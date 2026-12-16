//! Cosmetic participating media. Source positions and lengths are local metres.
//! Emission history is reconstructed from the simulation clock, never camera motion.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(crate) mod gpu;
mod sources;
pub(crate) use sources::Frame;

pub const SCENE_VERSION: u32 = 162;
pub const MAX_ZONES: usize = 24;
pub const MAX_PLUMES: usize = 6;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Low,
    #[default]
    Balanced,
    High,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Shape {
    Box,
    #[default]
    Ellipsoid,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Mode {
    #[default]
    Add,
    Replace,
    Multiply,
    Exclude,
    Limit,
    Tint,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Fog,
    Smoke,
    Steam,
    Dust,
    Custom,
    Wetland,
    Forest,
    Water,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Zone {
    pub id: String,
    pub enabled: bool,
    pub kind: Kind,
    pub mode: Mode,
    pub shape: Shape,
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub yaw_degrees: f32,
    pub color: [f32; 3],
    pub density: f32,
    pub softness: f32,
    pub variation: f32,
    pub scale_m: f32,
    pub wind: f32,
    pub drift: [f32; 3],
    pub scattering: f32,
    pub rise_mps: f32,
    pub cooling: f32,
    /// Continuous emission into the wind. Otherwise the envelope is stationary.
    pub release: bool,
    pub lifetime_s: f32,
    pub spread: f32,
    pub start_s: f32,
    pub duration_s: f32,
    pub fade_s: f32,
    pub period_s: f32,
}
impl Default for Zone {
    fn default() -> Self {
        Self {
            id: "fog".into(),
            enabled: true,
            kind: Kind::Fog,
            mode: Mode::Add,
            shape: Shape::Ellipsoid,
            center: [0., 1., 0.],
            size: [16., 3., 12.],
            yaw_degrees: 0.,
            color: [0.76, 0.84, 0.95],
            density: 0.16,
            softness: 0.55,
            variation: 0.65,
            scale_m: 3.,
            wind: 1.,
            drift: [0.; 3],
            scattering: 0.95,
            rise_mps: 0.,
            cooling: 0.35,
            release: false,
            lifetime_s: 5.,
            spread: 0.32,
            start_s: 0.,
            duration_s: 0.,
            fade_s: 0.,
            period_s: 0.,
        }
    }
}
impl Zone {
    pub fn preset(kind: Kind) -> Self {
        let mut z = Self {
            kind,
            ..Self::default()
        };
        match kind {
            Kind::Steam | Kind::Smoke | Kind::Dust => {
                z.release = true;
                z.size = [1.6, 1.6, 1.6];
                z.scale_m = 0.8;
                z.rise_mps = if kind == Kind::Dust { 0.25 } else { 2.4 };
                z.density = 1.45;
                z.color = match kind {
                    Kind::Smoke => [0.12, 0.13, 0.15],
                    Kind::Dust => [0.56, 0.36, 0.21],
                    _ => [0.96, 0.98, 1.],
                };
            }
            _ => {}
        }
        z
    }
    pub fn environmental(&self) -> bool {
        matches!(self.kind, Kind::Wetland | Kind::Forest | Kind::Water)
    }
    fn weight(&self, seconds: f64) -> f32 {
        let mut t = seconds - f64::from(self.start_s);
        if !self.enabled || t < 0. {
            return 0.;
        }
        if self.period_s > 0. {
            t %= f64::from(self.period_s);
        }
        let end = if self.duration_s > 0. {
            f64::from(self.duration_s) - t
        } else {
            f64::INFINITY
        };
        if end <= 0. {
            return 0.;
        }
        if self.fade_s == 0. {
            1.
        } else {
            (t.min(end) / f64::from(self.fade_s)).min(1.) as f32
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Climate {
    pub enabled: bool,
    pub water: f32,
    pub rivers: f32,
    pub spray: f32,
    pub forest: f32,
    pub soil: f32,
    pub humidity: f32,
    pub temperature_c: f32,
    pub cooling_c: f32,
    pub solar_drying: f32,
    pub lapse_c_km: f32,
    pub wind_drying: f32,
    pub density: f32,
    pub height_m: f32,
    pub color: [f32; 3],
    pub variation: f32,
    pub scale_m: f32,
    pub wind: f32,
    /// Explicit opt-in for imported tree meshes, independent of their names.
    pub canopy_assets: Vec<String>,
    pub canopy_radius_m: f32,
}
impl Default for Climate {
    fn default() -> Self {
        Self {
            enabled: false,
            water: 1.,
            rivers: 0.9,
            spray: 0.45,
            forest: 0.75,
            soil: 0.45,
            humidity: 0.88,
            temperature_c: 18.,
            cooling_c: 3.,
            solar_drying: 0.35,
            lapse_c_km: 6.5,
            wind_drying: 0.035,
            density: 0.11,
            height_m: 3.,
            color: [0.78, 0.85, 0.93],
            variation: 0.6,
            scale_m: 4.,
            wind: 1.,
            canopy_assets: vec![],
            canopy_radius_m: 5.,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Document {
    pub enabled: bool,
    pub quality: Quality,
    /// Native frame pacing target. Zero keeps the selected tier fixed.
    pub target_fps: u16,
    pub distance_m: f32,
    pub automatic: Climate,
    pub zones: Vec<Zone>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            enabled: true,
            quality: Quality::Balanced,
            target_fps: 60,
            distance_m: 80.,
            automatic: Default::default(),
            zones: vec![],
        }
    }
}
pub fn empty(doc: &Arc<Document>) -> bool {
    **doc == Document::default()
}
impl Document {
    pub fn active(&self) -> bool {
        self.enabled
            && ((self.automatic.enabled && self.automatic.density > 0.)
                || self.zones.iter().any(|z| {
                    z.enabled
                        && z.density > 0.
                        && matches!(z.mode, Mode::Add | Mode::Replace)
                        && (!z.environmental() || self.automatic.enabled)
                }))
    }
    pub fn validate(&self) -> Result<()> {
        let color = |v: [f32; 3]| v.into_iter().all(|c| (0. ..=1.).contains(&c));
        let a = &self.automatic;
        if (self.target_fps != 0 && !(15..=240).contains(&self.target_fps))
            || self.zones.len() > MAX_ZONES
            || self.zones.iter().filter(|z| z.release).count() > MAX_PLUMES
            || !(4. ..=512.).contains(&self.distance_m)
            || !color(a.color)
            || ![a.humidity, a.solar_drying, a.variation, a.wind_drying]
                .iter()
                .all(|v| (0. ..=1.).contains(v))
            || ![
                a.water, a.rivers, a.forest, a.spray, a.soil, a.density, a.wind,
            ]
            .iter()
            .all(|v| (0. ..=4.).contains(v))
            || !(-60. ..=65.).contains(&a.temperature_c)
            || !(0. ..=30.).contains(&a.cooling_c)
            || !(0. ..=15.).contains(&a.lapse_c_km)
            || !(0.1..=150.).contains(&a.height_m)
            || !(0.1..=500.).contains(&a.scale_m)
            || !(0.5..=100.).contains(&a.canopy_radius_m)
            || a.canopy_assets.len() > 128
            || a.canopy_assets
                .iter()
                .any(|s| s.is_empty() || s.len() > 128)
        {
            return Err(invalid(
                "Invalid mist quality, climate or source budget (24 zones, 6 plumes)",
            ));
        }
        for (i, z) in self.zones.iter().enumerate() {
            if z.id.trim().is_empty()
                || z.id.len() > 80
                || self.zones[..i].iter().any(|p| p.id == z.id)
                || !color(z.color)
                || !z.center.iter().all(|x| x.abs() <= 1e6)
                || !z.size.iter().all(|x| (0.05..=1e5).contains(x))
                || !z.yaw_degrees.is_finite()
                || ![z.variation, z.scattering]
                    .iter()
                    .all(|x| (0. ..=1.).contains(x))
                || !(0.001..=1.).contains(&z.softness)
                || !(0. ..=16.).contains(&z.density)
                || !(0.05..=500.).contains(&z.scale_m)
                || !(0. ..=4.).contains(&z.wind)
                || !z.drift.iter().all(|x| x.abs() <= 100.)
                || !(0. ..=10.).contains(&z.cooling)
                || !(-50. ..=50.).contains(&z.rise_mps)
                || !(0.1..=60.).contains(&z.lifetime_s)
                || !(0. ..=5.).contains(&z.spread)
                || ![z.start_s, z.duration_s, z.fade_s, z.period_s]
                    .iter()
                    .all(|x| (0. ..=1e8).contains(x))
                || (z.period_s > 0. && (z.duration_s == 0. || z.duration_s > z.period_s))
                || (z.release && !matches!(z.mode, Mode::Add | Mode::Replace))
            {
                return Err(invalid(format!(
                    "Invalid mist zone {i}: ID, dimensions, optics, timing or transport"
                )));
            }
        }
        Ok(())
    }
}
