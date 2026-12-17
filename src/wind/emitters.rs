//! Wind emitters: local air sources that live in the simulation and add to
//! the world field wherever it is sampled (free bodies, particles, hair, the
//! GPU grid, debug arrows). A blower, a fan or a landing craft is a jet; an
//! explosion or a shock wave is a pulse; a smoke ring is a vortex ring; a
//! fast vehicle drags a wake. Emitters are commands or program effects at
//! runtime: their state is saved, replayed and replicated like the rest of
//! the simulation.
//!
//! Only the vortex ring is divergence-free (the curl of a compact potential,
//! like the field's vortices). Jets, pulses, the ground spread of a jet and
//! wakes push air without a return flow; consumers only read velocities, so
//! the missing return flow is not visible.
use super::*;

/// Live emitters in a world.
pub const MAX_EMITTERS: usize = 32;
/// Simulation ticks per second (the field clock is tick / 60).
const TICK_HZ: f64 = 60.;

fn fade() -> f64 {
    0.25
}
fn two() -> f64 {
    2.
}
fn one() -> f64 {
    1.
}
fn forward() -> [f64; 3] {
    [0., 0., -1.]
}

/// One local source of air.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    /// Unique among live emitters; emitting an ID again replaces it.
    pub id: String,
    pub shape: Shape,
    /// Where the emitter sits and where it points. Jets and wakes follow it
    /// every tick; pulses and rings start from it and then travel freely.
    #[serde(default)]
    pub anchor: Anchor,
    /// None runs until stopped; a pulse also ends when its front reaches
    /// `reach`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// Smooth onset, end and stop.
    #[serde(default = "fade")]
    pub fade_seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// Air blown from a nozzle along the anchor direction, from a cylinder
    /// (`spread_degrees` 0) to a cone. Negative speed draws air in.
    Jet {
        /// m/s at the nozzle, on the axis.
        speed: f64,
        nozzle_radius: f64,
        /// Half angle of the cone; 0 is a cylinder.
        #[serde(default)]
        spread_degrees: f64,
        /// Metres along the axis where the jet has died out.
        range: f64,
        /// Exponent of `(1 - (r/R)²)` across the jet: higher is a narrower core.
        #[serde(default = "two")]
        radial_falloff: f64,
        /// Exponent of `(1 - (a/range)²)` along the jet; 0 keeps full speed
        /// until the end. A cone also slows as it widens (`nozzle / radius`).
        #[serde(default = "one")]
        axial_falloff: f64,
        /// Spread along a surface the jet hits (a landing craft's downwash).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ground: Option<GroundSpread>,
    },
    /// A front that leaves the anchor at `front_speed` and pushes air away
    /// from it (an explosion, a shock wave, a forceful ability). Negative
    /// peak speed pulls air in.
    Pulse {
        /// m/s at the start; it fades to nothing at `reach`.
        peak_speed: f64,
        front_speed: f64,
        /// Width of the pushing shell.
        thickness: f64,
        reach: f64,
        #[serde(default)]
        form: PulseForm,
    },
    /// A smoke ring: a toroidal vortex that travels along the anchor
    /// direction, air flowing forward through its hole.
    Ring {
        ring_radius: f64,
        /// Radius of the swirling core around the ring; the air it moves
        /// reaches twice the ring radius and flows through the hole.
        core_radius: f64,
        /// Swirl speed at the edge of the core, m/s.
        peak_speed: f64,
        /// m/s along the anchor direction.
        travel_speed: f64,
    },
    /// Air dragged behind and pushed aside by a moving anchor (a vehicle
    /// flying low over grass). Nothing moves while the anchor stands still.
    Wake {
        /// Metres behind the anchor.
        length: f64,
        radius: f64,
        /// Fraction of the anchor speed carried along behind it.
        drag: f64,
        /// Fraction of the anchor speed pushed outward from its path.
        push: f64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GroundSpread {
    /// Radius of the spread around the impact point.
    pub reach: f64,
    /// Height of the layer that spreads.
    pub thickness: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PulseForm {
    /// An expanding sphere.
    #[default]
    Sphere,
    /// An expanding ring in the plane across the anchor direction.
    Ring,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Anchor {
    /// A fixed place in scene coordinates.
    Point {
        position: [f64; 3],
        #[serde(default = "forward")]
        direction: [f64; 3],
    },
    /// An entity's pose, every tick. `offset` and `direction` are in the
    /// entity frame (forward is -Z; NPCs turn with their facing).
    Entity {
        entity: String,
        /// A mechanics socket of the entity, added to `offset`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        socket: Option<String>,
        #[serde(default)]
        offset: [f64; 3],
        #[serde(default = "forward")]
        direction: [f64; 3],
    },
}
impl Default for Anchor {
    fn default() -> Self {
        Self::Point {
            position: [0.; 3],
            direction: forward(),
        }
    }
}

fn unit(v: [f64; 3]) -> bool {
    vec(v, 2.) && (DVec3::from_array(v).length() - 1.).abs() < 1e-3
}

impl Emitter {
    pub fn validate(&self) -> Result<()> {
        if self.id.is_empty()
            || self.id.len() > 96
            || self
                .duration_seconds
                .is_some_and(|d| !bounded(d, 0.02, 1e6))
            || !bounded(self.fade_seconds, 0.01, 60.)
        {
            return Err(invalid(
                "Wind emitter: ID 1..96 bytes, duration 0.02..1e6 s, fade 0.01..60 s",
            ));
        }
        match &self.anchor {
            Anchor::Point {
                position,
                direction,
            } => {
                if !vec(*position, MAX_COORDINATE) || !unit(*direction) {
                    return Err(invalid(
                        "Wind emitter point: finite position and a unit direction",
                    ));
                }
            }
            Anchor::Entity {
                entity,
                socket,
                offset,
                direction,
            } => {
                if entity.is_empty()
                    || socket.as_ref().is_some_and(|s| s.is_empty())
                    || !vec(*offset, 1000.)
                    || !unit(*direction)
                {
                    return Err(invalid(
                        "Wind emitter entity: an entity, offset within 1000 m and a unit direction",
                    ));
                }
            }
        }
        let ok = match &self.shape {
            Shape::Jet {
                speed,
                nozzle_radius,
                spread_degrees,
                range,
                radial_falloff,
                axial_falloff,
                ground,
            } => {
                bounded(*speed, -200., 200.)
                    && bounded(*nozzle_radius, 0.01, 100.)
                    && bounded(*spread_degrees, 0., 80.)
                    && bounded(*range, 0.1, 1000.)
                    && bounded(*radial_falloff, 0.5, 8.)
                    && bounded(*axial_falloff, 0., 8.)
                    && ground.as_ref().is_none_or(|g| {
                        bounded(g.reach, 0.1, 1000.) && bounded(g.thickness, 0.05, 50.)
                    })
            }
            Shape::Pulse {
                peak_speed,
                front_speed,
                thickness,
                reach,
                ..
            } => {
                bounded(*peak_speed, -200., 200.)
                    && bounded(*front_speed, 0.1, 400.)
                    && bounded(*thickness, 0.05, 100.)
                    && bounded(*reach, 0.1, 2000.)
            }
            Shape::Ring {
                ring_radius,
                core_radius,
                peak_speed,
                travel_speed,
            } => {
                bounded(*ring_radius, 0.05, 100.)
                    && bounded(*core_radius, 0.02, 0.9 * ring_radius)
                    && bounded(*peak_speed, -200., 200.)
                    && bounded(*travel_speed, -100., 100.)
            }
            Shape::Wake {
                length,
                radius,
                drag,
                push,
            } => {
                bounded(*length, 0.1, 500.)
                    && bounded(*radius, 0.05, 100.)
                    && bounded(*drag, 0., 2.)
                    && bounded(*push, 0., 2.)
            }
        };
        if !ok {
            return Err(invalid(format!(
                "Wind emitter {}: shape values out of range (speeds within 200 m/s, a ring's core within its radius)",
                self.id
            )));
        }
        Ok(())
    }
    /// The highest air speed it can add, for the field's speed envelope.
    fn peak(&self) -> f64 {
        match &self.shape {
            Shape::Jet { speed, .. } => speed.abs(),
            Shape::Pulse { peak_speed, .. } => peak_speed.abs(),
            Shape::Ring { peak_speed, .. } => 3. * peak_speed.abs(),
            Shape::Wake { drag, push, .. } => MAX_WAKE_SPEED * (drag + push),
        }
    }
    fn follows(&self) -> bool {
        matches!(self.shape, Shape::Jet { .. } | Shape::Wake { .. })
    }
}
/// Anchor speeds a wake reads are clamped here.
const MAX_WAKE_SPEED: f64 = 100.;

/// Where a jet meets a surface.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Ground {
    pub point: [f64; 3],
    pub normal: [f64; 3],
}

/// An emitter in the world: its definition and its resolved pose.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Live {
    pub emitter: Emitter,
    pub start_tick: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_tick: Option<u64>,
    /// Scene coordinates and unit direction; for pulses and rings, the pose
    /// they started from.
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    /// Anchor velocity over the last tick (wakes).
    #[serde(default)]
    pub velocity: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Ground>,
}

fn smooth(t: f64) -> f64 {
    if t <= 0. {
        0.
    } else if t >= 1. {
        1.
    } else {
        let a = (-1. / t).exp();
        let b = (-1. / (1. - t)).exp();
        a / (a + b)
    }
}

impl Live {
    pub fn follows(&self) -> bool {
        self.emitter.follows()
    }
    /// Gone for good at `seconds`: ended, stopped and faded, or a pulse past
    /// its reach.
    pub fn finished(&self, seconds: f64) -> bool {
        let age = seconds - self.start_tick as f64 / TICK_HZ;
        let fade = self.emitter.fade_seconds;
        self.emitter
            .duration_seconds
            .is_some_and(|d| age >= d + fade)
            || self
                .stop_tick
                .is_some_and(|s| seconds >= s as f64 / TICK_HZ + fade)
            || matches!(self.emitter.shape, Shape::Pulse { front_speed, reach, .. } if age * front_speed >= reach)
    }
    /// Time-only terms at `seconds`.
    fn now(&self, seconds: f64) -> Now {
        let age = seconds - self.start_tick as f64 / TICK_HZ;
        if age < 0. || self.finished(seconds) {
            return Now::default();
        }
        let fade = self.emitter.fade_seconds;
        let mut envelope = smooth(age / fade);
        if let Some(d) = self.emitter.duration_seconds {
            envelope *= 1. - smooth((age - d) / fade);
        }
        if let Some(s) = self.stop_tick {
            envelope *= 1. - smooth((seconds - s as f64 / TICK_HZ) / fade);
        }
        let origin = DVec3::from_array(self.origin);
        let direction = DVec3::from_array(self.direction);
        let (center, front) = match self.emitter.shape {
            Shape::Pulse {
                front_speed, reach, ..
            } => {
                let front = age * front_speed;
                // The push fades as the front spreads, to nothing at reach.
                envelope *= (1. - (front / reach).powi(2)).max(0.).powi(2);
                (origin, front)
            }
            Shape::Ring { travel_speed, .. } => (origin + direction * (travel_speed * age), 0.),
            _ => (origin, 0.),
        };
        Now {
            envelope,
            center,
            front,
        }
    }
}

/// Time-only terms of one emitter at one instant.
#[derive(Clone, Copy, Default)]
pub(super) struct Now {
    envelope: f64,
    center: DVec3,
    front: f64,
}

/// Emitters prepared for sampling; shared by every consumer of a field.
#[derive(Clone, Default)]
pub(super) struct Compiled {
    pub live: Vec<Live>,
}
impl Compiled {
    pub fn now(&self, seconds: f64, out: &mut [Now; MAX_EMITTERS]) {
        for (l, n) in self.live.iter().zip(out.iter_mut()) {
            *n = l.now(seconds);
        }
    }
    pub fn peak(&self) -> f64 {
        self.live.iter().map(|l| l.emitter.peak()).sum()
    }
    pub fn sample(&self, now: &[Now; MAX_EMITTERS], x: DVec3) -> DVec3 {
        self.sample_except(now, x, 0)
    }
    /// Without the emitters whose bit is set in `skip`.
    pub fn sample_except(&self, now: &[Now; MAX_EMITTERS], x: DVec3, skip: u32) -> DVec3 {
        let mut flow = DVec3::ZERO;
        for (i, (l, n)) in self.live.iter().zip(now).enumerate() {
            if n.envelope > 0. && skip & (1 << i) == 0 {
                flow += sample(l, n, x) * n.envelope;
            }
        }
        flow
    }
    /// Rows for `render_wind.wgsl` at `seconds`: the active emitters nearest
    /// `camera` (field coordinates), at most `SHADER_EMITTERS`, mapped to the
    /// render frame by `place` (positions) and `turn` (directions), and the
    /// mask of the emitters they cover.
    pub fn shader_rows(
        &self,
        seconds: f64,
        camera: DVec3,
        place: impl Fn(DVec3) -> DVec3,
        turn: impl Fn(DVec3) -> DVec3,
    ) -> (Vec<ShaderRow>, u32) {
        let mut active: Vec<(f64, usize, Now)> = self
            .live
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                let n = l.now(seconds);
                (n.envelope > 0.).then(|| (n.center.distance_squared(camera), i, n))
            })
            .collect();
        active.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        active.truncate(SHADER_EMITTERS);
        let mut mask = 0;
        let rows = active
            .into_iter()
            .map(|(_, i, n)| {
                mask |= 1 << i;
                let l = &self.live[i];
                let f = |v: DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
                let center = f(place(n.center), n.envelope);
                let axis = turn(DVec3::from_array(l.direction));
                let mut row = ShaderRow {
                    center,
                    ..Default::default()
                };
                match &l.emitter.shape {
                    Shape::Jet {
                        speed,
                        nozzle_radius,
                        spread_degrees,
                        range,
                        radial_falloff,
                        axial_falloff,
                        ground,
                    } => {
                        row.axis = f(axis, 0.);
                        row.a = [
                            *speed as f32,
                            *nozzle_radius as f32,
                            spread_degrees.to_radians().tan() as f32,
                            *range as f32,
                        ];
                        row.b = [*radial_falloff as f32, *axial_falloff as f32, 0., 0.];
                        if let (Some(g), Some(h)) = (ground, l.ground) {
                            row.b[2] = g.thickness as f32;
                            row.b[3] = g.reach as f32;
                            row.c = f(place(DVec3::from_array(h.point)), 0.);
                            row.d = f(turn(DVec3::from_array(h.normal)), 0.);
                        }
                    }
                    Shape::Pulse {
                        peak_speed,
                        thickness,
                        form,
                        ..
                    } => {
                        let kind = match form {
                            PulseForm::Sphere => 1.,
                            PulseForm::Ring => 2.,
                        };
                        row.axis = f(axis, kind);
                        row.a = [*peak_speed as f32, n.front as f32, *thickness as f32, 0.];
                    }
                    Shape::Ring {
                        ring_radius,
                        core_radius,
                        peak_speed,
                        ..
                    } => {
                        row.axis = f(axis, 3.);
                        row.a = [
                            *ring_radius as f32,
                            *core_radius as f32,
                            ring_constant(*ring_radius, *core_radius, *peak_speed) as f32,
                            0.,
                        ];
                    }
                    Shape::Wake {
                        length,
                        radius,
                        drag,
                        push,
                    } => {
                        row.axis = f(axis, 4.);
                        row.a = [*length as f32, *radius as f32, *drag as f32, *push as f32];
                        row.b = f(turn(DVec3::from_array(l.velocity)), 0.);
                    }
                }
                row
            })
            .collect();
        (rows, mask)
    }
}

/// Emitters the shared GPU wind evaluates per sample (`render_wind.wgsl`).
pub const SHADER_EMITTERS: usize = 16;

/// One emitter as `render_wind.wgsl` reads it, in the render frame.
/// `center.w` is the envelope; `axis.w` the kind (0 jet, 1 pulse sphere,
/// 2 pulse ring, 3 vortex ring, 4 wake).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShaderRow {
    pub center: [f32; 4],
    pub axis: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
}

/// The vortex ring's stream function scale for a core swirl of `peak`.
fn ring_constant(ring_radius: f64, core_radius: f64, peak: f64) -> f64 {
    let t_core = (1. - (core_radius / (2. * ring_radius)).powi(2)).powi(2);
    peak * core_radius / t_core
}

/// A unit vector across `axis`.
fn across(axis: DVec3) -> DVec3 {
    let helper = if axis.y.abs() < 0.9 {
        DVec3::Y
    } else {
        DVec3::X
    };
    axis.cross(helper).normalize()
}

fn sample(l: &Live, n: &Now, x: DVec3) -> DVec3 {
    let axis = DVec3::from_array(l.direction);
    match &l.emitter.shape {
        Shape::Jet {
            speed,
            nozzle_radius,
            spread_degrees,
            range,
            radial_falloff,
            axial_falloff,
            ground,
        } => {
            let r0 = *nozzle_radius;
            let tan = spread_degrees.to_radians().tan();
            let centerline = |a: f64| {
                speed * r0 / (r0 + a * tan)
                    * (1. - (a / range).powi(2)).max(0.).powf(*axial_falloff)
            };
            let d = x - n.center;
            let a = d.dot(axis);
            let mut flow = DVec3::ZERO;
            let hit = ground.as_ref().zip(l.ground);
            // The free jet stops where it meets the surface.
            let end = hit.map_or(*range, |(g, h)| {
                (DVec3::from_array(h.point) - n.center)
                    .dot(axis)
                    .min(*range)
                    .max(g.thickness.min(*range))
            });
            if a > 0. && a < end {
                let q = d - axis * a;
                let radius = r0 + a * tan;
                let s = q.length_squared() / (radius * radius);
                if s < 1. {
                    let near = hit.map_or(1., |(g, _)| smooth((end - a) / g.thickness));
                    let along = (axis + q / radius * tan).normalize();
                    flow += along * (centerline(a) * (1. - s).powf(*radial_falloff) * near);
                }
            }
            if let Some((g, h)) = hit {
                // A wall jet: radial along the surface, thinning with distance.
                let normal = DVec3::from_array(h.normal);
                let impact = DVec3::from_array(h.point);
                let a = (impact - n.center).dot(axis).clamp(0., *range);
                let radius = r0 + a * tan;
                let strength = centerline(a) * axis.dot(-normal).max(0.);
                let p = x - impact;
                let height = p.dot(normal).max(0.);
                let flat = p - normal * p.dot(normal);
                let r = flat.length();
                if r > 1e-6 && r < g.reach {
                    let profile = if r < radius { r / radius } else { radius / r };
                    let layer = g.thickness * (r / radius).max(1.).sqrt();
                    let fade = (1. - (r / g.reach).powi(2)).powi(2);
                    let vertical = (-(height / layer).powi(2)).exp();
                    flow += flat / r * (strength * profile * fade * vertical);
                }
            }
            flow
        }
        Shape::Pulse {
            peak_speed,
            thickness,
            form,
            ..
        } => {
            let d = x - n.center;
            let (out, distance) = match form {
                PulseForm::Sphere => (d, d.length()),
                PulseForm::Ring => {
                    let h = d.dot(axis);
                    let flat = d - axis * h;
                    let r = flat.length();
                    // Distance to the expanding circle.
                    (flat, ((r - n.front).powi(2) + h * h).sqrt() + n.front)
                }
            };
            let length = out.length();
            if length < 1e-6 {
                return DVec3::ZERO;
            }
            let s = ((distance - n.front) / thickness).powi(2);
            if s >= 1. {
                return DVec3::ZERO;
            }
            out / length * (peak_speed * (1. - s).powi(2))
        }
        Shape::Ring {
            ring_radius,
            core_radius,
            peak_speed,
            ..
        } => {
            // v = curl(psi e_phi), psi = C (rho/R) w(q), q the distance to the
            // core circle: divergence-free by construction. w falls like
            // ln(L/q) outside the core (speed ~ 1/q, as around a thin vortex),
            // is smooth inside it and is tapered to zero at L = 2R, so air
            // also flows through the hole.
            let d = x - n.center;
            let z = d.dot(axis);
            let flat = d - axis * z;
            let rho = flat.length();
            let (big, core) = (*ring_radius, *core_radius);
            let reach = 2. * big;
            let q2 = (rho - big).powi(2) + z * z;
            if q2 >= reach * reach {
                return DVec3::ZERO;
            }
            let q = q2.sqrt();
            let (phi, phi_q) = if q < core {
                (
                    (reach / core).ln() + 0.5 * (1. - q2 / (core * core)),
                    -1. / (core * core),
                )
            } else {
                ((reach / q).ln(), -1. / q2)
            };
            let taper = 1. - q2 / (reach * reach);
            let (t, t_q) = (taper * taper, -4. / (reach * reach) * taper);
            let w = phi * t;
            // dw/dq divided by q, finite at the core.
            let wq = phi_q * t + phi * t_q;
            let c = ring_constant(big, core, *peak_speed);
            let radial = -c * (rho / big) * wq * z;
            let up = c / big * (2. * w + rho * (rho - big) * wq);
            let e = if rho > 1e-9 { flat / rho } else { across(axis) };
            e * radial + axis * up
        }
        Shape::Wake {
            length,
            radius,
            drag,
            push,
        } => {
            let v = DVec3::from_array(l.velocity);
            let speed = v.length().min(MAX_WAKE_SPEED);
            if speed < 0.1 {
                return DVec3::ZERO;
            }
            let heading = v.normalize();
            let d = x - n.center;
            // Distance behind the anchor; a short bow ahead of it.
            let a = -d.dot(heading);
            if a < -radius || a > *length {
                return DVec3::ZERO;
            }
            let q = d + heading * a;
            let spread = radius * (1. + 0.5 * a.max(0.) / length);
            let s = q.length_squared() / (spread * spread);
            if s >= 1. {
                return DVec3::ZERO;
            }
            let behind = (1. - a.max(0.) / length).powi(2);
            let bow = if a < 0. {
                1. - (a / radius).powi(2)
            } else {
                1.
            };
            let mut flow = heading * (speed * drag * (1. - s).powi(2) * behind * bow);
            let r = q.length();
            if r > 1e-6 {
                flow += q / r * (speed * push * (1. - s) * behind.powi(2) * bow);
            }
            flow
        }
    }
}

/// The emitters of a world, as simulation state.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub live: Vec<Live>,
}
impl State {
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }
    pub fn validate(&self) -> Result<()> {
        if self.live.len() > MAX_EMITTERS {
            return Err(invalid("Saved wind emitters exceed 32"));
        }
        let mut ids = BTreeSet::new();
        for l in &self.live {
            l.emitter.validate()?;
            if !ids.insert(l.emitter.id.as_str())
                || !vec(l.origin, MAX_COORDINATE)
                || !unit(l.direction)
                || !vec(l.velocity, 1e4)
            {
                return Err(invalid("Saved wind emitter identity or pose"));
            }
        }
        Ok(())
    }
}
