//! Bounded world-space humidity map. Re-index trees only on scene changes.
//! Wet columns come from the live simulation, not a scan of rendered triangles.
use super::*;
use crate::{earthwork::Grid, meshes, wind::grid::Source};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};
pub(super) const SIDE: usize = 96;
pub(super) const PATH: usize = 13;

#[derive(Default)]
pub(crate) struct Frame {
    pub(crate) fluids: super::interaction::Picture,
    pub(super) doc: Option<Arc<Document>>,
    pub(super) tick: u64,
    pub(crate) weather: Option<[f32; 3]>,
    pub(crate) tangent: Option<(glam::DVec3, glam::DQuat)>,
    pub(super) revision: u64,
    pub(super) banks: Arc<Vec<[f32; 4]>>,
    pub(super) environment: std::sync::Weak<crate::planet::environment::State>,
    trees: HashMap<(i32, i32), Vec<Vec3>>,
    pub(super) map: Arc<Vec<[f32; 4]>>,
    pub(super) map_id: u64,
    pub(super) placement: [f32; 4],
    pub(super) wet: usize,
    stamp: Option<(i32, i32, u64)>,
}
impl Frame {
    /// LOD adapters keep the same environmental inputs without copying the tree index.
    pub(crate) fn inherit(&mut self, source: &Self) {
        self.fluids.clone_from(&source.fluids);
        self.doc.clone_from(&source.doc);
        self.tick = source.tick;
        self.weather = source.weather;
        self.revision = source.revision;
        self.environment.clone_from(&source.environment);
        self.banks.clone_from(&source.banks);
        self.tangent = source.tangent;
        self.wet = source.wet;
        self.map_id = source.map_id;
        self.placement = source.placement;
        self.map.clone_from(&source.map);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update(
        &mut self,
        doc: &Arc<Document>,
        tick: u64,
        revision: u64,
        grids: &[Grid],
        meshes: &meshes::Document,
        botany: &[crate::botany::Recipe],
        eye: [f32; 3],
        planet: Option<&crate::planet::runtime::World>,
    ) {
        self.tangent = None;
        self.weather = None;
        if !doc.active() {
            if self.doc.is_some() {
                *self = Self::default();
            }
            return;
        }
        let a = &doc.automatic;
        let environment = planet
            .and_then(|w| w.environment.as_ref())
            .map(Arc::downgrade)
            .unwrap_or_default();
        let world_changed = self.revision != revision || !self.environment.ptr_eq(&environment);
        let previous = self.doc.as_ref();
        let edited = previous.is_none_or(|p| !Arc::ptr_eq(p, doc));
        if world_changed || (edited && previous.is_none_or(|p| !p.same_bank_layout(doc))) {
            self.banks = Arc::new(transport::surfaces(doc, grids, planet, meshes, botany));
        }
        if world_changed || (edited && previous.is_none_or(|p| {
            let old = &p.automatic;
            old.enabled != a.enabled || (old.forest > 0.) != (a.forest > 0.)
                || old.canopy_assets != a.canopy_assets || old.canopy_radius_m != a.canopy_radius_m
                || p.distance_m != doc.distance_m
        })) {
            self.trees.clear();
            self.stamp = None;
            self.wet = 0;
            self.map = Arc::default();
            if a.enabled && a.forest > 0. {
                let mut assets: HashSet<_> = a.canopy_assets.iter().cloned().collect();
                assets.extend(botany.iter().map(|b| format!("{}_wood", b.prefix)));
                let roots = meshes
                    .instances
                    .iter()
                    .filter(|i| assets.contains(&i.asset))
                    .map(|i| Vec3::from(i.position));
                // Co-located crowns share one source. Keeping one root per
                // quarter-radius bin also bounds work under very dense forests.
                let spacing = (a.canopy_radius_m * 0.25).max(doc.distance_m / (SIDE - 10) as f32);
                let mut occupied = HashSet::new();
                let backdrop = grids
                    .iter()
                    .filter_map(|g| g.backdrop.get())
                    .flat_map(|(_, roots)| roots.iter().copied());
                let planetary = planet
                    .and_then(|w| w.environment.as_ref())
                    .and_then(|e| Some((e, e.mist_anchor()?)))
                    .into_iter()
                    .flat_map(|(e, anchor)| e.mist_trees(anchor).map(|(root, _)| root));
                for p in roots.chain(backdrop).chain(planetary) {
                    if !occupied.insert((
                        (p.x / spacing).floor() as i32,
                        (p.z / spacing).floor() as i32,
                    )) {
                        continue;
                    }
                    self.trees
                        .entry(((p.x / 16.).floor() as i32, (p.z / 16.).floor() as i32))
                        .or_default()
                        .push(p);
                }
            }
        }
        if world_changed || edited {
            self.environment = environment;
            self.revision = revision;
            self.doc = Some(doc.clone());
            self.stamp = None;
        }
        self.tick = tick;
        if !a.enabled || (grids.is_empty() && self.trees.is_empty()) {
            return;
        }
        let step = doc.distance_m * 2. / (SIDE - 10) as f32;
        let x = (eye[0] / step).floor() as i32;
        let z = (eye[2] / step).floor() as i32;
        let x = x.div_euclid(4) * 4;
        let z = z.div_euclid(4) * 4;
        let key = (x, z, tick / 12);
        if self.stamp == Some(key) {
            return;
        }
        self.stamp = Some(key);
        let base = Vec2::new(x as f32, z as f32) * step - Vec2::splat(step * (SIDE / 2) as f32);
        self.placement = [base.x, base.y, step, SIDE as f32];
        self.map_id = crate::earthwork::drawn::next_revision();
        let map = Arc::make_mut(&mut self.map);
        map.resize(SIDE * SIDE, [0.; 4]);
        map.fill([0.; 4]);
        for g in grids {
            for (i, t) in map.iter_mut().enumerate() {
                let p = base + step * Vec2::new((i % SIDE) as f32, (i / SIDE) as f32);
                let Some(c) = g.column_at(p.x, p.y) else {
                    continue;
                };
                let mut y = g.column_top(c);
                let mut moisture = g.moisture.get(c).copied().unwrap_or(0.) * a.soil;
                let mut spray = 0.;
                if g.water_depth(c) > crate::earthwork::water::WET
                    && let Some((surface, _, flow)) =
                        crate::earthwork::water::at(g, Vec3::new(p.x, 0., p.y))
                {
                    y = surface;
                    let speed = flow.length();
                    let moving = (speed / 0.65).clamp(0., 1.);
                    moisture = a.water + (a.rivers - a.water) * moving;
                    spray = a.spray * ((speed - 1.5) * 0.25).clamp(0., 1.);
                }
                *t = [y, moisture, spray, 1.];
            }
        }
        let r = a.canopy_radius_m.max(step * 0.8);
        let lo = ((base - Vec2::splat(r)) / 16.).floor().as_ivec2();
        let hi = ((base + Vec2::splat(step * SIDE as f32 + r)) / 16.)
            .floor()
            .as_ivec2();
        for k in lo.y..=hi.y {
            for j in lo.x..=hi.x {
                let Some(roots) = self.trees.get(&(j, k)) else {
                    continue;
                };
                for p in roots {
                    let at = (Vec2::new(p.x, p.z) - base) / step;
                    let range = |v: f32| {
                        ((v - r / step).ceil().max(0.) as usize)
                            ..(((v + r / step).floor() + 1.) as usize).min(SIDE)
                    };
                    for z in range(at.y) {
                        for x in range(at.x) {
                            let d =
                                (Vec2::new(x as f32, z as f32) - at).length_squared() * step * step
                                    / (r * r);
                            let strength = a.forest * (1. - d).max(0.);
                            let t = &mut map[z * SIDE + x];
                            if strength > t[1] {
                                if t[3] == 0. {
                                    t[0] = p.y;
                                    t[3] = 1.;
                                }
                                t[1] = strength;
                            }
                        }
                    }
                }
            }
        }
        self.wet = map.iter().filter(|p| p[1] + p[2] > 0.).count();
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Medium {
    center: [f32; 4],
    radius: [f32; 4],
    color: [f32; 4],
    optics: [f32; 4],
    motion: [f32; 4],
    low: [f32; 4],
    high: [f32; 4],
    pub(crate) path: [[f32; 4]; PATH],
    flow: [[f32; 4]; 27],
    pub(super) bank: [f32; 4],
    pub(super) detail: [f32; 4],
}

pub(crate) fn activity(z: &Zone, a: &Climate) -> f32 {
    if !z.environmental() {
        return 1.;
    }
    if !a.enabled {
        return 0.;
    }
    match z.kind {
        Kind::Forest => a.forest,
        Kind::Water => a.water,
        _ => a.soil,
    }
}

impl Medium {
    pub(super) fn scale(&self) -> f32 {
        self.optics[2]
    }
    pub(super) fn speed(&self) -> Vec2 {
        Vec2::new(self.flow[13][0], self.flow[13][2])
    }
    pub(crate) fn prepare(
        z: &Zone,
        a: &Climate,
        time: f64,
        wind: Option<&Source>,
        eye: Vec3,
        far: f32,
    ) -> Option<Self> {
        let weight = z.weight(time);
        if !z.enabled
            || (z.bank.is_none() && !z.release && weight == 0.)
            || (z.environmental() && activity(z, a) == 0.)
            || (z.bank.is_none() && time < f64::from(z.start_s))
            || (z.bank.is_none() && z.mode == Mode::Add && z.density == 0.)
        {
            return None;
        }
        let center = Vec3::from(z.center);
        let radius = Vec3::from(z.size) * 0.5;
        let (s, c) = z.yaw_degrees.to_radians().sin_cos();
        let span = Vec3::new(
            c.abs() * radius.x + s.abs() * radius.z,
            radius.y,
            c.abs() * radius.z + s.abs() * radius.x,
        );
        let mut low = center - span;
        let mut high = center + span;
        let mut path = [[0.; 4]; PATH];
        let drift = Vec3::from(z.drift);
        let wind = wind.filter(|_| z.wind > 0.);
        if z.release {
            let mut any = false;
            let mut last_position = center;
            for (i, sample) in path.iter_mut().enumerate() {
                let age = z.lifetime_s * i as f32 / (PATH - 1) as f32;
                let birth = time - f64::from(age);
                let w = z.weight(birth);
                if w == 0. && birth < 0. {
                    *sample = if i > 0 {
                        last_position.extend(0.).to_array()
                    } else {
                        center.extend(0.).to_array()
                    };
                    continue;
                }
                any |= w > 0.;
                let mut p = center;
                // Reconstruct a different parcel for each birth, not a streamline
                // of today's wind. The analytic field resolves sub-grid vortices.
                let n = i.max(1);
                let dt = age / n as f32;
                for j in 0..n {
                    let t = (j as f32 + 0.5) * dt;
                    let mut v = drift + Vec3::Y * z.rise_mps * (-z.cooling * t).exp();
                    if let Some(w) = wind {
                        let field = w.field.at_time(birth + f64::from(t));
                        let mid =
                            p + 0.5 * dt * (v + z.wind * field.sample(p.as_dvec3()).as_vec3());
                        v += z.wind * field.sample(mid.as_dvec3()).as_vec3();
                    }
                    p += dt * v;
                }
                last_position = p;
                let extent = span + Vec3::splat(age * z.spread);
                low = low.min(p - extent);
                high = high.max(p + extent);
                let condensation = if z.kind == Kind::Steam {
                    let cold = ((35. - a.temperature_c) / 60.).clamp(0., 1.);
                    1. - (-age * (0.4 + 3. * a.humidity + 2. * cold)).exp()
                } else {
                    1.
                };
                *sample = p
                    .extend(w * condensation * (1. - age / z.lifetime_s).max(0.))
                    .to_array();
            }
            if !any {
                return None;
            }
        }
        if let Some(b) = &z.bank {
            let margin = Vec3::new(b.margin_m, 0., b.margin_m);
            low -= margin;
            high += margin;
        } else if eye.distance_squared(eye.clamp(low, high)) > far * far {
            return None;
        }
        let mut flow = [[0.; 4]; 27];
        let snapshot = wind.map(|w| w.field.at_time(time));
        for (i, f) in flow.iter_mut().enumerate() {
            let p = center
                + (high - low)
                    * 0.5
                    * (Vec3::new((i % 3) as f32, ((i / 3) % 3) as f32, (i / 9) as f32) - Vec3::ONE)
                    * 0.6;
            let v = snapshot
                .as_ref()
                .map_or(Vec3::ZERO, |w| w.sample(p.as_dvec3()).as_vec3());
            *f = (drift + z.wind * v).extend(0.).to_array();
        }
        if let Some(d) = &z.dense {
            path[0] = [d.initial_m, 0., 0., -1.];
        }
        Some(Self {
            center: center.extend(z.mode as u32 as f32).to_array(),
            radius: radius.extend(z.shape as u32 as f32).to_array(),
            color: Vec3::from(z.color).extend(z.density).to_array(),
            optics: [z.softness, z.variation, z.scale_m, z.scattering],
            motion: [
                s,
                c,
                if z.release {
                    z.spread * z.lifetime_s
                } else {
                    -1.
                },
                if z.environmental() {
                    activity(z, a)
                } else {
                    -1.
                },
            ],
            low: low.extend(if z.release { 1. } else { weight }).to_array(),
            high: high.extend(z.rise_mps).to_array(),
            path,
            flow,
            bank: z
                .bank
                .as_ref()
                .map_or([0.; 4], |b| [0., b.refill_s, b.decay_s, b.settling_mps]),
            detail: z
                .bank
                .as_ref()
                .map_or([0.; 4], |b| [b.turbulence, b.cohesion, 0., 0.]),
        })
    }
}
