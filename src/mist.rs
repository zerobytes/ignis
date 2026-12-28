//! Participating media and interactive gravity currents. Source positions and lengths are local metres.
//! Emission history is reconstructed from the simulation clock, never camera motion.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod clouds;
mod presets;
pub use presets::Preset;
pub(crate) mod interaction;
/// A gravity current. Depth is equivalent volume per square metre.
/// The source footprint emits into the bank's surrounding margin.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Dense {
    pub initial_m: f32,
    /// Optional distributed replenishment of the initial layer, zero disables it.
    pub recovery_s: f32,
    pub rate_m3_s: f32,
    pub relative_density: f32,
    pub friction: f32,
    pub diffusion: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed_from: Option<String>,
}
impl Default for Dense {
    fn default() -> Self {
        Self {
            initial_m: 0.,
            rate_m3_s: 0.5,
            recovery_s: 0.,
            relative_density: 1.6,
            friction: 1.1,
            diffusion: 0.035,
            feed_from: None,
        }
    }
}
pub(crate) mod gpu;
pub(crate) mod sources;
pub(crate) mod transport;
pub(crate) use sources::Frame;

pub const SCENE_VERSION: u32 = 162;
pub const MAX_ZONES: usize = 24;
pub const MAX_PLUMES: usize = 6;
pub const MAX_BANKS: usize = 6;

/// A low, deformable medium. The zone is its source, with space for a wake.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Bank {
    pub refill_s: f32,
    pub decay_s: f32,
    pub margin_m: f32,
    pub turbulence: f32,
    pub cohesion: f32,
    pub settling_mps: f32,
    pub follow_ground: bool,
}
impl Default for Bank {
    fn default() -> Self {
        Self {
            refill_s: 5.,
            decay_s: 14.,
            margin_m: 24.,
            turbulence: 0.6,
            cohesion: 0.7,
            settling_mps: 0.12,
            follow_ground: true,
        }
    }
}
/// Porous or solid box in wind-frame metres. Independent of gameplay physics.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Barrier {
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub resistance: f32,
}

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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dense: Option<Dense>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bank: Option<Bank>,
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
            tags: vec![],
            dense: None,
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
            bank: None,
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
            Kind::Fog => z.bank = Some(Bank::default()),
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
    pub(crate) fn weight(&self, seconds: f64) -> f32 {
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
/// Weather only adjusts condensation. Keep the authored sources and their
/// bank indices stable while the air warms or cools.
pub(crate) fn conditions(
    weather: Option<&crate::earthwork::weather::Weather>,
    tick: u64,
) -> Option<[f32; 3]> {
    weather.filter(|w| w.drive_mist).map(|w| {
        [
            w.humidity as f32,
            w.air(tick as f64 / 60., 0.).clamp(-60., 65.) as f32,
            w.cooling_c_per_km as f32,
        ]
    })
}

impl Climate {
    pub(crate) fn adjusted(&self, weather: Option<[f32; 3]>) -> std::borrow::Cow<'_, Self> {
        match weather {
            Some([humidity, temperature_c, lapse_c_km]) => std::borrow::Cow::Owned(Self {
                humidity,
                temperature_c,
                lapse_c_km,
                ..self.clone()
            }),
            None => std::borrow::Cow::Borrowed(self),
        }
    }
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
/// Optical detail shared by the transported banks, in units of each zone's scale.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Clouds {
    pub grouping: f32,
    pub porosity: f32,
    pub erosion: f32,
    pub filaments: f32,
    pub contrast: f32,
}
impl Default for Clouds {
    fn default() -> Self {
        Self {
            grouping: 0.55,
            porosity: 0.5,
            erosion: 0.55,
            filaments: 0.45,
            contrast: 0.7,
        }
    }
}

/// Direct occlusion, extinction through mist and a soft approximation to fill light.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Sunlight {
    pub shadows: f32,
    pub self_shadow: f32,
    pub indirect: f32,
    pub forward: f32,
}
impl Default for Sunlight {
    fn default() -> Self {
        Self {
            shadows: 0.94,
            self_shadow: 0.58,
            indirect: 0.26,
            forward: 0.55,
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub interactions: bool,
    pub automatic: Climate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clouds: Option<Clouds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sunlight: Option<Sunlight>,
    pub zones: Vec<Zone>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub barriers: Vec<Barrier>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            enabled: true,
            quality: Quality::Balanced,
            target_fps: 60,
            distance_m: 80.,
            interactions: false,
            automatic: Default::default(),
            clouds: None,
            sunlight: None,
            zones: vec![],
            barriers: vec![],
        }
    }
}
pub fn empty(doc: &Arc<Document>) -> bool {
    **doc == Document::default()
}
impl Document {
    pub(crate) fn banks(&self) -> impl Iterator<Item = &Zone> {
        self.zones.iter().filter(|z| {
            z.enabled && z.bank.is_some() && sources::activity(z, &self.automatic) > 0.
        })
    }

    // Physics publishes dense layers by bank slot. A visual preview must
    // never read another current's inventory as its own.
    pub(crate) fn same_currents(&self, other: &Self) -> bool {
        fn currents(doc: &Document) -> impl Iterator<Item = (usize, &Zone)> {
            doc.banks().enumerate().filter(|(_, z)| z.dense.is_some())
        }
        currents(self).eq(currents(other))
    }

    // Only these inputs affect the static height/resistance atlas. Dragging
    // a light, wind or color control must not re-bake trees or reseed gas.
    fn same_bank_layout(&self, other: &Self) -> bool {
        self.barriers == other.barriers
            && self.automatic.canopy_assets == other.automatic.canopy_assets
            && self.banks().map(bank_layout).eq(other.banks().map(bank_layout))
    }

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
        let unit = |v: f32| (0. ..=1.).contains(&v);
        if self.clouds.as_ref().is_some_and(|c| {
            ![c.grouping, c.porosity, c.erosion, c.filaments, c.contrast]
                .into_iter()
                .all(unit)
        }) || self.sunlight.as_ref().is_some_and(|s| {
            ![s.shadows, s.self_shadow, s.indirect, s.forward]
                .into_iter()
                .all(unit)
        }) {
            return Err(invalid("Mist cloud and sunlight controls must lie in 0..1"));
        }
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
        if self.zones.iter().filter(|z| z.bank.is_some()).count() > MAX_BANKS
            || self.barriers.len() > 128
            || self.barriers.iter().any(|b| {
                !b.center.iter().all(|x| x.abs() <= 1e6)
                    || !b.size.iter().all(|x| (0.05..=1e5).contains(x))
                    || !(0. ..=1.).contains(&b.resistance)
            })
        {
            return Err(invalid(
                "Invalid mist obstacles or transport budget (6 banks, 128 barriers)",
            ));
        }
        for (i, z) in self.zones.iter().enumerate() {
            if z.tags.len() > 16 || z.tags.iter().any(|t| t.trim().is_empty() || t.len() > 80) {
                return Err(invalid("Mist needs up to 16 nonempty medium tags"));
            }
            if let Some(d) = &z.dense
                && (z.bank.is_none()
                    || z.size[0] != z.size[2]
                    || z.yaw_degrees != 0.
                    || z.environmental()
                    || z.mode != Mode::Add
                    || !(0.0..=z.size[1]).contains(&d.initial_m)
                    || !(0.0..=1000.).contains(&d.rate_m3_s)
                    || !(0.0..=86400.).contains(&d.recovery_s)
                    || !(1.001..=100.).contains(&d.relative_density)
                    || !(0.0..=50.).contains(&d.friction)
                    || !(0.0..=2.).contains(&d.diffusion)
                    || d.feed_from.as_ref().is_some_and(|id| {
                        !self
                            .zones
                            .iter()
                            .any(|a| a.release && a.id == *id && a.mode == Mode::Add)
                    }))
            {
                return Err(invalid(format!(
                    "Invalid gravity current {i}. Use a square, unrotated additive bank and an optional additive plume as its feed"
                )));
            }
            if let Some(b) = &z.bank
                && (z.release
                    || !matches!(z.mode, Mode::Add | Mode::Replace)
                    || !(0.1..=300.).contains(&b.refill_s)
                    || !(0.1..=300.).contains(&b.decay_s)
                    || !(0.1..=512.).contains(&b.margin_m)
                    || !(0. ..=1.).contains(&b.turbulence)
                    || !(0. ..=1.).contains(&b.cohesion)
                    || !(0. ..=10.).contains(&b.settling_mps))
            {
                return Err(invalid(format!("Invalid transported mist bank {i}")));
            }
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

fn bank_layout(z: &Zone) -> (&str, [f32; 3], [f32; 3], f32, f32, bool, bool) {
    let b = z.bank.as_ref().expect("transported bank");
    (&z.id, z.center, z.size, z.yaw_degrees, b.margin_m, b.follow_ground, z.dense.is_some())
}
