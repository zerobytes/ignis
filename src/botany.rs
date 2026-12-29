//! Typed botanical sources, stable material addresses and native authoring.
use crate::{
    meshes,
    model::{Result, invalid},
};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub mod bake;
pub mod contact;
pub(crate) mod canopy_deposit;
pub(crate) mod wind;
pub mod blade_surface;
pub mod broadleaf;
pub mod cable_network;
pub mod deformation;
pub mod development;
pub mod dynamics;
pub mod growth;
pub mod junction_flow;
pub mod junction_quality;
pub mod lifecycle;
pub mod seasons;
pub mod lod;
pub mod representations;
pub mod source_levels;
pub mod moss_layer;
pub mod moss_habitat;
pub mod moss_world;
pub(crate) use moss_world::mark_mesh_changes;
pub mod production;
mod reproduction;
pub mod root_crown;
pub mod root_sections;
pub mod roots;
pub mod surface;
pub mod species;
pub(crate) mod surface_clocks;
pub mod wood_bundle;
pub mod wood_details;
pub mod wood_surface;
pub const VERSION: u16 = 36;
pub const LIVING_SCENE_VERSION: u32 = 121;
fn one() -> f64 {
    1.
}
fn is_zero(v: &f64) -> bool {
    *v == 0.
}
fn is_one(v: &f64) -> bool {
    *v == 1.
}
fn is_false(v: &bool) -> bool {
    !*v
}
// Dense crowns retain one source organ per real blade; mesh budgets remain separate.
pub const MAX_SOURCE_BYTES: usize = 192 * 1024 * 1024;
pub const MAX_ORGANS: usize = 131072;
pub const MAX_VERTICES: usize = 6_000_000;
pub const MAX_TRIANGLES: usize = 12_000_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub version: u16,
    pub name: String,
    pub seed: u64,
    pub organs: Vec<Organ>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub development: Option<development::Profile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub root_systems: Vec<roots::System>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    #[default]
    Graft,
    Sheath,
    /// One of two continuations at the end of the parent axis.
    Fork,
    Basal,
}
impl Connection {
    fn is_graft(&self) -> bool {
        *self == Self::Graft
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Organ {
    pub id: String,
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<development::OrganLife>,
    pub insertion: f64,
    /// Canonical control polygon in plant coordinates; never triangulated source.
    pub path: Vec<[f64; 3]>,
    pub normal: [f64; 3],
    #[serde(default)]
    pub twist: f64,
    pub shape: Shape,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub taper_power: f64,
    #[serde(default, skip_serializing_if = "Connection::is_graft")]
    pub connection: Connection,
    #[serde(default)]
    pub birth: f64,
    pub duration: f64,
    pub density: f64,
    pub young: f64,
    pub shear: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Axis {
        radius: f64,
        tip_ratio: f64,
        ellipticity: f64,
    },
    Blade {
        width: f64,
        thickness: f64,
        fold: f64,
        cup: f64,
        outline: Outline,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outline {
    Strip {
        base_power: f64,
        tip_power: f64,
    },
    /// A conifer shoot: the organ's path is the green shoot and it carries
    /// fascicles of needles. The blade's width is one needle's length and its
    /// thickness the needle's diameter.
    Needles {
        /// Needles bound in one fascicle (1 for spruce/fir-like single needles).
        per_fascicle: u8,
        /// Distance between fascicles along the shoot, in metres.
        spacing_m: f64,
        /// Shoot fraction where needles start; older wood below is bare.
        start: f64,
        /// Angle between a needle and the shoot, in radians.
        angle_radians: f64,
        /// Spread of the needles of one fascicle around its axis, in radians.
        spread_radians: f64,
        /// Downward sag of a needle's tip as a share of its length.
        droop: f64,
        /// Share of the needles' reach filled by a solid, toothed foliage
        /// core (two crossed strips along the shoot). A real shoot carries
        /// far more needles than a game can draw; the core keeps its mass.
        #[serde(default)]
        core: f64,
    },
    Palmate {
        tips: u8,
        spread: f64,
        depth: f64,
        rounding: f64,
        valley_rounding: f64,
        lengths: Vec<f64>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Store snow-ready geometry in the generated package. Absent retains
    /// legacy on-upload generation, false keeps only material coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canopy_snow: Option<bool>,
    #[serde(default, skip_serializing_if = "contact::Response::is_default")]
    pub contact: contact::Response,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phenology: Option<seasons::Binding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moss_layer: Option<moss_layer::Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cable_network: Option<cable_network::Network>,
    /// Adaptive subdivision of native swept wood and its welded joints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood_quality: Option<cable_network::TrunkQuality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<surface::Profile>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_single_root: bool,
    #[serde(default, skip_serializing_if = "crate::materials::Shadows::is_default")]
    pub shadows: crate::materials::Shadows,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_years: Option<f64>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub vigor: f64,
    pub scale: f64,
    pub crown_width: f64,
    pub radius: f64,
    pub leaf_length: f64,
    pub leaf_width: f64,
    pub leaf_density: f64,
    /// Strength of authored growth-stage differences on complete fronds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub frond_growth_variation: f64,
    pub axis_samples: u16,
    /// Longitudinal tessellation of strip blades; independent of axis/physics sampling.
    pub blade_samples: u8,
    /// Transverse tessellation, independently of the rounded longitudinal outline.
    #[serde(
        default = "default_blade_columns",
        skip_serializing_if = "is_default_blade_columns"
    )]
    pub blade_columns: u8,
    pub sides: u8,
    pub bark_color: [f32; 3],
    pub leaf_color: [f32; 3],
    pub position: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_pattern: Option<crate::materials::Pattern>,
    /// Fixed, plant-local bark for large populations without anatomical charts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bark_material: Option<surface::BarkMaterial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_pattern: Option<crate::materials::Pattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broadleaf: Option<broadleaf::Broadleaf>,
    /// Canonical shoot length, needle length and diameter in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needle_model_m: Option<[f64; 3]>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            canopy_snow: None,
            contact: Default::default(),
            phenology: None,
            cable_network: None,
            wood_quality: None,
            moss_layer: None,
            surface: None,
            require_single_root: false,
            shadows: Default::default(),
            age_years: None,
            vigor: 1.,
            scale: 1.,
            crown_width: 1.,
            radius: 1.,
            leaf_length: 1.,
            leaf_width: 1.,
            leaf_density: 1.,
            frond_growth_variation: 0.,
            axis_samples: 12,
            blade_samples: 12,
            blade_columns: 4,
            sides: 8,
            bark_color: [0.34, 0.23, 0.12],
            leaf_color: [0.16, 0.38, 0.10],
            position: [0.; 3],
            bark_pattern: None,
            bark_material: None,
            leaf_pattern: None,
            broadleaf: None,
            needle_model_m: None,
        }
    }
}
fn default_blade_columns() -> u8 {
    4
}
fn is_default_blade_columns(v: &u8) -> bool {
    *v == 4
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OrganEdit {
    #[serde(default, skip_serializing_if = "is_false")]
    pub snap_to_parent: bool,
    /// Explicit [longitudinal parameter, radius multiplier] keys for axes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radius_profile: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blade_surface: Option<blade_surface::Surface>,
    pub offset: [f64; 3],
    pub rotation: [f64; 3],
    pub length: f64,
    pub width: f64,
    pub radius: f64,
    #[serde(default, skip_serializing_if = "deformation::Deformation::is_default")]
    pub deformation: deformation::Deformation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood_surface: Option<wood_surface::Surface>,
    /// Local interior refinement for junctions incident to this woody organ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junction_refinement: Option<u8>,
    /// Opt-in implicit woody fusion; omitted keeps the legacy collar mesh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junction_flow: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood_bundle: Option<wood_bundle::Profile>,
}
impl Default for OrganEdit {
    fn default() -> Self {
        Self {
            snap_to_parent: false,
            radius_profile: vec![],
            blade_surface: None,
            offset: [0.; 3],
            rotation: [0.; 3],
            length: 1.,
            width: 1.,
            radius: 1.,
            deformation: Default::default(),
            wood_surface: None,
            junction_refinement: None,
            junction_flow: None,
            wood_bundle: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub individual: Option<species::Individual>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wood_details: Option<wood_details::Details>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub living: Option<growth::Plant>,
    pub version: u16,
    pub prefix: String,
    pub source: Arc<Source>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub edits: BTreeMap<String, OrganEdit>,
    #[serde(default)]
    pub pruned: BTreeSet<String>,
    /// Frame-local metre offsets, keyed by stable material address.
    #[serde(default)]
    pub manual: BTreeMap<String, [f64; 3]>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManualPolicy {
    #[default]
    Preserve,
    Reject,
    Discard,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    PreparePlanetEnvironment {runtime_path:String,environment_path:String},
    Seasons { action: seasons::Action },
    SetRepresentationPolicy {prefix: String, maximum_diameter_px:[f32;4]},
    InspectRepresentations { prefix: String },
    PrepareRepresentations { prefix: String },
    /// Gives Horizon generator-made levels for plants the scene holds as
    /// plain meshes baked from these `.ignis-botany` sources.
    PrepareSourceLevels { sources: Vec<String> },
    PreviewRepresentation { prefix: String, level: Option<u8> },
    /// Write a plant's octahedral image atlas (finest mip) as PNG: colour and
    /// coverage to `path`, surface normals beside it as `<path>_normal.png`.
    ExportImpostorAtlas { prefix: String, path: String },
    ClearWorldMoss { #[serde(default)] prefixes:Vec<String> },
    SetWorldMossEnvironment { #[serde(default)] prefixes:Vec<String>, environment:moss_world::Environment },
    PrepareWorldMoss { #[serde(default)] targets:Vec<moss_world::Target> },
    InspectWorldMoss { #[serde(default)] prefixes:Vec<String>, #[serde(default)] require_ready:bool },
    DescribeSpecies { prefix: String },
    SaveSpecies { prefix: String, path: String },
    LoadSpecies {
        path: String, prefix: String, seed: u64, age_years: f64,
        #[serde(default)] position: [f64; 3],
        #[serde(default)] preview: bool,
    },
    GenerateIndividual {
        profile: Box<species::Profile>, prefix: String, seed: u64, age_years: f64,
        #[serde(default)] position: [f64; 3],
        #[serde(default)] preview: bool,
    },
    NewIndividual {
        source_prefix: String, prefix: String, seed: u64, age_years: f64,
        #[serde(default)] position: [f64; 3],
        #[serde(default)] preview: bool,
    },
    SetCableNetwork {
        prefix: String,
        settings: Option<cable_network::Network>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    InspectCableNetwork {
        prefix: String,
        #[serde(default)]
        include_graph: bool,
    },
    SetMoss {
        prefix: String,
        settings: Option<crate::materials::moss::Moss>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    InspectMoss {
        prefix: String,
    },
    SetMossLayer {
        prefix: String,
        settings: Option<moss_layer::Layer>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    InspectMossLayer {
        prefix: String,
    },
    SetSurface {
        prefix: String,
        settings: Option<surface::Profile>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    RenewSurface {
        prefix: String,
        event: surface::Renewal,
        #[serde(default)]
        policy: ManualPolicy,
    },
    InspectSurface {
        prefix: String,
        points: Vec<[f32; 3]>,
    },
    SetShadows {
        prefix: String,
        shadows: crate::materials::Shadows,
    },
    CompileLods {
        prefix: String,
        #[serde(default)]
        settings: lod::Settings,
    },
    InspectLods,
    PreviewLod {
        prefix: String,
        level: Option<usize>,
    },
    SetLodsEnabled {
        prefix: String,
        enabled: bool,
    },
    ClearLods {
        prefix: String,
    },
    SaveLods {
        prefix: String,
        path: String,
    },
    LoadLods {
        prefix: String,
        path: String,
    },
    AdoptLiving {
        prefix: String,
        #[serde(default)]
        timing: growth::authored::Timing,
        #[serde(default)]
        born: u64,
    },
    SetWoodDetails {
        prefix: String,
        details: Option<wood_details::Details>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    LoseBranch {
        prefix: String,
        organ: String,
        cause: wood_details::Cause,
        #[serde(default)]
        policy: ManualPolicy,
    },
    CreateLiving {
        definition: growth::Definition,
        born: u64,
    },
    Living {
        prefix: String,
        action: growth::Action,
    },
    PreviewLivingAge {
        prefix: String,
        time: u64,
    },
    Inspect,
    Open {
        open: bool,
        prefix: Option<String>,
    },
    Preview {
        recipe: Box<Recipe>,
        #[serde(default)]
        policy: ManualPolicy,
    },
    CancelPreview,
    Publish {
        recipe: Box<Recipe>,
        #[serde(default)]
        policy: ManualPolicy,
    },
    SelectOrgan {
        prefix: String,
        organ: Option<String>,
    },
    SetRoots {
        prefix: String,
        stem: String,
        settings: Option<roots::Settings>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    SetAge {
        prefix: String,
        age_years: f64,
        #[serde(default)]
        vigor: Option<f64>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        policy: ManualPolicy,
    },
    EditOrgan {
        prefix: String,
        organ: String,
        edit: OrganEdit,
    },
    Save {
        prefix: String,
        path: String,
    },
    Load {
        path: String,
        #[serde(default)]
        publish: bool,
    },
    Physics {
        prefix: String,
        action: dynamics::Action,
    },
}

pub fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn finite(v: &[f64]) -> bool {
    v.iter().all(|x| x.is_finite() && x.abs() <= 10000.)
}
impl Source {
    pub fn validate(&self) -> Result<()> {
        if !(1..=VERSION).contains(&self.version)
            || self.name.len() > 128
            || self.organs.is_empty()
            || self.organs.len() > MAX_ORGANS
        {
            return Err(invalid(
                "Invalid botanical source version/name/organ budget",
            ));
        }
        if self.development.is_some() && self.version < 3 {
            return Err(invalid("Development profiles require botanical source3"));
        }
        if let Some(p) = &self.development {
            p.validate()?;
        }
        let mut seen = BTreeSet::new();
        let mut forks: BTreeMap<&str, usize> = BTreeMap::new();
        for o in &self.organs {
            if o.life.is_some() && (self.development.is_none() || self.version < 3) {
                return Err(invalid(
                    "Organ chronology requires a source3 development profile",
                ));
            }
            if let Some(life) = &o.life {
                life.validate()?;
                if life.growth_stage != 1. && self.version < 9 {
                    return Err(invalid("Frond growth stages require botanical source9"));
                }
                if life.role == development::Role::Root
                    && (self.version < 5 || roots::system_for(self, &o.id).is_none())
                {
                    return Err(invalid("Root chronology requires a source5 root system"));
                }
            }
            if o.connection == Connection::Fork {
                let parent = o
                    .parent
                    .as_deref()
                    .ok_or_else(|| invalid("A fork requires a parent"))?;
                if self.version < 4
                    || o.insertion != 1.
                    || !matches!(o.shape, Shape::Axis { .. })
                    || !self
                        .organs
                        .iter()
                        .any(|p| p.id == parent && matches!(p.shape, Shape::Axis { .. }))
                {
                    return Err(invalid(
                        "Terminal forks require source4 woody axes at insertion1",
                    ));
                }
                *forks.entry(parent).or_default() += 1;
            }
            if o.id.is_empty()
                || o.id.len() > 512
                || !o.id.is_ascii()
                || !seen.insert(o.id.as_str())
                || o.parent
                    .as_deref()
                    .is_some_and(|p| !seen.contains(p) || p == o.id)
                || !(0. ..=1.).contains(&o.insertion)
                || o.path.len() < 2
                || o.path.len() > 33
                || o.path.iter().any(|p| !finite(p))
                || !finite(&o.normal)
                || DVec3::from_array(o.normal).length_squared() < 1e-12
                || !finite(&[o.birth, o.duration, o.density, o.twist])
                || o.birth < 0.
                || o.duration <= 0.
                || o.density <= 0.
                || o.young <= 0.
                || o.shear <= 0.
            {
                // Moduli have a separate finite range below, not coordinate bounds.
                if !(o.young > 0. && o.young.is_finite() && o.shear > 0. && o.shear.is_finite()) {
                    return Err(invalid("Invalid botanical material"));
                }
                return Err(invalid(format!(
                    "Invalid botanical organ or parent order: {}",
                    o.id
                )));
            }
            if !o.young.is_finite() || !o.shear.is_finite() || o.young > 1e14 || o.shear > 1e14 {
                return Err(invalid("Botanical moduli must be finite and at most1e14Pa"));
            }
            if !o.taper_power.is_finite() || !(0.1..=8.).contains(&o.taper_power) {
                return Err(invalid("Invalid botanical taper exponent"));
            }
            if o.path
                .windows(2)
                .any(|p| DVec3::from_array(p[1]).distance_squared(DVec3::from_array(p[0])) < 1e-16)
            {
                return Err(invalid("Botanical path has coincident controls"));
            }
            match &o.shape {
                Shape::Axis {
                    radius,
                    tip_ratio,
                    ellipticity,
                } if radius.is_finite()
                    && *radius > 0.
                    && tip_ratio.is_finite()
                    && *tip_ratio > 0.
                    && *tip_ratio <= 1.
                    && ellipticity.is_finite()
                    && *ellipticity > 0.
                    && *ellipticity <= 10. => {}
                Shape::Blade {
                    width,
                    thickness,
                    fold,
                    cup,
                    outline,
                } if finite(&[*width, *thickness, *fold, *cup])
                    && *width > 0.
                    && *thickness > 0. =>
                {
                    outline.validate()?
                }
                _ => return Err(invalid("Invalid botanical section/lamina")),
            }
        }
        if forks.values().any(|n| *n != 2) {
            return Err(invalid(
                "A terminal fork requires exactly two authored continuations",
            ));
        }
        if !self.root_systems.is_empty() && self.version < 5 {
            return Err(invalid("Root systems require source5"));
        }
        if self.root_systems.len() > 16 {
            return Err(invalid("At most16 root crowns"));
        }
        let mut stems = BTreeSet::new();
        for system in &self.root_systems {
            system.settings.validate()?;
            if system.settings.buttress.is_some() && self.version < 6 {
                return Err(invalid("Buttress sections require source6"));
            }
            if !stems.insert(&system.stem)
                || !self.organs.iter().any(|o| {
                    o.id == system.stem
                        && o.parent.is_none()
                        && matches!(o.shape, Shape::Axis { .. })
                })
            {
                return Err(invalid("Invalid or duplicate root stem"));
            }
            let n = self
                .organs
                .iter()
                .filter(|o| {
                    o.parent.as_deref() == Some(&system.stem) && o.connection == Connection::Basal
                })
                .count();
            if n != system.settings.count as usize {
                return Err(invalid("Root primary count differs from root system"));
            }
        }
        if !self.root_systems.is_empty() {
            let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
            for o in &self.organs {
                let root = if o.connection == Connection::Basal {
                    o.parent.as_deref()
                } else {
                    o.parent.as_deref().and_then(|p| owner.get(p).copied())
                };
                if let Some(stem) = root {
                    if !self
                        .root_systems
                        .iter()
                        .any(|r| r.stem == stem && r.contains(&o.id))
                        || !matches!(o.shape, Shape::Axis { .. })
                    {
                        return Err(invalid("Root namespace or axis ownership mismatch"));
                    }
                    owner.insert(&o.id, stem);
                } else if roots::system_for(self, &o.id).is_some() {
                    return Err(invalid("Reserved root ID has no basal root ancestor"));
                }
            }
        }
        for o in &self.organs {
            if o.connection == Connection::Basal
                && (self.version < 5
                    || o.insertion != 0.
                    || !matches!(o.shape, Shape::Axis { .. })
                    || !self
                        .root_systems
                        .iter()
                        .any(|s| o.parent.as_deref() == Some(&s.stem) && s.contains(&o.id)))
            {
                return Err(invalid(
                    "Basal roots require source5 root crown at insertion0",
                ));
            }
        }
        Ok(())
    }
}
impl Outline {
    fn validate(&self) -> Result<()> {
        let valid = match self {
            Self::Strip {
                base_power,
                tip_power,
            } => finite(&[*base_power, *tip_power]) && *base_power > 0. && *tip_power > 0.,
            Self::Needles {
                per_fascicle,
                spacing_m,
                start,
                angle_radians,
                spread_radians,
                droop,
                core,
            } => {
                (1..=8).contains(per_fascicle)
                    && finite(&[*spacing_m, *start, *angle_radians, *spread_radians, *droop, *core])
                    && (0. ..=1.).contains(core)
                    && (0.0005..=0.2).contains(spacing_m)
                    && (0. ..0.95).contains(start)
                    && (0.05..=1.5).contains(angle_radians)
                    && (0. ..=1.).contains(spread_radians)
                    && (-0.5..=0.5).contains(droop)
            }
            Self::Palmate {
                tips,
                spread,
                depth,
                rounding,
                valley_rounding,
                lengths,
            } => {
                (3..=32).contains(tips)
                    && finite(&[*spread, *depth, *rounding, *valley_rounding])
                    && *spread > 0.
                    && *spread < std::f64::consts::PI
                    && (0. ..0.995).contains(depth)
                    && *rounding >= 0.2
                    && *rounding <= 4.
                    && *valley_rounding > 1.
                    && *valley_rounding <= 4.
                    && lengths.len() == *tips as usize
                    && lengths
                        .iter()
                        .all(|x| x.is_finite() && *x >= 0.05 && *x <= 2.)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(invalid("Invalid botanical contour"))
        }
    }
}
impl Recipe {
    pub fn validate(&self) -> Result<()> {
        self.settings.contact.validate()?;
        if !self.settings.contact.is_default() && self.version < contact::RECIPE_VERSION {
            return Err(invalid("Custom contact response requires botanical recipe36"));
        }
        if let Some(binding) = &self.settings.phenology {
            if self.version < seasons::RECIPE_VERSION {return Err(invalid("Phenology requires recipe35"));}
            binding.validate()?;
        }
        if self.settings.cable_network.as_ref().is_some_and(|cfg| cfg.analytic_crown) && self.version < 31 {
            return Err(invalid("Analytic structural crowns require botanical recipe31"));
        }
        if let Some(individual) = &self.individual {
            if self.version < 30 || individual.seed != self.source.seed {
                return Err(invalid("Species individuals require recipe30 and a matching source seed"));
            }
            individual.profile.validate()?;
        }
        if let Some(details) = &self.wood_details {
            details.validate(self)?;
        }
        if let Some(plant) = &self.living {
            if self.version < 8
                || self.source.version < 8
                || plant.definition.prefix != self.prefix
                || !self.pruned.is_empty()
            {
                return Err(invalid(
                    "Living plants require matching recipe/source8 and semantic pruning",
                ));
            }
            plant.validate()?;
            if plant.recipe()?.source != self.source {
                return Err(invalid("Living source does not match its canonical state"));
            }
        }
        if self.version < 16 && !self.settings.shadows.is_default() {
            return Err(invalid("Botanical shadow settings require recipe16"));
        }
        self.source.validate()?;
        if self.settings.require_single_root {
            if self.version < 19 {
                return Err(invalid("Connected botanical structures require recipe19"));
            }
            if self
                .source
                .organs
                .iter()
                .filter(|o| o.parent.is_none())
                .count()
                != 1
            {
                return Err(invalid(
                    "This botanical structure requires exactly one root organ; connect its independent organs to their supports",
                ));
            }
        }
        if self.version < 4
            && self
                .source
                .organs
                .iter()
                .any(|o| o.connection == Connection::Fork)
        {
            return Err(invalid("Terminal forks require botanical recipe4"));
        }
        if self.version < 4 && self.settings.blade_samples != 12 {
            return Err(invalid("Blade resolution requires botanical recipe4"));
        }
        if self.version < 17 && self.settings.blade_columns != 4 {
            return Err(invalid("Transverse blade resolution requires recipe17"));
        }
        if self.version < 18 && self.settings.blade_columns > 16 {
            return Err(invalid(
                "More than16 transverse blade divisions require recipe18",
            ));
        }
        if self.version < 5 && !self.source.root_systems.is_empty() {
            return Err(invalid("Root systems require recipe5"));
        }
        if self.version < 6
            && self
                .source
                .root_systems
                .iter()
                .any(|r| r.settings.buttress.is_some())
        {
            return Err(invalid("Buttress sections require recipe6"));
        }
        if self.version < 7
            && self.source.version >= 7
            && self
                .source
                .root_systems
                .iter()
                .any(|r| r.settings.buttress.is_some())
        {
            return Err(invalid("Valley crowns require recipe7"));
        }
        let s = &self.settings;
        if let Some(layer) = &s.moss_layer {
            if self.version < 27 {
                return Err(invalid(
                    "Independent moss layers require botanical recipe27",
                ));
            }
            if layer.material.required_scene_version() >= crate::materials::stochastic::SCENE_VERSION && self.version < 28 {
                return Err(invalid("Stochastic botanical coatings require recipe28"));
            }
            if layer.edge_darkening>0. && self.version<29 {return Err(invalid("Intrinsic moss edge shading requires botanical recipe29"));}
            if layer.relief.is_some() && self.version < 32 { return Err(invalid("Geometric moss cushions require botanical recipe32")); }
            if layer.habitat.is_some() && self.version < 33 { return Err(invalid("Environmental moss placement requires botanical recipe33")); }
            if layer.world.is_some() && self.version < 34 {return Err(invalid("World moss preparation requires recipe34"));}
            layer.validate()?;
            if s.surface.as_ref().is_some_and(|p| p.moss.is_some()) {
                return Err(invalid(
                    "Choose the independent moss layer or legacy bark coating, not both",
                ));
            }
        }
        if let Some(network) = &s.cable_network {
            if self.version < 21 {
                return Err(invalid(
                    "Structural cable networks require botanical recipe21",
                ));
            }
            network.validate(&self.source)?;
        }
        if let Some(surface) = &s.surface {
            if self.version < 20 {
                return Err(invalid(
                    "Source-owned anatomical appearance requires botanical recipe20",
                ));
            }
            if surface.continuous_frames && self.version < 22 {
                return Err(invalid(
                    "Continuous surface frames require botanical recipe22",
                ));
            }
            if surface.moss.is_some() && self.version < 23 {
                return Err(invalid("Source moss requires botanical recipe23"));
            }
            if surface
                .moss
                .as_ref()
                .is_some_and(|m| m.leaflet_contrast > 0.)
                && self.version < 24
            {
                return Err(invalid(
                    "Moss microleaf pigment requires botanical recipe24",
                ));
            }
            if surface.moss.as_ref().is_some_and(|m| m.tufts.is_some()) && self.version < 25 {
                return Err(invalid("Moss tuft geometry requires botanical recipe25"));
            }
            if surface.moss.as_ref().is_some_and(|m| m.granules.is_some()) && self.version < 26 {
                return Err(invalid("Moss shaded granules require botanical recipe26"));
            }
            surface.validate(&self.source)?;
        }
        if self.source.version >= 9 && self.version < 9 {
            return Err(invalid("Frond growth source9 requires recipe9"));
        }
        if !s.frond_growth_variation.is_finite()
            || !(0. ..=1.).contains(&s.frond_growth_variation)
            || (s.frond_growth_variation != 0. && self.version < 9)
        {
            return Err(invalid(
                "Frond growth variation must be0..1 and requires recipe9",
            ));
        }
        if self.source.development.is_some() {
            if self.version < 3 {
                return Err(invalid("Development profiles require botanical recipe3"));
            }
            development::state(self)?;
        } else if s.age_years.is_some() {
            return Err(invalid(
                "Age in years requires a development profile in the source",
            ));
        }
        if !s.vigor.is_finite() || !(0.25..=2.).contains(&s.vigor) {
            return Err(invalid("Invalid botanical vigor"));
        }
        if let Some([shoot, blade, diameter]) = s.needle_model_m
            && (s.broadleaf.is_some()
                || !(0.03..=0.6).contains(&shoot)
                || !(0.005..=0.2).contains(&blade)
                || !(0.0004..=0.01).contains(&diameter)
                || blade > shoot
                || diameter > blade)
        {
            return Err(invalid("Invalid shared needle shoot dimensions"));
        }
        if let Some(model) = s.broadleaf {
            model.validate()?;
            if self.source.organs.iter().any(|o| matches!(o.shape, Shape::Blade { outline: Outline::Needles { .. }, .. })) {
                return Err(invalid("Broadleaf templates cannot replace needle shoots"));
            }
        }
        for pattern in [s.bark_pattern, s.leaf_pattern].into_iter().flatten() {
            pattern.validate()?;
        }
        if let Some(bark) = &s.bark_material {
            if s.surface.is_some() || s.bark_pattern.is_some() {
                return Err(invalid("Choose one bark material source"));
            }
            bark.validate()?;
        }
        if !(1..=VERSION).contains(&self.version)
            || !identifier(&self.prefix)
            || !finite(&[
                s.scale,
                s.crown_width,
                s.leaf_length,
                s.leaf_width,
                s.leaf_density,
            ])
            || [s.scale, s.crown_width, s.leaf_length, s.leaf_width]
                .iter()
                .any(|v| *v < 0.1 || *v > 5.)
            || !s.radius.is_finite()
            || s.radius <= 0.
            || !(0. ..=1.).contains(&s.leaf_density)
            || !(4..=64).contains(&s.axis_samples)
            || !(4..=32).contains(&s.blade_samples)
            || !(2..=64).contains(&s.blade_columns)
            || !(6..=16).contains(&s.sides)
            || s.position
                .iter()
                .any(|x| !x.is_finite() || x.abs() > 10000.)
            || s.bark_color
                .iter()
                .chain(&s.leaf_color)
                .any(|x| !x.is_finite() || !(0. ..=1.).contains(x))
            || self.edits.len() > MAX_ORGANS
            || self.pruned.len() > MAX_ORGANS
            || self.manual.len() > MAX_VERTICES
        {
            return Err(invalid("Invalid botanical recipe/settings/budget"));
        }
        let ids: BTreeSet<_> = self.source.organs.iter().map(|o| o.id.as_str()).collect();
        if self.pruned.iter().any(|v| !ids.contains(v.as_str())) {
            return Err(invalid("Unknown pruned botanical organ"));
        }
        let archived: BTreeSet<&str> = self
            .wood_details
            .iter()
            .flat_map(|d| d.scars.iter())
            .filter(|s| s.year <= wood_details::age(self))
            .flat_map(|s| s.removed_organs.iter().map(String::as_str))
            .collect();
        let woody_ids: BTreeSet<&str> = self
            .source
            .organs
            .iter()
            .filter(|o| matches!(o.shape, Shape::Axis { .. }))
            .map(|o| o.id.as_str())
            .collect();
        for (id, e) in &self.edits {
            let archived_edit = !ids.contains(id.as_str()) && archived.contains(id.as_str());
            let woody = woody_ids.contains(id.as_str()) || archived_edit;
            e.deformation.validate()?;
            if e.snap_to_parent
                && (self.version < 19
                    || e.offset != [0.; 3]
                    || !self
                        .source
                        .organs
                        .iter()
                        .any(|o| o.id == *id && o.parent.is_some()))
            {
                return Err(invalid(
                    "Pinned botanical bases require recipe19, an existing parent and zero translation offset",
                ));
            }
            if !e.radius_profile.is_empty()
                && (self.version < 19
                    || !woody
                    || e.wood_surface.is_some()
                    || e.wood_bundle.is_some()
                    || e.radius_profile.len() < 2
                    || e.radius_profile.len() > 32
                    || e.radius_profile[0][0] != 0.
                    || e.radius_profile.last().unwrap()[0] != 1.
                    || e.radius_profile
                        .iter()
                        .any(|k| !finite(k) || !(0. ..=1.).contains(&k[0]) || k[1] <= 0.)
                    || e.radius_profile.windows(2).any(|k| k[1][0] <= k[0][0]))
                {
                    return Err(invalid(
                        "Axis radius profiles require recipe19, 2..32 increasing positive keys spanning0..1, and no competing wood surface or cable volume",
                    ));
                }
            if let Some(surface) = &e.blade_surface {
                if self.version < 18 || woody {
                    return Err(invalid("Blade surface requires recipe18 and a blade organ"));
                }
                surface.validate()?;
            }
            if let Some(profile) = &e.wood_bundle {
                if self.version < profile.required_version() || !woody {
                    return Err(invalid(
                        "Cable anatomy requires its declared recipe version and a woody axis",
                    ));
                }
                profile.validate()?;
            }
            if let Some(flow) = e.junction_flow
                && (self.version < 13 || !woody || !flow.is_finite() || !(0. ..=1.).contains(&flow))
            {
                return Err(invalid(
                    "Woody junction flow requires recipe13 and strength0..1",
                ));
            }
            if let Some(level) = e.junction_refinement
                && (self.version < 11 || level > 3 || !woody)
            {
                return Err(invalid(
                    "Junction refinement requires recipe11, a woody axis and level0..3",
                ));
            }
            if let Some(surface) = &e.wood_surface {
                if self.version < 10 || self.living.is_some() || !woody {
                    return Err(invalid(
                        "Wood surface requires recipe10 and a nonliving woody axis",
                    ));
                }
                surface.validate()?;
            }
            if (!ids.contains(id.as_str()) && !archived_edit)
                || !finite(&e.offset)
                || !finite(&e.rotation)
                || !e.radius.is_finite()
                || e.radius <= 0.
                || [e.length, e.width]
                    .iter()
                    .any(|x| !x.is_finite() || *x < 0.1 || *x > 5.)
            {
                return Err(invalid("Invalid botanical organ adjustment"));
            }
        }
        if self.manual.iter().any(|(k, d)| k.len() > 800 || !finite(d)) {
            return Err(invalid("Invalid botanical material offsets"));
        }
        Ok(())
    }
    pub fn all_parts(&self) -> Vec<String> {
        let mut ids = self.parts().to_vec();
        if self.living.is_some() || self.settings.phenology.as_ref().is_some_and(|b|b.profile.flowering.is_some()) {
            ids.extend(
                ["flowers", "green_fruit", "ripe_fruit"].map(|p| format!("{}_{}", self.prefix, p)),
            );
        }
        if self.settings.moss_layer.is_some() {
            ids.push(format!("{}_moss_layer", self.prefix));
        }
        ids
    }
    pub fn parts(&self) -> [String; 2] {
        [
            format!("{}_wood", self.prefix),
            format!("{}_leaves", self.prefix),
        ]
    }
}

pub fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if scene.botany.is_empty() {
        return Ok(());
    }
    if scene.version < 108 || scene.botany.len() > 64 {
        return Err(invalid(
            "Botanical sources require scene108, at most64 recipes",
        ));
    }
    let mut owned = BTreeSet::new();
    for recipe in &scene.botany {
        recipe.validate()?;
        if recipe.individual.is_some() && scene.version < species::SCENE_VERSION {
            return Err(invalid("Species individuals require scene134"));
        }
        if recipe.settings.moss_layer.as_ref().is_some_and(|m| m.world.is_some()) && scene.version < moss_world::SCENE_VERSION {
            return Err(invalid("World moss preparation requires scene138"));
        }
        if recipe.settings.moss_layer.as_ref().is_some_and(|m| m.habitat.is_some()) && scene.version < moss_habitat::SCENE_VERSION {
            return Err(invalid("Environmental moss placement requires scene137"));
        }
        if recipe.settings.moss_layer.as_ref().is_some_and(|m| m.relief.is_some()) && scene.version < moss_layer::RELIEF_SCENE_VERSION {
            return Err(invalid("Geometric moss cushions require scene136"));
        }
        if recipe.settings.moss_layer.is_some() && scene.version < moss_layer::SCENE_VERSION {
            return Err(invalid("Independent moss layers require scene131"));
        }
        if recipe.settings.cable_network.as_ref().is_some_and(|cfg|cfg.analytic_crown)
            && scene.version < cable_network::ANALYTIC_CROWN_SCENE_VERSION {
            return Err(invalid("Analytic structural crowns require scene135"));
        }
        if recipe.settings.cable_network.is_some() && scene.version < cable_network::SCENE_VERSION {
            return Err(invalid("Structural cable networks require scene125"));
        }
        if let Some(moss) = recipe
            .settings
            .surface
            .as_ref()
            .and_then(|s| s.moss.as_ref())
            && scene.version < moss.required_scene_version()
        {
            return Err(invalid(
                "Source moss configuration requires a newer scene version",
            ));
        }
        if recipe
            .settings
            .surface
            .as_ref()
            .is_some_and(|s| s.continuous_frames)
            && scene.version < crate::materials::anatomy::FRAMED_SCENE_VERSION
        {
            return Err(invalid("Continuous surface frames require scene126"));
        }
        if recipe.settings.surface.is_some()
            && scene.version < crate::materials::anatomy::SCENE_VERSION
        {
            return Err(invalid("Anatomical surface sources require scene124"));
        }
        if recipe.living.is_some() && scene.version < LIVING_SCENE_VERSION {
            return Err(invalid("Living plants require scene121"));
        }
        if let Some(world)=recipe.settings.moss_layer.as_ref().and_then(|m|m.world.as_ref())
            && world.prepared.iter().any(|p|p.target.prefix!=recipe.prefix) {
                return Err(invalid("World moss preparation source prefix mismatch"));
            }
        for id in recipe.all_parts() {
            if !owned.insert(id.clone())
                || !scene.meshes.assets.iter().any(|a| a.id == id)
                || !scene
                    .meshes
                    .instances
                    .iter()
                    .any(|i| i.id == id && i.asset == id)
            {
                return Err(invalid("Botanical bake parts missing or overlapping"));
            }
            if scene.characters.iter().any(|b| b.parts.contains(&id)) {
                return Err(invalid("Botanical and character ownership overlap"));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub selected: Option<String>,
    pub organ: Option<String>,
    pub revision: Option<u64>,
    pub preview: Option<Recipe>,
    pub overlay: Option<meshes::Document>,
    pub basis: Option<(Option<Recipe>, meshes::Document)>,
    pub physics: Option<dynamics::Session>,
}

impl State {
    pub(crate) fn wind_demand(&self, revision: u64) -> Option<crate::wind::SampleDemand> {
        self.physics
            .as_ref()
            .filter(|_| self.revision == Some(revision))?
            .wind_demand()
    }
}
