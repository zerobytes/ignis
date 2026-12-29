//! Local centre-console skiff. The player anchor travels with the deck.
use super::{hydrography::Obstacle, runtime::World};
use crate::model::{FIXED_DT as DT, MovementMode, Result, invalid};
use glam::{Quat, Vec2, Vec3, Vec3Swizzles};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod mesh;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub power_kw: f32,
    pub mass_kg: f32,
    pub heading_degrees: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            power_kw: 85.,
            mass_kg: 720.,
            heading_degrees: 35.,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    config: Config,
    yaw: f32,
    turn: f32,
    pitch: f32,
    roll: f32,
    velocity: Vec3,
    heave: f32,
    pitch_rate: f32,
    roll_rate: f32,
    load_g: f32,
    wet_stations: usize,
    wet_mask: u8,
    slams: u64,
    throttle: f32,
    grounded: bool,
    pub(crate) waves: crate::earthwork::water::waves::Field,
    // Integrated travel is independent of the rain patch's periodic recentering.
    path: Vec2,
    trail: Vec<Obstacle>,
    spacing: f32,
}

// Match pond_band in scene.wgsl at the four flotation stations.
fn swell(p: Vec2, wind: Vec2, time: f32) -> f32 {
    let mut height = 0.;
    for index in 0..48 {
        let i = index as f32;
        let d = Vec2::from_angle(2.399_963_1 * i);
        let k = 3.1 * (i * (3.25 / 47.)).exp2();
        let phase = ((i + 1.) * (i + 1.) * 0.414_213_57).fract() * std::f32::consts::TAU;
        let omega = ((1.85 * k).sqrt() * 95.492_966).round() / 95.492_966;
        let along = d.dot(wind).max(0.);
        height += 0.0215 * (0.12 + 0.88 * along * along) / k
            * (d.dot(p) * k + phase - omega * time).sin();
    }
    height
}

impl State {
    pub(crate) fn launch(world: &mut World, config: Config, half: f32) -> Result<Self> {
        if !(5.0..=180.).contains(&config.power_kw)
            || !(400.0..=1200.).contains(&config.mass_kg)
            || !config.heading_degrees.is_finite()
        {
            return Err(invalid(
                "Boat requires 5–180 kW, 400–1200 kg and a finite heading",
            ));
        }
        let map = world
            .sampler
            .hydro
            .as_ref()
            .ok_or_else(|| invalid("Boat requires perennial water"))?;
        let unit = map
            .launch_point()
            .ok_or_else(|| invalid("No open lake deep enough to launch"))?;
        let bed = world.sampler.height(unit);
        let water = map.water(unit, bed);
        if water.depth_m < 1.2 {
            return Err(invalid("Insufficient depth to launch"));
        }
        let boat = Self {
            config,
            wet_stations: 4,
            wet_mask: 15,
            yaw: config.heading_degrees.rem_euclid(360.).to_radians(),
            ..Default::default()
        };
        let height = bed + water.depth_m + f64::from(boat.freeboard() + half);
        let target = world.anchor.project(unit, height).as_vec3();
        world.transport(target.to_array(), half);
        Ok(boat)
    }
    fn freeboard(&self) -> f32 {
        // Linearised displacement about design load, waterplane area 4.5 m².
        0.28 - (self.config.mass_kg - 720.) / 4500.
    }
    pub(crate) fn attitude(&self) -> Quat {
        Quat::from_rotation_y(-self.yaw)
            * Quat::from_rotation_x(self.pitch)
            * Quat::from_rotation_z(self.roll)
    }
    pub(crate) fn label(&self) -> String {
        format!(
            " · {:.1} km/h{}",
            self.velocity.length() * 3.6,
            if self.grounded { " · raso" } else { "" }
        )
    }
    pub(crate) fn displacement(&self, offset: Vec2) -> f32 {
        self.waves.displacement(self.path + offset)
    }
    pub(crate) fn wave_mapping(&self, gpu: &mut super::wet::Gpu) {
        let film_center = Vec2::new(gpu.axis_x[3] + gpu.origin[0], gpu.axis_z[3] + gpu.origin[1]);
        gpu.wave_map = self.waves.mapping(self.path - film_center);
        gpu.wave_body = [0.; 4];
        let q = self.attitude();
        gpu.hull = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| (q * v).extend(1.).to_array());
    }
    pub(crate) fn inspect(&self) -> Value {
        json!({"config":self.config,"speed_kmh":self.velocity.length()*3.6,
            "vertical_m_s":self.heave,"support_g":self.load_g,"wet_stations":self.wet_stations,"slam_count":self.slams,"heading_degrees":self.yaw.to_degrees().rem_euclid(360.),
            "throttle":self.throttle,"grounded":self.grounded,"pitch_degrees":self.pitch.to_degrees(),"roll_degrees":self.roll.to_degrees(),"wake_samples":self.trail.len(),"waves":self.waves.reading(self.path)})
    }
    pub(crate) fn step(
        &mut self,
        world: &World,
        input: crate::physics::Input,
        tick: u64,
    ) -> (Vec3, f32) {
        let (surface, _, current) = world.still_column(Vec3::ZERO).unwrap_or_default();
        let flow = current * Vec3::new(1., 0., 1.);
        let relative = self.velocity - flow;
        let forward = Quat::from_rotation_y(-self.yaw) * Vec3::NEG_Z;
        let right = forward.cross(Vec3::Y);
        let speed = relative.dot(forward);
        let slip = relative.dot(right);
        let demand = -input.z
            * if input.z > 0. {
                0.38
            } else if input.mode == MovementMode::Run {
                1.
            } else {
                0.65
            };
        self.throttle += (demand - self.throttle).clamp(-3. * DT, 2. * DT);
        // Limit static thrust and shaft power; the keel resists lateral slip.
        let thrust = 0.56 * self.config.power_kw * 1000. * self.throttle / (speed.abs() + 6.);
        let drag = speed * (42. + 11. * speed.abs());
        let immersed = self.wet_stations as f32 * 0.25;
        let prop = if self.wet_mask & 12 == 0 { 0. } else { 1. };
        let accel = (thrust * prop - drag * immersed) / self.config.mass_kg;
        self.velocity +=
            (forward * accel - right * slip * immersed * (2.6 + 0.18 * speed.abs())) * DT;
        let steering = immersed * input.x * (speed / 5. + 0.45 * self.throttle).clamp(-1., 1.);
        self.turn += (steering * 0.86 - self.turn) * DT * 4.;
        let mut turn = self.turn * DT;
        let mut delta = self.velocity * DT;
        let dir = Quat::from_rotation_y(-turn) * forward;
        let beam = dir.cross(Vec3::Y);
        // Do not commit a turn or translation through a bank or resident stone.
        let mut stations = [super::swell::Surface::default(); 4];
        let (frame, wind, strength) = world.pond_frame();
        let origin = world.anchor.origin_in(frame).as_vec3();
        let rotation = world.anchor.rotation_to(frame).as_quat();
        let time = (tick % 36000) as f32 * DT;
        self.grounded = false;
        for (i, (z, x)) in [
            (1.55, -0.70),
            (1.55, 0.70),
            (-1.55, -0.70),
            (-1.55, 0.70),
            (2.65, 0.),
            (-2.1, 0.),
            (0., -0.98),
            (0., 0.),
            (0., 0.98),
        ]
        .into_iter()
        .enumerate()
        {
            let p = delta + dir * z + beam * x;
            let (_, depth, _) = world.still_column(p).unwrap_or_default();
            let mut keel = p + Vec3::Y * (surface + self.freeboard() - 0.64);
            if depth < 0.68 - self.freeboard() || world.limit_flight_descent(&mut keel, 0.) {
                self.grounded = true;
                break;
            }
            if i < 4 {
                let mut water = world.water_surface(p).unwrap_or_default();
                // boat_motion temporarily takes the boat out of the world.
                // Add only the offshore part of its wake here. The shallow
                // patch already includes the pressure wave at its boundary.
                let shore = world.shore.as_ref().and_then(|s| s.coverage(world.anchor, p.xz())).unwrap_or(0.);
                let wake = self.displacement(p.xz()) * (1. - shore);
                water.level_m += wake + strength * swell((origin + rotation * p).xz(), wind, time);
                water.depth_m = (water.depth_m + wake).max(0.);
                stations[i] = water;
            }
        }
        if self.grounded {
            delta = Vec3::ZERO;
            self.velocity = Vec3::ZERO;
            self.turn = 0.;
            turn = 0.;
            stations.fill(world.water_surface(Vec3::ZERO).unwrap_or_default());
        }
        self.yaw = (self.yaw + turn).rem_euclid(std::f32::consts::TAU);
        let gravity = world.config.document.surface_gravity_mps2 as f32;
        let mass = self.config.mass_kg;
        let mut force = 0.;
        let mut pitch_torque = 0.;
        let mut roll_torque = 0.;
        let mut drift = Vec2::ZERO;
        let previous = self.wet_mask;
        self.wet_stations = 0;
        self.wet_mask = 0;
        let mut impacts = [0.0_f32; 4];
        let plane = (speed.max(0.) / 12.).min(1.);
        for (i, water) in stations.iter().enumerate() {
            let z = if i < 2 { 1.55 } else { -1.55 };
            let x = if i % 2 == 0 { -0.70 } else { 0.70 };
            let bottom = -0.44 + z * self.pitch.sin() + x * self.roll.sin();
            let v =
                self.velocity + Vec3::Y * (self.heave + z * self.pitch_rate + x * self.roll_rate);
            let mut lift = water.support_n(bottom, 0.84, 4.5 / 4., mass / 4., v, gravity);
            if water.depth_m > 0. && water.level_m > bottom {
                self.wet_stations += 1;
                self.wet_mask |= 1 << i;
                if previous & (1 << i) == 0 {
                    let entry =
                        water.velocity_m_s[1] + Vec2::from(water.gradient).dot(v.xz()) - v.y;
                    if entry > 1.2 {
                        impacts[i] = (entry * 0.27).min(1.5);
                    }
                }
                let wet = ((water.level_m - bottom) / 0.12).clamp(0., 1.);
                lift += wet * gravity * mass * 0.25 * plane * if i < 2 { 0.60 } else { 0.10 };
            }
            force += lift;
            pitch_torque += lift * z;
            roll_torque += lift * x;
            drift -= Vec2::from(water.gradient) * lift;
        }
        self.load_g = force / (mass * gravity).max(0.001);
        self.heave += (force / mass - gravity) * DT;
        delta.y = self.heave * DT;
        self.velocity += Vec3::new(drift.x, 0., drift.y) * (0.22 * DT / mass);
        let contact = self.wet_stations as f32 * 0.25;
        self.pitch_rate +=
            (pitch_torque / (mass * 2.45) + contact * accel * 0.22 - 0.85 * self.pitch_rate) * DT;
        self.roll_rate += (roll_torque / (mass * 0.63)
            - contact * self.turn * speed * 0.76
            - 1.3 * self.roll_rate)
            * DT;
        self.pitch = (self.pitch + self.pitch_rate * DT).clamp(-0.62, 0.62);
        self.roll = (self.roll + self.roll_rate * DT).clamp(-0.79, 0.79);
        if self.pitch.abs() >= 0.62 {
            self.pitch_rate = 0.;
        }
        if self.roll.abs() >= 0.79 {
            self.roll_rate = 0.;
        }
        if impacts.iter().any(|&impact| impact > 0.) {
            self.slams += 1;
        }
        self.path += delta.xz();
        self.waves.step_hull(
            self.path,
            dir.xz(),
            (self.velocity - flow).xz(),
            world.config.document.surface_gravity_mps2 as f32,
            world.channel_wake_strength * contact,
            impacts,
            |p| {
                let Some(map) = &world.sampler.hydro else { return 0. };
                let (unit, _) = world.anchor.unproject((delta + Vec3::new(p.x, 0., p.y)).as_dvec3());
                let (water, signed, _, rim) = map.column(unit, world.sampler.height(unit));
                // Continue the pressure stencil onto the wettable beach.
                // This extra head is a propagation margin, never water depth.
                if rim.lake != 0 {
                    signed as f32 + 0.30 * rim.gain
                } else {
                    water.depth_m as f32
                }
            },
        );
        self.trail.retain_mut(|sample| {
            sample.center += flow * DT - delta;
            let age = sample.trail_age.get_or_insert(0.);
            *age += DT;
            sample.blockage *= 1. - 0.96 * DT;
            *age < 2.5 && sample.center.length_squared() < 32. * 32.
        });
        self.spacing += relative.length() * DT;
        if self.spacing >= 1.18 && relative.length() > 0.7 && !self.grounded && contact > 0. {
            self.spacing = 0.;
            self.trail.push(Obstacle {
                trail_age: Some(0.),
                seed: tick,
                center: Vec3::Y * surface - dir * 2.15,
                velocity: Vec3::ZERO,
                current: -relative,
                head: 0.14,
                radius: 1.,
                blockage: (relative.length() / 9.).min(1.),
            });
        }
        (delta, turn)
    }
    pub(crate) fn obstacles(&self, world: &World, out: &mut Vec<Obstacle>) {
        let f = self.attitude() * Vec3::NEG_Z;
        for (distance, radius) in [(1.55, 0.83), (-1.38, 0.96)] {
            let center = f * distance;
            let Some((surface, depth, flow)) = world.current_column(center) else {
                continue;
            };
            let extent = Vec3::new(radius, 0.60, radius);
            if let Some(mut body) = Obstacle::wet(
                center - extent,
                center + extent,
                surface,
                depth,
                Vec3::ZERO,
                flow - self.velocity,
                world.config.document.surface_gravity_mps2 as f32,
            ) {
                body.velocity = self.velocity;
                out.push(body);
            }
        }
        out.extend(self.trail.iter().rev().copied());
    }
}
