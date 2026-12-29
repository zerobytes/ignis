//! Bounded native mesh authoring. Visual assets never imply physical/sensory geometry.
use crate::model::{Result, invalid};
use glam::{Mat4, Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};
mod attachments;
pub(crate) mod authoring;
pub(crate) mod publication;
#[path = "meshes_wind.rs"]
mod wind;
pub(crate) use wind::RigidPose;
use attachments::{Hierarchy, Prepared};
mod extraction;
pub mod preview;
pub use extraction::{ExtractionMode, Island, IslandTransform, Islands};

// Legacy per-operation modeling budgets; these are not scene/render quotas.
pub const MAX_VERTICES: usize = 16384;
pub const MAX_TRIANGLES: usize = 32768;
/// u8 joint indices address the entire 0..=255 domain; never truncate a rig.
pub const MAX_BONES: usize = 256;
pub const MAX_INFLUENCES: usize = 16;
pub mod character;
pub const MAX_CLIPS: usize = 64;
pub const MAX_KEYS: usize = 131_072;
pub const MAX_TICK: u32 = 36000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default, skip_serializing_if = "crate::mesh_objects::is_empty")]
    pub objects: Arc<Vec<crate::mesh_objects::Object>>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub instances: Vec<Instance>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_coordinates: Option<Vec<[f32; 3]>>,
    /// Intrinsic0..1 transition from a coating edge to its interior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_edge: Option<Vec<f32>>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub id: String,
    pub geometry: Arc<Geometry>,
    #[serde(default)]
    pub shading: Shading,
    #[serde(default)]
    pub material: crate::materials::Material,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<Arc<Rig>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<Arc<Clip>>,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Shading {
    #[default]
    Flat,
    /// Area-weighted posed normals, shared only by authored vertex index.
    Smooth,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bone {
    pub name: String,
    pub parent: Option<u8>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weight {
    pub joints: [u8; 4],
    pub weights: [f32; 4],
    /// Keep the compact legacy four channels; allocate overflow only when needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Box<[Influence]>>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Influence {
    pub joint: u8,
    pub weight: f32,
}
impl Weight {
    pub fn influences(&self) -> impl Iterator<Item = (u8, f32)> + '_ {
        self.joints
            .iter()
            .copied()
            .zip(self.weights.iter().copied())
            .chain(
                self.extra
                    .iter()
                    .flat_map(|v| v.iter().map(|v| (v.joint, v.weight))),
            )
    }
    /// Preserve every positive influence; reject invalid totals or excess channels.
    pub fn from_sums(sums: &[f64; MAX_BONES]) -> Result<Self> {
        if sums.iter().any(|v| !v.is_finite() || *v < 0.)
            || (sums.iter().sum::<f64>() - 1.).abs() > 0.0001
        {
            return Err(invalid(
                "Skin influence sums must be finite, nonnegative and total1",
            ));
        }
        let mut out = Self {
            joints: [0; 4],
            weights: [0.; 4],
            extra: None,
        };
        let mut extra = Vec::new();
        let mut count = 0;
        for (joint, &weight) in sums.iter().enumerate() {
            if weight > 0. {
                if count == MAX_INFLUENCES {
                    return Err(invalid(
                        "Skin transfer exceeds16 influences; explicit reduction required",
                    ));
                }
                if count < 4 {
                    out.joints[count] = joint as u8;
                    out.weights[count] = weight as f32;
                } else {
                    extra.push(Influence {
                        joint: joint as u8,
                        weight: weight as f32,
                    });
                }
                count += 1;
            }
        }
        if !extra.is_empty() {
            out.extra = Some(extra.into_boxed_slice());
        }
        Ok(out)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub weights: Vec<Weight>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    pub tick: u32,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub bone: u8,
    pub keys: Vec<Keyframe>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: String,
    pub duration_ticks: u32,
    pub tracks: Vec<Track>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Playback {
    pub clip: String,
    pub offset_ticks: u32,
    pub looping: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub id: String,
    pub asset: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
    pub color: [f32; 3],
    #[serde(default)]
    pub playback: Option<Playback>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub parent: String,
    /// None follows the instance origin; Some follows an asset-space posed bone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bone: Option<String>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    Draw,
    Grab,
    Smooth,
    Flatten,
    Pinch,
    Crease,
    Scrape,
    Fill,
    Relax,
}
impl BrushKind {
    pub const ALL: [Self; 9] = [
        Self::Draw,
        Self::Grab,
        Self::Smooth,
        Self::Flatten,
        Self::Pinch,
        Self::Crease,
        Self::Scrape,
        Self::Fill,
        Self::Relax,
    ];
    pub fn frozen_surface(self) -> bool {
        !matches!(self, Self::Grab | Self::Smooth)
    }
    pub fn invertible(self) -> bool {
        matches!(
            self,
            Self::Draw | Self::Grab | Self::Pinch | Self::Crease | Self::Scrape | Self::Fill
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub kind: BrushKind,
    pub centers: Vec<[f32; 3]>,
    pub radius: f32,
    /// Metres per sample for draw/grab; blend factor [0,1] for smooth.
    pub strength: f32,
    /// Local displacement direction for grab, normalized on use.
    pub direction: [f32; 3],
}
impl Stroke {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.centers.is_empty()
            || self.centers.len() > 128
            || !self.radius.is_finite()
            || !(0.001..=100.).contains(&self.radius)
            || !self.strength.is_finite()
            || !(-1.0..=1.0).contains(&self.strength)
            || (!self.kind.invertible() && self.strength < 0.)
        {
            return Err(invalid(
                "Stroke requires1..128 samples, radius0.001..100 and strength[-1,1]; non-invertible brushes require nonnegative strength",
            ));
        }
        finite(&self.direction)?;
        for c in &self.centers {
            finite(c)?;
        }
        let direction = Vec3::from(self.direction).normalize_or_zero();
        if self.kind == BrushKind::Grab && direction == Vec3::ZERO {
            return Err(invalid("Grab requires a nonzero direction"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    PutObject {
        object: crate::mesh_objects::Object,
    },
    RemoveObject {
        id: String,
    },
    AssignObject {
        instance: String,
        object: Option<String>,
    },
    ModelSelection {
        asset: String,
        reference: crate::mesh_topology::Reference,
        operation: crate::mesh_modeling::Operation,
    },
    TransformVertices {
        asset: String,
        reference: crate::mesh_topology::Reference,
        vertices: Vec<u32>,
        transform: IslandTransform,
    },
    TransformIslands {
        asset: String,
        reference: crate::mesh_topology::Reference,
        islands: Vec<u32>,
        transform: IslandTransform,
    },
    SmoothRegion {
        asset: String,
        reference: crate::mesh_topology::Reference,
        vertices: Vec<u32>,
        anchors: Vec<u32>,
        options: crate::mesh_surface::Options,
    },
    RemoveFaces {
        asset: String,
        reference: crate::mesh_topology::Reference,
        faces: Vec<u32>,
    },
    BridgeBoundaryLoops {
        asset: String,
        reference: crate::mesh_topology::Reference,
        loops: [Vec<u32>; 2],
        spans: u8,
        handles: [f32; 2],
    },
    CopyMaterialCoordinates {
        asset: String,
        source: String,
        #[serde(default)]
        per_island: bool,
    },
    FitMaterialCoordinates {
        asset: String,
        #[serde(default)]
        per_island: bool,
        bounds: [[f32; 3]; 2],
    },
    ExtractIslands {
        asset: String,
        id: String,
        reference: crate::mesh_topology::Reference,
        islands: Vec<u32>,
        #[serde(default)]
        mode: ExtractionMode,
    },
    SetMaterialCoordinates {
        asset: String,
        coordinates: Option<Vec<[f32; 3]>>,
    },
    SetMaterial {
        asset: String,
        material: crate::materials::Material,
    },
    SetShading {
        asset: String,
        shading: Shading,
    },
    Subdivide {
        asset: String,
        reference: crate::mesh_topology::Reference,
        /// None refines the entire asset; explicit components split incident edges.
        components: Option<crate::mesh_topology::Components>,
    },
    PutAsset {
        asset: Asset,
    },
    Panel {
        id: String,
        dimensions: [f32; 3],
        #[serde(default)]
        openings: Vec<crate::mesh_panel::Opening>,
    },
    Grid {
        id: String,
        segments: u16,
        size: f32,
    },
    Sweep {
        id: String,
        sweeps: Vec<crate::mesh_sweep::Sweep>,
        #[serde(default)]
        append: bool,
    },
    ChamferBoxes {
        id: String,
        boxes: Vec<crate::mesh_chamfer_boxes::BoxSpec>,
        #[serde(default)]
        append: bool,
    },
    RemoveAsset {
        id: String,
    },
    Sculpt {
        asset: String,
        stroke: Stroke,
    },
    /// Interactive Draw uses relative strength/envelope; Grab limits safe travel.
    /// Optional detail consumes available budget without rejecting the stroke.
    SculptStroke {
        asset: String,
        reference: crate::mesh_topology::Reference,
        stroke: Stroke,
        adaptive_detail: bool,
        #[serde(default)]
        detail: crate::mesh_tools::SculptDetail,
    },
    SculptDetailed {
        asset: String,
        reference: crate::mesh_topology::Reference,
        stroke: Stroke,
        max_edge: f32,
    },
    SetRig {
        asset: String,
        rig: Option<Arc<Rig>>,
    },
    RetargetClip {
        asset: String,
        source: String,
        clip: String,
        output: String,
        mappings: Vec<crate::retarget::Mapping>,
    },
    PutClip {
        asset: String,
        clip: Arc<Clip>,
    },
    RemoveClip {
        asset: String,
        clip: String,
    },
    PutInstance {
        instance: Instance,
    },
    RemoveInstance {
        id: String,
    },
}
impl Edit {
    pub(crate) fn component_reference(&self) -> Option<(&str, &crate::mesh_topology::Reference)> {
        match self {
            Self::SculptStroke {
                asset, reference, ..
            }
            | Self::SculptDetailed {
                asset, reference, ..
            }
            | Self::ModelSelection {
                asset, reference, ..
            }
            | Self::TransformVertices {
                asset, reference, ..
            }
            | Self::TransformIslands {
                asset, reference, ..
            }
            | Self::SmoothRegion {
                asset, reference, ..
            } => Some((asset, reference)),
            Self::RemoveFaces {
                asset, reference, ..
            }
            | Self::BridgeBoundaryLoops {
                asset, reference, ..
            }
            | Self::Subdivide {
                asset, reference, ..
            }
            | Self::ExtractIslands {
                asset, reference, ..
            } => Some((asset, reference)),
            _ => None,
        }
    }
    pub(crate) fn authored_material(&self) -> Option<&crate::materials::Material> {
        match self {
            Self::SetMaterial { material, .. } => Some(material),
            Self::PutAsset { asset } => Some(&asset.material),
            _ => None,
        }
    }

    pub(crate) fn changed_assets(&self) -> [Option<&str>; 2] {
        let changed: Option<&str> = match self {
            Self::ExtractIslands {
                asset, id, mode, ..
            } => return [(*mode == ExtractionMode::Move).then_some(asset), Some(id)],
            Self::PutAsset { asset } => Some(&asset.id),
            Self::Panel { id, .. }
            | Self::Grid { id, .. }
            | Self::Sweep { id, .. }
            | Self::ChamferBoxes { id, .. }
            | Self::RemoveAsset { id } => Some(id),
            Self::SculptStroke { asset, .. }
            | Self::SculptDetailed { asset, .. }
            | Self::ModelSelection { asset, .. }
            | Self::TransformVertices { asset, .. }
            | Self::TransformIslands { asset, .. }
            | Self::RemoveFaces { asset, .. }
            | Self::SmoothRegion { asset, .. }
            | Self::BridgeBoundaryLoops { asset, .. }
            | Self::CopyMaterialCoordinates { asset, .. }
            | Self::FitMaterialCoordinates { asset, .. }
            | Self::Subdivide { asset, .. }
            | Self::SetShading { asset, .. }
            | Self::SetMaterial { asset, .. }
            | Self::SetMaterialCoordinates { asset, .. }
            | Self::Sculpt { asset, .. }
            | Self::SetRig { asset, .. }
            | Self::RetargetClip { asset, .. }
            | Self::PutClip { asset, .. }
            | Self::RemoveClip { asset, .. } => Some(asset),
            Self::PutInstance { .. }
            | Self::RemoveInstance { .. }
            | Self::PutObject { .. }
            | Self::RemoveObject { .. }
            | Self::AssignObject { .. } => None,
        };
        [changed, None]
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    pub instance: String,
    pub clip_tick: Option<u32>,
    /// World-space posed vertices; bone matrices below are asset-space globals.
    pub positions: Vec<[f32; 3]>,
    pub joints: Vec<[[f32; 4]; 4]>,
    pub world_transform: [[f32; 4]; 4],
}
fn id(s: &str) -> Result<()> {
    if s.is_empty()
        || s.len() > 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(invalid(
            "Mesh identifiers require 1..64 ASCII letters/digits/_/-",
        ));
    }
    Ok(())
}
fn finite(p: &[f32]) -> Result<()> {
    if p.iter().any(|v| !v.is_finite() || v.abs() > 10000.) {
        return Err(invalid("Mesh coordinates must be finite within +/-10000"));
    }
    Ok(())
}
fn quaternion(q: [f32; 4]) -> Result<()> {
    finite(&q)?;
    if (Quat::from_array(q).length_squared() - 1.).abs() > 0.0001 {
        return Err(invalid("Mesh rotations must be unit XYZW quaternions"));
    }
    Ok(())
}
fn transform(t: [f32; 3], r: [f32; 4]) -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_array(r).normalize(), Vec3::from(t))
}
impl Geometry {
    pub fn validate(&self) -> Result<()> {
        if let Some(edge) = &self.material_edge
            && (edge.len() != self.positions.len() || edge.iter().any(|v| !v.is_finite() || !(0. ..=1.).contains(v))) {
            return Err(invalid("Material edge weights require one finite0..1 value per vertex"));
        }
        if let Some(coordinates) = &self.material_coordinates {
            if coordinates.len() != self.positions.len() {
                return Err(invalid(
                    "Material coordinates require one entry per mesh vertex",
                ));
            }
            for p in coordinates {
                finite(p)?;
            }
        }
        if self.positions.len() < 3 || self.triangles.is_empty() {
            return Err(invalid("Mesh requires at least3 vertices and1 triangle"));
        }
        if self.positions.len() > u32::MAX as usize || self.triangles.len() > u32::MAX as usize {
            return Err(invalid("Mesh indices exceed the u32 geometry format"));
        }
        for p in &self.positions {
            finite(p)?;
        }
        for &[a, b, c] in &self.triangles {
            let n = self.positions.len() as u32;
            if a >= n || b >= n || c >= n || a == b || a == c || b == c {
                return Err(invalid("Mesh triangle has invalid/repeated vertex indices"));
            }
            let [a, b, c] = [a, b, c].map(|i| Vec3::from(self.positions[i as usize]));
            if (b - a).cross(c - a).length_squared() <= 0. {
                return Err(invalid("Mesh triangles must have nonzero area"));
            }
        }
        Ok(())
    }
    pub fn grid(segments: u16, size: f32) -> Result<Self> {
        if !(1..=63).contains(&segments) || !size.is_finite() || !(0.01..=100.).contains(&size) {
            return Err(invalid(
                "Grid requires segments1..63 and size0.01..100 metres",
            ));
        }
        let n = segments as u32;
        let mut positions = Vec::with_capacity(((n + 1) * (n + 1)) as usize);
        let mut triangles = Vec::with_capacity((n * n * 2) as usize);
        for z in 0..=n {
            for x in 0..=n {
                positions.push([
                    (x as f32 / n as f32 - 0.5) * size,
                    0.,
                    (z as f32 / n as f32 - 0.5) * size,
                ]);
            }
        }
        for z in 0..n {
            for x in 0..n {
                let a = z * (n + 1) + x;
                triangles.extend([[a, a + n + 1, a + 1], [a + 1, a + n + 1, a + n + 2]]);
            }
        }
        let g = Self {
            material_edge: None, material_coordinates: None,
            positions,
            triangles,
        };
        g.validate()?;
        Ok(g)
    }
    pub(crate) fn sculpt(&mut self, s: &Stroke) -> Result<()> {
        s.validate()?;
        let direction = Vec3::from(s.direction).normalize_or_zero();
        if !matches!(
            s.kind,
            BrushKind::Draw | BrushKind::Grab | BrushKind::Smooth
        ) {
            return crate::mesh_sculpt_shapes::apply(self, s);
        }
        if s.kind == BrushKind::Draw {
            return crate::mesh_sculpt_shapes::draw(self, s);
        }
        // Grab must not publish a folded patch. Keep its original positions for
        // atomic rejection; Smooth retains its existing sampling behavior.
        let original = (s.kind == BrushKind::Grab).then(|| self.positions.clone());
        // Each sample reads a frozen predecessor. Work is O(samples*(vertices+triangles)).
        let mut vectors = vec![Vec3::ZERO; self.positions.len()];
        let mut counts = vec![0u32; self.positions.len()];
        for center in &s.centers {
            vectors[..self.positions.len()].fill(Vec3::ZERO);
            counts[..self.positions.len()].fill(0);
            if s.kind != BrushKind::Grab {
                for &[a, b, c] in &self.triangles {
                    let [ia, ib, ic] = [a as usize, b as usize, c as usize];
                    let [a, b, c] = [ia, ib, ic].map(|i| Vec3::from(self.positions[i]));
                    if s.kind == BrushKind::Draw {
                        let normal = (b - a).cross(c - a);
                        for i in [ia, ib, ic] {
                            vectors[i] += normal;
                        }
                    } else {
                        for (i, sum) in [(ia, b + c), (ib, a + c), (ic, a + b)] {
                            vectors[i] += sum;
                            counts[i] += 2;
                        }
                    }
                }
            }
            for (i, p) in self.positions.iter_mut().enumerate() {
                let point = Vec3::from(*p);
                let d = point.distance(Vec3::from(*center)) / s.radius;
                if d >= 1. {
                    continue;
                }
                let falloff = (1. - d * d).powi(2);
                let delta = match s.kind {
                    BrushKind::Grab => direction,
                    BrushKind::Draw => vectors[i].normalize_or_zero(),
                    BrushKind::Smooth if counts[i] > 0 => vectors[i] / counts[i] as f32 - point,
                    BrushKind::Smooth => Vec3::ZERO,
                    _ => unreachable!("shaping brushes handled above"),
                };
                *p = (point + delta * (s.strength * falloff)).to_array();
            }
        }
        if let Some(original) = original {
            let result = crate::mesh_sculpt_shapes::check_orientation(
                &self.triangles,
                &original,
                &self.positions,
            )
            .and_then(|()| self.validate());
            if result.is_err() {
                self.positions = original;
            }
            result
        } else {
            self.validate()
        }
    }
}
impl Rig {
    fn validate(&self, vertices: usize) -> Result<()> {
        if self.bones.is_empty() || self.bones.len() > MAX_BONES || self.weights.len() != vertices {
            return Err(invalid(
                "Rig requires1..256 bones and one weight record per vertex (up to16 influences)",
            ));
        }
        let mut names = BTreeSet::new();
        for (i, b) in self.bones.iter().enumerate() {
            id(&b.name)?;
            if !names.insert(&b.name) || b.parent.is_some_and(|p| p as usize >= i) {
                return Err(invalid(
                    "Rig names must be unique; each parent must precede its child",
                ));
            }
            finite(&b.translation)?;
            quaternion(b.rotation)?;
        }
        for w in &self.weights {
            if w.extra
                .as_ref()
                .is_some_and(|v| v.is_empty() || v.len() > MAX_INFLUENCES - 4)
                || w.influences().any(|(j, v)| {
                    !v.is_finite() || !(0.0..=1.0).contains(&v) || j as usize >= self.bones.len()
                })
                || (w.influences().map(|(_, v)| v).sum::<f32>() - 1.).abs() > 0.0001
            {
                return Err(invalid(
                    "Rig weights require valid joints, nonnegative finite values summing to1",
                ));
            }
            let mut seen = [false; MAX_BONES];
            for (joint, weight) in w.influences() {
                if weight > 0. {
                    if seen[joint as usize] {
                        return Err(invalid("Duplicate nonzero joint influence"));
                    }
                    seen[joint as usize] = true;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn bind_globals(&self) -> [Mat4; MAX_BONES] {
        let mut out = [Mat4::IDENTITY; MAX_BONES];
        for (i, b) in self.bones.iter().enumerate() {
            let local = transform(b.translation, b.rotation);
            out[i] = b.parent.map_or(local, |p| out[p as usize] * local);
        }
        out
    }
}
impl Clip {
    fn validate(&self, rig: &Rig) -> Result<()> {
        id(&self.id)?;
        if !(1..=MAX_TICK).contains(&self.duration_ticks)
            || self.tracks.is_empty()
            || self.tracks.len() > rig.bones.len()
        {
            return Err(invalid(
                "Clip requires1..36000 duration ticks and nonempty tracks within rig size",
            ));
        }
        let mut bones = BTreeSet::new();
        let mut count = 0;
        for t in &self.tracks {
            count += t.keys.len();
            if t.bone as usize >= rig.bones.len()
                || !bones.insert(t.bone)
                || t.keys.is_empty()
                || count > MAX_KEYS
            {
                return Err(invalid(
                    "Clip tracks require unique valid bones and1..131072 total keys",
                ));
            }
            let mut previous = None;
            for k in &t.keys {
                if k.tick > self.duration_ticks || previous.is_some_and(|p| k.tick <= p) {
                    return Err(invalid(
                        "Keys must have strictly increasing ticks within clip duration",
                    ));
                }
                finite(&k.translation)?;
                quaternion(k.rotation)?;
                previous = Some(k.tick);
            }
        }
        Ok(())
    }
}
impl Asset {
    pub(crate) fn adaptation(&self) -> Option<crate::materials::adaptive::ProjectionKey> {
        let r = &self.material.procedural.as_ref()?.recipe;
        Some((
            r.adaptive?,
            std::array::from_fn(|i| r.coatings.get(i).map(|c| c.rule)),
            r.fields.clone(),
        ))
    }

    /// Project directly from the undeformed mesh without erasing a separate
    /// chart. Switching back to an authored material restores its coordinates.
    pub(crate) fn projects_mesh(&self) -> bool {
        self.material.procedural.as_ref().is_some_and(|p|
            p.recipe.mapping == crate::materials::recipe::Mapping::Mesh)
    }

    pub(crate) fn material_positions(&self) -> &[[f32; 3]] {
        if !self.projects_mesh() && let Some(rest) = &self.geometry.material_coordinates {
            return rest;
        }
        &self.geometry.positions
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.material.validate()?;
        id(&self.id)?;
        self.geometry.validate()?;
        if let Some(graph)=self.material.procedural.as_ref().and_then(|p|p.recipe.fields.as_ref()){
            graph.check_mesh(&self.geometry)?;
        }
        if self.material.procedural.as_ref().is_some_and(|p|p.recipe.edge_darkening>0.) && self.geometry.material_edge.is_none() {
            return Err(invalid("Edge shading requires the source coating's intrinsic edge weights; regenerate its geometry"));
        }
        if self.geometry.material_edge.is_some() && self.material.detail.is_some() {
            return Err(invalid("Coating edge weights cannot be used as legacy detail projection weights"));
        }
        if let Some(r) = &self.rig {
            r.validate(self.geometry.positions.len())?;
        }
        if self.clips.len() > MAX_CLIPS || (!self.clips.is_empty() && self.rig.is_none()) {
            return Err(invalid("Clips require a rig; maximum 64 clips"));
        }
        let mut ids = BTreeSet::new();
        for c in &self.clips {
            if !ids.insert(&c.id) {
                return Err(invalid("Duplicate clip ID"));
            }
            c.validate(self.rig.as_ref().expect("rig checked"))?;
        }
        Ok(())
    }
}
impl Document {
    /// Preflight the index format before allocating replacement vertices/weights.
    pub(crate) fn check_replacement_counts(
        &self,
        id: &str,
        vertices: usize,
        triangles: usize,
    ) -> Result<()> {
        let _ = id;
        if vertices > u32::MAX as usize || triangles > u32::MAX as usize {
            return Err(invalid("Mesh indices exceed the u32 geometry format"));
        }
        Ok(())
    }
    pub(crate) fn exceeds_legacy_limits(&self) -> bool {
        self.assets.len() > 16
            || self.instances.len() > 32
            || self
                .assets
                .iter()
                .any(|a| a.geometry.positions.len() > 16384 || a.geometry.triangles.len() > 32768)
            || self
                .assets
                .iter()
                .map(|a| a.geometry.positions.len())
                .sum::<usize>()
                > 32768
            || self
                .assets
                .iter()
                .map(|a| a.geometry.triangles.len())
                .sum::<usize>()
                > 65536
            || self
                .instances
                .iter()
                .filter_map(|i| self.assets.iter().find(|a| a.id == i.asset))
                .map(|a| a.geometry.triangles.len())
                .sum::<usize>()
                > 131072
    }
    pub fn is_empty(&self) -> bool {
        self.assets.is_empty() && self.instances.is_empty() && self.objects.is_empty()
    }
    pub fn validate(&self) -> Result<()> {
        if self.assets.len() >= u32::MAX as usize {
            return Err(invalid("Material indices exceed the u32 GPU format"));
        }
        let mut ids = BTreeSet::new();
        let (mut keys, mut clips) = (0, 0);
        for a in &self.assets {
            if !ids.insert(&a.id) {
                return Err(invalid("Duplicate mesh asset ID"));
            }
            a.validate()?;
            clips += a.clips.len();
            keys += a
                .clips
                .iter()
                .flat_map(|c| &c.tracks)
                .map(|t| t.keys.len())
                .sum::<usize>();
        }
        if clips > MAX_CLIPS || keys > MAX_KEYS {
            return Err(invalid(
                "Mesh document exceeds vertex/triangle/clip/key budget",
            ));
        }
        ids.clear();
        for i in &self.instances {
            id(&i.id)?;
            if !ids.insert(&i.id) {
                return Err(invalid("Duplicate mesh instance ID"));
            }
            let a = self.asset(&i.asset)?;
            finite(&i.position)?;
            quaternion(i.rotation)?;
            if !i.scale.is_finite()
                || !(0.001..=100.).contains(&i.scale)
                || i.color
                    .iter()
                    .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            {
                return Err(invalid(
                    "Instance requires positive uniform scale0.001..100 and linear RGB[0,1]",
                ));
            }
            if let Some(p) = &i.playback
                && (p.offset_ticks > MAX_TICK || !a.clips.iter().any(|c| c.id == p.clip))
            {
                return Err(invalid(
                    "Playback requires an existing clip and offset<=36000",
                ));
            }
        }
        Hierarchy::new(self)?;
        crate::mesh_objects::validate(self)?;
        Ok(())
    }
    pub fn asset(&self, name: &str) -> Result<&Asset> {
        self.assets
            .iter()
            .find(|a| a.id == name)
            .ok_or_else(|| invalid(format!("Mesh asset {name} not found")))
    }
    fn asset_mut(&mut self, name: &str) -> Result<&mut Asset> {
        self.assets
            .iter_mut()
            .find(|a| a.id == name)
            .ok_or_else(|| invalid(format!("Mesh asset {name} not found")))
    }
    pub(crate) fn model_selection(
        &mut self,
        asset: &str,
        operation: &crate::mesh_modeling::Operation,
    ) -> Result<crate::mesh_modeling::Report> {
        let source = self.asset(asset)?;
        let (source_v, source_t) = (
            source.geometry.positions.len(),
            source.geometry.triangles.len(),
        );
        self.check_replacement_counts(asset, source_v, source_t)?;
        let bound = |mut lo: usize, mut hi: usize, vertices: bool| {
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                let (v, t) = if vertices {
                    (mid, source_t)
                } else {
                    (source_v, mid)
                };
                if self.check_replacement_counts(asset, v, t).is_ok() {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            lo
        };
        let limits = crate::mesh_modeling::Limits {
            vertices: bound(source_v, MAX_VERTICES, true),
            triangles: bound(source_t, MAX_TRIANGLES, false),
        };
        let result = crate::mesh_modeling::evaluate_limited(source, operation, limits)?;
        self.check_replacement_counts(asset, result.report.vertices, result.report.triangles)?;
        *self.asset_mut(asset)? = result.asset;
        Ok(result.report)
    }
    /// Mutates only the engine's staged document. The engine validates the whole transaction before publishing.
    pub(crate) fn apply(&mut self, edit: Edit) -> Result<()> {
        match edit {
            Edit::ModelSelection {
                asset, operation, ..
            } => {
                self.model_selection(&asset, &operation)?;
            }
            Edit::TransformVertices {
                asset,
                vertices,
                transform,
                ..
            } => self.transform_vertices(&asset, &vertices, &transform)?,
            Edit::TransformIslands {
                asset,
                islands,
                transform,
                ..
            } => {
                self.transform_islands(&asset, &islands, &transform)?;
            }
            Edit::RemoveFaces { asset, faces, .. } => {
                let result = crate::mesh_bridge::remove_faces(self.asset(&asset)?, &faces)?;
                *self.asset_mut(&asset)? = result;
            }
            Edit::BridgeBoundaryLoops {
                asset,
                loops,
                spans,
                handles,
                ..
            } => {
                let source = self.asset(&asset)?;
                let (v, t) = crate::mesh_bridge::counts(source, &loops, spans)?;
                self.check_replacement_counts(&asset, v, t)?;
                let result =
                    crate::mesh_bridge::bridge(self.asset(&asset)?, &loops, spans, handles)?;
                *self.asset_mut(&asset)? = result;
            }
            Edit::CopyMaterialCoordinates {
                asset,
                source,
                per_island,
            } => self.copy_material_coordinates(&asset, &source, per_island)?,
            Edit::FitMaterialCoordinates {
                asset,
                per_island,
                bounds,
            } => self.fit_material_coordinates(&asset, per_island, bounds)?,
            Edit::ExtractIslands {
                asset,
                id,
                islands,
                mode,
                ..
            } => self.extract(&asset, &id, &islands, mode)?,
            Edit::SetMaterialCoordinates { asset, coordinates } => {
                Arc::make_mut(&mut self.asset_mut(&asset)?.geometry).material_coordinates =
                    coordinates;
            }
            Edit::SetMaterial { asset, material } => self.asset_mut(&asset)?.material = material,
            Edit::SetShading { asset, shading } => self.asset_mut(&asset)?.shading = shading,
            Edit::Subdivide {
                asset, components, ..
            } => {
                let source = self.asset(&asset)?;
                let plan = crate::mesh_topology::Plan::new(&source.geometry, components.as_ref())?;
                self.check_replacement_counts(&asset, plan.vertex_count(), plan.triangles().len())?;
                let subdivided = plan.asset(source)?;
                *self.asset_mut(&asset)? = subdivided;
            }
            Edit::PutAsset { asset } => {
                asset.validate()?;
                if let Some(a) = self.assets.iter_mut().find(|a| a.id == asset.id) {
                    *a = asset;
                } else {
                    self.assets.push(asset);
                }
            }
            Edit::Panel {
                id,
                dimensions,
                openings,
            } => self.apply(Edit::PutAsset {
                asset: Asset {
                    id,
                    geometry: Arc::new(crate::mesh_panel::build(dimensions, &openings)?),
                    shading: Shading::Flat,
                    material: Default::default(),
                    rig: None,
                    clips: vec![],
                },
            })?,
            Edit::Grid { id, segments, size } => self.apply(Edit::PutAsset {
                asset: Asset {
                    id,
                    geometry: Arc::new(Geometry::grid(segments, size)?),
                    shading: Shading::Flat,
                    material: Default::default(),
                    rig: None,
                    clips: vec![],
                },
            })?,
            Edit::Sweep { id, sweeps, append } => {
                let plan = crate::mesh_sweep::Plan::new(&sweeps)?;
                let source = if append { Some(self.asset(&id)?) } else { None };
                if source.is_some_and(|a| a.rig.is_some() || !a.clips.is_empty()) {
                    return Err(invalid(
                        "Sweep append requires an unrigged asset; author new skin explicitly",
                    ));
                }
                let previous_vertices = source.map_or(0, |a| a.geometry.positions.len());
                let previous_triangles = source.map_or(0, |a| a.geometry.triangles.len());
                self.check_replacement_counts(
                    &id,
                    previous_vertices + plan.vertices,
                    previous_triangles + plan.triangles,
                )?;
                let asset = if let Some(source) = source {
                    Asset {
                        geometry: Arc::new(plan.append_to((*source.geometry).clone())?),
                        ..source.clone()
                    }
                } else {
                    Asset {
                        id,
                        geometry: Arc::new(plan.generate()?),
                        shading: Shading::Flat,
                        material: Default::default(),
                        rig: None,
                        clips: vec![],
                    }
                };
                self.apply(Edit::PutAsset { asset })?;
            }
            Edit::ChamferBoxes { id, boxes, append } => {
                let plan = crate::mesh_chamfer_boxes::Plan::new(&boxes)?;
                let source = if append { Some(self.asset(&id)?) } else { None };
                if source.is_some_and(|a| a.rig.is_some() || !a.clips.is_empty()) {
                    return Err(invalid("Chamfer boxes append requires an unrigged asset"));
                }
                self.check_replacement_counts(
                    &id,
                    source.map_or(0, |a| a.geometry.positions.len()) + plan.vertices,
                    source.map_or(0, |a| a.geometry.triangles.len()) + plan.triangles,
                )?;
                let asset = if let Some(source) = source {
                    Asset {
                        geometry: Arc::new(plan.append_to((*source.geometry).clone())?),
                        ..source.clone()
                    }
                } else {
                    Asset {
                        id,
                        geometry: Arc::new(plan.generate()?),
                        shading: Shading::Flat,
                        material: Default::default(),
                        rig: None,
                        clips: vec![],
                    }
                };
                self.apply(Edit::PutAsset { asset })?;
            }
            Edit::RemoveAsset { id } => {
                let index = self
                    .assets
                    .iter()
                    .position(|a| a.id == id)
                    .ok_or_else(|| invalid("Mesh asset not found"))?;
                self.assets.remove(index);
            }
            Edit::SculptStroke {
                asset,
                stroke,
                adaptive_detail,
                detail,
                ..
            } => {
                let (result, _) = crate::mesh_sculpt_shapes::interactive(
                    self.asset(&asset)?,
                    &stroke,
                    adaptive_detail,
                    detail,
                    |v, t| self.check_replacement_counts(&asset, v, t),
                )?;
                *self.asset_mut(&asset)? = result;
            }
            Edit::SculptDetailed {
                asset,
                stroke,
                max_edge,
                ..
            } => {
                let result = crate::mesh_sculpt_shapes::detailed(
                    self.asset(&asset)?,
                    &stroke,
                    max_edge,
                    |v, t| self.check_replacement_counts(&asset, v, t),
                )?;
                *self.asset_mut(&asset)? = result;
            }
            Edit::Sculpt { asset, stroke } => {
                Arc::make_mut(&mut self.asset_mut(&asset)?.geometry).sculpt(&stroke)?
            }
            Edit::SmoothRegion {
                asset,
                vertices,
                anchors,
                options,
                ..
            } => {
                let filtered = crate::mesh_surface::smooth_region(
                    self.asset(&asset)?,
                    &vertices,
                    &anchors,
                    &options,
                )?;
                *self.asset_mut(&asset)? = filtered.asset;
            }
            Edit::SetRig { asset, rig } => self.asset_mut(&asset)?.rig = rig,
            Edit::RetargetClip {
                asset,
                source,
                clip,
                output,
                mappings,
            } => {
                let source = self
                    .assets
                    .iter()
                    .find(|a| a.id == source)
                    .ok_or_else(|| invalid("Unknown retarget source asset"))?;
                let target = self
                    .assets
                    .iter()
                    .find(|a| a.id == asset)
                    .ok_or_else(|| invalid("Unknown retarget target asset"))?;
                let clip = crate::retarget::bake(source, target, &clip, output, &mappings)?;
                self.apply(Edit::PutClip {
                    asset,
                    clip: Arc::new(clip),
                })?;
            }
            Edit::PutClip { asset, clip } => {
                let a = self.asset_mut(&asset)?;
                if let Some(c) = a.clips.iter_mut().find(|c| c.id == clip.id) {
                    *c = clip;
                } else {
                    a.clips.push(clip);
                }
            }
            Edit::RemoveClip { asset, clip } => {
                let a = self.asset_mut(&asset)?;
                let index = a
                    .clips
                    .iter()
                    .position(|c| c.id == clip)
                    .ok_or_else(|| invalid("Mesh clip not found"))?;
                a.clips.remove(index);
            }
            Edit::PutObject { object } => crate::mesh_objects::put(self, object)?,
            Edit::RemoveObject { id } => crate::mesh_objects::remove(self, &id)?,
            Edit::AssignObject { instance, object } => {
                crate::mesh_objects::assign(self, &instance, object)?
            }
            Edit::PutInstance { instance } => {
                if let Some(i) = self.instances.iter_mut().find(|i| i.id == instance.id) {
                    *i = instance;
                } else {
                    self.instances.push(instance);
                }
            }
            Edit::RemoveInstance { id } => {
                let index = self
                    .instances
                    .iter()
                    .position(|i| i.id == id)
                    .ok_or_else(|| invalid("Mesh instance not found"))?;
                self.instances.remove(index);
                crate::mesh_objects::forget(self, &id);
            }
        }
        Ok(())
    }
    pub fn pose(&self, instance: &str, tick: u64) -> Result<Pose> {
        let index = self
            .instances
            .iter()
            .position(|i| i.id == instance)
            .ok_or_else(|| invalid("Mesh instance not found"))?;
        let hierarchy = Hierarchy::new(self)?;
        let prepared = Prepared::new(self, &hierarchy, tick);
        self.prepared_pose(index, &prepared)
    }
    fn prepared_pose(&self, index: usize, prepared: &Prepared) -> Result<Pose> {
        let i = &self.instances[index];
        let a = self.asset(&i.asset)?;
        let mut positions = Vec::new();
        let skeleton = prepared.skeleton(index);
        evaluate(a, skeleton, prepared.worlds[index], &mut positions);
        Ok(Pose {
            instance: i.id.clone(),
            clip_tick: skeleton.clip_tick,
            positions: positions[..a.geometry.positions.len()].to_vec(),
            joints: skeleton.posed[..a.rig.as_ref().map_or(0, |r| r.bones.len())]
                .iter()
                .map(Mat4::to_cols_array_2d)
                .collect(),
            world_transform: prepared.worlds[index].to_cols_array_2d(),
        })
    }
    pub fn poses(&self, tick: u64) -> Vec<Pose> {
        let hierarchy = Hierarchy::new(self).expect("validated mesh hierarchy");
        let prepared = Prepared::new(self, &hierarchy, tick);
        self.instances
            .iter()
            .enumerate()
            .map(|(index, _)| {
                self.prepared_pose(index, &prepared)
                    .expect("validated mesh document")
            })
            .collect()
    }
    fn append_vertices(
        &self,
        tick: u64,
        hierarchy: &Hierarchy,
        projection_cache: &crate::mesh_projection::Cache,
        streams: (
            &mut Vec<crate::render::Vertex>,
            &mut Vec<crate::render::Vertex>,
            &mut Vec<crate::distant::selection::Draw>,
        ),
        (consumed, static_threshold, rigid_residency): (&[String], usize, &[String]),
        // Draw-to-instance map, and the shared streams already resident for
        // these same assets.
        (instance_of, mut ranges): (&mut Vec<(usize, usize)>, ResidentRanges),
    ) {
        let (out, shared_vertices, draws) = streams;
        instance_of.clear();
        let prepared = Prepared::new(self, hierarchy, tick);
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut counts = vec![0usize; self.assets.len()];
        let consumed: BTreeSet<_> = consumed.iter().map(String::as_str).collect();
        for (index, i) in self.instances.iter().enumerate() {
            if !consumed.contains(i.id.as_str()) && i.attachment.is_none() {
                counts[hierarchy.assets[index]] += 1;
            }
        }
        ranges.resize(self.assets.len(), None);
        for (index, i) in self.instances.iter().enumerate() {
            if consumed.contains(i.id.as_str()) {
                continue;
            }
            let slot = hierarchy.assets[index];
            let asset = &self.assets[slot];
            // Large static assets also benefit from resident local geometry when
            // used only once. Small unique draws retain the inexpensive legacy
            // path; this is a preparation heuristic, never an authoring limit.
            let shared = (counts[slot] > 1
                || asset.geometry.triangles.len() >= static_threshold
                || rigid_residency.contains(&i.id))
                && asset.rig.is_none()
                && asset.clips.is_empty()
                && i.playback.is_none()
                && i.attachment.is_none();
            if shared && let Some(range) = &ranges[slot] {
                instance_of.push((draws.len(), index));
                draws.push(crate::distant::selection::Draw {
                    instance: i.id.clone(),
                    range: range.clone(),
                    asset: slot,
                    material: (slot + 1) as u32,
                    world: prepared.worlds[index],
                    color: i.color,
                    eligible: true,
                    shared,
                    repeated: counts[slot] > 1,
                });
                continue;
            }
            let out = if shared {
                &mut *shared_vertices
            } else {
                &mut *out
            };
            let start = out.len();
            evaluate(
                asset,
                prepared.skeleton(index),
                if shared {
                    Mat4::IDENTITY
                } else {
                    prepared.worlds[index]
                },
                &mut positions,
            );
            push_vertices(
                asset,
                &positions,
                &mut normals,
                projection_cache,
                if shared { [1.; 3] } else { i.color },
                (slot + 1) as u32,
                out,
            );
            instance_of.push((draws.len(), index));
            draws.push(crate::distant::selection::Draw {
                instance: i.id.clone(),
                range: start..out.len(),
                asset: slot,
                material: (slot + 1) as u32,
                world: prepared.worlds[index],
                color: i.color,
                shared,
                repeated: counts[slot] > 1,
                eligible: asset.rig.is_none()
                    && asset.clips.is_empty()
                    && i.playback.is_none()
                    && i.attachment.is_none(),
            });
            if shared {
                ranges[slot] = Some(start..out.len());
            }
        }
    }
}
/// Per asset, the range of its resident shared vertices, if any.
type ResidentRanges = Vec<Option<std::ops::Range<usize>>>;
impl Document {
    /// Re-evaluates world-space draws whose source instance moved, recoloured
    /// or animates, in place. Shared draws only take the new transform.
    /// Returns whether a static (eligible) draw moved, or None, changing
    /// nothing, when a draw's vertex count would differ.
    fn refresh_unique(
        &self,
        previous: &[Instance],
        tick: u64,
        hierarchy: &Hierarchy,
        projection_cache: &crate::mesh_projection::Cache,
        (vertices, draws): (
            &mut [crate::render::Vertex],
            &mut [crate::distant::selection::Draw],
        ),
        instance_of: &[(usize, usize)],
    ) -> Option<bool> {
        let redo: Vec<(usize, usize)> = instance_of
            .iter()
            .copied()
            .filter(|&(d, i)| {
                !draws[d].shared && (!draws[d].eligible || previous[i] != self.instances[i])
            })
            .collect();
        if redo
            .iter()
            .any(|&(d, i)| draws[d].range.len() != self.assets[hierarchy.assets[i]].geometry.triangles.len() * 3)
        {
            return None;
        }
        let mut moved = false;
        for &(d, i) in instance_of {
            let new = &self.instances[i];
            moved |= draws[d].eligible && previous[i] != *new;
            if draws[d].shared && previous[i] != *new {
                draws[d].world =
                    transform(new.position, new.rotation) * Mat4::from_scale(Vec3::splat(new.scale));
                draws[d].color = new.color;
            }
        }
        let sparse = attachments::Sparse::new(self, hierarchy, tick, redo.iter().map(|&(_, i)| i));
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut out = Vec::new();
        for (d, i) in redo {
            let asset = &self.assets[hierarchy.assets[i]];
            let world = sparse.world(i);
            evaluate(asset, sparse.skeleton(i), world, &mut positions);
            out.clear();
            let draw = &mut draws[d];
            push_vertices(
                asset,
                &positions,
                &mut normals,
                projection_cache,
                self.instances[i].color,
                draw.material,
                &mut out,
            );
            vertices[draw.range.clone()].copy_from_slice(&out);
            draw.world = world;
            draw.color = self.instances[i].color;
        }
        Some(moved)
    }
}
fn push_vertices(
    asset: &Asset,
    positions: &[[f32; 3]],
    normals: &mut Vec<Vec3>,
    projection_cache: &crate::mesh_projection::Cache,
    color: [f32; 3],
    material: u32,
    out: &mut Vec<crate::render::Vertex>,
) {
    let smooth = asset.shading == Shading::Smooth;
    let (rest, projection_weights) = projection_cache.channels(asset);
    normals.resize(asset.geometry.positions.len(), Vec3::ZERO);
    if smooth {
        crate::mesh_normals::accumulate(
            &asset.geometry.triangles,
            &positions[..asset.geometry.positions.len()],
            &mut normals[..asset.geometry.positions.len()],
        );
    }
    for triangle in &asset.geometry.triangles {
        let [a, b, c] = triangle.map(|index| Vec3::from(positions[index as usize]));
        let face = crate::mesh_normals::face([a, b, c]).0;
        for (&index, p) in triangle.iter().zip([a, b, c]) {
            let normal = crate::mesh_normals::corner(smooth, normals[index as usize], face);
            out.push(crate::render::Vertex {
                position: p.to_array(),
                normal: normal.to_array(),
                color,
                rest_position: rest[index as usize],
                material,
                material_projection_weights: projection_weights[index as usize],
            });
        }
    }
}
/// Brings `held` up to `now` when they differ only at instances not marked
/// in `owned`; returns false, changing nothing, otherwise.
pub(crate) fn follow_unowned(held: &mut [Instance], now: &[Instance], owned: &[bool]) -> bool {
    if held.len() != now.len() || owned.len() != now.len() {
        return false;
    }
    let mut differ = vec![];
    for (n, (a, b)) in held.iter().zip(now).enumerate() {
        if a != b {
            if owned[n] {
                return false;
            }
            differ.push(n);
        }
    }
    for n in differ {
        held[n].clone_from(&now[n]);
    }
    true
}
pub(crate) fn sample(track: &Track, tick: u32) -> Mat4 {
    let upper = track.keys.partition_point(|k| k.tick <= tick);
    if upper == 0 {
        let k = &track.keys[0];
        return transform(k.translation, k.rotation);
    }
    let a = &track.keys[upper - 1];
    if upper == track.keys.len() {
        return transform(a.translation, a.rotation);
    }
    let b = &track.keys[upper];
    let f = (tick - a.tick) as f32 / (b.tick - a.tick) as f32;
    Mat4::from_rotation_translation(
        Quat::from_array(a.rotation)
            .normalize()
            .slerp(Quat::from_array(b.rotation).normalize(), f)
            .normalize(),
        Vec3::from(a.translation).lerp(Vec3::from(b.translation), f),
    )
}
#[derive(Clone)]
struct Skeleton {
    clip_tick: Option<u32>,
    posed: Vec<Mat4>,
    skin: Vec<Mat4>,
}
fn skeleton(asset: &Asset, instance: &Instance, tick: u64) -> Skeleton {
    let playback = instance.playback.as_ref().map(|p| {
        let clip = asset
            .clips
            .iter()
            .find(|c| c.id == p.clip)
            .expect("validated clip");
        let elapsed = tick.saturating_add(p.offset_ticks as u64);
        let t = if p.looping {
            elapsed % clip.duration_ticks as u64
        } else {
            elapsed.min(clip.duration_ticks as u64)
        } as u32;
        (clip, t)
    });
    let count = asset.rig.as_ref().map_or(0, |r| r.bones.len());
    let mut posed = vec![Mat4::IDENTITY; count];
    let mut skin = vec![Mat4::IDENTITY; count];
    if let Some(r) = &asset.rig {
        let bind = r.bind_globals();
        for (i, b) in r.bones.iter().enumerate() {
            let local = playback
                .as_ref()
                .and_then(|(c, t)| {
                    c.tracks
                        .iter()
                        .find(|tr| tr.bone as usize == i)
                        .map(|tr| sample(tr, *t))
                })
                .unwrap_or_else(|| transform(b.translation, b.rotation));
            posed[i] = b.parent.map_or(local, |p| posed[p as usize] * local);
            skin[i] = posed[i] * bind[i].inverse();
        }
    }
    Skeleton {
        clip_tick: playback.map(|(_, t)| t),
        posed,
        skin,
    }
}
fn evaluate(asset: &Asset, skeleton: &Skeleton, world: Mat4, positions: &mut Vec<[f32; 3]>) {
    positions.resize(asset.geometry.positions.len(), [0.; 3]);
    for (index, p) in asset.geometry.positions.iter().enumerate() {
        let p = Vec3::from(*p);
        let local = asset.rig.as_ref().map_or(p, |r| {
            let w = &r.weights[index];
            let mut v = Vec3::ZERO;
            let sum = w.influences().map(|(_, w)| w).sum::<f32>();
            for (joint, weight) in w.influences() {
                if weight > 0. {
                    v += skeleton.skin[joint as usize].transform_point3(p) * (weight / sum);
                }
            }
            v
        });
        positions[index] = world.transform_point3(local).to_array();
    }
}

/// Two f32 parts of a normalized geocentric coordinate, never an authored point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SplitPosition {
    pub high: [f32; 3],
    pub low: [f32; 3],
}
impl SplitPosition {
    pub(crate) fn new(value: glam::DVec3) -> Self {
        let high = value.as_vec3();
        Self {
            high: high.to_array(),
            low: (value - high.as_dvec3()).as_vec3().to_array(),
        }
    }
}
/// Reusable frame preparation; a paused/static document does not redo skinning.
fn next_frame_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
/// Geometry, the skin it was computed for, and its per-vertex fields.
type SkinFields = (Arc<Geometry>, crate::materials::skin::Skin, Arc<Vec<[f32; 3]>>);
/// Presentation-only rope motion of one hair attachment of one actor: strand
/// centre points and their previous positions (Verlet).
/// Strands of a groom asset: (first vertex, points along the strand).
type HairStrands = Vec<(u32, u32)>;
#[derive(Default)]
pub struct HairMotions {
    strands: std::collections::HashMap<(u64, usize), HairMotion>,
    clock: u64,
    /// Field evaluations made for hair wind since the start (27 per
    /// opted-in hair asset per drawn frame).
    pub wind_samples: u64,
}
struct HairMotion {
    points: Vec<Vec3>,
    previous: Vec<Vec3>,
    /// Skeleton segment nearest each point when the motion started: the
    /// strand may swing away from it but not toward it (into the body).
    bone: Vec<u16>,
    /// Index of each strand's tip in `points`.
    tips: Vec<u32>,
    seen: u64,
}
impl HairMotions {
    /// Mean tip position (render frame) and strand count of each hair
    /// attachment of `actor`, for inspection.
    pub fn tips(&self, actor: u64) -> Vec<(usize, [f32; 3], usize)> {
        let mut out: Vec<_> = self
            .strands
            .iter()
            .filter(|((a, _), m)| *a == actor && !m.tips.is_empty())
            .map(|((_, asset), m)| {
                let sum: Vec3 = m.tips.iter().map(|&i| m.points[i as usize]).sum();
                (*asset, (sum / m.tips.len() as f32).to_array(), m.tips.len())
            })
            .collect();
        out.sort_by_key(|t| t.0);
        out
    }
}
#[derive(Default)]
pub struct Frame {
    /// Optional per-asset camera cutaway. Only the view pass can hide
    /// obstructing instances. Shadow casters and transforms are untouched.
    pub(crate) camera_cutaway: Vec<bool>,
    pub(crate) hair_motion: HairMotions,
    /// Groom assets that opted into the world wind, with their response per
    /// second (`Groom::wind_response`); filled from the scene's recipes.
    pub(crate) hair_wind: Vec<(String, f32)>,
    hair_layout: Vec<(Arc<Geometry>, Arc<HairStrands>)>,
    hair_actor: Option<u64>,
    botanical_input_generation: Option<u64>,
    /// Input draw and vertex counts the placements were built over.
    botanical_static: Option<(usize, usize)>,
    /// Draws that follow an input draw: `(draw, input draw)`.
    botanical_followers: Vec<(usize, usize)>,
    /// Session overlays can replace geometry each mechanical step even without
    /// a rig. Never compile static material charts for those active assets.
    pub(crate) dynamic_material_assets: std::collections::BTreeSet<String>,
    /// Explicit finite planetary presentation; zero/absent retains legacy coverage.
    pub(crate) horizon_distance: Option<f32>,
    pub(crate) snow_tracks: Vec<Arc<Vec<[u16; 4]>>>,
    pub(crate) contact_waves: Option<Arc<Vec<[u16; 4]>>>,
    pub(crate) biome_lighting: Option<Arc<crate::overworld::LightField>>,
    pub(crate) water_film: Option<Arc<crate::planet::wet::Gpu>>,
    pub(crate) water_seconds: f32,
    pub(crate) channel_materials: Option<Arc<crate::render::channel::Images>>,
    pub(crate) vehicle_vertices: Vec<crate::render::Vertex>,
    pub(crate) current_obstacles: Vec<crate::planet::hydrography::Obstacle>,
    pub(crate) perennial: Vec<crate::planet::hydrography::Draw>,
    pub(crate) weather_sky: Option<[f32; 3]>,
    pub(crate) planet_grass: Option<crate::planet::grass::Frame>,
    /// The world wind this frame samples into the shared GPU grid.
    pub(crate) wind: Option<crate::wind::grid::Source>,
    pub(crate) mist: crate::mist::Frame,
    /// Where the render origin sits in a fixed world frame (origin,
    /// rotation) when the render frame travels with the eye, as on a planet.
    pub(crate) placement: Option<(glam::DVec3, glam::DQuat)>,
    pub(crate) contact: Option<crate::planet::contact::Frame>,
    /// World wind for plants that opt in, as the scene shader takes it.
    pub(crate) plant_wind: Option<std::sync::Arc<crate::planet::environment::PlantAir>>,
    wind_residency: Vec<String>,
    wind_draws: Vec<usize>,
    // Aerodynamic draw indices are checked against their instance IDs.
    pub(crate) canonical_planet: bool,
    /// Changes only when authored source/masks change, independent of avatar tails.
    pub static_generation: u64,
    pub(crate) generation: u64,
    /// Shared vertex payload/layout changes, independent of static placements.
    pub(crate) geometry_generation: u64,
    pub(crate) normal_overrides: Vec<Option<Arc<Vec<[f32; 3]>>>>,
    pub(crate) planet_coordinates: Vec<Option<Arc<Vec<SplitPosition>>>>,
    pub(crate) draws: Vec<crate::distant::selection::Draw>,
    base_vertices: usize,
    pub omitted_avatars: u32,
    pub drawn_avatars: Vec<u64>,
    pub(crate) source: Document,
    tick: Option<u64>,
    pub vertices: Vec<crate::render::Vertex>,
    pub(crate) shared_vertices: Vec<crate::render::Vertex>,
    pub materials: Vec<crate::materials::Material>,
    material_instances: std::collections::BTreeMap<String, u32>,
    hierarchy: Hierarchy,
    projection_cache: crate::mesh_projection::Cache,
    /// Per-vertex skin fields (regions, creases) by geometry, rig and skin.
    skin_cache: Vec<SkinFields>,
    /// Source instance of each draw, as `(draw, instance)`.
    instance_of: Vec<(usize, usize)>,
    consumed: Vec<String>,
    legacy_unique_static: bool,
    /// Planet surface normals are supplied per asset, including small landmarks.
    require_shared_normals: bool,
}
impl Frame {
    pub(crate) fn proxy_compatible(&self) -> bool {
        self.static_surface_compatible(false)
    }
    pub(crate) fn reconstructed_coordinates_compatible(&self) -> bool {
        self.static_surface_compatible(true)
    }
    fn static_surface_compatible(&self, allow_normal_overrides: bool) -> bool {
        !self.canonical_planet
            && !self.legacy_unique_static
            && self.wind_residency.is_empty()
            && self.wind_draws.is_empty()
            && self.drawn_avatars.is_empty()
            && (allow_normal_overrides || self.normal_overrides.iter().all(Option::is_none))
            && self
                .source
                .assets
                .iter()
                .all(|a| a.rig.is_none() && a.clips.is_empty())
            && self
                .source
                .assets
                .iter()
                .all(|a| a.material.procedural.is_none())
            && self
                .source
                .instances
                .iter()
                .all(|i| i.attachment.is_none() && i.playback.is_none())
    }
    pub(crate) fn generic_lod_compatible(&self) -> bool {
        !self.canonical_planet
            && !self.legacy_unique_static
            && self.wind_residency.is_empty()
            && self.wind_draws.is_empty()
            && self.drawn_avatars.is_empty()
            && self.normal_overrides.iter().all(Option::is_none)
            && self
                .source
                .assets
                .iter()
                .all(|a| a.rig.is_none() && a.clips.is_empty())
    }
    /// Per-draw contract: unrelated animated actors must not disable static
    /// scene visibility. Deformed draws keep their authoritative existing path.
    pub(crate) fn static_visibility_draw(&self, index: usize) -> bool {
        let draw = &self.draws[index];
        let asset = &self.source.assets[draw.asset];
        !self.canonical_planet && draw.shared && draw.eligible
            && asset.rig.is_none() && asset.clips.is_empty()
            && !self.dynamic_material_assets.contains(&asset.id)
            && !self.wind_draws.contains(&index)
            && !self.wind_residency.contains(&draw.instance)
    }
    pub(crate) fn regional_visibility_compatible(&self) -> bool {
        !self.canonical_planet
            && !self.legacy_unique_static
            && self.wind_residency.is_empty()
            && self.wind_draws.is_empty()
            && self.drawn_avatars.is_empty()
            && self
                .source
                .assets
                .iter()
                .all(|a| a.rig.is_none() && a.clips.is_empty())
            && self
                .source
                .instances
                .iter()
                .all(|i| i.attachment.is_none() && i.playback.is_none())
    }
    pub(crate) fn apply_proxy_normals(
        &mut self,
        overrides: &[(usize, Arc<Vec<[f32; 3]>>)],
    ) -> Result<()> {
        if overrides.iter().all(|(i, n)| {
            self.normal_overrides
                .get(*i)
                .and_then(Option::as_ref)
                .is_some_and(|a| Arc::ptr_eq(a, n))
        }) {
            return Ok(());
        }
        for (i, n) in overrides {
            let a = self
                .source
                .assets
                .get(*i)
                .ok_or_else(|| invalid("Proxy normal asset missing"))?;
            if n.len() != a.geometry.positions.len()
                || n.iter().any(|v| {
                    !Vec3::from(*v).is_finite()
                        || (Vec3::from(*v).length_squared() - 1.).abs() > 0.001
                })
            {
                return Err(invalid("Proxy normal stream mismatch"));
            }
        }
        self.normal_overrides.resize(self.source.assets.len(), None);
        for (i, n) in overrides {
            if let Some(d) = self.draws.iter().find(|d| d.asset == *i) {
                if !d.shared {
                    return Err(invalid("Proxy normals require static shared geometry"));
                }
                for (v, index) in self.shared_vertices[d.range.clone()]
                    .iter_mut()
                    .zip(self.source.assets[*i].geometry.triangles.iter().flatten())
                {
                    v.normal = n[*index as usize];
                }
            }
            self.normal_overrides[*i] = Some(n.clone());
        }
        self.generation = next_frame_generation();
        self.geometry_generation = self.generation;
        Ok(())
    }
    pub(crate) fn prepare_proxy_catalog(
        &mut self,
        document: &Document,
    ) -> Result<Vec<crate::distant::selection::Draw>> {
        let mut catalog = Document {
            objects: Default::default(),
            assets: document.assets.clone(),
            instances: document
                .assets
                .iter()
                .map(|a| Instance {
                    id: a.id.clone(),
                    asset: a.id.clone(),
                    position: [0.; 3],
                    rotation: [0., 0., 0., 1.],
                    scale: 1.,
                    color: [1.; 3],
                    playback: None,
                    attachment: None,
                })
                .collect(),
        };
        // This temporary catalog is never submitted to the renderer. Repetition
        // admits small assets to the same resident stream as large ones.
        let mut names = catalog
            .instances
            .iter()
            .map(|i| i.id.clone())
            .collect::<BTreeSet<_>>();
        for index in 0..catalog.assets.len() {
            let mut i = catalog.instances[index].clone();
            let mut salt = 0;
            loop {
                let id = format!("proxy_catalog_{index}_{salt}");
                if names.insert(id.clone()) {
                    i.id = id;
                    break;
                }
                salt += 1;
            }
            catalog.instances.push(i);
        }
        self.update(&catalog, 0);
        if self.draws.len() != catalog.assets.len() * 2 || self.draws.iter().any(|d| !d.shared) {
            return Err(invalid("Proxy catalog requires shared static assets"));
        }
        Ok(self.draws[..catalog.assets.len()].to_vec())
    }
    pub(crate) fn set_proxy_instances(
        &mut self,
        document: &Document,
        templates: &[crate::distant::selection::Draw],
    ) -> Result<()> {
        if self.source.instances == document.instances
            && Arc::ptr_eq(&self.source.objects, &document.objects)
        {
            return Ok(());
        }
        let lookup: std::collections::HashMap<_, _> = document
            .assets
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        let mut counts = vec![0usize; document.assets.len()];
        for i in &document.instances {
            let slot = *lookup
                .get(i.asset.as_str())
                .ok_or_else(|| invalid("Proxy placement asset missing"))?;
            counts[slot] += 1;
        }
        self.draws.clear();
        for i in &document.instances {
            let slot = lookup[i.asset.as_str()];
            let mut d = templates
                .get(slot)
                .ok_or_else(|| invalid("Proxy catalog asset missing"))?
                .clone();
            d.instance.clone_from(&i.id);
            d.world = transform(i.position, i.rotation) * Mat4::from_scale(Vec3::splat(i.scale));
            d.color = i.color;
            d.repeated = counts[slot] > 1;
            self.draws.push(d);
        }
        self.source.clone_from(document);
        self.generation = next_frame_generation();
        self.static_generation = self.generation;
        Ok(())
    }
    /// Static planetary streams are already canonical. Keep indexed source arrays
    /// instead of expanding every terrain corner again on each catalog change.
    pub(crate) fn update_planet_canonical(
        &mut self,
        document: &Document,
        normals: &[Arc<Vec<[f32; 3]>>],
        coordinates: &[Option<Arc<Vec<SplitPosition>>>],
    ) {
        // Preserve the material library's per-instance derivation policy. The
        // canonical terrain path has one material slot per asset; unique recipes
        // keep the existing expanded frame until that policy is shared here.
        if document.assets.iter().any(|a| {
            a.material
                .procedural
                .as_ref()
                .is_some_and(|p| p.fixed.is_none() && p.recipe.unique_instances)
        }) {
            self.update(document, 0);
            return;
        }
        assert_eq!(document.assets.len(), normals.len());
        assert_eq!(document.assets.len(), coordinates.len());
        let unchanged = self.canonical_planet
            && self.source.instances == document.instances
            && self.source.assets.len() == document.assets.len()
            && self
                .source
                .assets
                .iter()
                .zip(&document.assets)
                .all(|(a, b)| {
                    a.id == b.id
                        && Arc::ptr_eq(&a.geometry, &b.geometry)
                        && a.material == b.material
                })
            && self
                .normal_overrides
                .iter()
                .zip(normals)
                .all(|(a, b)| a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b)))
            && self.normal_overrides.len() == normals.len()
            && self.planet_coordinates.len() == coordinates.len()
            && self
                .planet_coordinates
                .iter()
                .zip(coordinates)
                .all(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                });
        if unchanged {
            return;
        }
        for (slot, asset) in document.assets.iter().enumerate() {
            assert!(
                asset.rig.is_none() && asset.clips.is_empty() && asset.shading == Shading::Smooth
            );
            assert_eq!(normals[slot].len(), asset.geometry.positions.len());
            if !self
                .normal_overrides
                .iter()
                .flatten()
                .any(|n| Arc::ptr_eq(n, &normals[slot]))
            {
                assert!(normals[slot].iter().all(|n| Vec3::from(*n).is_finite()
                    && (Vec3::from(*n).length_squared() - 1.).abs() <= 0.001));
            }
            if let Some(c) = &coordinates[slot] {
                assert_eq!(c.len(), asset.geometry.positions.len());
                if !self
                    .planet_coordinates
                    .iter()
                    .flatten()
                    .any(|old| Arc::ptr_eq(old, c))
                {
                    assert!(
                        c.iter().all(
                            |p| Vec3::from(p.high).is_finite() && Vec3::from(p.low).is_finite()
                        )
                    );
                }
            }
        }
        let lookup: std::collections::HashMap<_, _> = document
            .assets
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        self.shared_vertices.clear();
        self.draws.clear();
        for instance in &document.instances {
            assert!(instance.playback.is_none() && instance.attachment.is_none());
            let slot = lookup[instance.asset.as_str()];
            let asset = &document.assets[slot];
            let range = if coordinates[slot].is_some() {
                // A logical corner range; the renderer reads the indexed source.
                0..asset.geometry.triangles.len() * 3
            } else {
                let start = self.shared_vertices.len();
                self.shared_vertices.extend(Self::expand_canonical_asset(
                    asset,
                    &normals[slot],
                    slot,
                ));
                start..self.shared_vertices.len()
            };
            self.draws.push(crate::distant::selection::Draw {
                instance: instance.id.clone(),
                asset: slot,
                material: (slot + 1) as u32,
                range,
                world: transform(instance.position, instance.rotation)
                    * Mat4::from_scale(Vec3::splat(instance.scale)),
                color: instance.color,
                shared: true,
                repeated: false,
                eligible: true,
            });
        }
        if self.shared_vertices.capacity() > self.shared_vertices.len().max(4096) * 4 {
            self.shared_vertices.shrink_to_fit();
        }
        self.vertices.clear();
        self.base_vertices = 0;
        self.omitted_avatars = 0;
        self.drawn_avatars.clear();
        self.consumed.clear();
        self.material_instances.clear();
        self.materials = std::iter::once(Default::default())
            .chain(document.assets.iter().map(|a| a.material.clone()))
            .collect();
        self.source.clone_from(document);
        self.normal_overrides = normals.iter().cloned().map(Some).collect();
        self.planet_coordinates = coordinates.to_vec();
        self.tick = Some(0);
        self.canonical_planet = true;
        self.generation = next_frame_generation();
        self.geometry_generation = self.generation;
        self.static_generation = self.generation;
    }
    fn expand_canonical_asset(
        asset: &Asset,
        normals: &[[f32; 3]],
        slot: usize,
    ) -> Vec<crate::render::Vertex> {
        let weights =
            crate::mesh_projection::weights(&asset.geometry).expect("validated canonical geometry");
        let adaptive = crate::materials::adaptive::Projection::new(asset);
        let (rest, weights) = adaptive
            .as_ref()
            .map_or((asset.material_positions(), weights.as_slice()), |a| {
                (a.rest.as_slice(), a.masks.as_slice())
            });
        asset
            .geometry
            .triangles
            .iter()
            .flatten()
            .map(|&i| {
                let i = i as usize;
                crate::render::Vertex {
                    // Match the legacy evaluator, including signed-zero bits.
                    position: Mat4::IDENTITY
                        .transform_point3(asset.geometry.positions[i].into())
                        .to_array(),
                    normal: normals[i],
                    color: [1.; 3],
                    rest_position: rest[i],
                    material: (slot + 1) as u32,
                    material_projection_weights: weights[i],
                }
            })
            .collect()
    }
    pub(crate) fn expanded_planet_asset(&self, slot: usize) -> Vec<crate::render::Vertex> {
        Self::expand_canonical_asset(
            &self.source.assets[slot],
            self.normal_overrides[slot].as_ref().unwrap(),
            slot,
        )
    }
    /// Diagnostic oracle for the previous single-instance upload path. This
    /// changes derived render data only, never the document or physics.
    pub fn set_unique_static_residency(&mut self, enabled: bool) {
        if self.legacy_unique_static == enabled {
            self.legacy_unique_static = !enabled;
            self.tick = None;
            self.static_generation = next_frame_generation();
        }
    }
    pub fn triangle_count(&self) -> usize {
        self.vertices.len() / 3
            + self
                .draws
                .iter()
                .filter(|d| d.shared)
                .map(|d| d.range.len() / 3)
                .sum::<usize>()
    }
    pub fn resident_vertex_count(&self) -> usize {
        self.vertices.len() + self.shared_vertices.len()
    }
    /// Reset game-owned material tails while retaining every source/instance
    /// material. Call before appending derived character visuals to a frame.
    pub fn reset_external_materials(&mut self) {
        self.materials
            .truncate(1 + self.source.assets.len() + self.material_instances.len());
    }
    pub(crate) fn draw_positions(
        &self,
        draw: &crate::distant::selection::Draw,
    ) -> impl Iterator<Item = [f32; 3]> + '_ {
        let shared = draw.shared;
        let world = draw.world;
        let canonical = self.canonical_planet
            && self
                .planet_coordinates
                .get(draw.asset)
                .is_some_and(Option::is_some);
        let direct = if canonical {
            self.source.assets[draw.asset].geometry.positions.as_slice()
        } else {
            &[]
        };
        let vertices = if canonical {
            &[][..]
        } else if shared {
            &self.shared_vertices
        } else {
            &self.vertices
        };
        direct
            .iter()
            .copied()
            .chain(
                vertices[if canonical { 0..0 } else { draw.range.clone() }]
                    .iter()
                    .map(|v| v.position),
            )
            .map(move |position| {
                if shared {
                    world.transform_point3(position.into()).to_array()
                } else {
                    position
                }
            })
    }
    pub fn update(&mut self, document: &Document, tick: u64) {
        self.update_filtered(document, tick, std::iter::empty());
    }
    pub fn update_filtered<'a>(
        &mut self,
        document: &Document,
        tick: u64,
        consumed: impl Iterator<Item = &'a str> + Clone,
    ) {
        self.horizon_distance = None;
        self.weather_sky = None;
        self.snow_tracks.clear();
        self.contact_waves = None;
        self.biome_lighting = None;
        self.water_film = None;
        self.water_seconds = (tick % 36000) as f32 / 60.;
        self.perennial.clear();
        self.vehicle_vertices.clear();
        self.current_obstacles.clear();
        self.channel_materials = None;
        self.planet_grass = None;
        self.plant_wind = None;
        self.contact = None;
        let leaving_canonical = self.canonical_planet;
        if leaving_canonical {
            self.canonical_planet = false;
            self.tick = None;
        }
        if self.vertices.len() != self.base_vertices {
            self.generation = next_frame_generation();
        }
        self.vertices.truncate(self.base_vertices);
        self.omitted_avatars = 0;
        self.drawn_avatars.clear();
        let effective_tick = if document.instances.iter().any(|i| i.playback.is_some()) {
            tick
        } else {
            0
        };
        let mask_changed = !self
            .consumed
            .iter()
            .map(String::as_str)
            .eq(consumed.clone());
        // Immutable resident assets with stable membership: a rebase/color/pose edit
        // changes transforms, not evaluation, normals or the concatenated streams.
        if self.tick == Some(0)
            && effective_tick == 0
            && !mask_changed
            && self.vertices.is_empty()
            && self.draws.len() == document.instances.len()
            && self.draws.iter().all(|d| d.shared)
            && self.source.objects == document.objects
            && self.source.assets.len() == document.assets.len()
            && self
                .source
                .assets
                .iter()
                .zip(&document.assets)
                .all(|(a, b)| {
                    a.id == b.id
                        && Arc::ptr_eq(&a.geometry, &b.geometry)
                        && a.shading == b.shading
                        && a.material.resources_match(&b.material)
                        && a.material == b.material
                        && a.rig.is_none()
                        && b.rig.is_none()
                        && a.clips.is_empty()
                        && b.clips.is_empty()
                })
            && self.source.instances.len() == document.instances.len()
            && self
                .source
                .instances
                .iter()
                .zip(&document.instances)
                .all(|(a, b)| {
                    a.id == b.id
                        && a.asset == b.asset
                        && a.attachment.is_none()
                        && b.attachment.is_none()
                        && a.playback.is_none()
                        && b.playback.is_none()
                })
        {
            if self.source.instances != document.instances {
                for (draw, i) in self.draws.iter_mut().zip(&document.instances) {
                    draw.world =
                        transform(i.position, i.rotation) * Mat4::from_scale(Vec3::splat(i.scale));
                    draw.color = i.color;
                }
                self.source.instances.clone_from(&document.instances);
                self.generation = next_frame_generation();
                // Object bounds are world-space: a moved object must still invalidate them.
                self.static_generation = self.generation;
            }
            return;
        }
        let changed = leaving_canonical
            || self
                .source
                .assets
                .iter()
                .zip(&document.assets)
                .any(|(a, b)| !a.material.resources_match(&b.material))
            || self.source != *document;
        if self.tick == Some(effective_tick) && !changed && !mask_changed {
            return;
        }
        // Same assets and membership: only poses, colours or animation moved.
        // Shared draws take new transforms; world-space draws are redone in place.
        if self.tick.is_some()
            && !leaving_canonical
            && !mask_changed
            && self.source.objects == document.objects
            && self.source.assets.len() == document.assets.len()
            && self.source.assets.iter().zip(&document.assets).all(|(a, b)| {
                a.id == b.id
                    && Arc::ptr_eq(&a.geometry, &b.geometry)
                    && a.shading == b.shading
                    && a.material.resources_match(&b.material)
                    && a.material == b.material
                    && a.rig == b.rig
                    && a.clips == b.clips
            })
            && self.source.instances.len() == document.instances.len()
            && self
                .source
                .instances
                .iter()
                .zip(&document.instances)
                .all(|(a, b)| a.id == b.id && a.asset == b.asset && a.attachment == b.attachment)
            && let Some(moved) = document.refresh_unique(
                &self.source.instances,
                effective_tick,
                &self.hierarchy,
                &self.projection_cache,
                (&mut self.vertices, &mut self.draws),
                &self.instance_of,
            )
        {
            self.source.instances.clone_from(&document.instances);
            self.generation = next_frame_generation();
            self.geometry_generation = self.generation;
            if moved {
                self.static_generation = self.generation;
            }
            self.tick = Some(effective_tick);
            return;
        }
        if mask_changed {
            self.consumed.clear();
            self.consumed.extend(consumed.map(str::to_owned));
        }
        // Streaming changes which instances exist (trees entering or leaving
        // the area around the player) but not the immutable assets: keep the
        // resident shared streams and only list the draws again, instead of
        // evaluating every shared asset's vertices (tens of millions).
        let resident = !leaving_canonical
            && self.tick.is_some()
            && self.source.objects == document.objects
            && self.source.assets.len() == document.assets.len()
            && self.source.assets.iter().zip(&document.assets).all(|(a, b)| {
                a.id == b.id
                    && Arc::ptr_eq(&a.geometry, &b.geometry)
                    && a.shading == b.shading
                    && a.material.resources_match(&b.material)
                    && a.material == b.material
                    && a.rig.is_none()
                    && b.rig.is_none()
                    && a.clips.is_empty()
                    && b.clips.is_empty()
            });
        let mut resident_ranges = vec![None; document.assets.len()];
        if resident {
            for d in self.draws.iter().filter(|d| d.shared) {
                resident_ranges[d.asset] = Some(d.range.clone());
            }
        }
        self.generation = next_frame_generation();
        if !resident {
            self.geometry_generation = self.generation;
            self.normal_overrides.clear();
            self.planet_coordinates.clear();
            self.shared_vertices.clear();
        }
        if changed || mask_changed {
            self.static_generation = self.generation;
        }
        self.vertices.clear();
        self.draws.clear();
        self.projection_cache.prepare(&document.assets);
        if changed {
            self.hierarchy = Hierarchy::new(document).expect("validated mesh hierarchy");
        }
        document.append_vertices(
            effective_tick,
            &self.hierarchy,
            &self.projection_cache,
            (
                &mut self.vertices,
                &mut self.shared_vertices,
                &mut self.draws,
            ),
            (
                &self.consumed,
                if self.require_shared_normals {
                    0
                } else if self.legacy_unique_static {
                    usize::MAX
                } else {
                    1024
                },
                &self.wind_residency,
            ),
            (&mut self.instance_of, resident_ranges),
        );
        if changed {
            self.source.clone_from(document);
            self.materials.clear();
            self.materials.push(Default::default());
            self.materials
                .extend(document.assets.iter().map(|a| a.material.clone()));
            self.material_instances.clear();
            for (index, i) in document.instances.iter().enumerate() {
                let a = &document.assets[self.hierarchy.assets[index]];
                if let Some(p) = a
                    .material
                    .procedural
                    .as_ref()
                    .and_then(|p| p.instance(&i.id))
                {
                    let mut m = a.material.clone();
                    m.procedural = Some(Arc::new(p));
                    self.material_instances
                        .insert(i.id.clone(), self.materials.len() as u32);
                    self.materials.push(m);
                }
            }
        }
        for draw in &mut self.draws {
            if let Some(&slot) = self.material_instances.get(&draw.instance) {
                draw.material = slot;
                if !draw.shared {
                    for v in &mut self.vertices[draw.range.clone()] {
                        v.material = slot;
                    }
                }
            }
        }
        self.base_vertices = self.vertices.len();
        self.tick = Some(effective_tick);
    }
}

impl Frame {
    /// Shared geocentric coordinates split before GPU conversion. Identical
    /// surface keys use identical bits in every tile, independent of its anchor.
    pub(crate) fn apply_planet_coordinates(
        &mut self,
        coordinates: &[Option<Arc<Vec<SplitPosition>>>],
    ) -> Result<()> {
        if self.planet_coordinates.len() == coordinates.len()
            && self
                .planet_coordinates
                .iter()
                .zip(coordinates)
                .all(|(a, b)| match (a, b) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                })
        {
            return Ok(());
        }
        if coordinates.len() != self.source.assets.len()
            || coordinates.iter().zip(&self.source.assets).any(|(v, a)| {
                v.as_ref().is_some_and(|v| {
                    v.len() != a.geometry.positions.len()
                        || v.iter()
                            .flat_map(|p| p.high.iter().chain(&p.low))
                            .any(|x| !x.is_finite())
                })
            })
        {
            return Err(invalid(
                "Planet coordinate overrides must match immutable source vertices",
            ));
        }
        if self.canonical_planet {
            let source = self.source.clone();
            let normals: Vec<_> = self
                .normal_overrides
                .iter()
                .map(|n| n.clone().unwrap())
                .collect();
            let placements: Vec<_> = self.draws.iter().map(|d| d.world).collect();
            self.update_planet_canonical(&source, &normals, coordinates);
            self.apply_render_placements(&placements)?;
            return Ok(());
        }
        self.planet_coordinates = coordinates.to_vec();
        self.generation = next_frame_generation();
        self.geometry_generation = self.generation;
        Ok(())
    }
    /// Ephemeral camera-relative visual placements, never authored Instance transforms.
    /// Only uniform positive static transforms are admitted; geometry stays immutable.
    pub(crate) fn apply_render_placements(&mut self, matrices: &[Mat4]) -> Result<()> {
        if matrices.len() != self.draws.len()
            || self.draws.iter().any(|d| !d.shared)
            || matrices.iter().any(|m| {
                !m.is_finite()
                    || m.x_axis.w != 0.
                    || m.y_axis.w != 0.
                    || m.z_axis.w != 0.
                    || m.w_axis.w != 1.
                    || {
                        let axes = [
                            m.x_axis.truncate(),
                            m.y_axis.truncate(),
                            m.z_axis.truncate(),
                        ];
                        let scale = axes[0].length();
                        !scale.is_finite()
                            || scale <= 0.
                            || axes
                                .iter()
                                .any(|a| (a.length() / scale - 1.).abs() > 0.0001)
                            || (axes[0] / scale)
                                .cross(axes[1] / scale)
                                .dot(axes[2] / scale)
                                < 0.9999
                    }
            })
        {
            return Err(invalid(
                "Visual placement needs matching shared draws and finite positive affine transforms",
            ));
        }
        if self.draws.iter().zip(matrices).any(|(d, m)| d.world != *m) {
            for (d, m) in self.draws.iter_mut().zip(matrices) {
                d.world = *m;
            }
            self.generation = next_frame_generation();
            self.static_generation = self.generation;
        }
        Ok(())
    }
    /// Derived immutable vertex normals, e.g. a continuous procedural surface.
    /// Kept separate from authored geometry and part of GPU payload identity.
    pub(crate) fn apply_smooth_normals(&mut self, normals: &[Arc<Vec<[f32; 3]>>]) -> Result<()> {
        self.apply_terrain_surface(normals, &[])
    }
    /// Channel weights and normals belong to the same immutable tile.
    pub(crate) fn apply_terrain_surface(
        &mut self,
        normals: &[Arc<Vec<[f32; 3]>>],
        bed: &[Arc<Vec<[f32; 3]>>],
    ) -> Result<()> {
        if self.normal_overrides.len() == normals.len()
            && self
                .normal_overrides
                .iter()
                .zip(normals)
                .all(|(a, b)| a.as_ref().is_some_and(|a| Arc::ptr_eq(a, b)))
        {
            return Ok(());
        }
        if normals.len() != self.source.assets.len()
            || self.draws.iter().any(|d| !d.shared)
            || self.source.assets.iter().zip(normals).any(|(a, n)| {
                n.len() != a.geometry.positions.len()
                    || n.iter().any(|v| {
                        !Vec3::from(*v).is_finite()
                            || (Vec3::from(*v).length_squared() - 1.).abs() > 0.001
                    })
            })
        {
            return Err(invalid(
                "Derived normals require matching unit normals for shared static assets",
            ));
        }
        if self.canonical_planet {
            let source = self.source.clone();
            let coordinates = self.planet_coordinates.clone();
            let placements: Vec<_> = self.draws.iter().map(|d| d.world).collect();
            self.update_planet_canonical(&source, normals, &coordinates);
            self.apply_render_placements(&placements)?;
            return Ok(());
        }
        let mut done = vec![false; normals.len()];
        for draw in &self.draws {
            if done[draw.asset] {
                continue;
            }
            done[draw.asset] = true;
            let layer = bed.get(draw.asset).filter(|a| !a.is_empty());
            for (v, index) in self.shared_vertices[draw.range.clone()].iter_mut().zip(
                self.source.assets[draw.asset]
                    .geometry
                    .triangles
                    .iter()
                    .flatten(),
            ) {
                v.normal = normals[draw.asset][*index as usize];
                if let Some(weights) = layer {
                    v.material_projection_weights = weights[*index as usize];
                }
            }
        }
        self.normal_overrides = normals.iter().map(|n| Some(n.clone())).collect();
        self.generation = next_frame_generation();
        self.geometry_generation = self.generation;
        Ok(())
    }
    /// Append derived actor instances without enlarging the authored hierarchy.
    pub fn append_avatars(
        &mut self,
        document: &Document,
        poses: &[crate::npc_presentation::Pose],
        position: impl Fn(u64) -> Option<([f32; 3], [f32; 3])>,
    ) -> Result<()> {
        if !poses.is_empty() {
            self.generation = next_frame_generation();
        }
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        for p in poses {
            p.validate()?;
            let asset = document
                .assets
                .get(p.asset as usize)
                .ok_or_else(|| invalid("Avatar asset is absent in visual content"))?;
            p.validate_asset(asset)?;
            let Some((anchor, color)) = position(p.actor) else {
                return Err(invalid("Avatar actor absent"));
            };
            let world = avatar_world(p, anchor);
            let sk = avatar_skeleton(asset, p);
            self.push_skinned(asset, p.asset, &sk, world, color, &mut positions, &mut normals);
            self.drawn_avatars.push(p.actor);
        }
        Ok(())
    }

    /// Skin one asset with explicit bone locals (a creature pose) and append
    /// it, plus rigid attachments that follow bones (eyes, horns, gear).
    #[allow(clippy::too_many_arguments)]
    pub fn append_creature(
        &mut self,
        document: &Document,
        asset: usize,
        locals: &[Mat4],
        world: Mat4,
        color: [f32; 3],
        actor: u64,
        attachments: &[(usize, u8)],
    ) -> Result<()> {
        let a = document
            .assets
            .get(asset)
            .ok_or_else(|| invalid("Creature asset is absent in visual content"))?;
        let rig = a.rig.as_ref().ok_or_else(|| invalid("Creature asset has no rig"))?;
        if locals.len() != rig.bones.len() {
            return Err(invalid("Creature pose does not match its rig"));
        }
        self.generation = next_frame_generation();
        let mut local = [Mat4::IDENTITY; MAX_BONES];
        local[..locals.len()].copy_from_slice(locals);
        let globals = crate::avatar_ik::globals(rig, &local);
        let bind = rig.bind_globals();
        let count = rig.bones.len();
        let sk = Skeleton {
            clip_tick: None,
            posed: globals[..count].to_vec(),
            skin: (0..count).map(|i| globals[i] * bind[i].inverse()).collect(),
        };
        let (mut positions, mut normals) = (Vec::new(), Vec::new());
        self.push_skinned(a, asset as u32, &sk, world, color, &mut positions, &mut normals);
        self.hair_motion.clock += 1;
        self.hair_actor = Some(actor);
        let clock = self.hair_motion.clock;
        self.hair_motion.strands.retain(|_, m| clock - m.seen < 4096);
        for &(index, bone) in attachments {
            let part = document
                .assets
                .get(index)
                .ok_or_else(|| invalid("Creature attachment asset is absent"))?;
            if bone as usize >= count {
                return Err(invalid("Creature attachment bone is absent"));
            }
            // A part rigged to the same skeleton (published eyes, clothes)
            // deforms with the body; a rigid part follows its bone.
            if part.rig.as_ref().is_some_and(|r| r.bones.len() == count) {
                self.push_skinned(part, index as u32, &sk, world, color, &mut positions, &mut normals);
                continue;
            }
            let rigid = Skeleton { clip_tick: None, posed: vec![], skin: vec![] };
            let mut static_part = part.clone();
            static_part.rig = None;
            self.push_skinned(&static_part, index as u32, &rigid, world * globals[bone as usize], color, &mut positions, &mut normals);
        }
        self.hair_actor = None;
        self.drawn_avatars.push(actor);
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn push_skinned(
        &mut self,
        asset: &Asset,
        asset_index: u32,
        sk: &Skeleton,
        world: Mat4,
        color: [f32; 3],
        positions: &mut Vec<[f32; 3]>,
        normals: &mut Vec<Vec3>,
    ) {
        evaluate(asset, sk, world, positions);
        if asset.material.hair.is_some()
            && let Some(actor) = self.hair_actor
        {
            // Bone segments in world space, for keeping strands out of the body.
            let segments: Vec<(Vec3, Vec3)> = asset
                .rig
                .as_ref()
                .map(|rig| {
                    rig.bones
                        .iter()
                        .enumerate()
                        .filter_map(|(i, b)| {
                            let parent = b.parent? as usize;
                            let at = |j: usize| sk.posed.get(j).map(|m| world.transform_point3(m.w_axis.truncate()));
                            Some((at(parent)?, at(i)?))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let wind = self
                .hair_wind
                .iter()
                .find(|(id, _)| *id == asset.id)
                .map(|(_, r)| *r)
                .filter(|r| *r > 0.)
                .zip(self.wind.clone());
            self.swing_hair(asset, asset_index as usize, actor, positions, &segments, wind);
        }
        let smooth = asset.shading == Shading::Smooth;
        normals.resize(asset.geometry.positions.len(), Vec3::ZERO);
        if smooth {
            crate::mesh_normals::accumulate(
                &asset.geometry.triangles,
                &positions[..asset.geometry.positions.len()],
                &mut normals[..asset.geometry.positions.len()],
            );
        }
        let skin_fields = asset.material.skin.as_ref().map(|skin| {
            self.skin_cache
                .retain(|(g, _, _)| Arc::strong_count(g) > 1);
            if let Some((_, _, f)) = self
                .skin_cache
                .iter()
                .find(|(g, s, _)| Arc::ptr_eq(g, &asset.geometry) && s == skin)
            {
                return f.clone();
            }
            let fields = Arc::new(crate::materials::skin::vertex_fields(asset, skin));
            self.skin_cache
                .push((asset.geometry.clone(), skin.clone(), fields.clone()));
            fields
        });
        let (rest, weights) = self.projection_cache.channels(asset);
        for tri in &asset.geometry.triangles {
            let corners = tri.map(|i| Vec3::from(positions[i as usize]));
            let face = crate::mesh_normals::face(corners).0;
            for (index, point) in tri.iter().zip(corners) {
                let index = *index as usize;
                self.vertices.push(crate::render::Vertex {
                    position: point.to_array(),
                    normal: crate::mesh_normals::corner(smooth, normals[index], face)
                        .to_array(),
                    color: skin_fields.as_ref().map_or(color, |f| f[index]),
                    rest_position: rest[index],
                    material: asset_index + 1,
                    material_projection_weights: weights[index],
                });
            }
        }
    }
}
impl Frame {
    /// Strands of a groom asset: (first vertex, centre points). A strand is a
    /// run of vertex pairs whose strand parameter starts at 0 and rises.
    fn hair_strands(&mut self, asset: &Asset) -> Arc<HairStrands> {
        self.hair_layout.retain(|(g, _)| Arc::strong_count(g) > 1);
        if let Some((_, l)) = self.hair_layout.iter().find(|(g, _)| Arc::ptr_eq(g, &asset.geometry)) {
            return l.clone();
        }
        let mut out = Vec::new();
        if let Some(c) = &asset.geometry.material_coordinates {
            let mut i = 0;
            while i + 1 < c.len() {
                if c[i][0] == 0. && c[i + 1][0] == 0. {
                    let mut n = 1;
                    while i + 2 * n + 1 < c.len() && c[i + 2 * n][0] > c[i + 2 * n - 2][0] {
                        n += 1;
                    }
                    out.push((i as u32, n as u32));
                    i += 2 * n;
                } else {
                    i += 1;
                }
            }
        }
        let layout = Arc::new(out);
        self.hair_layout.push((asset.geometry.clone(), layout.clone()));
        layout
    }
    /// Rope motion for hair: each strand centre follows its skinned (draped)
    /// shape loosely, more at the root than at the tip, keeps its segment
    /// lengths, and carries momentum, so hair lags and swings when the body
    /// moves. Presentation only; simulation state is untouched.
    fn swing_hair(
        &mut self,
        asset: &Asset,
        key: usize,
        actor: u64,
        positions: &mut [[f32; 3]],
        segments: &[(Vec3, Vec3)],
        wind: Option<(f32, crate::wind::grid::Source)>,
    ) {
        let closest = |k: usize, p: Vec3| -> Vec3 {
            let (a, b) = segments[k];
            let ab = b - a;
            a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0., 1.)
        };
        let layout = self.hair_strands(asset);
        let points: usize = layout.iter().map(|s| s.1 as usize).sum();
        let clock = self.hair_motion.clock;
        let motion = self.hair_motion.strands.entry((actor, key)).or_insert_with(|| HairMotion {
            points: Vec::new(),
            previous: Vec::new(),
            bone: Vec::new(),
            tips: Vec::new(),
            seen: clock,
        });
        let fresh = motion.points.len() != points;
        motion.seen = clock;
        if fresh {
            motion.points.clear();
            motion.previous.clear();
            motion.bone.clear();
            motion.tips.clear();
        }
        // Opt-in wind: air over the hair's box, and the implicit drag factor
        // of one step (the swing steps once per drawn frame, taken as 1/60 s).
        let air = wind.and_then(|(response, source)| {
            let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for p in positions.iter().take(asset.geometry.positions.len()) {
                min = min.min(Vec3::from(*p));
                max = max.max(Vec3::from(*p));
            }
            (min.x <= max.x).then(|| (response / 60., source.lattice(min, max)))
        });
        self.hair_motion.wind_samples += air.as_ref().map_or(0, |_| 27);
        let mut at = 0;
        for &(first, count) in layout.iter() {
            let centres: Vec<Vec3> = (0..count)
                .map(|s| {
                    let v = (first + 2 * s) as usize;
                    (Vec3::from(positions[v]) + Vec3::from(positions[v + 1])) * 0.5
                })
                .collect();
            let centre = |s: u32| centres[s as usize];
            if fresh || centre(0).distance(motion.points[at]) > 0.5 {
                for s in 0..count {
                    if fresh {
                        motion.points.push(centre(s));
                        motion.previous.push(centre(s));
                        let nearest = (0..segments.len())
                            .min_by(|a, b| {
                                closest(*a, centre(s))
                                    .distance_squared(centre(s))
                                    .total_cmp(&closest(*b, centre(s)).distance_squared(centre(s)))
                            })
                            .unwrap_or(0);
                        motion.bone.push(nearest as u16);
                        if s + 1 == count {
                            motion.tips.push((at + s as usize) as u32);
                        }
                    } else {
                        motion.points[at + s as usize] = centre(s);
                        motion.previous[at + s as usize] = centre(s);
                    }
                }
                at += count as usize;
                continue;
            }
            // TressFX-style strand: velocity shock propagation, then fixed
            // substeps of Verlet, global shape (root only), local shape in
            // the frame of the parent segment, length and body side.
            let n = count as usize;
            let shock = centre(0) - motion.points[at];
            for k in 1..n {
                // Most of a sudden head move carries the whole strand along.
                motion.points[at + k] += shock * 0.7;
                motion.previous[at + k] += shock * 0.7;
            }
            motion.points[at] = centre(0);
            motion.previous[at] = centre(0);
            const SUBSTEPS: usize = 2;
            let h = 1. / (60. * SUBSTEPS as f32);
            let fall = Vec3::new(0., -9.81 * h * h, 0.);
            let rest = |k: usize| centre(k as u32);
            for _ in 0..SUBSTEPS {
                for k in 1..n {
                    let i = at + k;
                    let x = motion.points[i];
                    let mut velocity = (x - motion.previous[i]) * 0.9;
                    if let Some((c, lattice)) = &air {
                        // Drag toward the air relative to the point's own
                        // motion, implicit so any response stays stable.
                        velocity = (velocity + lattice.at(x) * (c * h)) / (1. + c * 0.5);
                    }
                    motion.previous[i] = x;
                    motion.points[i] = x + velocity + fall;
                }
                for k in 1..n {
                    let i = at + k;
                    let t = k as f32 / (n - 1).max(1) as f32;
                    let base = motion.points[i - 1];
                    let mut x = motion.points[i];
                    // Global shape: only near the root, so the style holds
                    // its volume where it leaves the head.
                    let global = 0.45 * (1. - t).powi(2) + 0.08;
                    x = x.lerp(rest(k), global);
                    // Local shape: the groomed bend between this segment and
                    // its parent, carried by the parent's current direction.
                    let parent_rest = if k == 1 { rest(1) - rest(0) } else { rest(k - 1) - rest(k - 2) };
                    let parent_now = if k == 1 { rest(1) - rest(0) } else { base - motion.points[i - 2] };
                    let turn = Quat::from_rotation_arc(
                        parent_rest.normalize_or(Vec3::NEG_Y),
                        parent_now.normalize_or(Vec3::NEG_Y),
                    );
                    let want = base + turn * (rest(k) - rest(k - 1));
                    x = x.lerp(want, 0.25 - 0.1 * t);
                    let length = rest(k).distance(rest(k - 1));
                    x = base + (x - base).normalize_or(want - base) * length;
                    // Never closer to the body than the groomed shape: drop
                    // the part of the swing that points into the nearest bone.
                    if let Some(&b) = motion.bone.get(i)
                        && (b as usize) < segments.len()
                    {
                        let target = rest(k);
                        let out = (target - closest(b as usize, target)).normalize_or_zero();
                        let inward = (x - target).dot(out);
                        if inward < 0. {
                            x -= out * inward;
                        }
                    }
                    motion.points[i] = x;
                }
            }
            for k in 1..n {
                let shift = (motion.points[at + k] - rest(k)).to_array();
                for v in [(first + 2 * k as u32) as usize, (first + 2 * k as u32 + 1) as usize] {
                    for c in 0..3 {
                        positions[v][c] += shift[c];
                    }
                }
            }
            at += count as usize;
        }
    }
}
pub(crate) fn avatar_world(p: &crate::npc_presentation::Pose, anchor: [f32; 3]) -> Mat4 {
    let rotation = Quat::from_rotation_y(-f32::from(p.yaw) * 0.01f32.to_radians())
        * Quat::from_rotation_x(f32::from(p.pitch) * 0.01f32.to_radians())
        * Quat::from_array(p.orientation).normalize();
    Mat4::from_scale_rotation_translation(
        Vec3::splat(p.scale),
        rotation,
        Vec3::from(anchor) + rotation * Vec3::from(p.offset),
    )
}
pub(crate) fn avatar_locals(asset: &Asset, p: &crate::npc_presentation::Pose) -> [Mat4; MAX_BONES] {
    let mut out = [Mat4::IDENTITY; MAX_BONES];
    if let Some(rig) = &asset.rig {
        let local = |bone: usize, clip: Option<u8>, tick: u32| {
            let value = clip
                .and_then(|i| {
                    asset.clips[i as usize]
                        .tracks
                        .iter()
                        .find(|t| t.bone as usize == bone)
                })
                .map_or_else(
                    || transform(rig.bones[bone].translation, rig.bones[bone].rotation),
                    |t| sample(t, tick),
                );
            if p.strip_root == Some(bone as u8) {
                let (_, r, mut t) = value.to_scale_rotation_translation();
                t.x = rig.bones[bone].translation[0];
                t.z = rig.bones[bone].translation[2];
                Mat4::from_rotation_translation(r, t)
            } else {
                value
            }
        };
        for (i, slot) in out.iter_mut().enumerate().take(rig.bones.len()) {
            let current = local(i, p.clip, p.clip_tick);
            *slot = if p.blend < 10000 {
                let before = local(i, p.previous_clip, p.previous_tick);
                let (_, ar, at) = before.to_scale_rotation_translation();
                let (_, br, bt) = current.to_scale_rotation_translation();
                let f = f32::from(p.blend) / 10000.;
                Mat4::from_rotation_translation(ar.slerp(br, f), at.lerp(bt, f))
            } else {
                current
            };
        }
        for j in &p.joints[..p.joint_count as usize] {
            out[j.bone as usize] = transform(j.translation, j.rotation);
        }
    }
    out
}
fn avatar_skeleton(asset: &Asset, p: &crate::npc_presentation::Pose) -> Skeleton {
    let count = asset.rig.as_ref().map_or(0, |r| r.bones.len());
    let mut out = Skeleton {
        clip_tick: p.clip.map(|_| p.clip_tick),
        posed: vec![Mat4::IDENTITY; count],
        skin: vec![Mat4::IDENTITY; count],
    };
    if let Some(rig) = &asset.rig {
        let bind = rig.bind_globals();
        out.posed
            .copy_from_slice(&crate::avatar_ik::globals(rig, &avatar_locals(asset, p))[..count]);
        for (i, mat) in bind.iter().enumerate().take(rig.bones.len()) {
            out.skin[i] = out.posed[i] * mat.inverse();
        }
    }
    out
}

impl Frame {
    /// The botanical selector changes static plants only. Unrelated rigs,
    /// attachments, avatars and aerodynamic geometry keep their posed draw data.
    pub(crate) fn botanical_input_generation(&self) -> Option<u64> {
        self.botanical_input_generation
    }
    pub(crate) fn botanical_static_draw(&self,index:usize)->bool {
        let Some(draw)=self.draws.get(index) else{return false;};
        let asset=&self.source.assets[draw.asset];
        !self.canonical_planet && draw.eligible && asset.rig.is_none() && asset.clips.is_empty()
            && !self.dynamic_material_assets.contains(&asset.id)
            && !self.wind_draws.contains(&index) && !self.wind_residency.contains(&draw.instance)
    }
    pub(crate) fn prepare_botanical_catalog(
        &mut self,
        document: &Document,
        input: &Frame,
    ) -> Result<Vec<crate::distant::selection::Draw>> {
        let mut static_catalog=document.clone();
        for a in &mut static_catalog.assets {a.rig=None;a.clips.clear();}
        let templates = self.prepare_proxy_catalog(&static_catalog)?;
        // Rebuilding the shared catalog from the authored assets loses the
        // terrain's derived normals and substrate. Transfer those attributes
        // once, before the catalog is reused for changing plant placements.
        if !input.canonical_planet && input.normal_overrides.iter().any(Option::is_some) {
            let mut copied = vec![false; templates.len()];
            for draw in input.draws.iter().filter(|d| d.shared) {
                let slot = draw.asset;
                if input.normal_overrides.get(slot).is_none_or(Option::is_none) {
                    continue;
                }
                let Some(template) = templates.get(slot) else { continue };
                if copied[slot]
                    || !Arc::ptr_eq(&document.assets[slot].geometry, &input.source.assets[slot].geometry)
                    || template.range.len() != draw.range.len()
                {
                    continue;
                }
                copied[slot] = true;
                let source = &input.shared_vertices[draw.range.clone()];
                let target = &mut self.shared_vertices[template.range.clone()];
                for (v, original) in target.iter_mut().zip(source) {
                    v.normal = original.normal;
                    v.material_projection_weights = original.material_projection_weights;
                }
            }
        }
        Ok(templates)
    }
    /// Per-frame inputs a derived frame (plant, Horizon and proxy paths)
    /// shares with the frame it was built from: the world wind, the plant
    /// wind uniform, the regional grass and the horizon. They change every
    /// frame even when the placements do not.
    pub(crate) fn follow_frame(&mut self,input:&Frame) {
        self.planet_grass.clone_from(&input.planet_grass);
        self.plant_wind.clone_from(&input.plant_wind);
        self.contact.clone_from(&input.contact);
        self.placement = input.placement;
        self.wind.clone_from(&input.wind);
        self.hair_wind.clone_from(&input.hair_wind);
        self.horizon_distance=input.horizon_distance;
        self.weather_sky = input.weather_sky;
        self.snow_tracks.clone_from(&input.snow_tracks);
        self.contact_waves.clone_from(&input.contact_waves);
        self.biome_lighting.clone_from(&input.biome_lighting);
        self.water_film.clone_from(&input.water_film);
        self.perennial.clone_from(&input.perennial);
        self.vehicle_vertices.clone_from(&input.vehicle_vertices);
        self.current_obstacles.clone_from(&input.current_obstacles);
        self.channel_materials.clone_from(&input.channel_materials);
    }
    pub(crate) fn set_botanical_instances(&mut self,document:&Document,templates:&[crate::distant::selection::Draw],input:&Frame)->Result<()> {
        self.follow_frame(input);
        if self.botanical_input_generation==Some(input.generation) && self.source.instances==document.instances && Arc::ptr_eq(&self.source.objects,&document.objects) {return Ok(());}
        // Same placements over an input whose static part held still: only
        // animated or unique-stream draws and their vertices follow it.
        if self.botanical_input_generation.is_some()
            && self.botanical_static==Some((input.draws.len(),input.vertices.len()))
            && Arc::ptr_eq(&self.source.objects,&document.objects)
            && self.source.instances==document.instances
            && self.botanical_followers.iter().all(|&(_,n)|input.draws.get(n).is_some())
        {
            let original_assets=input.source.assets.len();let added=(document.assets.len()-original_assets) as u32;
            self.vertices.clone_from(&input.vertices);
            for v in &mut self.vertices {if v.material as usize>original_assets {v.material+=added;}}
            for &(t,n) in &self.botanical_followers {
                let from=&input.draws[n];let target=&mut self.draws[t];
                target.world=from.world;target.color=from.color;target.range=from.range.clone();
            }
            self.wind_draws=input.wind_draws.iter().filter_map(|n|input.draws.get(*n)).filter_map(|d|self.draws.iter().position(|p|p.instance==d.instance)).collect();
            self.drawn_avatars.clone_from(&input.drawn_avatars);self.omitted_avatars=input.omitted_avatars;
            self.base_vertices=input.base_vertices;
            for (target,normal) in self.normal_overrides.iter_mut().zip(&input.normal_overrides){target.clone_from(normal);}
            self.generation=next_frame_generation();self.static_generation=input.static_generation;self.botanical_input_generation=Some(input.generation);
            return Ok(());
        }
        self.botanical_followers.clear();
        let input_index:std::collections::HashMap<_,_>=input.draws.iter().enumerate().map(|(n,d)|(d.instance.as_str(),n)).collect();
        let lookup:std::collections::HashMap<_,_>=document.assets.iter().enumerate().map(|(n,a)|(a.id.as_str(),n)).collect();
        let originals:std::collections::HashMap<_,_>=input.draws.iter().map(|d|(d.instance.as_str(),d)).collect();
        let original_assets=input.source.assets.len();let added=document.assets.len()-original_assets;
        self.vertices.clone_from(&input.vertices);
        for v in &mut self.vertices {if v.material as usize>original_assets {v.material+=added as u32;}}
        self.materials.truncate(document.assets.len()+1);
        self.materials.extend_from_slice(&input.materials[(original_assets+1).min(input.materials.len())..]);
        let mut drawn=0;
        for i in &document.instances {
            let slot=*lookup.get(i.asset.as_str()).ok_or_else(||invalid("Botanical placement source missing"))?;
            // Consumed avatar/hidden instances are represented elsewhere in the
            // input frame; never resurrect their undeformed source template.
            if slot<original_assets && !originals.contains_key(i.id.as_str()){continue;}
            let template=templates.get(slot).ok_or_else(||invalid("Botanical draw template missing"))?;
            let original=originals.get(i.id.as_str()).filter(|d|d.asset==slot).copied();
            let from=original.unwrap_or(template);
            if drawn==self.draws.len(){self.draws.push(from.clone());}
            let target=&mut self.draws[drawn];
            target.range=if from.shared {template.range.clone()}else{from.range.clone()};target.instance.clone_from(&i.id);target.asset=slot;target.material=from.material;
            target.world=if original.is_some(){from.world}else{transform(i.position,i.rotation)*Mat4::from_scale(Vec3::splat(i.scale))};
            target.color=if original.is_some(){from.color}else{i.color};target.eligible=from.eligible;target.shared=from.shared;target.repeated=true;
            if original.is_some() && target.material as usize>original_assets{target.material+=added as u32;}
            if original.is_some() {self.botanical_followers.push((drawn,input_index[i.id.as_str()]));}
            drawn+=1;
        }
        self.draws.truncate(drawn);
        self.legacy_unique_static=input.legacy_unique_static;
        self.dynamic_material_assets.clone_from(&input.dynamic_material_assets);
        self.wind_residency.clone_from(&input.wind_residency);
        self.wind_draws=input.wind_draws.iter().filter_map(|n|input.draws.get(*n)).filter_map(|d|self.draws.iter().position(|p|p.instance==d.instance)).collect();
        self.drawn_avatars.clone_from(&input.drawn_avatars);self.omitted_avatars=input.omitted_avatars;
        self.base_vertices=input.base_vertices;
        for (target,normal) in self.normal_overrides.iter_mut().zip(&input.normal_overrides){target.clone_from(normal);}
        self.source.clone_from(document);
        self.generation=next_frame_generation();self.static_generation=input.static_generation;self.botanical_input_generation=Some(input.generation);
        self.botanical_static=Some((input.draws.len(),input.vertices.len()));
        Ok(())
    }
}
