//! Game-space dense gas and a local wake field. Both use the fixed wind frame.
//! Only the small optical wake follows a player. The inventory stays put.
use super::{transport::N, *};
use crate::{
    fluids::{self, BodySample},
    wind::grid::Source,
};
use glam::{Vec2, Vec3, Vec3Swizzles, Vec4, Vec4Swizzles};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const STEP: f32 = 0.05;
const CELL: f32 = 12. / N as f32;
#[derive(Default, Clone)]
pub(crate) struct Picture {
    pub layers: Arc<Vec<[f32; 4]>>,
    pub wake: Arc<Vec<[u8; 4]>>,
    pub origin: [f32; 4],
    pub tick: u64,
}
#[derive(Default)]
pub(crate) struct State {
    pub bodies: Vec<BodySample>,
    pub picture: Picture,
    pub inside: BTreeMap<String, Vec<usize>>,
    pub instances: BTreeMap<String, crate::identity::Reference>,
    pub tick: u64,
    pub events: VecDeque<Value>,
    pub sequence: u64,
    pub tags: Vec<Vec<String>>,
    pub names: Vec<String>,
    pub gas: Vec<Layer>,
    pub terrain: Vec<[f32; 4]>,
    pub environment: std::sync::Weak<crate::planet::environment::State>,
    pub initialized: bool,
    pub wake: Wake,
    pub last_ms: f64,
    pub saved: Option<Saved>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Saved {
    layers: Vec<(usize, String, String)>,
    inside: BTreeMap<String, Vec<usize>>,
    #[serde(default)]
    instances: BTreeMap<String, crate::identity::Reference>,
    sequence: u64,
}
impl State {
    pub fn save(&self) -> Option<Saved> {
        if self.saved.is_some() {
            return self.saved.clone();
        }
        if !self.initialized {
            return None;
        }
        Some(Saved {
            layers: self
                .gas
                .iter()
                .map(|g| {
                    (
                        g.zone,
                        crate::earthwork::pack(g.depth.iter().copied()),
                        crate::earthwork::pack(g.flux.iter().flatten().copied()),
                    )
                })
                .collect(),
            inside: self.inside.clone(),
            instances: self.instances.clone(),
            sequence: self.sequence,
        })
    }
    /// One index space for live events, restored contacts and program reactions.
    /// Authored gas slots keep their indices even when the gas is disabled.
    pub fn prepare_contacts(&mut self, scene: &crate::model::Scene) {
        self.names.clear();
        self.tags.clear();
        let mut register = |id: &str, kind: &str, tags: &[String]| {
            let mut tags = tags.to_vec();
            tags.extend([id.to_owned(), kind.to_owned()]);
            self.names.push(id.to_owned());
            self.tags.push(tags);
        };
        for z in &scene.mist.zones {
            register(&z.id, "gas", &z.tags);
        }
        if let Some(w) = scene
            .earthwork
            .simulated_water()
            .filter(|w| !w.liquids.is_empty())
        {
            for l in &w.liquids {
                register(&l.id, "liquid", &l.tags);
            }
            register(&w.medium.id, "liquid", &w.medium.tags);
        }
    }

    pub fn restore(
        &mut self,
        saved: Option<Saved>,
        scene: &crate::model::Scene,
        tick: u64,
    ) -> Result<()> {
        if let Some(s) = &saved {
            let doc = &scene.mist;
            self.prepare_contacts(scene);
            self.tick = tick;
            let expected = doc
                .zones
                .iter()
                .enumerate()
                .filter(|(_, z)| doc.enabled && z.enabled && z.dense.is_some())
                .map(|(i, _)| i);
            if !expected.eq(s.layers.iter().map(|v| v.0))
                || s.inside.values().flatten().any(|&i| i >= self.names.len())
            {
                return Err(invalid("Fluid save does not match its sources"));
            }
            for (_, d, f) in &s.layers {
                if crate::earthwork::unpack(d, N * N)?
                    .into_iter()
                    .chain(crate::earthwork::unpack(f, 4 * N * N)?)
                    .any(|x| !(0.0..=1e12).contains(&x))
                {
                    return Err(invalid("Invalid saved fluid volume"));
                }
            }
            self.sequence = s.sequence;
            self.instances.clone_from(&s.instances);
            self.inside = s.inside.clone();
        }
        self.saved = saved;
        Ok(())
    }
    pub fn inspect(&self, after: u64, points: &[[f32; 3]]) -> Value {
        json!({"last_step_ms":self.last_ms,"tick":self.tick,"flow_tick":self.picture.tick,"sequence":self.sequence,
            "first_available":self.events.front().map(|v|&v["sequence"]),
            "events":self.events.iter().filter(|v|v["sequence"].as_u64().unwrap_or(0)>after).take(128).collect::<Vec<_>>(),
            "contacts":self.inside.iter().map(|(actor,ids)|json!({"body":actor,"media":ids.iter().filter_map(|&i|self.names.get(i)).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "bodies":self.bodies.iter().take(128).collect::<Vec<_>>(),
            "wake_cells":self.wake.data.iter().filter(|v|v[0].abs()>0.025).count(),
            "currents":self.gas.iter().map(|g|json!({"zone":g.zone,"id":self.names.get(g.zone),"volume_m3":g.depth.iter().map(|&x|x as f64).sum::<f64>()*f64::from(g.dx*g.dx),"peak_m":g.depth.iter().copied().fold(0.,f32::max),"moving_cells":g.flux.iter().filter(|f|f.iter().any(|&q|q>0.001)).count(),
            "depth_m":points.iter().map(|p|g.cell(Vec3::from(*p)).map(|i|g.depth[i])).collect::<Vec<_>>() })).collect::<Vec<_>>()})
    }
}
pub(crate) struct Layer {
    pub zone: usize,
    pub slot: usize,
    pub depth: Vec<f32>,
    flux: Vec<[f32; 4]>,
    origin: Vec2,
    dx: f32,
    head: Vec<f32>,
    solid: Vec<f32>,
    neighbours: Vec<f32>,
}
impl Layer {
    pub fn new(zone: usize, slot: usize, z: &Zone, saved: Option<&Saved>) -> Self {
        let cfg = z.dense.as_ref().unwrap();
        let width = z.size[0] + z.bank.as_ref().unwrap().margin_m * 2.;
        let mut g = Self {
            zone,
            slot,
            depth: vec![cfg.initial_m; N * N],
            flux: vec![[0.; 4]; N * N],
            head: vec![0.; N * N],
            solid: vec![0.; N * N],
            neighbours: Vec::new(),
            dx: width / N as f32,
            origin: Vec3::from(z.center).xz() - width * 0.5,
        };
        if let Some((_, d, f)) = saved.and_then(|v| v.layers.iter().find(|v| v.0 == zone)) {
            g.depth = crate::earthwork::unpack(d, N * N).expect("validated depth");
            for (dst, src) in g.flux.iter_mut().zip(
                crate::earthwork::unpack(f, 4 * N * N)
                    .expect("validated flux")
                    .chunks_exact(4),
            ) {
                dst.copy_from_slice(src);
            }
        }
        g
    }
    pub fn cell(&self, p: Vec3) -> Option<usize> {
        let q = (p.xz() - self.origin) / self.dx;
        (q.min_element() >= 0. && q.max_element() < N as f32)
            .then(|| q.x as usize + q.y as usize * N)
    }
    fn pos(&self, i: usize) -> Vec2 {
        self.origin + (Vec2::new((i % N) as f32, (i / N) as f32) + 0.5) * self.dx
    }
    /// Collect the other partial depths before any component advances.
    /// The single-layer path never allocates or copies a second field.
    pub fn share_pressure(layers: &mut [Self], doc: &Document) {
        if layers.len() < 2 {
            return;
        }
        for i in 0..layers.len() {
            let (before, rest) = layers.split_at_mut(i);
            let (layer, after) = rest.split_first_mut().unwrap();
            layer.neighbours.fill(0.);
            let floor = |l: &Self| doc.zones[l.zone].bank.as_ref().unwrap().follow_ground;
            for other in before.iter().chain(after.iter()) {
                let span = layer.dx * N as f32;
                if floor(layer) != floor(other)
                    || (layer.origin + span).cmple(other.origin).any()
                    || (other.origin + other.dx * N as f32)
                        .cmple(layer.origin)
                        .any()
                {
                    continue;
                }
                layer.neighbours.resize(N * N, 0.);
                for j in 0..N * N {
                    if let Some(k) = other.cell(layer.pos(j).extend(0.).xzy()) {
                        layer.neighbours[j] += other.depth[k];
                    }
                }
            }
        }
    }
    pub fn publish(&self, z: &Zone, terrain: &[[f32; 4]], out: &mut [[f32; 4]]) {
        for (i, dst) in out.iter_mut().enumerate() {
            let f = self.flux[i];
            let d = self.depth[i];
            let vel = (Vec2::new(f[0] - f[1], f[2] - f[3]) / (self.dx * d.max(0.02)))
                .clamp_length_max(5.);
            *dst = [d.min(z.size[1]), vel.x, vel.y, terrain[i][0]];
        }
    }
    pub fn advance(
        &mut self,
        doc: &Document,
        climate: &Climate,
        time: f64,
        wind: &Source,
        terrain: &[[f32; 4]],
        bodies: &[BodySample],
    ) {
        let z = &doc.zones[self.zone];
        let cfg = z.dense.as_ref().unwrap();
        let b = z.bank.as_ref().unwrap();
        let area = self.dx * self.dx;
        let mut point = Vec3::from(z.center);
        let mut rate = cfg.rate_m3_s * z.weight(time);
        let mut radius = z.size[0] * 0.5;
        if let Some(id) = &cfg.feed_from {
            let src = doc.zones.iter().find(|v| v.id == *id).unwrap();
            let path = sources::Medium::prepare(src, climate, time, Some(wind));
            let hit = path.and_then(|m| {
                m.path.into_iter().find(|v| {
                    let p = Vec3::new(v[0], v[1], v[2]);
                    v[3] > 0.
                        && self.cell(p).is_some_and(|i| {
                            p.y <= terrain[i][0] + self.depth[i] + 0.5 * src.size[1]
                        })
                })
            });
            if let Some(v) = hit {
                point = Vec3::new(v[0], v[1], v[2]);
                rate *= v[3];
                radius = src.size[0] * 0.5;
            } else {
                rate = 0.;
            }
        }
        let r = radius.max(self.dx);
        let mut total = 0.;
        if rate > 0. {
            for i in 0..N * N {
                let f = (1. - self.pos(i).distance_squared(point.xz()) / (r * r)).max(0.);
                self.head[i] = f;
                total += f;
            }
            if total > 0. {
                for (d, f) in self.depth.iter_mut().zip(&self.head) {
                    *d += rate * STEP / area * (*f / total);
                }
            }
        }
        self.solid.fill(0.);
        for body in bodies {
            let mid = (body.center.xz() - self.origin) / self.dx;
            let reach = body.radius() / self.dx + 1.;
            let a = (mid - reach)
                .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                .as_uvec2();
            let end = (mid + reach)
                .ceil()
                .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                .as_uvec2();
            for y in a.y..end.y {
                for x in a.x..end.x {
                    let i = (y as usize) * N + x as usize;
                    let occupied =
                        body.obstruction(self.pos(i), terrain[i][0], self.depth[i], self.dx);
                    self.solid[i] = self.solid[i].max(occupied);
                    let v = body.velocity;
                    for (f, s) in self.flux[i].iter_mut().zip([v.x, -v.x, v.z, -v.z]) {
                        *f += s.clamp(0., 12.) * occupied * self.dx * 0.3;
                    }
                }
            }
        }
        let g = 9.81 * (1. - cfg.relative_density.recip());
        let steps = ((STEP * (g * self.depth.iter().copied().fold(0., f32::max)).sqrt() * 2.
            / self.dx)
            .ceil() as usize)
            .clamp(1, 6);
        let dt = STEP / steps as f32;
        let loss = (-dt / b.decay_s).exp();
        let restore = if cfg.recovery_s > 0. {
            (1. - (-dt / cfg.recovery_s).exp()) * z.weight(time)
        } else {
            0.
        };
        let damping = (-dt * cfg.friction).exp();
        let air = wind.field.at_time(time);
        let mut flow = [Vec2::ZERO; 16];
        for (i, v) in flow.iter_mut().enumerate() {
            let p =
                self.origin + Vec2::new((i % 4) as f32, (i / 4) as f32) * (self.dx * N as f32 / 3.);
            let w = air
                .sample(glam::DVec3::new(p.x as f64, z.center[1] as f64, p.y as f64))
                .as_vec3();
            *v = (w.xz() * z.wind + Vec3::from(z.drift).xz()).clamp_length_max(20.);
        }
        for _ in 0..steps {
            for (i, h) in self.head.iter_mut().enumerate() {
                *h = terrain[i][0]
                    + self.depth[i]
                    + self.solid[i]
                    + self.neighbours.get(i).copied().unwrap_or(0.);
            }
            for i in 0..N * N {
                let d = self.depth[i];
                if d < 1e-6 {
                    self.flux[i] = [0.; 4];
                    continue;
                }
                let x = i % N;
                let y = i / N;
                let uv = Vec2::new(x as f32, y as f32) * (3. / N as f32);
                let j = uv.x as usize + 4 * uv.y as usize;
                let v = flow[j]
                    .lerp(flow[j + 1], uv.x.fract())
                    .lerp(flow[j + 4].lerp(flow[j + 5], uv.x.fract()), uv.y.fract());
                let fraction = d / (d + self.neighbours.get(i).copied().unwrap_or(0.));
                let gust = b.turbulence * 0.22;
                let v = v + Vec2::new(
                    (y as f32 * 0.24 + time as f32).sin(),
                    (x as f32 * 0.21 - time as f32).cos(),
                ) * gust;
                for (a, (k, valid, s)) in [
                    (i + 1, x < N - 1, v.x),
                    (i.wrapping_sub(1), x > 0, -v.x),
                    (i + N, y < N - 1, v.y),
                    (i.wrapping_sub(N), y > 0, -v.y),
                ]
                .into_iter()
                .enumerate()
                {
                    let (jump, other, pass) = if valid {
                        (
                            self.head[i] - self.head[k],
                            self.depth[k],
                            1. - terrain[i][1].max(terrain[k][1]),
                        )
                    } else {
                        (0., 0., 1.)
                    };
                    let force =
                        fluids::pipe(self.flux[i][a], damping, dt * g * self.dx * fraction, jump);
                    self.flux[i][a] = (force
                        + dt * (s.max(0.) * d * self.dx + cfg.diffusion * (d - other).max(0.)))
                        * pass;
                }
                fluids::limit(&mut self.flux[i], dt, d * area);
            }
            for i in 0..N * N {
                let q = self.flux[i];
                let mut incoming = 0.;
                if i % N != 0 {
                    incoming += self.flux[i - 1][0];
                }
                if i % N < N - 1 {
                    incoming += self.flux[i + 1][1];
                }
                if i >= N {
                    incoming += self.flux[i - N][2];
                }
                if i < N * (N - 1) {
                    incoming += self.flux[i + N][3];
                }
                self.depth[i] = ((self.depth[i] + (incoming - q.iter().sum::<f32>()) * dt / area)
                    * loss)
                    .max(0.);
                self.depth[i] += restore * (cfg.initial_m - self.depth[i]).max(0.);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct PreviewWake {
    pub bodies: Vec<BodySample>,
    pub wake: Wake,
    pub picture: Picture,
}

#[derive(Default)]
pub(crate) struct Wake {
    // Relative concentration, world height and horizontal displacement.
    data: Vec<Vec4>,
    scratch: Vec<Vec4>,
    origin: Vec2,
    last: BTreeMap<String, (Option<crate::identity::Reference>, Vec3)>,
}
impl Wake {
    pub fn update(&mut self, bodies: &[BodySample], wind: &Source, picture: &mut Picture) {
        let Some(focus) = bodies.iter().find(|b| b.player).or_else(|| bodies.first()) else {
            *self = Self::default();
            picture.wake = Arc::default();
            picture.origin = [0.; 4];
            return;
        };
        let origin = ((focus.center.xz() / CELL).floor() - N as f32 * 0.5) * CELL;
        self.data.resize(N * N, Vec4::ZERO);
        self.scratch.resize(N * N, Vec4::ZERO);
        let air = wind
            .field
            .at_time(wind.time)
            .sample(focus.center.as_dvec3())
            .as_vec3()
            .xz();
        let shift = ((origin - self.origin) / CELL).round().as_ivec2();
        let air_step = air * (0.12 * STEP / CELL);
        for i in 0..N * N {
            let at = glam::IVec2::new((i % N) as i32, (i / N) as i32) + shift;
            let inside = |p: glam::IVec2, side: i32| p.min_element() >= 0 && p.max_element() < side;
            let index = |p: glam::IVec2| p.y as usize * N + p.x as usize;
            let drift = if inside(at, N as i32) {
                self.data[index(at)].zw() * (STEP / CELL)
            } else {
                Vec2::ZERO
            };
            let from = at.as_vec2() - air_step - drift;
            let base = from.floor().as_ivec2();
            self.scratch[i] = if inside(base, N as i32 - 1) {
                let j = index(base);
                let f = from - base.as_vec2();
                let row = |k: usize| self.data[k].lerp(self.data[k + 1], f.x);
                let mut v = row(j).lerp(row(j + N), f.y);
                v.x *= 0.949;
                v.z *= 0.91;
                v.w *= 0.91;
                v
            } else {
                Vec4::ZERO
            };
        }
        std::mem::swap(&mut self.data, &mut self.scratch);
        self.origin = origin;
        let mut next = BTreeMap::new();
        for b in bodies {
            let p = b.center;
            let old = self
                .last
                .get(&b.id)
                .filter(|(id, q)| *id == b.instance && p.distance_squared(*q) < 9.)
                .map_or(p, |v| v.1);
            let speed = ((p - old).xz() / STEP - air * 0.12).length().min(10.);
            let motion = (p - old).xz();
            let flow = (motion / STEP - air * 0.12).normalize_or_zero();
            let lateral = Vec2::new(-flow.y, flow.x);
            let moving = (speed / 4.).min(1.);
            let r = (b.radius() * (1. + 0.48 * moving)).clamp(0.11, 3.);
            let reach = r * 3. + CELL;
            {
                let a = old.xz();
                let end = p.xz();
                let lo = ((a.min(end) - reach - origin) / CELL)
                    .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                    .as_uvec2();
                let hi = ((a.max(end) + reach - origin) / CELL)
                    .ceil()
                    .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                    .as_uvec2();
                for y in lo.y..hi.y {
                    for x in lo.x..hi.x {
                        let pos = origin + (Vec2::new(x as f32, y as f32) + 0.5) * CELL;
                        let t = ((pos - a).dot(motion) / motion.length_squared().max(0.00001))
                            .clamp(0., 1.);
                        let delta = (pos - a - motion * t) / r;
                        let d = delta.length();
                        if d > 3. {
                            continue;
                        }
                        let j = y as usize * N + x as usize;
                        let core = (1.55 - d).clamp(0., 1.);
                        let edge = (1. - (d - 1.65).abs()).max(0.);
                        // Divert parcels to either side of the swept body.
                        // The outside of each lobe turns back into the trail.
                        let radial = delta.normalize_or_zero();
                        let side = radial.dot(lateral);
                        let bend = lateral * side + flow * (0.48 - 0.85 * side * side);
                        let push = (bend + radial * 0.48) * (moving * (core + edge) * 0.29);
                        let v = &mut self.data[j];
                        let displacement = (v.zw() + push).clamp_length_max(0.82);
                        v.z = displacement.x;
                        v.w = displacement.y;
                        v.x = (v.x * (1. - 0.45 * core) + moving * edge * 0.29
                            - core * (0.56 + 0.69 * moving))
                            .clamp(-1., 0.78);
                        v.y = b.foot() + b.half.y.min(0.74);
                    }
                }
            }
            next.insert(b.id.clone(), (b.instance, p));
        }
        self.last = next;
        picture.origin = [origin.x, origin.y, focus.center.y, CELL * N as f32];
        let image = Arc::make_mut(&mut picture.wake);
        image.resize(N * N, [0; 4]);
        for (v, pixel) in self.data.iter().zip(image) {
            *pixel = [
                (v[0] * 127. + 128.).round() as u8,
                ((v[1] - focus.center.y) * 16. + 128.).round() as u8,
                (v.z * 127. + 128.).round() as u8,
                (v.w * 127. + 128.).round() as u8,
            ];
        }
    }
}
