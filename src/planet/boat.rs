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
    throttle: f32,
    grounded: bool,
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
    pub(crate) fn inspect(&self) -> Value {
        json!({"config":self.config,"speed_kmh":self.velocity.length()*3.6,"heading_degrees":self.yaw.to_degrees().rem_euclid(360.),
            "throttle":self.throttle,"grounded":self.grounded,"pitch_degrees":self.pitch.to_degrees(),"roll_degrees":self.roll.to_degrees(),"wake_samples":self.trail.len()})
    }
    pub(crate) fn step(
        &mut self,
        world: &World,
        input: crate::physics::Input,
        tick: u64,
    ) -> (Vec3, f32) {
        let (surface, _, current) = world.current_column(Vec3::ZERO).unwrap_or_default();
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
        let accel = (thrust - drag) / self.config.mass_kg;
        self.velocity += (forward * accel - right * slip * (2.6 + 0.18 * speed.abs())) * DT;
        let steering = input.x * (speed / 5. + 0.45 * self.throttle).clamp(-1., 1.);
        self.turn += (steering * 0.86 - self.turn) * DT * 4.;
        let mut turn = self.turn * DT;
        let mut delta = self.velocity * DT;
        let dir = Quat::from_rotation_y(-turn) * forward;
        let beam = dir.cross(Vec3::Y);
        // Do not commit a turn or translation through a bank or resident stone.
        let mut levels = [0.; 4];
        let (frame, wind, strength) = world.pond_frame();
        let origin = world.anchor.origin_in(frame).as_vec3();
        let rotation = world.anchor.rotation_to(frame).as_quat();
        let time = (tick % 36000) as f32 * DT;
        self.grounded = false;
        for (i, (z, x)) in [
            (1.75, -0.64),
            (1.75, 0.64),
            (-1.55, -0.64),
            (-1.55, 0.64),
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
            let (level, depth, _) = world.current_column(p).unwrap_or_default();
            let mut keel = p + Vec3::Y * (self.freeboard() - 0.64);
            if depth < 0.68 - self.freeboard() || world.limit_flight_descent(&mut keel, 0.) {
                self.grounded = true;
                break;
            }
            if i < 4 {
                levels[i] = level + strength * swell((origin + rotation * p).xz(), wind, time);
            }
        }
        if self.grounded {
            delta = Vec3::ZERO;
            self.velocity = Vec3::ZERO;
            self.turn = 0.;
            turn = 0.;
            levels.fill(surface);
        }
        let [a, b, c, d] = levels;
        self.yaw = (self.yaw + turn).rem_euclid(std::f32::consts::TAU);
        let plane = (speed.max(0.) / 12.).min(1.);
        let lift = 0.25 * (a + b + c + d) + self.freeboard() + 0.065 * plane;
        self.heave += (lift * 44. - self.heave * 9.) * DT;
        delta.y = self.heave * DT;
        let trim = (a + b - c - d) / 6.6 + plane * 0.055 + accel * 0.004;
        let bank = (b + d - a - c) / 2.56 - self.turn * speed * 0.017;
        self.pitch += (trim.clamp(-0.14, 0.18) - self.pitch) * DT * 5.;
        self.roll += (bank.clamp(-0.27, 0.27) - self.roll) * DT * 5.5;
        self.trail.retain_mut(|sample| {
            sample.center += flow * DT - delta;
            let age = sample.trail_age.get_or_insert(0.);
            *age += DT;
            sample.blockage *= 1. - 0.96 * DT;
            *age < 2.5 && sample.center.length_squared() < 32. * 32.
        });
        self.spacing += relative.length() * DT;
        if self.spacing >= 1.18 && relative.length() > 0.7 && !self.grounded {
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
