//! Shared response to liquid precipitation. This visual film is independent
//! of particle samples. Ground overflow has exactly one destination.
use crate::materials::wet::Profiles;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PuddleModel {
    Visual,
    #[default]
    Earthwork,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WaterOptics {
    /// Linear RGB radiance of deep water under white illumination.
    pub color: [f32; 3],
    pub clarity_m: f32,
    /// Depth at which the full surface reflection returns. Zero disables the taper.
    pub shore_depth_m: f32,
    pub refraction: f32,
    pub reflection_steps: u32,
    /// Visual height and slope of advected rolls, independent of hydraulic velocity.
    pub mixing_strength: f32,
}
impl Default for WaterOptics {
    fn default() -> Self {
        Self {
            color: [0.032, 0.135, 0.128],
            clarity_m: 1.65,
            shore_depth_m: 0.35,
            refraction: 1.,
            reflection_steps: 10,
            mixing_strength: 1.,
        }
    }
}
impl WaterOptics {
    fn valid(self) -> bool {
        self.color.iter().all(|c| (0. ..=1.).contains(c))
            && (0.05..=100.).contains(&self.clarity_m)
            && (0. ..=2.).contains(&self.shore_depth_m)
            && (0. ..=2.).contains(&self.refraction)
            && self.reflection_steps <= 24
            && (0. ..=1.).contains(&self.mixing_strength)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Surfaces {
    pub water_optics: WaterOptics,
    pub enabled: bool,
    pub pre_rain_s: f32,
    pub puddles: bool,
    pub puddle_model: PuddleModel,
    pub waves: crate::earthwork::water::waves::Waves,
    pub soil_storage: crate::earthwork::weather::Reservoir,
    pub canopy_storage_mm: f64,
    pub canopy_drip_mm_h: f64,
    pub evaporation_mm_h: f32,
    pub puddle_capacity_mm: f32,
    pub drain_seconds: f32,
    pub impacts: f32,
    pub interception: f32,
    pub profiles: Profiles,
    pub snow: super::deposit::Snow,
}
impl Default for Surfaces {
    fn default() -> Self {
        Self {
            enabled: true,
            pre_rain_s: 300.,
            puddles: true,
            puddle_model: PuddleModel::Earthwork,
            waves: Default::default(),
            water_optics: Default::default(),
            soil_storage: Default::default(),
            canopy_storage_mm: 1.5,
            canopy_drip_mm_h: 3.,
            evaporation_mm_h: 4.,
            puddle_capacity_mm: 3.,
            drain_seconds: 720.,
            impacts: 1.,
            interception: 0.76,
            profiles: Default::default(),
            snow: Default::default(),
        }
    }
}
impl Surfaces {
    pub const LEAD: std::ops::RangeInclusive<f32> = 0. ..=86400.;
    pub const DRAIN: std::ops::RangeInclusive<f32> = 1. ..=86400.;
    pub const POOL: std::ops::RangeInclusive<f32> = 0.1..=100.;
    pub(crate) fn valid(self) -> bool {
        self.snow.valid()
            && self.waves.valid()
            && self.water_optics.valid()
            && Self::LEAD.contains(&self.pre_rain_s)
            && self.soil_storage.valid()
            && (0. ..=1000.).contains(&self.canopy_storage_mm)
            && (0. ..=1000.).contains(&self.canopy_drip_mm_h)
            && Self::DRAIN.contains(&self.drain_seconds)
            && Self::POOL.contains(&self.puddle_capacity_mm)
            && (0. ..=1000.).contains(&self.evaporation_mm_h)
            && (0. ..=1.).contains(&self.impacts)
            && (0. ..=1.).contains(&self.interception)
            && self.profiles.entries().into_iter().all(|p| p.valid())
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Film {
    pub amounts: [f32; 5],
    pub pool_mm: f32,
}
impl Film {
    /// Returns ground overflow in mm for a hydraulic receiver. Other profiles
    /// describe alternative materials at this point, not extra water sources.
    pub fn step(
        &mut self,
        settings: &Surfaces,
        rain_mm: f32,
        melt_mm: f32,
        drying_s: f32,
        exposure: f32,
        retention: f32,
    ) -> f32 {
        let mut overflow = 0.;
        for (i, profile) in settings.profiles.entries().iter().enumerate() {
            // Melt has already passed the crown and reaches the soil once.
            let input = match i {
                0 => rain_mm * exposure + melt_mm,
                2 => rain_mm,
                _ => rain_mm * exposure,
            };
            let excess = profile.advance(&mut self.amounts[i], input, drying_s);
            if i == 0 {
                overflow = excess;
            }
        }
        if settings.puddles && settings.puddle_model == PuddleModel::Earthwork {
            return overflow;
        }
        let capacity = settings.puddle_capacity_mm;
        self.pool_mm = if settings.puddles {
            (self.pool_mm + overflow * retention - drying_s * capacity / settings.drain_seconds)
                .clamp(0., capacity * retention)
        } else {
            0.
        };
        0.
    }
    pub fn levels(&self, s: &Surfaces) -> [f32; 5] {
        let profiles = s.profiles.entries();
        std::array::from_fn(|i| profiles[i].fraction(self.amounts[i]))
    }
}

/// Contact with the receiving surface in the same local space as the falling drop.
pub(crate) struct Contact {
    pub ground_y: f64,
    pub grass_m: f64,
    pub pool: f32,
    pub exposure: f32,
    pub canopy_y: f64,
}
pub(crate) trait Receiver {
    fn at(&self, point: glam::DVec3) -> Option<Contact>;
}

pub(super) struct RainImpact {
    pub point: glam::DVec3,
    pub velocity: glam::DVec3,
    pub seed: f64,
    pub phase: f64,
    pub strength: f32,
    pub slot: u32,
    pub tint: [f32; 3],
}

/// Reuse the particle slot below contact for a short secondary droplet. The
/// original fall velocity locates the impact even in strong sideways wind.
pub(super) fn strike(
    field: &dyn Receiver,
    RainImpact {
        point,
        velocity,
        seed,
        phase,
        strength,
        slot,
        tint,
    }: RainImpact,
    frame: &mut crate::particles::Frame,
) -> bool {
    let Some(site) = field.at(point) else {
        return false;
    };
    let intercept = |s: &Contact| {
        if seed > f64::from(s.exposure) && s.canopy_y.is_finite() {
            s.canopy_y
        } else {
            s.ground_y + s.grass_m * (0.25 + phase * 0.65) * (1. - 0.5 * s.pool as f64)
        }
    };
    let mut age = (point.y - intercept(&site)) / velocity.y;
    if age < 0. {
        return false;
    }
    let life = 0.105 + 0.105 * phase;
    if strength <= 0. || age > life {
        return true;
    }
    let mut hit = point - velocity * age;
    if let Some(root) = field.at(hit) {
        age = (point.y - intercept(&root)) / velocity.y;
        if !(0. ..life).contains(&age) {
            return true;
        }
        hit = point - velocity * age;
    }
    let t = age / life;
    let angle = seed * std::f64::consts::TAU;
    let outward = glam::DVec3::new(angle.cos(), 0., angle.sin()) * (0.3 + phase * 0.7);
    let rebound = outward + glam::DVec3::Y * (4.905 * life);
    let pos = hit + rebound * age - glam::DVec3::Y * (4.905 * age * age);
    frame.rain_impacts += 1;
    frame.samples.push(crate::particles::Sample {
        position: pos.as_vec3().to_array(),
        velocity: (rebound - glam::DVec3::Y * (9.81 * age))
            .as_vec3()
            .to_array(),
        color: glam::Vec3::from(tint)
            .lerp(glam::Vec3::ONE, 0.55)
            .extend(strength * (1. - t as f32) * 0.86)
            .to_array(),
        size: 0.055 + 0.045 * (1. - t as f32),
        angle: 0.,
        aspect: 0.40,
        softness: 0.8,
        align_velocity: true,
        rain_streak: false,
        snowflake: false,
        age: t as f32,
        material: slot,
    });
    true
}
