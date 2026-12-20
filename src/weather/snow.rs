//! Snow is a visual sample of the same storm as rain. No sprite owns mass.
use super::{Motion, rain::Volume};
use crate::{
    model::{Result, invalid},
    particles::Sample,
};
use glam::{DVec3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Snowflakes {
    pub diameter_mm: [f32; 2],
    pub size_bias: f32,
    pub terminal_m_s: [f32; 2],
    pub wind_response: f32,
    pub flutter_m: f32,
    pub tumble_turns_s: f32,
    pub orientation_spread: f32,
    pub focus_m: f32,
    pub near_blur: f32,
    pub opacity: f32,
}
impl Default for Snowflakes {
    fn default() -> Self {
        Self {
            diameter_mm: [11., 39.],
            size_bias: 2.,
            terminal_m_s: [0.55, 1.65],
            wind_response: 0.76,
            flutter_m: 0.18,
            tumble_turns_s: 0.65,
            orientation_spread: 1.,
            focus_m: 7.,
            near_blur: 0.85,
            opacity: 0.91,
        }
    }
}
impl Snowflakes {
    pub(super) fn validate(self) -> Result<()> {
        let [lo, hi] = self.diameter_mm;
        let [slow, fast] = self.terminal_m_s;
        if !(1.0..=80.).contains(&lo)
            || !(lo..=80.).contains(&hi)
            || !(0.25..=5.).contains(&self.size_bias)
            || !(0.05..=6.).contains(&slow)
            || !(slow..=6.).contains(&fast)
            || !(0.0..=1.).contains(&self.wind_response)
            || !(0.0..=1.).contains(&self.flutter_m)
            || !(0.0..=4.).contains(&self.tumble_turns_s)
            || !(0.0..=1.).contains(&self.orientation_spread)
            || !(3.0..=20.).contains(&self.focus_m)
            || !(0.0..=1.).contains(&self.near_blur)
            || !(0.0..=1.).contains(&self.opacity)
        {
            return Err(invalid(
                "Invalid snowflake size, distribution, motion or optical settings",
            ));
        }
        Ok(())
    }
}

pub(super) struct Flight {
    settings: Snowflakes,
    volumes: [Volume; 2],
    eye: DVec3,
    forward: DVec3,
    up: DVec3,
    slope: f64,
    travel: DVec3,
    origin: DVec3,
    wind: Vec3,
    time: f64,
    tint: Vec3,
}
impl Flight {
    pub fn new(
        settings: Snowflakes,
        motion: Motion,
        camera: &crate::model::Camera,
        time: f64,
        dt: f64,
        tint: [f32; 3],
    ) -> Self {
        let eye = DVec3::from_array(camera.position.map(f64::from));
        let forward = (DVec3::from_array(camera.target.map(f64::from)) - eye).normalize_or_zero();
        let up = forward.cross(DVec3::Y).normalize_or_zero().cross(forward);
        let volume = |scale: f64| {
            let half = f64::from(settings.focus_m) * scale;
            Volume {
                centre: eye + forward * (half * 0.82),
                half,
            }
        };
        let [x, z] = motion.wind_travel;
        Self {
            settings,
            volumes: [volume(1.08), volume(2.3)],
            eye,
            forward,
            up,
            slope: (0.5 * f64::from(camera.fov_degrees).to_radians()).tan(),
            // Wind may be attenuated. The planet's moving origin never is.
            origin: DVec3::new(motion.drift[0] - x, -motion.altitude, motion.drift[1] - z),
            travel: DVec3::new(x + dt * motion.wind.x, 0., z + dt * motion.wind.z),
            wind: motion.wind.as_vec3(),
            time,
            tint: tint.into(),
        }
    }
    pub fn flake(&self, seed: DVec3, r: f32, stratum: f64, slot: u32) -> Option<Sample> {
        let s = self.settings;
        let large = if s.size_bias == 2. {
            r * r
        } else {
            r.powf(s.size_bias)
        };
        let [slow, fast] = s.terminal_m_s;
        let speed = slow + (fast - slow) * r;
        let coupling = s.wind_response * (1. - 0.28 * large);
        let phase = seed.y as f32 * std::f32::consts::TAU;
        let omega = 1.6 + 2.4 * seed.x as f32;
        let angle = phase + self.time as f32 * omega;
        let (sn, cs) = angle.sin_cos();
        let amplitude = s.flutter_m * (0.4 + 0.6 * seed.z as f32);
        let wobble = Vec3::new(cs, 0.28 * sn, sn) * amplitude;
        let shift = self.origin + self.travel * f64::from(coupling) + wobble.as_dvec3()
            - DVec3::Y * (self.time * f64::from(speed));
        let (pos, seam) = self.volumes[usize::from(stratum >= 0.67)].position(seed, shift);
        // The vertical frustum is known before the render target is selected.
        // Keep a conservative margin for the largest stretched, blurred quad.
        let offset = pos - self.eye;
        let ahead = offset.dot(self.forward);
        if ahead <= 0. || offset.dot(self.up).abs() > ahead * self.slope + 0.30 {
            return None;
        }
        let distance = offset.length() as f32;
        let depth = distance / s.focus_m;
        let fade = super::rain::smooth(((distance - 0.25) / 1.8).clamp(0., 1.))
            * super::rain::smooth(((3.8 - depth) / 1.8).clamp(0., 1.))
            * seam;
        if fade <= 0. || s.opacity == 0. {
            return None;
        }
        let blur = s.near_blur * (1. - depth).max(0.).powi(2);
        let spin = (seed.z as f32 * 2. - 1.) * s.tumble_turns_s * std::f32::consts::TAU;
        let turn = (phase - std::f32::consts::PI) * s.orientation_spread + spin * self.time as f32;
        let tilt = turn.cos().abs();
        let [small, big] = s.diameter_mm;
        let diameter = (small + (big - small) * large) * 0.001;
        let velocity = Vec3::new(self.wind.x * coupling, -speed, self.wind.z * coupling)
            + Vec3::new(-sn, 0.28 * cs, cs) * (amplitude * omega);
        Some(Sample {
            position: pos.as_vec3().to_array(),
            velocity: velocity.to_array(),
            color: (self.tint * (0.83 + 0.17 * tilt))
                .extend(s.opacity * fade * (0.72 + 0.28 * tilt) / (1. + 2.5 * blur))
                .to_array(),
            size: diameter * (1. + blur),
            angle: turn,
            aspect: 0.47 + 0.48 * tilt,
            softness: blur,
            align_velocity: false,
            rain_streak: false,
            snowflake: true,
            age: seed.x as f32,
            material: slot,
        })
    }
}
