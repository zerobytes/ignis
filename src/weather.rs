//! Prescribed precipitation shared by local sites and planetary surface views.
//! The receiver supplies elevations and clipping. Only the receiver owns water.
use crate::model::{Result, invalid};
use glam::DVec3;
use serde::{Deserialize, Serialize};
mod lighting;
mod rain;
mod response;
pub mod surface;
pub use lighting::{Lighting, LightingReading, Palette};
pub use rain::RainDepth;
pub use response::{Conditions, Response, Rule};

pub(crate) const STRIDE: u64 = 6;
pub(crate) const BATCH_SECONDS: f64 = STRIDE as f64 / 60.;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Precipitation {
    pub intensity_mm_h: f64,
    pub duration_s: f64,
    pub start_s: f64,
    pub air_c: f64,
    pub humidity: f64,
    /// Extra contrast loss over 1 km at saturated humidity in planetary surface views.
    pub humidity_haze_1km: f64,
    pub humidity_exponent: f64,
    pub reference_y_m: f64,
    pub cooling_c_per_km: f64,
    pub fall_height_m: f64,
    pub particles: u32,
    pub surfaces: surface::Surfaces,
}

impl Default for Precipitation {
    fn default() -> Self {
        Self {
            intensity_mm_h: 12.,
            duration_s: 1800.,
            start_s: 0.,
            air_c: 12.,
            humidity: 0.85,
            humidity_haze_1km: 0.30,
            humidity_exponent: 3.,
            reference_y_m: 0.,
            cooling_c_per_km: 6.5,
            fall_height_m: 8.,
            particles: 3500,
            surfaces: Default::default(),
        }
    }
}

impl Precipitation {
    pub const AIR_C: std::ops::RangeInclusive<f64> = -100.0..=100.;
    pub const HUMIDITY: std::ops::RangeInclusive<f64> = 0.0..=1.;
    pub const HUMIDITY_HAZE_1KM: std::ops::RangeInclusive<f64> = 0.0..=0.95;
    pub const INTENSITY_MM_H: std::ops::RangeInclusive<f64> = 0.0..=1000.;
    pub const START_S: std::ops::RangeInclusive<f64> = 0.0..=86400.;
    pub const DURATION_S: std::ops::RangeInclusive<f64> = 0.01..=86400.;
    pub const COOLING_C_PER_KM: std::ops::RangeInclusive<f64> = 0.0..=30.;
    pub const FALL_HEIGHT_M: std::ops::RangeInclusive<f64> = 0.0..=100.;
    pub const REFERENCE_Y_M: std::ops::RangeInclusive<f64> = -1e7..=1e7;
    pub const MAX_PARTICLES: u32 = 20000;
    pub const FULL_DENSITY_MM_H: f64 = 32.;

    pub(crate) fn sample_count(&self) -> u32 {
        let fraction = (self.intensity_mm_h / Self::FULL_DENSITY_MM_H)
            .sqrt()
            .min(1.);
        (self.particles as f64 * fraction).ceil() as u32
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !self.surfaces.valid() {
            return Err(invalid(
                "Invalid surface wetting, retention or impact settings",
            ));
        }
        if !Self::AIR_C.contains(&self.air_c)
            || !Self::HUMIDITY.contains(&self.humidity)
            || !(0.1..=16.).contains(&self.humidity_exponent)
            || !Self::HUMIDITY_HAZE_1KM.contains(&self.humidity_haze_1km)
            || !Self::INTENSITY_MM_H.contains(&self.intensity_mm_h)
            || !Self::START_S.contains(&self.start_s)
            || !Self::DURATION_S.contains(&self.duration_s)
            || !Self::COOLING_C_PER_KM.contains(&self.cooling_c_per_km)
            || !Self::FALL_HEIGHT_M.contains(&self.fall_height_m)
            || !Self::REFERENCE_Y_M.contains(&self.reference_y_m)
            || self.particles > Self::MAX_PARTICLES
        {
            return Err(invalid(
                "Invalid precipitation, temperature or particle budget",
            ));
        }
        Ok(())
    }

    pub(crate) fn air(&self, elevation: f64) -> f64 {
        self.air_c - (elevation - self.reference_y_m) * self.cooling_c_per_km * 0.001
    }

    /// Artistic response weighted towards high humidity. Convert the loss
    /// at 1 km to additive extinction for the existing exponential air path.
    pub fn humidity_extinction_per_m(&self) -> f64 {
        let loss = self.humidity_haze_1km * self.humidity.powf(self.humidity_exponent);
        -(-loss).ln_1p() / 1000.
    }

    pub fn humidity_fade(&self, distance_m: f64) -> f64 {
        -(-self.humidity_extinction_per_m() * distance_m.max(0.)).exp_m1()
    }

    // Authoring approximation. Dry air widens the range in which snow survives.
    pub(crate) fn solid(&self, air: f64) -> f64 {
        ((1. + (1. - self.humidity) * 2. - air) * 0.5).clamp(0., 1.)
    }

    pub(crate) fn active(&self, t: f64) -> bool {
        self.particles != 0 && self.intensity_at(t) > 0.
    }

    pub(crate) fn intensity_at(&self, t: f64) -> f64 {
        if t >= self.start_s && t < self.start_s + self.duration_s {
            self.intensity_mm_h
        } else {
            0.
        }
    }
}

/// Session settings for a visual surface event. Its schedule uses the same
/// simulation clock as the environment that supplied the initial event.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub enabled: bool,
    pub event: Precipitation,
}

/// Current surface conditions. The wind is the latest sample used by the
/// moving precipitation, in the player's local axes.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Reading {
    pub settings: Control,
    pub active: bool,
    /// Number of shared rain and snow candidates before spatial clipping.
    pub sample_count: u32,
    pub local_air_c: f64,
    pub snow_fraction: f64,
    pub humidity_fade_1km: f64,
    pub wind_m_s: [f64; 3],
}

impl From<Precipitation> for Control {
    fn from(event: Precipitation) -> Self {
        Self {
            enabled: true,
            event,
        }
    }
}

/// The horizontal displacement is integrated on the simulation clock. Multiplying
/// instantaneous gust velocity by elapsed time would teleport the entire storm.
pub(crate) fn advect(drift: &mut [f64; 2], wind: DVec3) {
    drift[0] += wind.x * BATCH_SECONDS;
    drift[1] += wind.z * BATCH_SECONDS;
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Motion {
    pub wind: DVec3,
    pub drift: [f64; 2],
    pub altitude: f64,
}

pub(crate) struct WeatherView<'a> {
    pub lighting: &'a LightingReading,
    pub tick: u64,
    pub camera: &'a crate::model::Camera,
}

/// A bounded, camera-local sample of the storm. Wrapping a world-space
/// distribution keeps drops stationary relative to the ground when panning.
pub(crate) fn draw(
    w: &Precipitation,
    WeatherView {
        lighting,
        tick,
        camera,
    }: WeatherView<'_>,
    motion: Motion,
    frame: &mut crate::particles::Frame,
    contacts: Option<&dyn surface::Receiver>,
    // Receiver returns phase and optional clipping height in local metres.
    surface: impl Fn(f64, f64, f64) -> Option<(bool, Option<f64>)>,
) {
    let t = tick as f64 / 60.;
    if !w.active(t) {
        return;
    }
    let eye = glam::Vec3::from(camera.position).as_dvec3();
    let forward = (glam::Vec3::from(camera.target).as_dvec3() - eye).normalize_or_zero();
    let colors = lighting.effective;
    let depth = lighting.settings.rain_depth;
    let volumes = depth.volumes(eye, forward);
    let wind = motion.wind;
    let dt = (tick % STRIDE) as f64 / 60.;
    let count = w.sample_count();
    let slot = frame.start_weather();
    let mut seed = 0x7bc391ae_u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f64 / 4294967296.
    };
    let wrap = |v: f64, centre: f64, span: f64| centre + (v - centre).rem_euclid(span) - span * 0.5;
    let dx = motion.drift[0] + dt * wind.x;
    let dz = motion.drift[1] + dt * wind.z;
    for i in 0..count {
        // Preserve the original five draws per slot, including the snow phase.
        let (u, v, p, phase, r) = (random(), random(), random(), random(), random());
        let x = wrap(u * 32. + dx, eye.x, 32.);
        let z = wrap(v * 32. + dz, eye.z, 32.);
        let (pos, speed, alpha, blur) = if let Some((true, clip)) = surface(x, z, p) {
            let speed = 1.1 + 0.8 * r;
            let y = wrap(phase * 24. - t * speed - motion.altitude, eye.y, 24.);
            if clip.is_some_and(|height| y <= height) {
                continue;
            }
            let pos = DVec3::new(x, y, z);
            let distance = pos.distance(eye);
            let fade = ((16. - distance) * 0.25).clamp(0., 1.) as f32
                * ((distance - 0.25) * 2.).clamp(0., 1.) as f32;
            (pos, speed, 0.86 * fade, None)
        } else {
            // Stable assignment across changes in intensity and particle budget.
            let stratum = f64::from(i.wrapping_mul(0x9e3779b9)) / 4294967296.;
            let volume = &volumes[usize::from(stratum >= f64::from(depth.focus_share))];
            let speed = 7. + 2. * r;
            let (pos, seam) = volume.position(
                DVec3::new(u, phase, v),
                DVec3::new(dx, -t * speed - motion.altitude, dz),
            );
            let (opacity, blur) = depth.appearance(pos.distance(eye) as f32);
            if opacity <= 0. {
                continue;
            }
            // A local site's precipitation footprint and water height must be
            // evaluated at the actual rain position, never the snow candidate.
            let Some((false, clip)) = surface(pos.x, pos.z, p) else {
                continue;
            };
            if clip.is_some_and(|height| pos.y <= height) {
                continue;
            }
            if let Some(receiver) = contacts
                && surface::strike(
                    receiver,
                    surface::RainImpact {
                        point: pos,
                        velocity: DVec3::new(wind.x, -speed, wind.z),
                        seed: u,
                        phase: r,
                        strength: w.surfaces.impacts * seam * (opacity / 0.38).min(1.),
                        slot,
                        tint: colors.rain,
                    },
                    frame,
                )
            {
                continue;
            }
            (pos, speed, opacity * seam, Some(blur))
        };
        if alpha <= 0. {
            continue;
        }
        let solid = blur.is_none();
        let blur = blur.unwrap_or_default();
        frame.samples.push(crate::particles::Sample {
            position: pos.as_vec3().to_array(),
            velocity: [wind.x as f32, -speed as f32, wind.z as f32],
            color: if solid {
                glam::Vec3::from(colors.snow).extend(alpha).to_array()
            } else {
                glam::Vec3::from(colors.rain).extend(alpha).to_array()
            },
            size: if solid {
                0.032 + 0.033 * r as f32
            } else {
                0.17 + 0.1 * r as f32
            },
            angle: 0.,
            aspect: if solid { 1. } else { 0.045 + blur * 0.22 },
            softness: if solid { 0.64 } else { blur },
            align_velocity: !solid,
            rain_streak: !solid,
            age: phase as f32,
            material: slot,
        });
    }
}
