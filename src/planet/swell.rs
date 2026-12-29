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
        let lake = world.sampler.hydro.as_ref().map_or(0, |m| {
            let unit = world.anchor.basis.y_axis;
            m.column(unit, world.sampler.height(unit)).3.lake
        });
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

    // Same phase lag and shallow crest response as vs_water. Keep the
    // travelling signal at zero still depth. The bed clips the moving
    // surface instead of pinning every wave to a stationary waterline.
    pub(super) fn sample(
        &self,
        frame: &[[f32; 4]; 8],
        point: Vec2,
        depth: f32,
        gain: f32,
    ) -> (f32, Vec2, f32) {
        let hs = self.config.significant_height_m;
        let t = (depth / (hs * 1.6)).clamp(0., 1.);
        let near = 1. - t * t * (3. - 2. * t);
        let mut h = 0.;
        let mut v = 0.;
        let mut gradient = Vec2::ZERO;
        for &[x, z, phase, amp] in frame {
            let k = Vec2::new(x, z);
            // Shorten the distance between fronts as they shoal. The
            // positive phase offset delays arrival for k.x - omega.t.
            let (s, c) = (point.dot(k) + phase + 0.48 * near).sin_cos();
            let skew = 0.16 + 0.18 * near;
            h += amp * (s + skew * (s * s - 0.5));
            let slope = amp * c * (1. + 2. * skew * s);
            gradient += k * slope;
            v -= slope * (self.gravity * k.length()).sqrt();
        }
        // Limit the swash head smoothly and dissipate it towards the
        // outer edge of the connected lake's interpolation footprint.
        let scale = gain * (1. - 0.14 * near);
        let limit = (1. + near * (h / hs).powi(2)).sqrt().recip();
        let derivative = scale * limit * limit * limit;
        (h * scale * limit, gradient * derivative, v * derivative)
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
        let map = self.sampler.hydro.as_ref()?;
        let (unit, _) = self.anchor.unproject(p.as_dvec3());
        let bed = self.sampler.height(unit);
        let (water, signed, _, rim) = map.column(unit, bed);
        let mut velocity = map.current(self.anchor, water);
        let mut depth = if rim.lake != 0 {
            signed as f32
        } else {
            water.depth_m as f32
        };
        let mut gradient = Vec2::ZERO;
        if let Some(state) = &self.swell
            && rim.lake == state.lake
        {
            let (h, slope, v) = state.sample(&state.frame(self.anchor), p.xz(), depth, rim.gain);
            depth += h;
            gradient = slope;
            velocity.y += v;
        }
        if let Some(boat) = &self.boat
            && (rim.lake != 0 || depth > 0.)
        {
            depth += boat.displacement(p.xz());
        }
        if let Some(shore) = self
            .shore
            .as_ref()
            .and_then(|patch| patch.sample(self.anchor, p.xz(), rim.lake))
        {
            depth += (signed as f32 + shore.eta - depth) * shore.weight;
            gradient = gradient.lerp(shore.gradient, shore.weight);
            velocity = velocity.lerp(shore.velocity, shore.weight);
        }
        if depth <= 0. {
            velocity = Vec3::ZERO;
            gradient = Vec2::ZERO;
        }
        let level = self.anchor.project(unit, bed + f64::from(depth.max(0.))).y as f32;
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
        if let Some(patch) = &self.shore {
            patch.upload(self.anchor, gpu);
        }
        if let Some(s) = &self.swell {
            gpu.swell = s.frame(self.anchor);
            gpu.basin = [
                s.lake as f32,
                s.config.significant_height_m * 1.6,
                s.config.significant_height_m,
                0.,
            ];
        }
        if let Some(boat) = &self.boat {
            gpu.basin[3] = 1.;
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
