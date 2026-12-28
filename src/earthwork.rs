//! Earthwork: ground made of material columns that tools dig, dump, push,
//! level and fracture, and that settles at each material's angle of repose.
//!
//! A site is a grid of columns over a fixed floor. Each column holds layers of
//! material (bottom to top), so a cut shows the strata it goes through. Tools
//! move volume between columns and a carried load; nothing becomes a body.
//! Settling only visits columns that changed, so the cost follows what is
//! being worked on, not the size of the site. It is a height field: no
//! tunnels or overhangs.
use crate::model::{Result, invalid};
use base64::Engine as _;
use glam::{Vec2, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

mod blade;
pub use blade::Blade;
pub(crate) use blade::BladeMotion;
pub mod drawn;
pub mod landscape;
pub mod loose;
pub mod mirror;
pub mod water;
pub mod weather;

pub const SCENE_VERSION: u32 = 145;
/// Scenes with water on earthwork sites.
pub const WATER_VERSION: u32 = 146;
/// Scene version that adds material surface detail.
pub const SURFACE_VERSION: u32 = 149;
/// Scene version that adds erosion by water.
pub const EROSION_VERSION: u32 = 151;
/// Scene version that adds friction per material.
pub const FRICTION_VERSION: u32 = 152;
/// Scene version that adds tools driven by contact force and material
/// cutting resistance.
pub const FORCE_VERSION: u32 = 153;
pub const MAX_SITES: usize = 4;
pub const MAX_MATERIALS: usize = 32;
pub const MAX_SITE_LAYERS: usize = 8;
/// Even a saturated column has space for every distinct material.
pub const MAX_LAYERS: usize = MAX_MATERIALS;
pub const MAX_CELLS: u32 = 512;
pub const CHUNK: usize = 32;
pub const MAX_ACTIONS: usize = 64;
/// Columns one action may touch.
pub const MAX_ACTION_COLUMNS: usize = 250_000;
pub const MAX_SAMPLES: usize = 1024;

// ---------------------------------------------------------------- document

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub sites: Vec<Site>,
    /// Column visits per tick for settling, over all sites.
    #[serde(default = "settle_budget")]
    pub settle_budget: u32,
    /// Chunks remeshed and recollided per tick, over all sites.
    #[serde(default = "chunk_budget")]
    pub chunk_budget: u32,
    /// Granular stones that become ground: resting ones over a site, and
    /// the slowest moving ones while more than `max_moving_stones` move.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absorb: Vec<Absorb>,
    /// Stones absorbed per tick at most.
    #[serde(default = "absorb_budget")]
    pub absorb_budget: u32,
    /// Moving granular stones allowed over sites before the slowest become ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_moving_stones: Option<u32>,
    /// Shallow water over the sites; none keeps them dry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<water::Water>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather: Option<weather::Weather>,
    /// Shapes carried by bodies that work the ground as the bodies move:
    /// buckets, blades, shovels, ploughs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Tool>,
    /// Loose material (scene 158): what is lifted from the ground becomes
    /// grains of soil and water that fall, pile and flow until they settle
    /// back into the columns. None keeps lifted material a number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loose: Option<loose::Loose>,
}

pub const MAX_TOOLS: usize = 32;

/// A tool rides a body (a scene entity or a mechanics body) and works the
/// ground each tick its shape reaches it while the body moves.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub id: String,
    /// Scene entity ID, or mechanics body ID.
    pub body: String,
    /// The working shape in the body's frame (centre relative to the body;
    /// a box's yaw adds to the body's yaw).
    pub shape: Shape,
    #[serde(default)]
    pub mode: ToolMode,
    /// Hardness the tool still cuts, 0..1.
    #[serde(default = "strength")]
    pub strength: f32,
    /// Digging stops when the load reaches this, m³ (unload with `unload`).
    #[serde(default = "capacity")]
    pub capacity_m3: f32,
    /// The tool works only while its body moves at least this fast, m/s.
    #[serde(default = "min_speed")]
    pub min_speed: f32,
    /// Which way the tool faces.
    #[serde(default)]
    pub heading: ToolHeading,
    /// Scene 153: the tool works by force, not by reach. It cuts only while
    /// its body presses the ground (contact force over the shape's
    /// footprint) at least as hard as the material's `resistance_kpa`, and
    /// the work of cutting slows the body, so a weak machine stalls in hard
    /// ground. Its body must collide with the ground; the shape should
    /// reach a little past the body's colliders (the cutting edge).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contact: bool,
    /// Scene 158, with `loose`: the tool cuts the ground its body's own
    /// shape presses into (down to the body's underside) and what it cuts
    /// becomes grains in its `shape`, here the hollow of the body (a
    /// bucket's inside), turned with the body. The hollow under water
    /// fills with water grains. Grains in the hollow are a load; they spill
    /// when the body turns. Implies `contact`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grains: bool,
    /// Scene 159, grain tools: the cutting edge (a bucket's lip). With it
    /// the tool also cuts the slice of ground the edge sweeps as it moves
    /// against `inward`, and what it cuts enters at the edge, moving with
    /// it into the hollow, rather than appearing inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<Edge>,
    /// A grading blade uses the lower front edge of its box, facing local +Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blade: Option<Blade>,
    /// External power pays the digging work. Geometry, hardness and load room still apply.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub power_assist: bool,
}

/// Scene 159: a grain tool's cutting edge in its body's frame: a segment,
/// and the direction from it into the tool's hollow. The edge cuts moving
/// the other way.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub inward: [f32; 3],
}
pub const BLADE_VERSION: u32 = 160;
pub const EDGE_VERSION: u32 = 159;

/// Cutting resistance of a material, Pa.
pub fn resistance_pa(m: &Material) -> f32 {
    m.resistance_kpa.unwrap_or(100.) * 1000.
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolHeading {
    /// Turns with the body (machines, vehicles).
    #[default]
    Body,
    /// Faces the direction the body moves over the ground (characters,
    /// whose bodies do not turn).
    Motion,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolMode {
    /// Removes what the shape reaches into the tool's load.
    #[default]
    Dig,
    /// A blade: the shape's footprint cuts above its bottom and pushes the
    /// material ahead along the body's heading (local +Z).
    Push,
    /// Cuts above the shape's bottom and fills below it.
    Level,
}

fn capacity() -> f32 {
    2.
}
fn min_speed() -> f32 {
    0.05
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Absorb {
    /// Granular material IDs or tags this rule takes (any match).
    pub stones: Vec<String>,
    /// Earthwork material the stones become.
    pub material: String,
    /// Seconds a stone rests before it becomes ground (0: as soon as it sleeps).
    #[serde(default)]
    pub rest_seconds: f32,
}

fn absorb_budget() -> u32 {
    256
}

pub fn document_empty(d: &Arc<Document>) -> bool {
    d.sites.is_empty() && d.materials.is_empty()
}

fn settle_budget() -> u32 {
    40_000
}
fn chunk_budget() -> u32 {
    24
}
fn one() -> f32 {
    1.
}
fn density() -> f32 {
    1600.
}
fn repose() -> f32 {
    35.
}
fn hardness() -> f32 {
    0.2
}
fn yes() -> bool {
    true
}
fn strength() -> f32 {
    0.5
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: String,
    pub color: [f32; 3],
    /// kg/m³ in place.
    #[serde(default = "density")]
    pub density: f32,
    /// Steepest stable slope in degrees; 90 never slides (intact rock).
    #[serde(default = "repose")]
    pub repose_degrees: f32,
    /// 0..1. A tool digs a layer only if its strength reaches this.
    #[serde(default = "hardness")]
    pub hardness: f32,
    /// Material this one becomes when fractured (rock to rubble).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken: Option<String>,
    /// Legacy expansion hint. Explicit densities determine the volume ratio.
    #[serde(default = "one")]
    pub swell: f32,
    #[serde(default = "roughness")]
    pub roughness: f32,
    /// Friction of bodies on this material where it is exposed (scene 152):
    /// a contact uses the lower of this and the body's own friction (a tyre
    /// slips on ice, a sled slides on clay). None keeps the ground's 0.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friction: Option<f32>,
    /// Cutting resistance, kPa (scene 153): the pressure a contact tool must
    /// press with to cut this material, and the work each cubic metre cut
    /// costs (kJ/m³), which slows the tool's body. None: 100 (loose soil;
    /// clay ~300, soft rock several thousand).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resistance_kpa: Option<f32>,
    /// Maximum tensile acceleration of a dry clod in m/s².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cohesion: Option<f32>,
    /// Procedural surface detail drawn on the exposed material (scene 149).
    #[serde(default, skip_serializing_if = "Surface::is_plain")]
    pub surface: Surface,
}
fn roughness() -> f32 {
    0.92
}

/// Detail drawn over a material's colour where it is exposed, computed per
/// pixel from world position: no textures.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    /// Strength of the mottling and bumps, 0..1 (0 draws flat colour).
    #[serde(default)]
    pub grain: f32,
    /// Size of the grain features, metres (0.02..10).
    #[serde(default = "grain_size")]
    pub size_m: f32,
    /// Share of the surface covered by stones and clods, 0..1.
    #[serde(default)]
    pub stones: f32,
}
fn grain_size() -> f32 {
    0.5
}
impl Default for Surface {
    fn default() -> Self {
        Self {
            grain: 0.,
            size_m: grain_size(),
            stones: 0.,
        }
    }
}
impl Surface {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
    /// Packed for the vertex: grain, size, stones.
    pub fn packed(&self) -> [f32; 3] {
        [self.grain, self.size_m, self.stones]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Site {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landscape: Option<landscape::Landscape>,
    pub id: String,
    /// Corner of the grid at the floor: columns go +X and +Z from here.
    pub origin: [f32; 3],
    /// Column width in metres.
    pub cell_size: f32,
    /// Columns along X and Z.
    pub cells: [u32; 2],
    /// Layers from the floor up, generated once.
    pub layers: Vec<LayerRecipe>,
    /// Draw the strata on the site's outer walls.
    #[serde(default = "yes")]
    pub walls: bool,
    /// Edited chunks, "cx,cz" to encoded columns. Written by edits made
    /// while paused and by `bake`; everything else is generated.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub chunks: BTreeMap<String, String>,
    /// Water depth of wet chunks, "cx,cz" to encoded depths.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub water: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LayerRecipe {
    pub material: String,
    /// Metres.
    pub thickness: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise: Option<Noise>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Noise {
    /// Metres added or removed at most.
    pub amplitude: f32,
    /// Metres between features.
    pub wavelength: f32,
    #[serde(default)]
    pub seed: u64,
    #[serde(default = "octaves")]
    pub octaves: u32,
}
fn octaves() -> u32 {
    3
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() <= 100_000.)
}
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl Document {
    pub fn simulated_water(&self) -> Option<&water::Water> {
        self.water.as_ref().filter(|w| !w.visual_only)
    }
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty() && self.materials.is_empty()
    }
    pub fn material(&self, id: &str) -> Option<usize> {
        self.materials.iter().position(|m| m.id == id)
    }
    pub fn site(&self, id: &str) -> Option<usize> {
        self.sites.iter().position(|s| s.id == id)
    }
    /// Lowest scene version that holds what this document uses.
    pub fn scene_version(&self) -> u32 {
        if self.water.as_ref().is_some_and(|w| !w.liquids.is_empty()) {
            return water::mix::VERSION;
        }
        if self.weather.is_some() {
            return weather::VERSION;
        }
        if self.water.as_ref().is_some_and(water::Water::uses_hydraulics) {
            return water::HYDRAULICS_VERSION;
        }
        if self.sites.iter().any(|s| s.landscape.is_some())
            || self.tools.iter().any(|t| t.power_assist)
        {
            return 161;
        }
        let watered = self.water.is_some() || self.sites.iter().any(|s| !s.water.is_empty());
        if self.tools.iter().any(|t| t.blade.is_some())
            || self.materials.iter().any(|m| m.cohesion.is_some())
        {
            BLADE_VERSION
        } else if self.tools.iter().any(|t| t.edge.is_some()) {
            EDGE_VERSION
        } else if self.loose.is_some() {
            loose::LOOSE_VERSION
        } else if self.tools.iter().any(|t| t.contact)
            || self.materials.iter().any(|m| m.resistance_kpa.is_some())
        {
            FORCE_VERSION
        } else if self.materials.iter().any(|m| m.friction.is_some()) {
            FRICTION_VERSION
        } else if self.water.as_ref().is_some_and(|w| w.erosion.is_some()) {
            EROSION_VERSION
        } else if self.materials.iter().any(|m| !m.surface.is_plain()) {
            SURFACE_VERSION
        } else if watered {
            WATER_VERSION
        } else {
            SCENE_VERSION
        }
    }

    pub fn validate(&self, version: u32) -> Result<()> {
        if let Some(w) = &self.weather {
            w.validate(self, version)?;
        }
        if self.is_empty() {
            return Ok(());
        }
        if let Some(l) = &self.loose {
            if version < loose::LOOSE_VERSION {
                return Err(invalid(format!(
                    "Earthwork loose material requires scene{}",
                    loose::LOOSE_VERSION
                )));
            }
            if !l.validate() {
                return Err(invalid(
                    "Loose material: radius 0.03..0.5 m, capacity 1..100000, substeps 1..16, iterations 1..8, water viscosity 0..1, settle 0..60 s, rest speed 0..5 m/s",
                ));
            }
        }
        if version < SCENE_VERSION {
            return Err(invalid(format!("Earthwork requires scene{SCENE_VERSION}")));
        }
        if self.materials.is_empty() || self.materials.len() > MAX_MATERIALS {
            return Err(invalid("Earthwork needs 1..32 materials"));
        }
        if self.sites.len() > MAX_SITES {
            return Err(invalid("Earthwork holds at most 4 sites"));
        }
        let watered = self.water.is_some() || self.sites.iter().any(|s| !s.water.is_empty());
        if watered && version < WATER_VERSION {
            return Err(invalid(format!(
                "Earthwork water requires scene{WATER_VERSION}"
            )));
        }
        if version < BLADE_VERSION && self.scene_version() == BLADE_VERSION {
            return Err(invalid(format!(
                "Grading blades and soil cohesion require scene{BLADE_VERSION}"
            )));
        }
        if version < FORCE_VERSION
            && (self.materials.iter().any(|m| m.resistance_kpa.is_some())
                || self.tools.iter().any(|t| t.contact))
        {
            return Err(invalid(format!(
                "Earthwork contact tools and cutting resistance require scene{FORCE_VERSION}"
            )));
        }
        if version < FRICTION_VERSION && self.materials.iter().any(|m| m.friction.is_some()) {
            return Err(invalid(format!(
                "Earthwork material friction requires scene{FRICTION_VERSION}"
            )));
        }
        if version < SURFACE_VERSION && self.materials.iter().any(|m| !m.surface.is_plain()) {
            return Err(invalid(format!(
                "Earthwork material surfaces require scene{SURFACE_VERSION}"
            )));
        }
        if let Some(w) = &self.water {
            if !w.liquids.is_empty() && version < water::mix::VERSION {
                return Err(invalid("Liquid mixtures require scene 165"));
            }
            if w.uses_hydraulics() && version < water::HYDRAULICS_VERSION {
                return Err(invalid("Water options require scene 163"));
            }
            if w.erosion.is_some() && version < EROSION_VERSION {
                return Err(invalid(format!(
                    "Earthwork erosion requires scene{EROSION_VERSION}"
                )));
            }
            w.validate(&self.sites)?;
        }
        if self.tools.len() > MAX_TOOLS {
            return Err(invalid("Earthwork holds at most 32 tools"));
        }
        for (i, t) in self.tools.iter().enumerate() {
            if !valid_id(&t.id) || self.tools[..i].iter().any(|o| o.id == t.id) {
                return Err(invalid(format!(
                    "Tool ID `{}` is invalid or repeated",
                    t.id
                )));
            }
            t.shape.validate()?;
            if t.power_assist && (version < 161 || !(t.grains || t.blade.is_some())) {
                return Err(invalid(
                    "Power assist requires a grading blade or grain bucket and scene161",
                ));
            }
            if let Some(blade) = t.blade
                && (t.mode != ToolMode::Push
                    || t.heading != ToolHeading::Body
                    || !matches!(t.shape, Shape::Box { .. })
                    || !t.contact
                    || blade.grade_y.is_some_and(|v| !v.is_finite())
                    || !(1. ..=1e9).contains(&blade.max_force_n))
            {
                return Err(invalid(
                    "A blade needs a body-facing contact push box, finite grade and 1..1e9 N",
                ));
            }
            if t.grains && (self.loose.is_none() || t.mode != ToolMode::Dig) {
                return Err(invalid(format!(
                    "Tool `{}`: grains need `loose` and the dig mode",
                    t.id
                )));
            }
            if let Some(edge) = t.edge {
                let (s, e, i) = (
                    Vec3::from(edge.start),
                    Vec3::from(edge.end),
                    Vec3::from(edge.inward),
                );
                if !t.grains
                    || !s.is_finite()
                    || !e.is_finite()
                    || !i.is_finite()
                    || s.abs().max_element() > 50.
                    || e.abs().max_element() > 50.
                    || !(0.02..=20.).contains(&s.distance(e))
                    || i.length() < 0.1
                {
                    return Err(invalid(format!(
                        "Tool `{}`: an edge needs `grains`, ends within 50 m of the body \
                         0.02..20 m apart, and an inward direction",
                        t.id
                    )));
                }
            }
            if t.body.is_empty()
                || !(0. ..=1.).contains(&t.strength)
                || !(0. ..=1000.).contains(&t.capacity_m3)
                || !(0. ..=50.).contains(&t.min_speed)
            {
                return Err(invalid(
                    "Tool: a body, strength 0..1, capacity 0..1000 m³, min speed 0..50 m/s",
                ));
            }
        }
        for a in &self.absorb {
            if a.stones.is_empty()
                || a.stones.len() > 16
                || self.material(&a.material).is_none()
                || !(0. ..=600.).contains(&a.rest_seconds)
            {
                return Err(invalid(
                    "Absorb rules need 1..16 stone filters, a known material and rest 0..600 s",
                ));
            }
        }
        if !(1..=20_000).contains(&self.absorb_budget)
            || self.max_moving_stones.is_some_and(|m| m > 20_000)
        {
            return Err(invalid(
                "absorb_budget is 1..20000 and max_moving_stones at most 20000",
            ));
        }
        if !(1_000..=2_000_000).contains(&self.settle_budget)
            || !(1..=1024).contains(&self.chunk_budget)
        {
            return Err(invalid(
                "settle_budget is 1000..2000000 and chunk_budget 1..1024",
            ));
        }
        for (i, m) in self.materials.iter().enumerate() {
            if !valid_id(&m.id) || self.materials[..i].iter().any(|o| o.id == m.id) {
                return Err(invalid(format!(
                    "Material ID `{}` is invalid or repeated",
                    m.id
                )));
            }
            if !m.color.iter().all(|c| (0. ..=1.).contains(c))
                || !(100. ..=25_000.).contains(&m.density)
                || !(0. ..=90.).contains(&m.repose_degrees)
                || !(0. ..=1.).contains(&m.hardness)
                || !(1. ..=2.).contains(&m.swell)
                || !(0. ..=1.).contains(&m.roughness)
                || !(0. ..=1.).contains(&m.surface.grain)
                || !(0.02..=10.).contains(&m.surface.size_m)
                || !(0. ..=1.).contains(&m.surface.stones)
                || m.friction.is_some_and(|f| !(0. ..=4.).contains(&f))
                || m.cohesion.is_some_and(|c| !(0. ..=100.).contains(&c))
                || m.resistance_kpa.is_some_and(|r| !(1. ..=1e6).contains(&r))
            {
                return Err(invalid(format!(
                    "Material `{}`: color and hardness 0..1, density 100..25000, repose 0..90, swell 1..2, friction 0..4, resistance 1..1e6 kPa, cohesion 0..100 m/s²",
                    m.id
                )));
            }
            if let Some(b) = &m.broken
                && (self.material(b).is_none() || b == &m.id)
            {
                return Err(invalid(format!(
                    "Material `{}` breaks into unknown material `{b}`",
                    m.id
                )));
            }
        }
        for (i, s) in self.sites.iter().enumerate() {
            if let Some(l) = &s.landscape {
                l.validate(self, version)?;
            }
            if !valid_id(&s.id) || self.sites[..i].iter().any(|o| o.id == s.id) {
                return Err(invalid(format!(
                    "Site ID `{}` is invalid or repeated",
                    s.id
                )));
            }
            if !finite(&s.origin)
                || !(0.1..=4.).contains(&s.cell_size)
                || !s.cells.iter().all(|c| (2..=MAX_CELLS).contains(c))
            {
                return Err(invalid(format!(
                    "Site `{}`: finite origin, cell_size 0.1..4 m, 2..512 cells per axis",
                    s.id
                )));
            }
            if s.layers.is_empty() || s.layers.len() > MAX_SITE_LAYERS {
                return Err(invalid(format!("Site `{}` needs 1..8 layers", s.id)));
            }
            for l in &s.layers {
                if self.material(&l.material).is_none() {
                    return Err(invalid(format!(
                        "Site `{}` uses unknown material `{}`",
                        s.id, l.material
                    )));
                }
                if !(0. ..=500.).contains(&l.thickness) {
                    return Err(invalid("Layer thickness is 0..500 m"));
                }
                if let Some(n) = &l.noise
                    && (!(0. ..=500.).contains(&n.amplitude)
                        || !(0.5..=10_000.).contains(&n.wavelength)
                        || !(1..=6).contains(&n.octaves))
                {
                    return Err(invalid(
                        "Layer noise: amplitude 0..500 m, wavelength 0.5..10000 m, 1..6 octaves",
                    ));
                }
            }
            let (cx, cz) = chunk_counts(s.cells);
            for (key, data) in &s.chunks {
                let (x, z) = parse_key(key)
                    .filter(|&(x, z)| x < cx && z < cz)
                    .ok_or_else(|| invalid(format!("Site `{}`: bad chunk key `{key}`", s.id)))?;
                decode_chunk(s, x, z, data, self.materials.len())?;
            }
            if !s.water.is_empty() && self.water.is_none() {
                return Err(invalid(format!(
                    "Site `{}` stores water but the document has no water",
                    s.id
                )));
            }
            for (key, data) in &s.water {
                let (x, z) = parse_key(key)
                    .ok_or_else(|| invalid(format!("Site `{}`: bad water key `{key}`", s.id)))?;
                water::decode(s, x, z, data)?;
            }
            if let Some(w) = self.simulated_water()
                && w.liquids.iter().any(|l| l.columns.contains_key(&s.id))
            {
                // Check packed components against the authored depth before publishing a scene.
                water::mix::validate_site(s, w)?;
            }
        }
        Ok(())
    }
}

fn chunk_counts(cells: [u32; 2]) -> (usize, usize) {
    (
        (cells[0] as usize).div_ceil(CHUNK),
        (cells[1] as usize).div_ceil(CHUNK),
    )
}
fn parse_key(key: &str) -> Option<(usize, usize)> {
    let (a, b) = key.split_once(',')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}
fn chunk_range(cells: [u32; 2], cx: usize, cz: usize) -> (usize, usize, usize, usize) {
    let x0 = cx * CHUNK;
    let z0 = cz * CHUNK;
    (
        x0,
        (x0 + CHUNK).min(cells[0] as usize),
        z0,
        (z0 + CHUNK).min(cells[1] as usize),
    )
}

// ---------------------------------------------------------------- shapes

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Sphere {
        centre: [f32; 3],
        radius: f32,
    },
    /// Box turned about Y.
    Box {
        centre: [f32; 3],
        half_extents: [f32; 3],
        #[serde(default)]
        yaw_degrees: f32,
    },
    /// Vertical cylinder.
    Cylinder {
        centre: [f32; 3],
        radius: f32,
        half_height: f32,
    },
}

impl Shape {
    /// Points `spacing` apart filling the shape, in a fixed order.
    pub fn lattice(&self, spacing: f32) -> Vec<Vec3> {
        self.lattice_with_limit(spacing, usize::MAX).unwrap()
    }

    /// Reserve a spill before editing any grid. Stop at the first grain
    /// that does not fit, even when the requested shape is very large.
    pub(crate) fn lattice_with_limit(&self, spacing: f32, room: usize) -> Result<Vec<Vec3>> {
        let c = self.centre();
        let reach = self.reach();
        let steps = (2. * reach / spacing).floor() as i32;
        let start = -0.5 * steps as f32 * spacing;
        let mut out = Vec::new();
        for k in 0..=steps {
            for i in 0..=steps {
                let (x, z) = (
                    c.x + start + i as f32 * spacing,
                    c.z + start + k as f32 * spacing,
                );
                let Some((bottom, top)) = self.span(x, z) else {
                    continue;
                };
                let mut y = bottom + 0.5 * spacing;
                while y <= top {
                    if out.len() == room {
                        return Err(invalid(format!(
                            "Spill exceeds remaining capacity of {room} grains"
                        )));
                    }
                    out.push(Vec3::new(x, y, z));
                    y += spacing;
                }
            }
        }
        Ok(out)
    }

    fn validate(&self) -> Result<()> {
        let ok = match self {
            Shape::Sphere { centre, radius } => finite(centre) && (0.01..=60.).contains(radius),
            Shape::Box {
                centre,
                half_extents,
                yaw_degrees,
            } => {
                finite(centre)
                    && yaw_degrees.is_finite()
                    && half_extents.iter().all(|h| (0.01..=60.).contains(h))
            }
            Shape::Cylinder {
                centre,
                radius,
                half_height,
            } => {
                finite(centre)
                    && (0.01..=60.).contains(radius)
                    && (0.01..=200.).contains(half_height)
            }
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Shape needs a finite centre and sizes 0.01..60 m (cylinder height 0.01..200)",
            ))
        }
    }
    pub fn centre(&self) -> Vec3 {
        match self {
            Shape::Sphere { centre, .. }
            | Shape::Box { centre, .. }
            | Shape::Cylinder { centre, .. } => Vec3::from(*centre),
        }
    }
    /// Horizontal reach from the centre.
    fn reach(&self) -> f32 {
        match self {
            Shape::Sphere { radius, .. } | Shape::Cylinder { radius, .. } => *radius,
            Shape::Box { half_extents, .. } => half_extents[0].hypot(half_extents[2]),
        }
    }
    /// The shape's vertical extent over the point (x, z), world Y.
    fn span(&self, x: f32, z: f32) -> Option<(f32, f32)> {
        match self {
            Shape::Sphere { centre, radius } => {
                let d2 = (x - centre[0]).powi(2) + (z - centre[2]).powi(2);
                (d2 <= radius * radius).then(|| {
                    let h = (radius * radius - d2).sqrt();
                    (centre[1] - h, centre[1] + h)
                })
            }
            Shape::Box {
                centre,
                half_extents,
                yaw_degrees,
            } => {
                let local = turn(Vec2::new(x - centre[0], z - centre[2]), -*yaw_degrees);
                (local.x.abs() <= half_extents[0] && local.y.abs() <= half_extents[2])
                    .then(|| (centre[1] - half_extents[1], centre[1] + half_extents[1]))
            }
            Shape::Cylinder {
                centre,
                radius,
                half_height,
            } => {
                let d2 = (x - centre[0]).powi(2) + (z - centre[2]).powi(2);
                (d2 <= radius * radius).then(|| (centre[1] - half_height, centre[1] + half_height))
            }
        }
    }
}

impl Shape {
    /// The shape carried by a body at `position` turned by `rotation`: its
    /// centre follows the body and a box turns with the body's heading.
    pub fn placed(&self, position: Vec3, rotation: glam::Quat) -> (Shape, f32) {
        let forward = rotation * Vec3::Z;
        let yaw = forward.x.atan2(forward.z).to_degrees();
        let at = |c: &[f32; 3]| (position + rotation * Vec3::from(*c)).to_array();
        let shape = match self {
            Shape::Sphere { centre, radius } => Shape::Sphere {
                centre: at(centre),
                radius: *radius,
            },
            Shape::Box {
                centre,
                half_extents,
                yaw_degrees,
            } => Shape::Box {
                centre: at(centre),
                half_extents: *half_extents,
                yaw_degrees: yaw + yaw_degrees,
            },
            Shape::Cylinder {
                centre,
                radius,
                half_height,
            } => Shape::Cylinder {
                centre: at(centre),
                radius: *radius,
                half_height: *half_height,
            },
        };
        (shape, yaw)
    }
    /// Lowest world Y of the shape.
    pub fn bottom(&self) -> f32 {
        match self {
            Shape::Sphere { centre, radius } => centre[1] - radius,
            Shape::Box {
                centre,
                half_extents,
                ..
            } => centre[1] - half_extents[1],
            Shape::Cylinder {
                centre,
                half_height,
                ..
            } => centre[1] - half_height,
        }
    }
    /// Half width (X) and half length (Z) of the footprint.
    pub fn footprint(&self) -> [f32; 2] {
        match self {
            Shape::Sphere { radius, .. } | Shape::Cylinder { radius, .. } => [*radius; 2],
            Shape::Box { half_extents, .. } => [half_extents[0], half_extents[2]],
        }
    }
}

/// Turns (x, z) by `degrees` about Y (right-handed, +X toward -Z).
fn turn(v: Vec2, degrees: f32) -> Vec2 {
    let (s, c) = degrees.to_radians().sin_cos();
    Vec2::new(c * v.x + s * v.y, -s * v.x + c * v.y)
}

// ---------------------------------------------------------------- actions

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Load {
    pub material: String,
    /// m³.
    pub volume: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Removes material inside the shape from the surface down (a bucket,
    /// shovel or trench). Stops at layers harder than `strength`. Returns
    /// the removed volume per material.
    Dig {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        shape: Shape,
        #[serde(default = "strength")]
        strength: f32,
    },
    /// Drops volumes on a disc (unloading a bucket or truck); settling then
    /// forms the pile.
    Dump {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        centre: [f32; 3],
        radius: f32,
        load: Vec<Load>,
    },
    /// Raises the ground inside the shape up to the shape's top with one material.
    Fill {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        shape: Shape,
        material: String,
    },
    /// A blade: cuts above `height` inside the footprint and pushes the
    /// material into the strip ahead (local +Z after `yaw_degrees`).
    Push {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        centre: [f32; 3],
        /// Half width (X) and half length (Z) of the blade's sweep.
        half_extents: [f32; 2],
        #[serde(default)]
        yaw_degrees: f32,
        /// Blade bottom, world Y.
        height: f32,
        #[serde(default = "strength")]
        strength: f32,
    },
    /// A grader: cuts above `height` and fills below it from what was cut,
    /// inside the footprint. What is left over is returned as removed.
    Level {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        centre: [f32; 3],
        half_extents: [f32; 2],
        #[serde(default)]
        yaw_degrees: f32,
        height: f32,
        #[serde(default = "strength")]
        strength: f32,
    },
    /// Drilling, blasting or a breaker: material inside the shape with a
    /// `broken` form and hardness up to `strength` becomes that form.
    Fracture {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        shape: Shape,
        #[serde(default = "one")]
        strength: f32,
    },
    /// Adds water on a disc (a bucket, a tank, a burst pipe); it flows from there.
    Pour {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        liquid: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        centre: [f32; 3],
        radius: f32,
        /// Cubic metres.
        volume: f32,
    },
    /// Removes the water inside the shape (a pump).
    Drain {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        shape: Shape,
    },
    /// Fills a shape with loose grains (scene 158; needs `loose` and a
    /// running scene): soil of `material`, or water without one. They fall
    /// from there.
    Spill {
        shape: Shape,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
        /// Water held in the soil, 0..1.
        #[serde(default)]
        moisture: f32,
    },
    /// Empties a tool's load as a dump at `centre` (default: under the tool).
    Unload {
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        centre: Option<[f32; 3]>,
        #[serde(default = "unload_radius")]
        radius: f32,
    },
}

fn unload_radius() -> f32 {
    1.
}

impl Action {
    pub fn site(&self) -> Option<&str> {
        match self {
            Action::Dig { site, .. }
            | Action::Dump { site, .. }
            | Action::Fill { site, .. }
            | Action::Push { site, .. }
            | Action::Level { site, .. }
            | Action::Fracture { site, .. }
            | Action::Pour { site, .. }
            | Action::Drain { site, .. } => site.as_deref(),
            Action::Unload { .. } | Action::Spill { .. } => None,
        }
    }
    fn point(&self) -> Vec3 {
        match self {
            Action::Dig { shape, .. }
            | Action::Fill { shape, .. }
            | Action::Fracture { shape, .. }
            | Action::Drain { shape, .. }
            | Action::Spill { shape, .. } => shape.centre(),
            Action::Pour { centre, .. } => Vec3::from(*centre),
            Action::Unload { centre, .. } => Vec3::from(centre.unwrap_or_default()),
            Action::Dump { centre, .. }
            | Action::Push { centre, .. }
            | Action::Level { centre, .. } => Vec3::from(*centre),
        }
    }
    pub fn validate(&self, d: &Document) -> Result<()> {
        let strength_ok = |s: f32| (0. ..=1.).contains(&s);
        let rect = |c: &[f32; 3], h: &[f32; 2], yaw: f32, height: f32| {
            finite(c)
                && yaw.is_finite()
                && height.is_finite()
                && h.iter().all(|v| (0.05..=60.).contains(v))
        };
        let ok = match self {
            Action::Dig {
                shape, strength, ..
            }
            | Action::Fracture {
                shape, strength, ..
            } => {
                shape.validate()?;
                strength_ok(*strength)
            }
            Action::Fill {
                shape, material, ..
            } => {
                shape.validate()?;
                if d.material(material).is_none() {
                    return Err(invalid(format!("Unknown earthwork material `{material}`")));
                }
                true
            }
            Action::Dump {
                centre,
                radius,
                load,
                ..
            } => {
                for l in load {
                    if d.material(&l.material).is_none() {
                        return Err(invalid(format!(
                            "Unknown earthwork material `{}`",
                            l.material
                        )));
                    }
                }
                finite(centre)
                    && (0.05..=60.).contains(radius)
                    && (1..=8).contains(&load.len())
                    && load.iter().all(|l| (0. ..=100_000.).contains(&l.volume))
            }
            Action::Push {
                centre,
                half_extents,
                yaw_degrees,
                height,
                strength,
                ..
            }
            | Action::Level {
                centre,
                half_extents,
                yaw_degrees,
                height,
                strength,
                ..
            } => rect(centre, half_extents, *yaw_degrees, *height) && strength_ok(*strength),
            Action::Pour {
                liquid,
                centre,
                radius,
                volume,
                ..
            } => {
                if d.simulated_water().is_none() {
                    return Err(invalid(
                        "Pour needs simulated water in the earthwork document",
                    ));
                }
                if liquid.as_ref().is_some_and(|id| {
                    !d.simulated_water()
                        .is_some_and(|w| w.liquids.iter().any(|l| &l.id == id))
                }) {
                    return Err(invalid("Unknown liquid in pour"));
                }
                finite(centre) && (0.05..=60.).contains(radius) && (0. ..=100_000.).contains(volume)
            }
            Action::Drain { shape, .. } => {
                shape.validate()?;
                if d.simulated_water().is_none() {
                    return Err(invalid("Drain needs simulated water in the earthwork document"));
                }
                true
            }
            Action::Spill {
                shape,
                material,
                moisture,
            } => {
                shape.validate()?;
                if d.loose.is_none() {
                    return Err(invalid("Spill needs `loose` in the earthwork document"));
                }
                if let Some(m) = material
                    && d.material(m).is_none()
                {
                    return Err(invalid(format!("Unknown earthwork material `{m}`")));
                }
                (0. ..=1.).contains(moisture)
            }
            Action::Unload {
                tool,
                centre,
                radius,
            } => {
                if !d.tools.iter().any(|t| &t.id == tool) {
                    return Err(invalid(format!("Unknown earthwork tool `{tool}`")));
                }
                centre.as_ref().is_none_or(|c| finite(c)) && (0.05..=60.).contains(radius)
            }
        };
        if !ok {
            return Err(invalid(
                "Earthwork action needs finite positions, sizes 0.05..60 m, strength 0..1 and 1..8 loads of 0..100000 m³",
            ));
        }
        if let Some(site) = self.site()
            && d.site(site).is_none()
        {
            return Err(invalid(format!("Unknown earthwork site `{site}`")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Sites, volumes per material, settling and chunk state.
    Inspect,
    /// Paused scene: replaces the document and regenerates every site.
    Replace { document: Arc<Document> },
    /// Set the weather before starting the scene. Null clears it.
    SetWeather { weather: Option<weather::Weather> },
    /// Compact live inventory without a copy of the site document.
    InspectWeather,
    /// Applies tools in order. Before the scene runs (paused at tick 0), the
    /// result is stored in the scene (undoable); once it has run, playing or
    /// paused, it is runtime state until `bake`.
    Act { actions: Vec<Action> },
    /// Ground height and layers at points (x, z).
    Sample {
        points: Vec<[f32; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
    },
    /// Signed flux through a grid-aligned section. X faces count eastward
    /// and Z faces southward. The transverse cell interval excludes end.
    Discharge {
        site: String,
        axis: water::Axis,
        face: usize,
        start: usize,
        end: usize,
    },
    /// Paused scene: stores the current ground of every site in the scene.
    Bake,
}

// ---------------------------------------------------------------- grid

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Layer {
    pub material: u8,
    pub thickness: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Column {
    /// The common case (bedrock, subsoil, topsoil and a deposit) stays inline.
    pub layers: smallvec::SmallVec<[Layer; 4]>,
    /// Top above the floor, metres.
    pub height: f32,
}

impl Column {
    fn layers(&self) -> &[Layer] {
        &self.layers
    }

    fn refresh(&mut self) {
        self.layers.retain(|l| l.thickness > 0.);
        self.layers.dedup_by(|upper, lower| {
            if upper.material != lower.material {
                return false;
            }
            lower.thickness += upper.thickness;
            true
        });
        self.height = self.layers.iter().map(|l| l.thickness).sum();
    }

    fn add(&mut self, material: u8, thickness: f32) {
        if thickness <= 0. {
            return;
        }
        self.height += thickness;
        if let Some(top) = self.layers.last_mut()
            && top.material == material
        {
            top.thickness += thickness;
            return;
        }
        if self.layers.len() == MAX_LAYERS {
            // Among MAX_MATERIALS + 1 layers there must be a repeat. Fold
            // the closest pair of the same kind, preserving the new surface.
            let mut seen = [None; MAX_MATERIALS];
            let mut pair = (0, MAX_LAYERS + 1);
            for (i, m) in self
                .layers
                .iter()
                .map(|l| l.material)
                .chain([material])
                .enumerate()
            {
                if let Some(prev) = seen[m as usize].replace(i)
                    && i - prev < pair.1 - pair.0
                {
                    pair = (prev, i);
                }
            }
            let mut deposit = thickness;
            if pair.1 == MAX_LAYERS {
                deposit += self.layers.remove(pair.0).thickness;
            } else {
                self.layers[pair.0].thickness += self.layers.remove(pair.1).thickness;
            }
            self.layers.push(Layer {
                material,
                thickness: deposit,
            });
            self.refresh();
        } else {
            self.layers.push(Layer {
                material,
                thickness,
            });
        }
    }

    /// Removes from the top down to `floor` (above the column floor), stopping
    /// at a layer harder than `strength`. Adds what was removed to `out`.
    fn cut_up_to(
        &mut self,
        floor: f32,
        strength: f32,
        materials: &[Material],
        out: &mut [f32],
        limit: f32,
    ) -> f32 {
        let mut removed = 0.;
        while !self.layers.is_empty() && self.height > floor + 1e-6 && removed < limit {
            let n = self.layers.len() - 1;
            let l = self.layers[n];
            if materials[l.material as usize].hardness > strength + 1e-6 {
                break;
            }
            let take = l.thickness.min(self.height - floor).min(limit - removed);
            if l.thickness - take == l.thickness {
                break;
            }
            out[l.material as usize] += take;
            removed += take;
            self.layers[n].thickness -= take;
            self.height -= take;
            if self.layers[n].thickness <= 0. {
                self.layers.pop();
            }
        }
        if removed > 0. {
            self.refresh();
        }
        removed
    }
    /// The layer at height `y` above the floor (the top one above it).
    fn material_at(&self, y: f32) -> Option<u8> {
        let mut bottom = 0.;
        for l in self.layers() {
            if y < bottom + l.thickness {
                return Some(l.material);
            }
            bottom += l.thickness;
        }
        self.layers().last().map(|l| l.material)
    }
}

/// One site's columns at run time.
#[derive(Clone)]
pub struct Grid {
    pub(crate) backdrop: std::sync::OnceLock<(crate::render_earthwork::Chunk, Vec<Vec3>)>,
    sod: Option<(usize, usize)>,
    pub origin: Vec3,
    pub cell: f32,
    pub nx: usize,
    pub nz: usize,
    pub columns: Vec<Column>,
    pub(crate) blades: Vec<blade::Fence>,
    active: Vec<u32>,
    queued: Vec<bool>,
    /// Chunks whose mesh and collider are stale.
    pub stale: Vec<bool>,
    /// Chunks that differ from the document.
    pub changed: Vec<bool>,
    pub chunks_x: usize,
    pub chunks_z: usize,
    pub water: water::Field,
    pub(crate) weather: Option<weather::State>,
    /// How wet the ground is per column, 0 (dry) .. 1 (soaked: under
    /// water). Kept with `loose`: see [`loose::soak`].
    pub moisture: Vec<f32>,
}

impl Grid {
    pub fn new(site: &Site, document: &Document) -> Result<Self> {
        let (nx, nz) = (site.cells[0] as usize, site.cells[1] as usize);
        let (chunks_x, chunks_z) = chunk_counts(site.cells);
        let layers: Vec<(u8, &LayerRecipe)> = site
            .layers
            .iter()
            .map(|l| (document.material(&l.material).unwrap() as u8, l))
            .collect();
        let mut columns = vec![Column::default(); nx * nz];
        for k in 0..nz {
            for i in 0..nx {
                let x = site.origin[0] + (i as f32 + 0.5) * site.cell_size;
                let z = site.origin[2] + (k as f32 + 0.5) * site.cell_size;
                let c = &mut columns[k * nx + i];
                for &(m, l) in &layers {
                    let mut t = l.thickness;
                    if let Some(n) = &l.noise {
                        let p = Vec3::new(x / n.wavelength, 0.37, z / n.wavelength);
                        t += n.amplitude * crate::rocks::fbm(p, n.seed, n.octaves);
                    }
                    c.add(m, t.max(0.));
                }
            }
        }
        for (key, data) in &site.chunks {
            let (cx, cz) = parse_key(key).unwrap();
            let decoded = decode_chunk(site, cx, cz, data, document.materials.len())?;
            let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
            let mut it = decoded.into_iter();
            for k in z0..z1 {
                for i in x0..x1 {
                    columns[k * nx + i] = it.next().unwrap();
                }
            }
        }
        Ok(Self {
            backdrop: Default::default(),
            sod: site.landscape.as_ref().map(|l| (document.material(&l.turf).unwrap(), document.material(&l.soil).unwrap())),
            origin: Vec3::from(site.origin),
            cell: site.cell_size,
            nx,
            nz,
            columns,
            blades: Vec::new(),
            active: Vec::new(),
            queued: vec![false; nx * nz],
            stale: vec![true; chunks_x * chunks_z],
            changed: vec![false; chunks_x * chunks_z],
            chunks_x,
            chunks_z,
            water: match document.water.as_ref() {
                Some(w) => water::Field::configured(site, nx, nz, chunks_x * chunks_z, w)?,
                None => Default::default(),
            },
            weather: document.weather.as_ref().and_then(|w|
                weather::State::new(w, document, site, nx * nz, chunks_x * chunks_z)),
            moisture: vec![0.; nx * nz],
        })
    }
    fn index(&self, i: usize, k: usize) -> usize {
        k * self.nx + i
    }
    fn centre(&self, i: usize, k: usize) -> (f32, f32) {
        (
            self.origin.x + (i as f32 + 0.5) * self.cell,
            self.origin.z + (k as f32 + 0.5) * self.cell,
        )
    }
    pub fn contains(&self, p: Vec3) -> bool {
        let l = (p - self.origin) / self.cell;
        l.x >= 0. && l.z >= 0. && l.x < self.nx as f32 && l.z < self.nz as f32
    }
    /// Columns whose centres lie within `reach` of (x, z), clamped to the grid.
    fn window(&self, p: Vec3, reach: f32) -> (usize, usize, usize, usize) {
        let lo =
            |v: f32, n: usize| (((v - reach) / self.cell - 0.5).floor().max(0.) as usize).min(n);
        let hi = |v: f32, n: usize| {
            (((v + reach) / self.cell - 0.5).ceil() as i64 + 1).clamp(0, n as i64) as usize
        };
        let l = p - self.origin;
        (
            lo(l.x, self.nx),
            hi(l.x, self.nx),
            lo(l.z, self.nz),
            hi(l.z, self.nz),
        )
    }
    /// Marks a column's chunk for remeshing only (its look changed).
    pub fn remesh(&mut self, index: usize) {
        let (i, k) = (index % self.nx, index / self.nx);
        self.stale[(k / CHUNK) * self.chunks_x + i / CHUNK] = true;
    }
    fn touch(&mut self, index: usize) {
        let (i, k) = (index % self.nx, index / self.nx);
        let chunk = (k / CHUNK) * self.chunks_x + i / CHUNK;
        self.stale[chunk] = true;
        self.changed[chunk] = true;
        // Water rests on the ground: its surface moves with it.
        if self.water.wet.get(chunk) == Some(&true) {
            self.water.stale[chunk] = true;
        }
        // A border column also shapes the neighbouring chunk's mesh.
        if i % CHUNK == 0 && i > 0 {
            self.stale[chunk - 1] = true;
        }
        if k % CHUNK == 0 && k > 0 {
            self.stale[chunk - self.chunks_x] = true;
            if i % CHUNK == 0 && i > 0 {
                self.stale[chunk - self.chunks_x - 1] = true;
            }
        }
        self.wake(index);
    }
    fn wake(&mut self, index: usize) {
        if !self.queued[index] {
            self.queued[index] = true;
            self.active.push(index as u32);
        }
    }
    fn wake_around(&mut self, index: usize) {
        let (i, k) = ((index % self.nx) as i64, (index / self.nx) as i64);
        for (di, dk) in NEIGHBOURS {
            let (a, b) = (i + di, k + dk);
            if a >= 0 && b >= 0 && (a as usize) < self.nx && (b as usize) < self.nz {
                self.wake(b as usize * self.nx + a as usize);
            }
        }
    }
    pub fn active(&self) -> usize {
        self.active.len()
    }
    /// Material exposed at (x, z): the top layer of the column there.
    /// Lays `volume` m³ of `material` around (x, z): half on the column
    /// under it, half shared by its eight neighbours, so one grain does not
    /// raise a single column into a spike.
    pub fn deposit(&mut self, x: f32, z: f32, material: u8, volume: f32, moisture: f32) -> bool {
        if !self.contains(Vec3::new(x, 0., z)) {
            return false;
        }
        let i = (((x - self.origin.x) / self.cell) as usize).min(self.nx - 1);
        let k = (((z - self.origin.z) / self.cell) as usize).min(self.nz - 1);
        let mut around = Vec::with_capacity(8);
        for dk in -1i32..=1 {
            for di in -1i32..=1 {
                let (ni, nk) = (i as i32 + di, k as i32 + dk);
                if (di, dk) != (0, 0)
                    && ni >= 0
                    && nk >= 0
                    && (ni as usize) < self.nx
                    && (nk as usize) < self.nz
                {
                    around.push(self.index(ni as usize, nk as usize));
                }
            }
        }
        let thickness = volume / (self.cell * self.cell);
        let centre = self.index(i, k);
        let own = if around.is_empty() { 1. } else { 0.5 };
        self.columns[centre].add(material, thickness * own);
        for &idx in &around {
            self.columns[idx].add(material, thickness * (1. - own) / around.len() as f32);
        }
        self.moisture[centre] = self.moisture[centre].max(moisture);
        for idx in std::iter::once(centre).chain(around) {
            self.touch(idx);
            self.wake_around(idx);
        }
        true
    }

    /// Columns whose centres lie in the rectangle, with their centres.
    pub fn columns_in(&self, min: Vec2, max: Vec2) -> Vec<(usize, f32, f32)> {
        let c = Vec3::new(0.5 * (min.x + max.x), 0., 0.5 * (min.y + max.y));
        let reach = 0.5 * (max - min).length() + self.cell;
        let (x0, x1, z0, z1) = self.window(c, reach);
        let mut out = Vec::new();
        for k in z0..z1 {
            for i in x0..x1 {
                let (x, z) = self.centre(i, k);
                if x >= min.x && x <= max.x && z >= min.y && z <= max.y {
                    out.push((self.index(i, k), x, z));
                }
            }
        }
        out
    }
    /// The column under (x, z).
    pub fn column_at(&self, x: f32, z: f32) -> Option<usize> {
        if !self.contains(Vec3::new(x, 0., z)) {
            return None;
        }
        let i = (((x - self.origin.x) / self.cell) as usize).min(self.nx - 1);
        let k = (((z - self.origin.z) / self.cell) as usize).min(self.nz - 1);
        Some(self.index(i, k))
    }
    /// Ground height of a column, world Y.
    pub fn column_top(&self, index: usize) -> f32 {
        self.origin.y + self.columns[index].height
    }
    /// Cuts a column down to `floor` (world Y), stopping at layers harder
    /// than `strength`; adds the volume removed per material to `out`.
    pub fn cut_column(
        &mut self,
        index: usize,
        floor: f32,
        strength: f32,
        materials: &[Material],
        out: &mut [f32],
    ) -> f32 {
        self.cut_column_up_to(index, floor, strength, materials, out, f32::INFINITY)
    }

    pub(crate) fn cut_column_up_to(
        &mut self,
        index: usize,
        floor: f32,
        strength: f32,
        materials: &[Material],
        out: &mut [f32],
        room: f32,
    ) -> f32 {
        let mut cut = [0.; MAX_MATERIALS];
        let area = self.cell * self.cell;
        let removed = self.columns[index].cut_up_to(
            floor - self.origin.y,
            strength,
            materials,
            &mut cut,
            room / area,
        );
        if removed > 0. {
            // A cut severs the roots. Return bare soil to the tool, and
            // strip any remaining cap in the worked column only.
            if let Some((sod, soil)) = self.sod {
                cut[soil] += cut[sod];
                cut[sod] = 0.;
                if let Some(top) = self.columns[index].layers.last_mut()
                    && top.material as usize == sod {
                    top.material = soil as u8;
                }
            }
            for (o, c) in out.iter_mut().zip(cut) {
                *o += c * area;
            }
            self.touch(index);
            self.wake_around(index);
        }
        removed * self.cell * self.cell
    }
    /// Water depth of a column, m.
    pub fn water_depth(&self, index: usize) -> f32 {
        self.water.depth.get(index).copied().unwrap_or(0.)
    }
    /// Takes up to `volume` m³ of water from a column; returns what it took.
    pub fn take_water(&mut self, index: usize, volume: f32) -> f32 {
        let area = self.cell * self.cell;
        let before = self.water_depth(index);
        let after = (before - volume / area).max(0.);
        if after >= before {
            return 0.;
        }
        self.water.retain_fraction(index, after / before);
        self.water.depth[index] = after;
        water::touch(self, index);
        (before - after) * area
    }

    /// A discrete water grain must be funded in full before any debit.
    pub(crate) fn take_water_grain(&mut self, index: usize, volume: f32) -> bool {
        let area = self.cell * self.cell;
        let before = self.water_depth(index);
        if before * area < volume {
            return false;
        }
        let after = (before - volume / area).max(0.);
        if after >= before {
            return false;
        }
        self.water.retain_fraction(index, after / before);
        self.water.depth[index] = after;
        water::touch(self, index);
        true
    }

    pub fn top_material(&self, x: f32, z: f32) -> Option<u8> {
        if !self.contains(Vec3::new(x, 0., z)) {
            return None;
        }
        let i = (((x - self.origin.x) / self.cell) as usize).min(self.nx - 1);
        let k = (((z - self.origin.z) / self.cell) as usize).min(self.nz - 1);
        self.columns[self.index(i, k)]
            .layers()
            .last()
            .map(|l| l.material)
    }
    /// Surface height (world Y) at (x, z), bilinear between column centres.
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        let p = Vec3::new(x, 0., z);
        if !self.contains(p) {
            return None;
        }
        let u = ((x - self.origin.x) / self.cell - 0.5).clamp(0., (self.nx - 1) as f32);
        let v = ((z - self.origin.z) / self.cell - 0.5).clamp(0., (self.nz - 1) as f32);
        let (i, k) = ((u as usize).min(self.nx - 2), (v as usize).min(self.nz - 2));
        let (fu, fv) = (u - i as f32, v - k as f32);
        let h = |i, k| self.columns[self.index(i, k)].height;
        let a = h(i, k) + (h(i + 1, k) - h(i, k)) * fu;
        let b = h(i, k + 1) + (h(i + 1, k + 1) - h(i, k + 1)) * fu;
        Some(self.origin.y + a + (b - a) * fv)
    }
}

const NEIGHBOURS: [(i64, i64); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
];

/// Volumes (m³) per material moved by one action.
#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub removed: BTreeMap<String, f32>,
    pub added: BTreeMap<String, f32>,
    /// Material that fell outside the site and was lost.
    pub spilled: f32,
    pub columns: usize,
    pub mass_kg: f32,
    /// Water added (positive) or removed (negative), m³.
    #[serde(skip_serializing_if = "is_zero")]
    pub water: f32,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.
}

impl Outcome {
    fn from(materials: &[Material], removed: &[f32], added: &[f32], area: f32) -> Self {
        let mut o = Outcome::default();
        for (m, mat) in materials.iter().enumerate() {
            if removed[m] > 0. {
                o.removed.insert(mat.id.clone(), removed[m] * area);
                o.mass_kg += removed[m] * area * mat.density;
            }
            if added[m] > 0. {
                o.added.insert(mat.id.clone(), added[m] * area);
            }
        }
        o
    }
}

/// The only fallible part of applying a validated grid action. The bounds
/// depend on site dimensions, never on edits earlier in the same batch.
pub(crate) fn action_window(
    grid: &Grid,
    action: &Action,
    attached: bool,
) -> Result<(usize, usize, usize, usize)> {
    let reach = match action {
        Action::Pour { .. } => return Ok((0, 0, 0, 0)),
        Action::Dump { radius, .. } => *radius,
        Action::Push {
            half_extents: h, ..
        }
        | Action::Level {
            half_extents: h, ..
        } => {
            if attached || matches!(action, Action::Push { .. }) {
                h[0].hypot(h[1] + 2. * grid.cell) + grid.cell
            } else {
                h[0].hypot(h[1])
            }
        }
        Action::Dig { shape, .. }
        | Action::Drain { shape, .. }
        | Action::Fracture { shape, .. }
        | Action::Fill { shape, .. } => shape.reach(),
        Action::Unload { .. } | Action::Spill { .. } => {
            return Err(invalid("Unload and spill are resolved by the runtime"));
        }
    };
    let w = grid.window(action.point(), reach);
    if (w.1 - w.0) * (w.3 - w.2) > MAX_ACTION_COLUMNS {
        return Err(invalid("Earthwork action reaches too many columns"));
    }
    Ok(w)
}

pub fn apply(grid: &mut Grid, materials: &[Material], action: &Action) -> Result<Outcome> {
    let bounds = action_window(grid, action, false)?;
    Ok(apply_window(grid, materials, action, bounds, None))
}

/// An attached tool has a finite receiving volume. A blade must keep
/// its surplus in the world, while an authoring cut can return it.
pub(crate) fn apply_window(
    grid: &mut Grid,
    materials: &[Material],
    action: &Action,
    (x0, x1, z0, z1): (usize, usize, usize, usize),
    room_m3: Option<f32>,
) -> Outcome {
    let area = grid.cell * grid.cell;
    let mut removed = vec![0f32; materials.len()];
    let mut added = vec![0f32; materials.len()];
    let mut touched = 0usize;
    let mut spilled = 0f32;
    match action {
        Action::Pour {
            liquid,
            centre,
            radius,
            volume,
            ..
        } => {
            let o = Outcome {
                water: water::pour_named(
                    grid,
                    centre[0],
                    centre[2],
                    *radius,
                    *volume,
                    liquid.as_deref(),
                ),
                ..Default::default()
            };
            return o;
        }
        Action::Unload { .. } | Action::Spill { .. } => {
            unreachable!("action_window only accepts grid actions");
        }
        Action::Drain { shape, .. } => {
            let o = Outcome {
                water: -water::drain(grid, shape),
                ..Default::default()
            };
            return o;
        }
        Action::Dig {
            shape, strength, ..
        } => {
            let mut remaining = room_m3.unwrap_or(f32::INFINITY) / area;
            'dig: for k in z0..z1 {
                for i in x0..x1 {
                    let (x, z) = grid.centre(i, k);
                    let Some((lo, hi)) = shape.span(x, z) else {
                        continue;
                    };
                    let idx = grid.index(i, k);
                    let top = grid.origin.y + grid.columns[idx].height;
                    // A height field digs from the surface: the shape must
                    // reach it (half a cell of slack).
                    if lo >= top || hi < top - 0.5 * grid.cell {
                        continue;
                    }
                    let floor = (lo - grid.origin.y).max(0.);
                    let cut = grid.columns[idx].cut_up_to(
                        floor,
                        *strength,
                        materials,
                        &mut removed,
                        remaining,
                    );
                    if cut > 0. {
                        remaining -= cut;
                        touched += 1;
                        grid.touch(idx);
                        grid.wake_around(idx);
                        if remaining <= 0. {
                            break 'dig;
                        }
                    }
                }
            }
        }
        Action::Fracture {
            shape, strength, ..
        } => {
            for k in z0..z1 {
                for i in x0..x1 {
                    let (x, z) = grid.centre(i, k);
                    let Some((lo, hi)) = shape.span(x, z) else {
                        continue;
                    };
                    let idx = grid.index(i, k);
                    let (lo, hi) = (lo - grid.origin.y, hi - grid.origin.y);
                    if fracture(
                        &mut grid.columns[idx],
                        lo,
                        hi,
                        *strength,
                        materials,
                        &mut added,
                    ) {
                        touched += 1;
                        grid.touch(idx);
                        grid.wake_around(idx);
                    }
                }
            }
        }
        Action::Fill {
            shape, material, ..
        } => {
            let m = materials.iter().position(|x| &x.id == material).unwrap();
            for k in z0..z1 {
                for i in x0..x1 {
                    let (x, z) = grid.centre(i, k);
                    let Some((_, hi)) = shape.span(x, z) else {
                        continue;
                    };
                    let idx = grid.index(i, k);
                    let rise = hi - grid.origin.y - grid.columns[idx].height;
                    if rise > 1e-5 {
                        grid.columns[idx].add(m as u8, rise);
                        added[m] += rise;
                        touched += 1;
                        grid.touch(idx);
                        grid.wake_around(idx);
                    }
                }
            }
        }
        Action::Dump {
            centre,
            radius,
            load,
            ..
        } => {
            let c = Vec3::from(*centre);
            let mut disc: Vec<usize> = (z0..z1)
                .flat_map(|k| (x0..x1).map(move |i| (i, k)))
                .filter(|&(i, k)| {
                    let (x, z) = grid.centre(i, k);
                    (x - c.x).powi(2) + (z - c.z).powi(2) <= radius * radius
                })
                .map(|(i, k)| grid.index(i, k))
                .collect();
            if disc.is_empty()
                && let Some(idx) = grid.column_at(c.x, c.z)
            {
                disc.push(idx);
            }
            if load.is_empty() {
                return Outcome::default();
            }
            let total: f32 = load.iter().map(|l| l.volume).sum();
            if disc.is_empty() {
                spilled = total;
            } else {
                // A cone: twice the mean thickness at the centre, none at the rim.
                let weights: Vec<f32> = disc
                    .iter()
                    .map(|&idx| {
                        let (x, z) = grid.centre(idx % grid.nx, idx / grid.nx);
                        1.05 - ((x - c.x).powi(2) + (z - c.z).powi(2)).sqrt()
                            / radius.max(grid.cell)
                    })
                    .collect();
                let sum: f32 = weights.iter().sum();
                for l in load {
                    let m = materials.iter().position(|x| x.id == l.material).unwrap();
                    for (&idx, &w) in disc.iter().zip(&weights) {
                        let t = l.volume / area * w / sum;
                        grid.columns[idx].add(m as u8, t);
                        added[m] += t;
                    }
                }
                for &idx in &disc {
                    grid.touch(idx);
                    grid.wake_around(idx);
                }
                touched = disc.len();
            }
        }
        Action::Push {
            centre,
            half_extents,
            yaw_degrees,
            height,
            strength,
            ..
        }
        | Action::Level {
            centre,
            half_extents,
            yaw_degrees,
            height,
            strength,
            ..
        } => {
            let c = Vec3::from(*centre);
            let level = matches!(action, Action::Level { .. });
            let attached = room_m3.is_some();
            let floor = (height - grid.origin.y).max(0.);
            let mut strip = Vec::new();
            let mut high = Vec::new();
            let mut low = Vec::new();
            for k in z0..z1 {
                for i in x0..x1 {
                    let (x, z) = grid.centre(i, k);
                    let local = turn(Vec2::new(x - c.x, z - c.z), -*yaw_degrees);
                    if local.x.abs() > half_extents[0] {
                        continue;
                    }
                    let idx = grid.index(i, k);
                    if local.y.abs() <= half_extents[1] {
                        let deficit = floor - grid.columns[idx].height;
                        if deficit < 0. {
                            high.push(idx);
                        } else if level && deficit > 1e-5 {
                            low.push((idx, deficit));
                        }
                    } else if local.y > half_extents[1]
                        && local.y <= half_extents[1] + 2. * grid.cell
                    {
                        strip.push(idx);
                    }
                }
            }
            // At a site boundary with no receiving strip, an attached blade
            // can move only as much material as fits in the low columns.
            let need: f32 = low.iter().map(|l| l.1).sum();
            let mut room = if attached && strip.is_empty() {
                need
            } else {
                f32::INFINITY
            };
            for idx in high {
                if room <= 0. {
                    break;
                }
                let cut =
                    grid.columns[idx].cut_up_to(floor, *strength, materials, &mut removed, room);
                if cut > 0. {
                    room -= cut;
                    touched += 1;
                    grid.touch(idx);
                    grid.wake_around(idx);
                }
            }
            let have: f32 = removed.iter().sum();
            if have > 0. {
                let fill = (need / have).min(1.);
                for (m, cut) in removed.iter_mut().enumerate() {
                    if *cut <= 0. {
                        continue;
                    }
                    let used = *cut * fill;
                    for &(idx, deficit) in &low {
                        grid.columns[idx].add(m as u8, used * (deficit / need));
                    }
                    added[m] += used;
                    let excess = *cut - used;
                    if level && !attached {
                        // Authoring returns the surplus. Contact work below
                        // uses the gross cut, including redistributed soil.
                        *cut = excess;
                    } else if strip.is_empty() {
                        spilled += excess * area;
                    } else if excess > 0. {
                        for &idx in &strip {
                            grid.columns[idx].add(m as u8, excess / strip.len() as f32);
                        }
                        added[m] += excess;
                    }
                }
                touched += low.len();
                for idx in low.into_iter().map(|(i, _)| i).chain(
                    strip
                        .into_iter()
                        .filter(|_| (!level || attached) && fill < 1.),
                ) {
                    grid.touch(idx);
                    grid.wake_around(idx);
                }
            }
        }
    }
    let mut outcome = Outcome::from(materials, &removed, &added, area);
    outcome.spilled = spilled;
    outcome.columns = touched;
    outcome
}

/// Converts the part of the column inside [lo, hi] (above the floor) into
/// broken material where hardness allows.
fn fracture(
    c: &mut Column,
    lo: f32,
    hi: f32,
    strength: f32,
    materials: &[Material],
    added: &mut [f32],
) -> bool {
    let (lo, hi) = (lo.max(0.), hi.min(c.height));
    if hi <= lo {
        return false;
    }
    let mut out: Vec<Layer> = Vec::with_capacity(c.layers.len() + 2);
    let mut bottom = 0.;
    let mut changed = false;
    for l in c.layers() {
        let top = bottom + l.thickness;
        let m = &materials[l.material as usize];
        let broken = m
            .broken
            .as_ref()
            .filter(|_| m.hardness <= strength + 1e-6)
            .and_then(|b| materials.iter().position(|x| &x.id == b));
        let (a, b) = (lo.max(bottom), hi.min(top));
        match broken {
            Some(into) if b > a => {
                // Density is the mass per occupied cubic metre. Swell is
                // implicit in the two densities, never a second multiplier.
                let swell = m.density / materials[into].density;
                out.push(Layer {
                    material: l.material,
                    thickness: a - bottom,
                });
                out.push(Layer {
                    material: into as u8,
                    thickness: (b - a) * swell,
                });
                added[into] += (b - a) * swell;
                out.push(Layer {
                    material: l.material,
                    thickness: top - b,
                });
                changed = true;
            }
            _ => out.push(*l),
        }
        bottom = top;
    }
    if !changed {
        return false;
    }
    // Rebuild, merging when the column runs out of layers.
    c.layers.clear();
    c.height = 0.;
    for l in out.into_iter().filter(|l| l.thickness > 0.) {
        c.add(l.material, l.thickness);
    }
    c.refresh();
    true
}

/// Settles active columns toward their materials' angles of repose, visiting
/// at most `budget` columns. Returns the columns visited.
pub fn settle(grid: &mut Grid, slopes: &[f32], budget: usize) -> usize {
    let mut visited = 0;
    let mut retained = Vec::new();
    while visited < budget && !grid.active.is_empty() {
        let batch = std::mem::take(&mut grid.active);
        for (n, &index) in batch.iter().enumerate() {
            if visited >= budget {
                // Keep the rest for the next tick.
                // Their queued bits are already set. Calling wake would skip them.
                grid.active.extend_from_slice(&batch[n..]);
                break;
            }
            visited += 1;
            let index = index as usize;
            grid.queued[index] = false;
            relax(grid, index, slopes, &mut retained);
        }
        if visited >= budget {
            break;
        }
    }
    // Reconsider supported slopes next tick, even if the blade was raised
    // or detached. Do not exhaust this tick's budget on a blocked slope.
    for index in retained {
        grid.wake(index);
    }
    grid.blades.clear();
    visited
}

fn relax(grid: &mut Grid, index: usize, slopes: &[f32], retained: &mut Vec<usize>) {
    let c = &grid.columns[index];
    let Some(top) = c.layers().last().copied() else {
        return;
    };
    let slope = slopes[top.material as usize];
    if !slope.is_finite() {
        return;
    }
    let (i, k) = ((index % grid.nx) as i64, (index / grid.nx) as i64);
    // Excess over the stable drop toward each lower neighbour.
    let mut excess = [(0usize, 0f32); 8];
    let mut count = 0;
    let mut total = 0.;
    for (di, dk) in NEIGHBOURS {
        let (a, b) = (i + di, k + dk);
        if a < 0 || b < 0 || a as usize >= grid.nx || b as usize >= grid.nz {
            continue;
        }
        let n = b as usize * grid.nx + a as usize;
        let distance = if di != 0 && dk != 0 {
            std::f32::consts::SQRT_2
        } else {
            1.
        } * grid.cell;
        let e = c.height - grid.columns[n].height - slope * distance;
        if e > 1e-4 {
            let free = grid.blades.iter().fold(e, |head, blade| {
                blade.free_head(grid, index, n, head)
            });
            if free < e && retained.last() != Some(&index) {
                retained.push(index);
            }
            if free <= 1e-4 {
                continue;
            }
            let e = free;
            excess[count] = (n, e);
            count += 1;
            total += e;
        }
    }
    if count == 0 {
        return;
    }
    // Move half the largest excess (shared by the neighbours' excess), but
    // only from the top layer: the layer below moves on a later visit.
    let largest = excess[..count].iter().map(|e| e.1).fold(0., f32::max);
    let amount = (largest * 0.5).min(top.thickness);
    if amount <= 0. {
        return;
    }
    let column = &mut grid.columns[index];
    let n = column.layers.len() - 1;
    column.layers[n].thickness -= amount;
    column.height -= amount;
    if column.layers[n].thickness <= 0. {
        column.layers.pop();
    }
    grid.touch(index);
    // Lowering the donor removes support from previously stable neighbours.
    // They may have already been visited in this batch.
    grid.wake_around(index);
    for &(n, e) in &excess[..count] {
        let moved = match grid.sod {
            Some((sod, soil)) if sod == top.material as usize => soil as u8,
            _ => top.material,
        };
        grid.columns[n].add(moved, amount * e / total);
        grid.touch(n);
    }
}

// ---------------------------------------------------------------- persistence

fn encode_chunk(grid: &Grid, cx: usize, cz: usize) -> String {
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    let mut bytes = Vec::with_capacity((x1 - x0) * (z1 - z0) * 6);
    for k in z0..z1 {
        for i in x0..x1 {
            let c = &grid.columns[grid.index(i, k)];
            bytes.push(c.layers.len() as u8);
            for l in c.layers() {
                bytes.push(l.material);
                bytes.extend_from_slice(&l.thickness.to_le_bytes());
            }
        }
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn decode_chunk(
    site: &Site,
    cx: usize,
    cz: usize,
    data: &str,
    materials: usize,
) -> Result<Vec<Column>> {
    let bad = || invalid(format!("Site `{}`: chunk {cx},{cz} is corrupt", site.id));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad())?;
    let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
    let mut out = Vec::with_capacity((x1 - x0) * (z1 - z0));
    let mut at = 0;
    for _ in 0..(x1 - x0) * (z1 - z0) {
        let count = *bytes.get(at).ok_or_else(bad)? as usize;
        at += 1;
        if count > MAX_LAYERS {
            return Err(bad());
        }
        let mut c = Column::default();
        for _ in 0..count {
            let raw = bytes.get(at..at + 5).ok_or_else(bad)?;
            let material = raw[0];
            let thickness = f32::from_le_bytes(raw[1..5].try_into().unwrap());
            if material as usize >= materials
                || !thickness.is_finite()
                || !(0. ..=10_000.).contains(&thickness)
            {
                return Err(bad());
            }
            c.add(material, thickness);
            at += 5;
        }
        c.refresh();
        out.push(c);
    }
    if at != bytes.len() {
        return Err(bad());
    }
    Ok(out)
}

// ---------------------------------------------------------------- checkpoints

/// A grid's run-time state beyond its document, for native checkpoints:
/// changed chunks with their exact heights, chunks awaiting a rebuild, the
/// settling queue in order and the water.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GridState {
    /// "cx,cz" → encoded columns and their heights (f32, base64).
    chunks: BTreeMap<String, (String, String)>,
    stale: Vec<u32>,
    settling: Vec<u32>,
    water: water::FieldState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weather: Option<weather::State>,
    /// "cx,cz" → moisture per column (f32, base64), chunks with any.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    moisture: BTreeMap<String, String>,
}

pub(crate) fn pack(values: impl Iterator<Item = f32>) -> String {
    let bytes: Vec<u8> = values.flat_map(f32::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub(crate) fn unpack(data: &str, n: usize) -> Result<Vec<f32>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| invalid("Earthwork checkpoint data is corrupt"))?;
    if bytes.len() != n * 4 {
        return Err(invalid("Earthwork checkpoint data has the wrong size"));
    }
    let v: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    if v.iter().any(|x| !x.is_finite()) {
        return Err(invalid("Earthwork checkpoint data is not finite"));
    }
    Ok(v)
}

impl Grid {
    pub fn state(&self) -> GridState {
        let mut chunks = BTreeMap::new();
        for cz in 0..self.chunks_z {
            for cx in 0..self.chunks_x {
                if self.changed[cz * self.chunks_x + cx] {
                    let (x0, x1, z0, z1) = chunk_range([self.nx as u32, self.nz as u32], cx, cz);
                    let heights =
                        pack((z0..z1).flat_map(|k| {
                            (x0..x1).map(move |i| self.columns[k * self.nx + i].height)
                        }));
                    chunks.insert(format!("{cx},{cz}"), (encode_chunk(self, cx, cz), heights));
                }
            }
        }
        let flags = |v: &[bool]| {
            v.iter()
                .enumerate()
                .filter(|(_, s)| **s)
                .map(|(i, _)| i as u32)
                .collect()
        };
        let mut moisture = BTreeMap::new();
        for cz in 0..self.chunks_z {
            for cx in 0..self.chunks_x {
                let (x0, x1, z0, z1) = chunk_range([self.nx as u32, self.nz as u32], cx, cz);
                let cells = (z0..z1).flat_map(|k| (x0..x1).map(move |i| k * self.nx + i));
                if cells.clone().any(|c| self.moisture[c] > 0.) {
                    moisture.insert(format!("{cx},{cz}"), pack(cells.map(|c| self.moisture[c])));
                }
            }
        }
        GridState {
            chunks,
            stale: flags(&self.stale),
            settling: self.active.clone(),
            water: water::state(self),
            weather: self.weather.clone(),
            moisture,
        }
    }

    /// Takes the state over a grid freshly built from the same site.
    pub fn restore(&mut self, site: &Site, materials: usize, state: GridState) -> Result<()> {
        let chunks = self.chunks_x * self.chunks_z;
        let columns = self.nx * self.nz;
        if state.stale.iter().any(|c| *c as usize >= chunks)
            || state.settling.iter().any(|c| *c as usize >= columns)
        {
            return Err(invalid("Earthwork checkpoint indices are out of range"));
        }
        for (key, (data, heights)) in &state.chunks {
            let (cx, cz) = parse_key(key)
                .filter(|(x, z)| *x < self.chunks_x && *z < self.chunks_z)
                .ok_or_else(|| invalid(format!("Earthwork checkpoint: bad chunk `{key}`")))?;
            let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
            let decoded = decode_chunk(site, cx, cz, data, materials)?;
            let heights = unpack(heights, decoded.len())?;
            let mut it = decoded.into_iter().zip(heights);
            for k in z0..z1 {
                for i in x0..x1 {
                    let (mut c, h) = it.next().unwrap();
                    c.height = h;
                    self.columns[k * self.nx + i] = c;
                }
            }
            self.changed[cz * self.chunks_x + cx] = true;
        }
        self.stale.fill(false);
        for c in &state.stale {
            self.stale[*c as usize] = true;
        }
        for c in std::mem::take(&mut self.active) {
            self.queued[c as usize] = false;
        }
        for c in state.settling {
            self.wake(c as usize);
        }
        self.moisture.fill(0.);
        for (key, data) in &state.moisture {
            let (cx, cz) = parse_key(key)
                .filter(|(x, z)| *x < self.chunks_x && *z < self.chunks_z)
                .ok_or_else(|| invalid(format!("Earthwork checkpoint: bad chunk `{key}`")))?;
            let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
            let values = unpack(data, (x1 - x0) * (z1 - z0))?;
            if values.iter().any(|m| !(0. ..=1.).contains(m)) {
                return Err(invalid("Earthwork checkpoint moisture is out of range"));
            }
            let mut it = values.into_iter();
            for k in z0..z1 {
                for i in x0..x1 {
                    self.moisture[k * self.nx + i] = it.next().unwrap();
                }
            }
        }
        match (&mut self.weather, state.weather) {
            (Some(w), Some(saved)) => w.restore(saved)?,
            (None, None) => {}
            _ => return Err(invalid("Weather state does not match site")),
        }
        water::restore(self, state.water, materials)
    }
}

/// The document with every changed chunk of `grids` stored.
pub fn baked(document: &Document, grids: &[Grid]) -> Document {
    let mut out = document.clone();
    for (site, grid) in out.sites.iter_mut().zip(grids) {
        if let Some(w) = &mut out.water {
            for (l, v) in w.liquids.iter_mut().zip(&grid.water.parts) {
                let columns = Arc::make_mut(&mut l.columns);
                if v.iter().any(|d| *d > 0.) {
                    columns.insert(site.id.clone(), pack(v.iter().copied()));
                } else {
                    columns.remove(&site.id);
                }
            }
        }
        for cz in 0..grid.chunks_z {
            for cx in 0..grid.chunks_x {
                if grid.changed[cz * grid.chunks_x + cx] {
                    site.chunks
                        .insert(format!("{cx},{cz}"), encode_chunk(grid, cx, cz));
                }
                if !grid.water.parts.is_empty()
                    || grid.water.changed.get(cz * grid.chunks_x + cx) == Some(&true)
                {
                    let key = format!("{cx},{cz}");
                    match water::encode(grid, cx, cz) {
                        Some(data) => site.water.insert(key, data),
                        None => site.water.remove(&key),
                    };
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- meshing

pub(crate) fn vertex(p: [f32; 3], n: [f32; 3], color: [f32; 3]) -> crate::render::Vertex {
    crate::render::Vertex {
        position: p,
        normal: n,
        color,
        rest_position: p,
        material: 0,
        material_projection_weights: [1. / 3.; 3],
    }
}

/// A ground vertex: the exposed material's colour and surface detail.
fn ground(p: [f32; 3], n: [f32; 3], m: &Material) -> crate::render::Vertex {
    let mut v = vertex(p, n, m.color);
    v.material_projection_weights = m.surface.packed();
    v
}

/// Triangles of one chunk in world space, three vertices each, coloured by
/// the material exposed there; smooth normals from the height field.
pub fn chunk_vertices(
    grid: &Grid,
    cx: usize,
    cz: usize,
    walls: bool,
    materials: &[Material],
    stride: usize,
) -> Vec<crate::render::Vertex> {
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    // Vertices at column centres, one past the chunk so chunks meet.
    let (x1v, z1v) = ((x1 + 1).min(grid.nx), (z1 + 1).min(grid.nz));
    let h = |i: usize, k: usize| grid.columns[grid.index(i, k)].height;
    let point = |i: usize, k: usize| {
        [
            grid.origin.x + (i as f32 + 0.5) * grid.cell,
            grid.origin.y + h(i, k),
            grid.origin.z + (k as f32 + 0.5) * grid.cell,
        ]
    };
    let normal = |i: usize, k: usize| {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(grid.nx - 1));
        let (c, d) = (k.saturating_sub(1), (k + 1).min(grid.nz - 1));
        let dx = (h(b, k) - h(a, k)) / ((b - a).max(1) as f32 * grid.cell);
        let dz = (h(i, d) - h(i, c)) / ((d - c).max(1) as f32 * grid.cell);
        Vec3::new(-dx, 1., -dz).normalize().to_array()
    };
    let mut out = Vec::with_capacity((x1v - x0) * (z1v - z0) * 6);
    // The colour at a vertex is the material exposed at its height in the
    // highest neighbouring column: on a cut slope that is the stratum the
    // slope passes through, blended between vertices; on flat ground, the top.
    let exposed = |i: usize, k: usize| {
        let y = h(i, k);
        let mut high = grid.index(i, k);
        for (di, dk) in NEIGHBOURS {
            let (a, b) = (i as i64 + di, k as i64 + dk);
            if a >= 0 && b >= 0 && (a as usize) < grid.nx && (b as usize) < grid.nz {
                let n = grid.index(a as usize, b as usize);
                if grid.columns[n].height > grid.columns[high].height {
                    high = n;
                }
            }
        }
        let column = &grid.columns[high];
        let m = column
            .material_at(y.min(column.height - 1e-4))
            .map_or(0, |m| m as usize);
        &materials[m]
    };
    // Coarser levels skip columns; the last row and column always close the chunk.
    let (xl, zl) = (x1v - 1, z1v - 1);
    let steps = |a: usize, last: usize| {
        let mut v: Vec<usize> = (a..last).step_by(stride).collect();
        v.push(last);
        v
    };
    let (xs, zs) = (steps(x0, xl), steps(z0, zl));
    for kk in zs.windows(2) {
        for ii in xs.windows(2) {
            let (i, k, i2, k2) = (ii[0], kk[0], ii[1], kk[1]);
            let corners = [(i, k), (i2, k), (i2, k2), (i, k2)];
            for t in [0, 2, 1, 0, 3, 2] {
                let (i, k) = corners[t];
                let mut v = ground(point(i, k), normal(i, k), exposed(i, k));
                // Wet ground is darker.
                let wet = 1. - 0.45 * grid.moisture[grid.index(i, k)];
                v.color = v.color.map(|c| c * wet);
                if let Some(w) = &grid.weather {
                    w.tint(grid.index(i, k), &mut v.color);
                }
                out.push(v);
            }
        }
    }
    if stride > 1 {
        // Skirts under the chunk's inner edges hide cracks against a
        // neighbour drawn at another level.
        let depth = 2. * stride as f32 * grid.cell;
        let mut skirt = |a: (usize, usize), b: (usize, usize)| {
            let (pa, pb) = (point(a.0, a.1), point(b.0, b.1));
            let column = &grid.columns[grid.index(a.0, a.1)];
            let color = column
                .layers()
                .last()
                .map_or([0.5; 3], |l| materials[l.material as usize].color);
            let n = normal(a.0, a.1);
            let q = [
                pa,
                pb,
                [pb[0], pb[1] - depth, pb[2]],
                [pa[0], pa[1] - depth, pa[2]],
            ];
            // Both faces, so the skirt shows from either side.
            for t in [0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2] {
                out.push(vertex(q[t], n, color));
            }
        };
        for w in xs.windows(2) {
            if z0 > 0 {
                skirt((w[0], z0), (w[1], z0));
            }
            if zl < grid.nz - 1 {
                skirt((w[0], zl), (w[1], zl));
            }
        }
        for w in zs.windows(2) {
            if x0 > 0 {
                skirt((x0, w[0]), (x0, w[1]));
            }
            if xl < grid.nx - 1 {
                skirt((xl, w[0]), (xl, w[1]));
            }
        }
    }
    if walls {
        // Outer walls of the site, split at layer boundaries.
        let mut wall = |a: (usize, usize), b: (usize, usize), outward: [f32; 2]| {
            let (ha, hb) = (h(a.0, a.1), h(b.0, b.1));
            let edge = |i: usize, k: usize| {
                [
                    grid.origin.x + (i as f32 + 0.5 + outward[0] * 0.5) * grid.cell,
                    grid.origin.z + (k as f32 + 0.5 + outward[1] * 0.5) * grid.cell,
                ]
            };
            let (pa, pb) = (edge(a.0, a.1), edge(b.0, b.1));
            let column = if ha >= hb {
                &grid.columns[grid.index(a.0, a.1)]
            } else {
                &grid.columns[grid.index(b.0, b.1)]
            };
            let n = [outward[0], 0., outward[1]];
            // Facing outward: (b - a) x up points along `outward` or against it.
            let flip = (pb[0] - pa[0]) * outward[1] - (pb[1] - pa[1]) * outward[0] > 0.;
            let y = grid.origin.y;
            let mut bottom = 0.;
            for l in column.layers() {
                let top = bottom + l.thickness;
                let (ya, yb) = (top.min(ha), top.min(hb));
                let (ba, bb) = (bottom.min(ha), bottom.min(hb));
                if ya > ba || yb > bb {
                    let q = [
                        [pa[0], y + ba, pa[1]],
                        [pb[0], y + bb, pb[1]],
                        [pb[0], y + yb, pb[1]],
                        [pa[0], y + ya, pa[1]],
                    ];
                    let order = if flip {
                        [0, 2, 1, 0, 3, 2]
                    } else {
                        [0, 1, 2, 0, 2, 3]
                    };
                    let color = materials[l.material as usize].color;
                    for t in order {
                        out.push(vertex(q[t], n, color));
                    }
                }
                bottom = top;
            }
        };
        let (nx, nz) = (grid.nx, grid.nz);
        let xe = x1v.saturating_sub(1);
        let ze = z1v.saturating_sub(1);
        if z0 == 0 {
            for i in x0..xe {
                wall((i, 0), (i + 1, 0), [0., -1.]);
            }
        }
        if z1 == nz {
            for i in x0..xe {
                wall((i, nz - 1), (i + 1, nz - 1), [0., 1.]);
            }
        }
        if x0 == 0 {
            for k in z0..ze {
                wall((0, k), (0, k + 1), [-1., 0.]);
            }
        }
        if x1 == nx {
            for k in z0..ze {
                wall((nx - 1, k), (nx - 1, k + 1), [1., 0.]);
            }
        }
    }
    out
}

/// Column-centre heights of one chunk (plus the shared border), rows along Z.
pub fn chunk_heights(grid: &Grid, cx: usize, cz: usize) -> (usize, usize, usize, usize, Vec<f32>) {
    let (x0, x1, z0, z1) = chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
    let (x1v, z1v) = ((x1 + 1).min(grid.nx), (z1 + 1).min(grid.nz));
    let mut h = Vec::with_capacity((x1v - x0) * (z1v - z0));
    // Column-major for nalgebra: rows (Z) vary fastest.
    for i in x0..x1v {
        for k in z0..z1v {
            h.push(grid.columns[grid.index(i, k)].height);
        }
    }
    (x0, x1v, z0, z1v, h)
}

/// Slope (rise per metre) each material holds; infinite never slides.
pub fn slopes(materials: &[Material]) -> Vec<f32> {
    materials
        .iter()
        .map(|m| {
            if m.repose_degrees >= 89.9 {
                f32::INFINITY
            } else {
                m.repose_degrees.to_radians().tan()
            }
        })
        .collect()
}

/// Ground height and layers at a point.
pub fn sample(grid: &Grid, materials: &[Material], x: f32, z: f32) -> serde_json::Value {
    let Some(height) = grid.height_at(x, z) else {
        return serde_json::Value::Null;
    };
    let i = (((x - grid.origin.x) / grid.cell) as usize).min(grid.nx - 1);
    let k = (((z - grid.origin.z) / grid.cell) as usize).min(grid.nz - 1);
    let c = &grid.columns[grid.index(i, k)];
    serde_json::json!({
        "height": height,
        "layers": c.layers().iter().rev().map(|l| serde_json::json!({
            "material": materials[l.material as usize].id, "thickness": l.thickness
        })).collect::<Vec<_>>(),
    })
}

/// Total volume per material over a grid, m³.
pub fn volumes(grid: &Grid, materials: &[Material]) -> BTreeMap<String, f64> {
    let v = ground_volumes(grid, materials.len());
    materials
        .iter()
        .zip(v)
        .map(|(m, v)| (m.id.clone(), (v * 1000.).round() / 1000.))
        .collect()
}

pub(crate) fn ground_volumes(grid: &Grid, count: usize) -> Vec<f64> {
    let mut v = vec![0f64; count];
    for c in &grid.columns {
        for l in c.layers() {
            v[l.material as usize] += f64::from(l.thickness);
        }
    }
    let area = f64::from(grid.cell * grid.cell);
    for amount in &mut v {
        *amount *= area;
    }
    v
}

pub(crate) fn suspended_volumes(grid: &Grid, counts: &mut [f64]) {
    let area = f64::from(grid.cell * grid.cell);
    for (&s, &m) in grid
        .water
        .sediment
        .iter()
        .zip(&grid.water.sediment_material)
    {
        if s > 0. {
            counts[m as usize] += f64::from(s) * area;
        }
    }
}

/// Which site an action works on: named, or the one under its point.
pub fn site_for(document: &Document, grids: &[Grid], action: &Action) -> Result<usize> {
    if let Some(id) = action.site() {
        return document
            .site(id)
            .ok_or_else(|| invalid(format!("Unknown earthwork site `{id}`")));
    }
    let p = action.point();
    grids
        .iter()
        .position(|g| g.contains(p))
        .ok_or_else(|| invalid("The action is outside every earthwork site; name a site"))
}
