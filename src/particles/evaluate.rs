use super::*;
use glam::{DQuat, DVec3, Vec3};
use serde_json::json;
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub color: [f32; 4],
    pub size: f32,
    pub angle: f32,
    pub aspect: f32,
    pub softness: f32,
    pub align_velocity: bool,
    pub rain_streak: bool,
    pub snowflake: bool,
    pub age: f32,
    pub material: u32,
}
#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub tick: u64,
    pub evaluated: u64,
    pub candidates: u64,
    pub alive: usize,
    pub expired: u64,
    pub budget_drops: u64,
    pub projection_drops: u64,
    pub work_limited: bool,
    pub rebuilds: u64,
    /// World wind field samples taken by `Wind` modules this tick.
    pub wind_samples: u64,
}
/// The effects a scene's abilities may play: every particle source named by
/// a program cue. The renderer prepares them while loading the scene.
#[derive(Debug, Default)]
pub struct Declared {
    pub(crate) key: (usize, usize),
    pub sources: Vec<String>,
    /// Emitter materials of the declared sources, for resident images.
    pub materials: Vec<Material>,
    /// Particle budget of the scene: the instance pool is sized for it.
    pub max_particles: u32,
}
#[derive(Default)]
pub struct Frame {
    /// Kept across [`Frame::clear`]: it belongs to the scene, not the tick.
    declared: Option<Arc<Declared>>,
    document: Option<Arc<Document>>,
    tick: Option<u64>,
    /// The world wind field the samples were evaluated in.
    wind: Option<usize>,
    pub samples: Vec<Sample>,
    pub materials: Vec<Material>,
    pub stats: Stats,
    pub(crate) rain_impacts: usize,
    pub(crate) channel_drops: usize,
    pub(crate) weather_start: Option<usize>,
    births: Vec<Birth>,
    compiled: Vec<Coefficients>,
}
fn hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn name(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |a, b| {
        (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
fn random(seed: u64, channel: u64) -> f64 {
    (hash(seed ^ channel.wrapping_mul(0x9e3779b97f4a7c15)) >> 11) as f64 * (1. / 9007199254740992.)
}
fn range(r: [f32; 2], u: f64) -> f64 {
    f64::from(r[0]) + (f64::from(r[1]) - f64::from(r[0])) * u
}
/// Closed-form x/v for dv/dt=a-drag*v. Stable as drag approaches zero.
pub fn trajectory(
    position: [f64; 3],
    velocity: [f64; 3],
    acceleration: [f64; 3],
    drag: f64,
    time: f64,
) -> ([f64; 3], [f64; 3]) {
    let p = DVec3::from(position);
    let v = DVec3::from(velocity);
    let a = DVec3::from(acceleration);
    if drag == 0. {
        return (
            (p + v * time + a * (0.5 * time * time)).to_array(),
            (v + a * time).to_array(),
        );
    }
    let z = drag * time;
    let decay = (-z).exp();
    let (first, second) = if z.abs() < 0.0001 {
        (
            time * (1. - z / 2. + z * z / 6. - z * z * z / 24.),
            time * time * (0.5 - z / 6. + z * z / 24. - z * z * z / 120.),
        )
    } else {
        let f = -(-z).exp_m1() / drag;
        (f, (time - f) / drag)
    };
    (
        (p + v * first + a * second).to_array(),
        (v * decay + a * first).to_array(),
    )
}
/// Air carriage of a particle: a velocity `u` that starts at zero and
/// relaxes toward the air at `response` per second, added to the authored
/// motion `base(t)`. Each of `steps` spans holds the air sampled at its
/// midpoint (predicted position, seconds since birth) and is integrated
/// exactly, so the result is a pure function of the particle's age and the
/// field. Returns the carried displacement and velocity.
fn carried(
    response: f64,
    time: f64,
    steps: u32,
    base: impl Fn(f64) -> DVec3,
    mut air: impl FnMut(DVec3, f64) -> DVec3,
) -> (DVec3, DVec3) {
    let h = time / f64::from(steps);
    let decay = (-response * h).exp();
    let first = -(-response * h).exp_m1() / response;
    let (mut x, mut u) = (DVec3::ZERO, DVec3::ZERO);
    for i in 0..steps {
        let at = (f64::from(i) + 0.5) * h;
        let w = air(base(at) + x + u * (0.5 * h), at);
        x += w * h + (u - w) * first;
        u = w + (u - w) * decay;
    }
    (x, u)
}
fn curve_time<'a>(
    time: f32,
    keys: impl Iterator<Item = (f32, &'a [f32])>,
) -> Option<(&'a [f32], &'a [f32], f32)> {
    let mut previous: Option<(f32, &[f32])> = None;
    for (t, v) in keys {
        if let Some((pt, pv)) = previous
            && time <= t
        {
            return Some((pv, v, ((time - pt) / (t - pt)).clamp(0., 1.)));
        }
        previous = Some((t, v));
    }
    None
}
#[derive(Clone, Copy)]
struct Birth {
    tick: u64,
    key: u64,
}
#[derive(Clone, Copy)]
struct Coefficients {
    offset: DVec3,
    acceleration: DVec3,
    drag: f64,
    wind: f64,
    wind_steps: u32,
    rotation: DQuat,
    seed: u64,
    axis: DVec3,
    side: DVec3,
    other: DVec3,
    cone_cos: f64,
}
impl Coefficients {
    fn new(s: &Source, p: &Placement, e: &Emitter) -> Self {
        let mut offset = DVec3::ZERO;
        let mut acceleration = DVec3::ZERO;
        let mut drag = 0.;
        let mut wind = 0.;
        let mut wind_steps = 1;
        for m in &e.modules {
            match m {
                Module::Wind { response, steps } => {
                    wind += f64::from(*response);
                    wind_steps = wind_steps.max(u32::from(*steps));
                }
                Module::Offset { value } => offset += DVec3::from(value.map(f64::from)),
                Module::Acceleration { value } => acceleration += DVec3::from(value.map(f64::from)),
                Module::Drag { coefficient } => drag += f64::from(*coefficient),
                _ => {}
            }
        }
        let rotation = DQuat::from_xyzw(
            f64::from(p.rotation[0]),
            f64::from(p.rotation[1]),
            f64::from(p.rotation[2]),
            f64::from(p.rotation[3]),
        )
        .normalize();
        let seed = hash(
            hash(u64::from(s.seed) ^ name(&s.id))
                ^ name(&p.id).rotate_left(17)
                ^ u64::from(p.seed)
                ^ name(&e.id).rotate_left(33)
                ^ u64::from(e.seed),
        );
        let axis = DVec3::from(e.direction.map(f64::from)).normalize();
        let side = axis.any_orthonormal_vector();
        let other = axis.cross(side);
        Self {
            offset,
            acceleration,
            drag,
            wind,
            wind_steps,
            rotation,
            seed,
            axis,
            side,
            other,
            cone_cos: f64::from(e.spread_degrees).to_radians().cos(),
        }
    }
}
impl Frame {
    /// Declares the effects of the scene's programs; cheap when unchanged.
    pub fn declare(&mut self, programs: &Arc<crate::programs::Document>, scene: &Arc<Document>) {
        let key = (
            Arc::as_ptr(programs) as usize,
            Arc::as_ptr(scene) as usize,
        );
        if self.declared.as_ref().is_some_and(|d| d.key == key) {
            return;
        }
        let mut sources: Vec<String> = programs
            .cues
            .iter()
            .filter_map(|c| c.particles.clone())
            .collect();
        sources.sort();
        sources.dedup();
        let materials = sources
            .iter()
            .filter_map(|id| scene.sources.iter().find(|s| s.id == *id))
            .flat_map(|s| s.emitters.iter().map(|e| e.material.clone()))
            .collect();
        let max_particles = if sources.is_empty() {
            0
        } else {
            scene.max_particles
        };
        self.samples
            .reserve(max_particles as usize - self.samples.len().min(max_particles as usize));
        self.declared = Some(Arc::new(Declared {
            key,
            sources,
            materials,
            max_particles,
        }));
    }
    pub fn declared(&self) -> Option<&Arc<Declared>> {
        self.declared.as_ref()
    }
    pub(crate) fn cache_key(&self) -> Option<(&Arc<Document>, u64)> {
        Some((self.document.as_ref()?, self.tick?))
    }
    /// Copy only the render payload into an LOD frame, without simulation caches.
    pub(crate) fn copy_draw_from(&mut self, source: &Self) {
        self.samples.clone_from(&source.samples);
        self.materials.clone_from(&source.materials);
        self.stats.clone_from(&source.stats);
        self.weather_start = source.weather_start;
        self.rain_impacts = source.rain_impacts;
        self.channel_drops = source.channel_drops;
    }
    pub(crate) fn start_weather(&mut self) -> u32 {
        // Rain and channel spray share a single transient tail and material.
        if self.weather_start.is_some() {
            return (self.materials.len() - 1) as u32;
        }
        let slot = self.materials.len() as u32;
        self.weather_start = Some(self.samples.len());
        self.materials.push(super::default_material());
        slot
    }
    pub fn clear(&mut self) {
        self.rain_impacts = 0;
        self.channel_drops = 0;
        self.weather_start = None;
        self.document = None;
        self.tick = None;
        self.wind = None;
        self.samples.clear();
        self.materials.clear();
        self.compiled.clear();
        self.births.clear();
        self.stats = Stats::default();
    }
    /// Evaluates the document at `tick`. `wind` is the world wind for
    /// emitters with a `Wind` module; its clock is taken from `tick`, so a
    /// preview tick sees the wind of that tick.
    pub fn update(
        &mut self,
        document: &Arc<Document>,
        tick: u64,
        wind: Option<&crate::wind::grid::Source>,
    ) {
        self.rain_impacts = 0;
        self.channel_drops = 0;
        if let Some(start) = self.weather_start.take() {
            self.samples.truncate(start);
            self.materials.pop();
        }
        let wind_key = wind.map(|w| Arc::as_ptr(&w.field) as usize);
        if self.tick == Some(tick)
            && self.wind == wind_key
            && self
                .document
                .as_ref()
                .is_some_and(|d| Arc::ptr_eq(d, document))
        {
            return;
        }
        self.wind = wind_key;
        let now = tick as f64 / 60.;
        let changed = self
            .document
            .as_ref()
            .is_none_or(|d| !Arc::ptr_eq(d, document));
        self.stats = Stats {
            tick,
            rebuilds: self.stats.rebuilds + 1,
            ..Default::default()
        };
        self.samples.clear();
        if changed {
            self.materials.clear();
            self.compiled.clear();
            for p in &document.instances {
                let s = document
                    .sources
                    .iter()
                    .find(|s| s.id == p.source)
                    .expect("validated effect source");
                for e in &s.emitters {
                    self.compiled.push(Coefficients::new(s, p, e));
                    let m = if let Some(recipe) = &e.material.procedural {
                        recipe
                            .instance(&format!("{}/{}", p.id, e.id))
                            .map(|r| {
                                let mut m = e.material.clone();
                                m.procedural = Some(Arc::new(r));
                                m
                            })
                            .unwrap_or_else(|| e.material.clone())
                    } else {
                        e.material.clone()
                    };
                    self.materials.push(m);
                }
            }
        }
        let work_limit = u64::from(document.max_particles) * 16;
        let mut material = 0;
        for p in &document.instances {
            let s = document.sources.iter().find(|s| s.id == p.source).unwrap();
            for e in &s.emitters {
                let slot = material;
                let c = self.compiled[slot as usize];
                material += 1;
                if !p.enabled || tick < p.start_tick {
                    continue;
                }
                let time = tick - p.start_tick;
                if time < u64::from(e.delay_ticks) {
                    continue;
                }
                let max_life = u64::from(e.lifetime_ticks[1]);
                let lo = time.saturating_sub(max_life - 1);
                self.births.clear();
                let births = &mut self.births;
                let rate = (f64::from(e.rate_per_second) * 1000.).round() as u128;
                let end = if s.looping {
                    time
                } else {
                    time.min(u64::from(s.duration_ticks) - 1)
                };
                let start = u64::from(e.delay_ticks);
                let available = (work_limit - self.stats.candidates)
                    .min(u64::from(e.max_particles) * 16) as usize;
                if end >= start && rate > 0 && available > 0 {
                    let high = u128::from(end - start) * rate / 60000;
                    let low = if lo > start {
                        u128::from(lo - start - 1) * rate / 60000 + 1
                    } else {
                        1
                    };
                    if high >= low {
                        let count = (high - low + 1).min(available as u128);
                        self.stats.work_limited |= high - low + 1 > count;
                        self.stats.budget_drops = self.stats.budget_drops.saturating_add(
                            (high - low + 1 - count).min(u128::from(u64::MAX)) as u64,
                        );
                        for n in 0..count {
                            let ordinal = high - n;
                            let born = (ordinal * 60000).div_ceil(rate) as u64 + start;
                            births.push(Birth {
                                tick: born,
                                key: hash(ordinal as u64)
                                    ^ hash((ordinal >> 64) as u64)
                                    ^ 0xA341316C,
                            });
                        }
                    }
                }
                if e.burst > 0 && available > 0 {
                    let period = u64::from(s.duration_ticks);
                    let high = (time - start) / period;
                    let high = if s.looping { high } else { 0 };
                    let low = if lo > start {
                        (lo - start).div_ceil(period)
                    } else {
                        0
                    };
                    if high >= low {
                        let mut full = false;
                        for cycle in (low..=high).rev() {
                            let born = cycle * period + start;
                            if born > time {
                                continue;
                            }
                            for n in 0..e.burst {
                                if births.len() >= available {
                                    self.stats.work_limited = true;
                                    full = true;
                                    break;
                                }
                                births.push(Birth {
                                    tick: born,
                                    key: hash(hash(cycle) ^ u64::from(n)) ^ 0xC8013EA4,
                                });
                            }
                            if full {
                                break;
                            }
                        }
                    }
                }
                births.sort_unstable_by_key(|b| (std::cmp::Reverse(b.tick), b.key));
                let mut accepted = 0;
                for b in births.drain(..) {
                    if self.stats.candidates >= work_limit {
                        self.stats.work_limited = true;
                        break;
                    }
                    self.stats.candidates += 1;
                    if accepted >= e.max_particles
                        || self.samples.len() >= document.max_particles as usize
                    {
                        self.stats.budget_drops += 1;
                        continue;
                    }
                    self.stats.evaluated += 1;
                    let key = hash(c.seed ^ b.key);
                    let life = e.lifetime_ticks[0]
                        + (hash(key) % u64::from(e.lifetime_ticks[1] - e.lifetime_ticks[0] + 1))
                            as u32;
                    let age = time - b.tick;
                    if age >= u64::from(life) {
                        self.stats.expired += 1;
                        continue;
                    }
                    let t = age as f64 / 60.;
                    let fraction = age as f32 / life as f32;
                    let az = random(key, 1) * std::f64::consts::TAU;
                    let z = 1. - 2. * random(key, 2);
                    let radius = (1. - z * z).sqrt();
                    let unit = DVec3::new(radius * az.cos(), z, radius * az.sin());
                    let spawn = match e.shape {
                        Shape::Point => DVec3::ZERO,
                        Shape::Sphere { radius } => {
                            unit * (f64::from(radius) * random(key, 3).cbrt())
                        }
                        Shape::Box { half_extents } => {
                            DVec3::new(
                                random(key, 3) * 2. - 1.,
                                random(key, 4) * 2. - 1.,
                                random(key, 5) * 2. - 1.,
                            ) * DVec3::from(half_extents.map(f64::from))
                        }
                        Shape::Disc { radius } => {
                            DVec3::new(az.cos(), 0., az.sin())
                                * (f64::from(radius) * random(key, 3).sqrt())
                        }
                    };
                    let cosine = 1. - random(key, 6) * (1. - c.cone_cos);
                    let sine = (1. - cosine * cosine).max(0.).sqrt();
                    let angle = random(key, 7) * std::f64::consts::TAU;
                    let initial = (c.axis * cosine
                        + (c.side * angle.cos() + c.other * angle.sin()) * sine)
                        * range(e.speed, random(key, 8));
                    let air = wind.filter(|_| c.wind > 0.).and_then(|w| {
                        let anchor = p.position.project(origin(), 1_000_000., 0.001).ok()?;
                        Some((w, DVec3::from(anchor.map(f64::from))))
                    });
                    let authored = |time: f64| {
                        let (pos, vel) = trajectory(
                            (spawn + c.offset).to_array(),
                            initial.to_array(),
                            c.acceleration.to_array(),
                            c.drag,
                            time,
                        );
                        (DVec3::from(pos), DVec3::from(vel))
                    };
                    let (mut pos, mut vel) = authored(t);
                    if let Some((w, anchor)) = air {
                        let scale = f64::from(p.scale);
                        let born = now - t;
                        let mut samples = 0;
                        let (x, u) = carried(
                            c.wind,
                            t,
                            c.wind_steps,
                            |at| authored(at).0,
                            |local, at| {
                                samples += 1;
                                let world = anchor + c.rotation * local * scale;
                                let flow = w.rotation.inverse()
                                    * w.field.sample(w.origin + w.rotation * world, born + at);
                                c.rotation.inverse() * flow / scale
                            },
                        );
                        self.stats.wind_samples += samples;
                        pos += x;
                        vel += u;
                    }
                    let mut rgba = std::array::from_fn(|c| {
                        e.color_min[c]
                            + (e.color_max[c] - e.color_min[c]) * random(key, 20 + c as u64) as f32
                    });
                    let mut size = range(e.size, random(key, 9)) as f32;
                    for m in &e.modules {
                        match m {
                            Module::Wave {
                                amplitude,
                                frequency_hz,
                            } => {
                                for c in 0..3 {
                                    let w = f64::from(frequency_hz[c]) * std::f64::consts::TAU;
                                    let phase = random(key, 40 + c as u64) * std::f64::consts::TAU;
                                    pos[c] += f64::from(amplitude[c])
                                        * ((w * t + phase).sin() - phase.sin());
                                    vel[c] += f64::from(amplitude[c]) * w * (w * t + phase).cos();
                                }
                            }
                            Module::ColorOverLife { keys } => {
                                if let Some((a, b, u)) = curve_time(
                                    fraction,
                                    keys.iter().map(|k| (k.time, k.value.as_slice())),
                                ) {
                                    for c in 0..4 {
                                        rgba[c] *= a[c] + (b[c] - a[c]) * u;
                                    }
                                }
                            }
                            Module::SizeOverLife { keys } => {
                                if let Some((a, b, u)) = curve_time(
                                    fraction,
                                    keys.iter()
                                        .map(|k| (k.time, std::slice::from_ref(&k.value))),
                                ) {
                                    size *= a[0] + (b[0] - a[0]) * u;
                                }
                            }
                            _ => {}
                        }
                    }
                    for (c, tint) in rgba.iter_mut().zip(p.tint) {
                        *c *= tint;
                    }
                    pos = c.rotation * pos * f64::from(p.scale);
                    vel = c.rotation * vel * f64::from(p.scale);
                    let projected = p
                        .position
                        .translated(pos.to_array())
                        .and_then(|w| w.project(origin(), 1_000_000., 0.001));
                    let Ok(position) = projected else {
                        self.stats.projection_drops += 1;
                        continue;
                    };
                    self.samples.push(Sample {
                        position,
                        velocity: Vec3::new(vel.x as f32, vel.y as f32, vel.z as f32).to_array(),
                        color: rgba,
                        size: size * p.scale,
                        angle: (range(e.rotation_radians, random(key, 10))
                            + range(e.angular_velocity, random(key, 11)) * t)
                            as f32,
                        aspect: e.aspect,
                        softness: e.softness,
                        align_velocity: e.align_velocity,
                        rain_streak: false,
                        snowflake: false,
                        age: fraction,
                        material: slot,
                    });
                    accepted += 1;
                }
            }
        }
        self.stats.alive = self.samples.len();
        self.document = Some(document.clone());
        self.tick = Some(tick);
    }
    pub fn inspect(&self) -> serde_json::Value {
        // Mean position per emitter slot: where each plume is, for checks.
        let mut slots = vec![(DVec3::ZERO, 0u32); self.materials.len()];
        for p in &self.samples {
            if let Some(slot) = slots.get_mut(p.material as usize) {
                slot.0 += DVec3::from(p.position.map(f64::from));
                slot.1 += 1;
            }
        }
        let centroids: Vec<_> = slots
            .iter()
            .map(|(sum, n)| (*n > 0).then(|| (*sum / f64::from(*n)).to_array()))
            .collect();
        json!({"stats":self.stats,"backend":"cpu_analytic_60hz","material_slots":self.materials.len(),"slot_centroids":centroids,"sample":self.samples.iter().take(16).map(|p|json!({"position":p.position,"velocity":p.velocity,"color":p.color,"size":p.size,"age":p.age})).collect::<Vec<_>>()})
    }
}
