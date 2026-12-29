//! One connected lake in the planetary chart. Physics and GPU consume
//! the same travelling spectrum expressed in the current tangent frame.
use super::{residency::Anchor, runtime::World};
use crate::model::{Result, invalid};
use glam::{Vec2, Vec3, Vec3Swizzles};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub significant_height_m: f32,
    pub peak_wavelength_m: f32,
    pub travel_degrees: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            significant_height_m: 1.45,
            peak_wavelength_m: 16.,
            travel_degrees: 190.,
        }
    }
}

pub(crate) struct State {
    pub config: Config,
    pub lake: u32,
    anchor: Anchor,
    pub tick: u64,
    gravity: f32,
}

impl State {
    pub fn new(world: &World, config: Config, tick: u64) -> Result<Self> {
        if !(0.01..=3.).contains(&config.significant_height_m)
            || !(9.0..=80.).contains(&config.peak_wavelength_m)
            || config.significant_height_m > 0.12 * config.peak_wavelength_m
            || !config.travel_degrees.is_finite()
        {
            return Err(invalid(
                "Lake waves require 0.01–3 m height, 9–80 m wavelength, height/wavelength <= 0.12 and a finite direction",
            ));
        }
        let lake = world
            .sampler
            .hydro
            .as_ref()
            .map_or(0, |m| m.lake_id(world.anchor.basis.y_axis));
        if lake == 0
            || world
                .perennial_water()
                .is_none_or(|w| w.depth_m <= 0.01 || w.discharge_m3_s > 0.)
        {
            return Err(invalid("Select a position above a lake to set waves"));
        }
        Ok(Self {
            lake,
            config,
            anchor: world.anchor,
            tick,
            gravity: world.config.document.surface_gravity_mps2 as f32,
        })
    }

    pub fn frame(&self, current: Anchor) -> [[f32; 4]; 8] {
        // Wavelength ratio, directional spread, spectral weight and phase.
        let bands: [(f32, f32, f32, f32); 8] = [
            (1., 0., 1., 0.61),
            (1.31, 13., 0.78, 3.78),
            (0.82, -17., 0.73, 5.11),
            (1.62, -8., 0.54, 1.93),
            (0.68, 26., 0.46, 4.04),
            (0.55, -31., 0.31, 2.37),
            (0.43, 8., 0.23, 5.83),
            (0.38, 44., 0.14, 0.13),
        ];
        let norm = (8. * bands.iter().map(|b| b.2 * b.2).sum::<f32>()).sqrt();
        let offset = current.origin_in(self.anchor).as_vec3();
        let q = self.anchor.rotation_to(current).as_quat();
        bands.map(|(ratio, angle, weight, phase)| {
            let k = std::f32::consts::TAU / (ratio * self.config.peak_wavelength_m);
            let angle = (self.config.travel_degrees.rem_euclid(360.) + angle).to_radians();
            let d = Vec3::new(angle.sin(), 0., -angle.cos()) * k;
            let local = q * d;
            let omega = (self.gravity * k).sqrt();
            let t = self.tick as f64 / 60.;
            let a = (f64::from(d.dot(offset) + phase) - t * f64::from(omega))
                .rem_euclid(std::f64::consts::TAU);
            [
                local.x,
                local.z,
                a as f32,
                weight * self.config.significant_height_m / norm,
            ]
        })
    }

    // Height, gradient and vertical water velocity. Match vs_water.
    fn sample(&self, current: Anchor, point: Vec2, depth: f32) -> (f32, Vec2, f32) {
        let mut h = 0.;
        let mut v = 0.;
        let mut gradient = Vec2::ZERO;
        let t = (depth / (self.config.significant_height_m * 1.6)).clamp(0., 1.);
        let fade = t * t * (3. - 2. * t);
        for [x, z, phase, amp] in self.frame(current) {
            let k = Vec2::new(x, z);
            let (s, c) = (point.dot(k) + phase).sin_cos();
            h += amp * (s + 0.16 * (s * s - 0.5));
            let slope = amp * c * (1. + 0.32 * s);
            gradient += k * slope;
            v -= slope * (self.gravity * k.length()).sqrt();
        }
        (h * fade, gradient * fade, v * fade)
    }
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct Surface {
    pub level_m: f32,
    pub depth_m: f32,
    pub gradient: [f32; 2],
    pub velocity_m_s: [f32; 3],
}

impl World {
    pub(crate) fn water_surface(&self, p: Vec3) -> Option<Surface> {
        let (mut level, mut depth, mut velocity) = self.still_column(p)?;
        let mut gradient = Vec2::ZERO;
        if depth > 0.
            && let Some(state) = &self.swell
        {
            let (unit, _) = self.anchor.unproject(p.as_dvec3());
            if self.sampler.hydro.as_ref()?.lake_id(unit) == state.lake {
                let (h, slope, v) = state.sample(self.anchor, p.xz(), depth);
                level += h;
                depth += h;
                gradient = slope;
                velocity.y += v;
            }
        }
        if let Some(boat) = &self.boat {
            let h = boat.displacement(p.xz());
            level += h;
            depth += h;
        }
        Some(Surface {
            level_m: level,
            depth_m: depth.max(0.),
            gradient: gradient.to_array(),
            velocity_m_s: velocity.to_array(),
        })
    }
    pub(crate) fn current_column(&self, p: Vec3) -> Option<(f32, f32, Vec3)> {
        self.water_surface(p)
            .map(|s| (s.level_m, s.depth_m, Vec3::from(s.velocity_m_s)))
    }
    pub(crate) fn configure_water(&self, gpu: &mut super::wet::Gpu) {
        if let Some(s) = &self.swell {
            gpu.swell = s.frame(self.anchor);
            gpu.basin = [s.lake as f32, s.config.significant_height_m * 1.6, 0., 0.];
        }
        if let Some(boat) = &self.boat {
            boat.wave_mapping(gpu);
        }
    }
}

impl Surface {
    /// Vertical force on one immersed column of an arbitrary floating body.
    /// Each station represents part of its waterplane and supported mass.
    /// Compression drag depends on the speed at which the bottom enters water.
    pub fn support_n(
        &self,
        bottom: f32,
        height: f32,
        area: f32,
        mass: f32,
        velocity: Vec3,
        gravity: f32,
    ) -> f32 {
        let immersion = (self.level_m - bottom).min(height).min(self.depth_m);
        if immersion <= 0. || mass <= 0. || area <= 0. || gravity <= 0. {
            return 0.;
        }
        let slope = Vec2::from(self.gradient);
        let entry = self.velocity_m_s[1] + velocity.xz().dot(slope) - velocity.y;
        let buoyancy = 1000. * gravity * area * immersion;
        let wet = (immersion / 0.10).min(1.);
        let drag = wet * (6.5 * mass * entry + 68. * area * entry * entry.abs());
        (buoyancy + drag).clamp(0., mass * gravity * 7.)
    }
}
