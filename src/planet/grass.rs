//! Seeded regional groundcover. Plant roots follow resident terrain triangles;
//! the regional definition and planting identities do not follow the camera.
use super::{Pose, residency::Anchor};
use crate::{
    model::{Result, invalid},
    surface_field::{self, BladeVertex, Continuous, Level, Pack, SampleVertex},
};
use glam::{DVec3, Mat4, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
mod prepared;
pub use prepared::{Publication, load_project, prepare};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Rendering {
    pub retriangulate: bool,
    pub sampled_support: bool,
    pub shared_templates: bool,
    /// Bake every level with the botanical generator at the geometric
    /// tolerance of the distance where it is drawn, instead of simplifying the
    /// full mesh. Thin laminae become two-sided sheets. Omitted when off, so
    /// configs, keys and prepared masks from before it stay identical.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub generated_levels: bool,
}
impl Rendering {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn generated(&self) -> bool {
        self.generated_levels
            || std::env::var("IGNIS_HORIZON_GRASS_GENERATED").is_ok_and(|v| v == "1")
    }
}
/// Level transition centres in metres per camera pixel.
const THRESHOLDS: [f32; 5] = [0.01, 0.022, 0.05, 0.12, 0.3];
/// Generated levels are cheap enough to start coarsening much closer: the
/// first transition sits about 2.6 m away in a 1000-pixel-high 60 degree view.
const GENERATED_THRESHOLDS: [f32; 5] = [0.003, 0.01, 0.022, 0.05, 0.12];
const BLEND: f32 = 0.25;
/// A uniform fraction in [0, 1) from an organ id.
fn mixed_fraction(id: &str) -> f64 {
    let mut x = id.bytes().fold(0x9e37_79b9_7f4a_7c15u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 53) as f64
}
/// Share of foliage organs a generated level keeps; IGNIS_HORIZON_GRASS_DENSITY
/// (six comma-separated fractions) overrides it for measurements.
fn generated_density(level: usize) -> f64 {
    const DENSITY: [f64; 6] = [1., 1., 0.7, 0.45, 0.3, 0.2];
    std::env::var("IGNIS_HORIZON_GRASS_DENSITY")
        .ok()
        .and_then(|v| v.split(',').nth(level)?.trim().parse().ok())
        .filter(|v: &f64| *v > 0. && *v <= 1.)
        .unwrap_or(DENSITY[level])
}
/// Metres per pixel where the full level is drawn nearest: a blade about
/// 0.4 m from the same view.
const NEAREST: f32 = 0.0005;
/// Fraction of a pixel a generated level may deviate from the authored surface.
const LEVEL_PIXELS: f64 = 0.4;
impl Rendering {
    pub fn thresholds(&self) -> [f32; 5] {
        if self.generated() {
            GENERATED_THRESHOLDS
        } else {
            THRESHOLDS
        }
    }
    /// Geometric tolerance, in metres, of a generated level: a fraction of a
    /// pixel where the level is first drawn.
    fn tolerance(&self, level: usize) -> f64 {
        let start = if level == 0 {
            NEAREST
        } else {
            self.thresholds()[level - 1] * (1. - BLEND)
        };
        f64::from(start) * LEVEL_PIXELS
    }
}

pub const LEAVES: usize = 24;
pub const STEM_ID: usize = 4095;
pub const FADE_START: f32 = 55.;
pub const FADE_END: f32 = 90.;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Rendering::is_default")]
    pub rendering: Rendering,
    pub seed: u32,
    pub center: Pose,
    pub region_radius_meters: f32,
    pub height_limit_meters: f32,
    pub slope_start_degrees: f32,
    pub slope_end_degrees: f32,
    pub blade_height_meters: [f32; 2],
    pub blade_width_meters: f32,
    pub blades_per_square_meter: f32,
    pub stalk_height_meters: [f32; 2],
    pub stalks_per_square_meter: f32,
    pub color: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blade_root_color: Option<[f32; 3]>,
    /// Tufts: neighboring blades share height, facing and lean, and patches
    /// dry out, so a field reads as grown rather than as a uniform carpet.
    /// Shading only; prepared templates do not depend on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clumps: Option<Clumps>,
    /// Light through and off thin blades. Shading only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blade_light: Option<BladeLight>,
    /// Distances over which blade geometry thins out, [start, end] metres.
    /// The resident window grows to cover the end, within the root budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_fade_meters: Option<[f32; 2]>,
    /// Blades cast sun shadows only this close to the eye (default 30 m);
    /// farther, a blade's shadow is below a pixel and costs a full pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_meters: Option<f32>,
    /// Gust waves rolling across the field with the mean wind, and a flutter
    /// of single blades. Needs the environment's wind; shading only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gust_waves: Option<GustWaves>,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GustWaves {
    /// Spacing between wave fronts along the wind.
    pub wavelength_meters: f32,
    /// Extra lean at a wave crest, as tip offset per metre of blade height.
    pub strength: f32,
    /// Speed of the fronts as a multiple of the mean wind speed.
    pub speed_gain: f32,
    /// Tip flutter of single blades, metres per metre of height squared.
    pub flutter: f32,
    /// Brightening at a crest, where bent blades show their lit side (0..1).
    pub sheen: f32,
}
impl GustWaves {
    fn valid(&self) -> bool {
        (1. ..=500.).contains(&self.wavelength_meters)
            && (0. ..=2.).contains(&self.strength)
            && (0. ..=4.).contains(&self.speed_gain)
            && (0. ..=0.5).contains(&self.flutter)
            && (0. ..=1.).contains(&self.sheen)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BladeLight {
    /// Sunlight carried through a blade seen against the sun (0..2).
    pub translucency: f32,
    /// Glossy sheen of the waxy blade surface (0..1).
    pub sheen: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clumps {
    /// Mean spacing between tuft centres.
    pub size_meters: f32,
    /// Height multiplier range drawn per tuft.
    pub height_gain: [f32; 2],
    /// Horizontal tip lean as a fraction of blade height, away from the tuft centre.
    pub lean: f32,
    /// Share of each blade's offset drawn toward its tuft centre (0..1).
    pub pull: f32,
    /// Colour of dry grass; tips dry first.
    pub dry_color: [f32; 3],
    /// Share of the field that is dry, in patches.
    pub dry_share: f32,
    /// Size of dry and green patches.
    pub patch_meters: f32,
}
impl Clumps {
    fn valid(&self) -> bool {
        (0.1..=20.).contains(&self.size_meters)
            && self.height_gain.iter().all(|v| (0.1..=4.).contains(v))
            && self.height_gain[0] <= self.height_gain[1]
            && (0. ..=1.5).contains(&self.lean)
            && (0. ..=1.).contains(&self.pull)
            && self.dry_color.iter().all(|v| (0. ..=1.).contains(v))
            && (0. ..=1.).contains(&self.dry_share)
            && (1. ..=10000.).contains(&self.patch_meters)
    }
    /// Shader parameters: [size, gain min, gain max, lean], [pull, dry share, patch, 1], [dry rgb, 0].
    pub(crate) fn packed(&self) -> [[f32; 4]; 3] {
        [
            [
                self.size_meters,
                self.height_gain[0],
                self.height_gain[1],
                self.lean,
            ],
            [self.pull, self.dry_share, self.patch_meters, 1.],
            [self.dry_color[0], self.dry_color[1], self.dry_color[2], 0.],
        ]
    }
}
impl Config {
    pub fn validate(self) -> Result<()> {
        if self.blade_light.is_some_and(|l| {
            !(0. ..=2.).contains(&l.translucency) || !(0. ..=1.).contains(&l.sheen)
        }) {
            return Err(invalid(
                "Blade light requires translucency 0..2 and sheen 0..1",
            ));
        }
        if self
            .geometry_fade_meters
            .is_some_and(|[a, b]| !(a >= 1. && a < b && b <= 1000.))
        {
            return Err(invalid(
                "Grass geometry fade requires 1 <= start < end <= 1000 m",
            ));
        }
        if self
            .shadow_meters
            .is_some_and(|m| !(0. ..=1000.).contains(&m))
        {
            return Err(invalid("Grass shadow distance requires 0..1000 m"));
        }
        if self.gust_waves.is_some_and(|g| !g.valid()) {
            return Err(invalid(
                "Grass gust waves require wavelength 1..500 m, strength 0..2, speed gain 0..4, flutter 0..0.5 and sheen 0..1",
            ));
        }
        if self.clumps.is_some_and(|c| !c.valid()) {
            return Err(invalid(
                "Grass clumps require size 0.1..20 m, ordered height gain 0.1..4, lean 0..1.5, pull and dry share 0..1, RGB 0..1 and patch 1..10000 m",
            ));
        }
        if self.rendering.sampled_support && !self.rendering.retriangulate {
            return Err(invalid("Sampled grass support requires retriangulation"));
        }
        self.center.frame()?;
        let numbers = [
            self.region_radius_meters,
            self.height_limit_meters,
            self.slope_start_degrees,
            self.slope_end_degrees,
            self.blade_width_meters,
            self.blades_per_square_meter,
            self.stalks_per_square_meter,
        ];
        if numbers
            .iter()
            .chain(&self.blade_height_meters)
            .chain(&self.stalk_height_meters)
            .any(|v| !v.is_finite())
            || !self.center.altitude_meters.is_finite()
            || self.center.altitude_meters.abs() > 100000.
            || !(128. ..=100000.).contains(&self.region_radius_meters)
            || self.height_limit_meters.abs() > 100000.
            || self.slope_start_degrees < 0.
            || self.slope_end_degrees > 90.
            || (self.slope_end_degrees == self.slope_start_degrees
                && self.slope_start_degrees != 90.)
            || self.slope_start_degrees > self.slope_end_degrees
            || self.blade_height_meters[0] <= 0.
            || self.blade_height_meters[1] < self.blade_height_meters[0]
            || self.stalk_height_meters[0] <= 0.
            || self.stalk_height_meters[1] < self.stalk_height_meters[0]
            || self.blade_height_meters[1].max(self.stalk_height_meters[1]) > 10.
            || !(0.00001..=1.).contains(&self.blade_width_meters)
            || self.blades_per_square_meter <= 0.
            || !self.spacing().is_finite()
            || self.stalks_per_square_meter < 0.
            || self.stalks_per_square_meter > self.blades_per_square_meter / LEAVES as f32
            || self
                .color
                .iter()
                .chain(self.blade_root_color.iter().flatten())
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err(invalid(
                "Invalid regional grass dimensions, density, slope, height or RGB",
            ));
        }
        let side = self
            .half_cells()
            .checked_mul(2)
            .ok_or_else(|| invalid("Grass grid overflow"))?;
        if side == 0 || u64::from(side) * u64::from(side) > 4_194_304 {
            return Err(invalid(
                "Regional grass exceeds the 4M resident-root height budget",
            ));
        }
        Ok(())
    }
    pub fn spacing(self) -> f32 {
        (LEAVES as f32 / self.blades_per_square_meter).sqrt()
    }
    pub fn shadow_reach(self) -> f32 {
        self.shadow_meters.unwrap_or(30.)
    }
    // [90, 90] keeps the entire upward hemisphere, including vertical
    // samples, without passing coincident edges to GPU smoothstep.
    pub(crate) fn slope_cosines(self) -> (f32, f32) {
        if self.slope_start_degrees == 90. {
            (0., -1.)
        } else {
            (
                self.slope_start_degrees.to_radians().cos(),
                self.slope_end_degrees.to_radians().cos(),
            )
        }
    }
    pub fn fade(self) -> [f32; 2] {
        self.geometry_fade_meters.unwrap_or([FADE_START, FADE_END])
    }
    pub fn half_cells(self) -> u32 {
        let reach = (self.fade()[1] + 8.).max(128.);
        ((reach / (self.spacing() * surface_field::SIDE as f32)).ceil() as u32)
            .saturating_mul(surface_field::SIDE)
    }
    pub fn stalk_fraction(self) -> f32 {
        self.stalks_per_square_meter * self.spacing().powi(2)
    }
    pub(crate) fn coverage(self, radius: f32, altitude: f32, cosine: f32) -> f32 {
        let smooth = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        (1. - smooth(
            self.region_radius_meters * 0.9,
            self.region_radius_meters,
            radius,
        )) * (1.
            - smooth(
                self.height_limit_meters - 200.,
                self.height_limit_meters,
                altitude,
            ))
            * smooth(self.slope_cosines().1, self.slope_cosines().0, cosine)
    }
}

/// Continuous templates retain one identity per foliage organ and share
/// the last slot for the stem/plume assembly, even in prepared field packs.
pub(crate) type Contact = [[f32; 4]; LEAVES + 1];
pub(crate) fn contact_response(sources: &[Source]) -> Result<Contact> {
    let mut response = [[0.; 4]; LEAVES + 1];
    let mut first = 0;
    let mut stalk_count = 0;
    for source in sources {
        let recipe = &source.recipe;
        for pose in crate::botany::bake::history_poses(recipe)? {
            let flex = recipe.settings.contact.blade(recipe, &pose);
            let slot = if source.role == Role::Foliage {
                first + pose.source
            } else {
                stalk_count += 1;
                LEAVES
            };
            response[slot][0] += flex.gain;
            response[slot][1] += flex.fast;
        }
        if source.role == Role::Foliage {
            first += recipe.source.organs.len();
        }
    }
    if stalk_count > 0 {
        response[LEAVES][0] /= stalk_count as f32;
        response[LEAVES][1] /= stalk_count as f32;
    }
    Ok(response)
}

pub(crate) struct State {
    pub contact: Contact,
    pub prepared_templates: bool,
    pub exclusion: Option<Arc<super::groundcover::Baked>>,
    pub config: Config,
    pub anchor: Anchor,
    pub origin_cells: [i32; 2],
    pub pack: Arc<Pack>,
    pub templates: Arc<Templates>,
    pub sources: Arc<Vec<Source>>,
}
#[derive(Clone)]
pub(crate) struct Frame {
    pub water: Option<Arc<super::wet::GrassWater>>,
    pub snow: Option<Arc<super::wet::SnowField>>,
    pub contact: Contact,
    pub config: Config,
    pub exclusion: Option<Arc<super::groundcover::Baked>>,
    pub pack: Arc<Pack>,
    pub planar_origin: Option<[u32; 2]>,
    pub block_styles: Option<Arc<[BlockStyle]>>,
    pub source_hash: [u8; 32],
    pub transform: Mat4,
    pub radius: f32,
    pub terrain_materials: u32,
    pub casts_shadows: bool,
    /// Grass bend response to the world wind grid; None keeps it still.
    pub wind_response: Option<f32>,
}
/// Height, width and seedhead multipliers, then RGB tint in the second vec4.
pub(crate) type BlockStyle = [f32; 8];
impl State {
    pub fn desired_origin(config: Config, region: Anchor, current: Anchor) -> [i32; 2] {
        let p = current.origin_in(region);
        let half = config.half_cells() as i32;
        [p.x, p.z].map(|v| ((v / f64::from(config.spacing()) / 16.).floor() as i32) * 16 - half)
    }
    pub fn frame(
        &self,
        current: Anchor,
        materials: usize,
        wind_response: Option<f32>,
        snow: Option<Arc<super::wet::SnowField>>,
        water: Option<Arc<super::wet::GrassWater>>,
    ) -> Frame {
        let q = self.anchor.rotation_to(current).as_quat();
        Frame {
            water,
            snow,
            contact: self.contact,
            wind_response,
            config: self.config,
            source_hash: self
                .exclusion
                .as_ref()
                .map_or(self.templates.source_hash, |b| {
                    b.render_key(self.templates.source_hash)
                }),
            exclusion: self.exclusion.clone(),
            pack: self.pack.clone(),
            planar_origin: None,
            block_styles: None,
            transform: Mat4::from_rotation_translation(q, self.anchor.origin_in(current).as_vec3()),
            radius: self.anchor.radius as f32,
            terrain_materials: materials as u32,
            casts_shadows: self.sources.iter().any(|s| s.recipe.settings.shadows.cast),
        }
    }
}

fn packed_color(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|v| (v * 255.).round() as u32);
    ((r << 16) | (g << 8) | b) as f32
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Foliage,
    Stem,
    Plume,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub role: Role,
    pub recipe: Box<crate::botany::Recipe>,
}

pub(crate) struct Templates {
    pub levels: [Level; 6],
    pub metadata: [Vec<BladeVertex>; 6],
    pub source_hash: [u8; 32],
}
// Aggressive far representation: sample support points around the longest chord.
// Indices still address original vertices, preserving planting/deformation data.
fn sampled_support(positions: &[[f32; 3]]) -> Option<Vec<u32>> {
    let farthest = |origin: Vec3| {
        positions
            .iter()
            .enumerate()
            .max_by(|a, b| {
                Vec3::from(*a.1)
                    .distance_squared(origin)
                    .total_cmp(&Vec3::from(*b.1).distance_squared(origin))
            })
            .map(|(i, _)| i)?
            .try_into()
            .ok()
    };
    let a: u32 = farthest(Vec3::from(*positions.first()?))?;
    let b: u32 = farthest(Vec3::from(positions[a as usize]))?;
    let origin = Vec3::from(positions[a as usize]);
    let axis = Vec3::from(positions[b as usize]) - origin;
    let length = axis.length_squared();
    if !length.is_finite() || length <= f32::MIN_POSITIVE {
        return None;
    }
    let side = positions
        .iter()
        .map(|p| {
            let v = Vec3::from(*p) - origin;
            v - axis * (v.dot(axis) / length)
        })
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?;
    if side.length_squared() <= f32::MIN_POSITIVE {
        return None;
    }
    let mut output = Vec::new();
    for direction in [side, axis.cross(side)] {
        for sign in [-1., 1.] {
            let direction = direction * sign;
            let (c, _) = positions.iter().enumerate().max_by(|a, b| {
                (Vec3::from(*a.1) - origin)
                    .dot(direction)
                    .total_cmp(&(Vec3::from(*b.1) - origin).dot(direction))
            })?;
            let area = axis
                .cross(Vec3::from(positions[c]) - origin)
                .length_squared();
            if area.is_finite() && area > f32::MIN_POSITIVE {
                output.extend([a, b, c as u32, b, a, c as u32]);
            }
        }
    }
    (!output.is_empty()).then_some(output)
}

impl Templates {
    pub fn load_prepared(bytes: &[u8], config: Config, sources: &[Source]) -> Result<Option<Self>> {
        prepared::load(bytes, config, sources)
    }
    fn source_hash(sources: &[Source]) -> Result<[u8; 32]> {
        if sources.is_empty() || sources.len() > 16 {
            return Err(invalid("Regional grass needs native botanical sources"));
        }
        for s in sources {
            s.recipe.validate()?;
        }
        let source_hash: [u8; 32] = ring::digest::digest(
            &ring::digest::SHA256,
            &serde_json::to_vec(sources).map_err(|e| invalid(e.to_string()))?,
        )
        .as_ref()
        .try_into()
        .unwrap();
        let foliage: usize = sources
            .iter()
            .filter(|s| s.role == Role::Foliage)
            .map(|s| s.recipe.source.organs.len())
            .sum();
        if foliage != LEAVES {
            return Err(invalid(
                "This grass preset requires 24 native foliage organs per planting site",
            ));
        }
        Ok(source_hash)
    }
    pub fn compile(sources: &[Source], config: Config) -> Result<Self> {
        let source_hash = Self::source_hash(sources)?;
        let retriangulate = config.rendering.retriangulate
            || std::env::var("IGNIS_HORIZON_GRASS_RETRIANGULATE").is_ok_and(|v| v == "1");
        let generated = config.rendering.generated();
        let retriangulate = retriangulate && !generated;
        let coarse_support = config.rendering.sampled_support
            || std::env::var("IGNIS_HORIZON_GRASS_COARSE").is_ok_and(|v| v == "1");
        let mut levels: [Level; 6] = std::array::from_fn(|_| Level {
            vertices: Vec::new(),
            stride: 1,
        });
        let mut metadata: [Vec<BladeVertex>; 6] = Default::default();
        for level in 0..6 {
            let mut first_leaf = 0;
            for source in sources {
                let mut recipe = *source.recipe.clone();
                // Every representation is evaluated by the native botanical
                // compiler from the same curves. Close geometry keeps the full
                // authored source and resolution; no hand-built ribbons/cards.
                if generated && source.role == Role::Foliage {
                    // Coarser levels keep fewer, wider leaves (the field
                    // widens each by the ratio of foliage organs).
                    // Prune by a well-mixed hash of each organ id, nested
                    // across levels (the recipe's leaf density hash is
                    // nearly constant over ids that differ in a few digits).
                    let keep = generated_density(level);
                    for organ in &source.recipe.source.organs {
                        if organ.parent.is_none() && mixed_fraction(&organ.id) >= keep {
                            recipe.pruned.insert(organ.id.clone());
                        }
                    }
                }
                if level > 1 && !retriangulate && !generated {
                    if source.role == Role::Plume {
                        recipe.version = recipe.version.max(17);
                        // Wide floral bracts need transverse curvature too.
                        // Derive tiers from the authored quality instead of
                        // replacing a broad flower with the grass blade budget.
                        let fraction = [1., 1., 0.75, 0.5, 0.375, 0.25][level];
                        recipe.settings.blade_samples =
                            ((source.recipe.settings.blade_samples as f64 * fraction).round()
                                as u8)
                                .max(4);
                        recipe.settings.blade_columns =
                            ((source.recipe.settings.blade_columns as f64 * fraction).round()
                                as u8)
                                .max(2);
                        recipe.settings.axis_samples =
                            ((source.recipe.settings.axis_samples as f64 * fraction).round()
                                as u16)
                                .max(4);
                        recipe.settings.sides =
                            ((source.recipe.settings.sides as f64 * fraction).round() as u8).max(6);
                    } else {
                        recipe.settings.blade_samples = [16, 16, 10, 8, 6, 4][level];
                    }
                    if source.role == Role::Foliage {
                        recipe.settings.leaf_density = [1., 1., 0.65, 0.32, 0.14, 0.07][level];
                    }
                }
                // The plume's spikelets keep a few triangles each at any
                // tolerance: far away they held almost every triangle of the
                // tuft. Coarser levels keep a nested, well-mixed share of
                // them, like the leaves.
                if generated && source.role == Role::Plume {
                    let keep = [1., 1., 0.6, 0.35, 0.2, 0.12][level];
                    for organ in &source.recipe.source.organs {
                        if mixed_fraction(&organ.id) >= keep {
                            recipe.pruned.insert(organ.id.clone());
                        }
                    }
                }
                let detail = generated.then(|| crate::botany::bake::Detail {
                    tolerance: config.rendering.tolerance(level),
                    // Blades bend in the wind at draw time: keep joints
                    // close enough that the bent blade still reads curved.
                    flexible_segments: [8, 6, 5, 4, 3, 2][level],
                });
                let compiled = match crate::botany::bake::compile_with(&recipe, detail) {
                    Err(error)
                        if level > 1 && error.message == "Recipe excludes every botanical root" =>
                    {
                        // A small native source can have no surviving roots at
                        // a coarse density. Preserve its full source instead.
                        recipe.settings.leaf_density = source.recipe.settings.leaf_density;
                        crate::botany::bake::compile_with(&recipe, detail)?
                    }
                    result => result?,
                };
                for part in 0..2 {
                    if compiled.vertices[part].is_empty() {
                        continue;
                    }
                    let geometry = &compiled.document.assets[part].geometry;
                    let color = packed_color(compiled.document.instances[part].color);
                    let mut normals = vec![Vec3::ZERO; geometry.positions.len()];
                    crate::mesh_normals::accumulate(
                        &geometry.triangles,
                        &geometry.positions,
                        &mut normals,
                    );
                    let mut peaks = vec![0f32; compiled.poses.len()];
                    for (p, binding) in geometry.positions.iter().zip(&compiled.vertices[part]) {
                        let base = compiled.poses[binding.organ].at(0.).p;
                        peaks[binding.organ] = peaks[binding.organ].max(p[1] - base.y as f32);
                    }
                    let reduced;
                    let triangles = if retriangulate && level > 0 {
                        // Never reconnect independently moving organs to each other.
                        let mut groups = std::collections::BTreeMap::<usize, Vec<u32>>::new();
                        let mut keep = Vec::new();
                        for t in &geometry.triangles {
                            let organ = if source.role == Role::Foliage {
                                compiled.vertices[part][t[0] as usize].organ
                            } else {
                                0
                            };
                            if source.role != Role::Foliage
                                || t.iter()
                                    .all(|&i| compiled.vertices[part][i as usize].organ == organ)
                            {
                                groups.entry(organ).or_default().extend(t);
                            } else {
                                keep.push(*t);
                            }
                        }
                        let divisor = [1, 4, 16, 64, 128, 256][level];
                        for indices in groups.values() {
                            let mut remap = std::collections::BTreeMap::new();
                            let mut originals = Vec::new();
                            let local: Vec<u32> = indices
                                .iter()
                                .map(|&i| {
                                    *remap.entry(i).or_insert_with(|| {
                                        let next = originals.len() as u32;
                                        originals.push(i);
                                        next
                                    })
                                })
                                .collect();
                            let positions: Vec<[f32; 3]> = originals
                                .iter()
                                .map(|&i| geometry.positions[i as usize])
                                .collect();
                            let adapter = meshopt::VertexDataAdapter::new(
                                bytemuck::cast_slice(&positions),
                                12,
                                0,
                            )
                            .map_err(|e| invalid(e.to_string()))?;
                            let target =
                                (indices.len() / 3 / divisor).max(2).min(indices.len() / 3) * 3;
                            let mut result =
                                meshopt::simplify_sloppy(&local, &adapter, target, 1., None);
                            if result.is_empty() || result.len() > target {
                                let candidate = meshopt::simplify(
                                    &local,
                                    &adapter,
                                    target,
                                    1.,
                                    meshopt::SimplifyOptions::Permissive
                                        | meshopt::SimplifyOptions::Prune,
                                    None,
                                );
                                if !candidate.is_empty()
                                    && (result.is_empty() || candidate.len() < result.len())
                                {
                                    result = candidate;
                                }
                            }
                            if coarse_support
                                && level >= 3
                                && let Some(sampled) = sampled_support(&positions)
                                && (result.is_empty() || sampled.len() < result.len())
                            {
                                result = sampled;
                            }
                            if result.is_empty() {
                                result = local.clone();
                            }
                            keep.extend(result.chunks_exact(3).map(|t| {
                                [
                                    originals[t[0] as usize],
                                    originals[t[1] as usize],
                                    originals[t[2] as usize],
                                ]
                            }));
                        }
                        reduced = keep;
                        &reduced
                    } else {
                        &geometry.triangles
                    };
                    for triangle in triangles {
                        let face = crate::mesh_normals::face(
                            triangle.map(|i| Vec3::from(geometry.positions[i as usize])),
                        )
                        .0;
                        for &i in triangle {
                            let binding = &compiled.vertices[part][i as usize];
                            let pose = &compiled.poses[binding.organ];
                            let p = geometry.positions[i as usize];
                            let n = crate::mesh_normals::corner(true, normals[i as usize], face);
                            let (root, id, center, height) = if source.role == Role::Foliage {
                                (
                                    pose.at(0.).p,
                                    first_leaf + pose.source,
                                    pose.at(binding.u).p,
                                    peaks[binding.organ],
                                )
                            } else {
                                (
                                    DVec3::ZERO,
                                    STEM_ID,
                                    DVec3::from(p.map(f64::from)),
                                    (config.stalk_height_meters[0] + config.stalk_height_meters[1])
                                        * 0.5,
                                )
                            };
                            levels[level].vertices.push(SampleVertex {
                                position: [p[0], p[1], p[2], color],
                                normal: [n.x, n.y, n.z, binding.u as f32],
                            });
                            metadata[level].push(BladeVertex {
                                root: [root.x as f32, root.y as f32, root.z as f32, id as f32],
                                center: [center.x as f32, center.y as f32, center.z as f32, height],
                            });
                        }
                    }
                }
                if source.role == Role::Foliage {
                    first_leaf += source.recipe.source.organs.len();
                }
            }
        }
        if retriangulate {
            for level in 1..6 {
                if levels[level].vertices.len() > levels[level - 1].vertices.len() {
                    levels[level].vertices = levels[level - 1].vertices.clone();
                    metadata[level] = metadata[level - 1].clone();
                }
            }
        }
        Ok(Self {
            levels,
            metadata,
            source_hash,
        })
    }
}

pub(crate) fn pack(
    config: Config,
    origin_cells: [i32; 2],
    heights: Vec<f32>,
    mask: Vec<u32>,
    templates: &Templates,
) -> Arc<Pack> {
    pack_at(config, origin_cells.map(|v| v as f32 * config.spacing()), heights, mask, templates)
}

pub(crate) fn pack_at(
    config: Config,
    origin: [f32; 2],
    heights: Vec<f32>,
    mask: Vec<u32>,
    templates: &Templates,
) -> Arc<Pack> {
    let side = config.half_cells() * 2;
    let levels = std::array::from_fn(|i| Level {
        vertices: templates.levels[i].vertices.clone(),
        stride: templates.levels[i].stride,
    });
    let metadata = templates.metadata.clone();
    Arc::new(Pack {
        origin,
        spacing: config.spacing(),
        tiles: [side / 16; 2],
        heights,
        levels,
        color: config.color,
        continuous: Some(Continuous {
            plant_mask: Some(mask),
            thresholds: config.rendering.thresholds(),
            blend: BLEND,
            blade_width: config.blade_width_meters,
            blade_height: config.stalk_height_meters[1],
            vertices: metadata,
        }),
    })
}

/// Rasterize the *rendered triangles*, rather than floating plants on an
/// analytical height that the current terrain sampling does not contain.
pub(crate) fn raster_triangle(
    p: [DVec3; 3],
    origin: [f32; 2],
    spacing: f32,
    side: usize,
    rows: &mut [f32],
    slopes: &mut [f32],
    radial: Vec3,
) {
    let p = p.map(|v| v.as_vec3());
    let v1 = p[1] - p[0];
    let v2 = p[2] - p[0];
    let det = v1.x * v2.z - v1.z * v2.x;
    if det.abs() < 1e-10 {
        return;
    }
    let min = Vec3::min(p[0], Vec3::min(p[1], p[2]));
    let max = Vec3::max(p[0], Vec3::max(p[1], p[2]));
    let x0 = (((min.x - origin[0]) / spacing - 0.5).ceil() as i32).max(0) as usize;
    let z0 = (((min.z - origin[1]) / spacing - 0.5).ceil() as i32).max(0) as usize;
    let x1 = (((max.x - origin[0]) / spacing - 0.5).floor() as i32).min(side as i32 - 1);
    let z1 = (((max.z - origin[1]) / spacing - 0.5).floor() as i32).min(side as i32 - 1);
    if x1 < 0 || z1 < 0 || x0 >= side || z0 >= side {
        return;
    }
    let cosine = v1.cross(v2).normalize().dot(radial).abs();
    for z in z0..=z1 as usize {
        for x in x0..=x1 as usize {
            let dx = origin[0] + (x as f32 + 0.5) * spacing - p[0].x;
            let dz = origin[1] + (z as f32 + 0.5) * spacing - p[0].z;
            let u = (dx * v2.z - dz * v2.x) / det;
            let v = (v1.x * dz - v1.z * dx) / det;
            if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 {
                let y = p[0].y + u * v1.y + v * v2.y;
                let i = z * side + x;
                if !rows[i].is_finite() || y > rows[i] {
                    rows[i] = y;
                    slopes[i] = cosine;
                }
            }
        }
    }
}
