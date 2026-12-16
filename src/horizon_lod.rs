//! Generic, approximate static-mesh LODs. Source materials/physics remain authoritative.
//! Disconnected surface patches are compiled into spatial cutout cards; connected
//! surfaces use reduced source vertices. No botanical recipe or species lookup.
use crate::{
    materials::{
        self,
        recipe::{Fixed, Procedural, Recipe, Sample},
    },
    meshes::{self, Asset, Geometry, Shading},
    model::{Result, invalid},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
pub(crate) mod codec;
pub(crate) mod compiler;
pub mod generated;
pub mod clusters;
mod regions;
mod selection;
pub(crate) use regions::ordered_geometry;
pub use regions::{Region, RegionSource};
pub(crate) use selection::State;
const MAGIC: &[u8; 8] = b"IGLOD2\0\0";
#[derive(Clone, Serialize, Deserialize)]
pub struct Level {
    pub diameter_px: f32,
    pub asset: Asset,
    pub normals: Arc<Vec<[f32; 3]>>,
    pub clusters: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub source: String,
    pub hash: [u8; 32],
    pub triangles: usize,
    pub center: [f32; 3],
    pub radius: f32,
    pub levels: Vec<Level>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Pack {
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub regions: Vec<RegionSource>,
    #[serde(skip)]
    cached_bytes: std::sync::OnceLock<usize>,
}
impl Pack {
    pub(crate) fn byte_len(&self) -> usize {
        *self.cached_bytes.get_or_init(|| self.encode().len())
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"format":"IGL2","appearance_is_approximate":true,"visibility_regions":self.regions.iter().map(|r|serde_json::json!({"asset":r.asset,"triangles":r.triangles,"regions":r.nodes.len()})).collect::<Vec<_>>(),"assets":self.entries.iter().map(|e|serde_json::json!({"asset":e.source,"source_triangles":e.triangles,"levels":e.levels.iter().map(|l|serde_json::json!({"triangles":l.asset.geometry.triangles.len(),"clusters":l.clusters,"maximum_diameter_px":l.diameter_px})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
    }
    pub fn filtered(&self, doc: &meshes::Document) -> Self {
        let entries: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                doc.assets
                    .iter()
                    .any(|a| a.id == e.source && crate::distant::digest(a) == e.hash)
            })
            .cloned()
            .collect();
        let regions = self
            .regions
            .iter()
            .filter(|r| {
                doc.assets
                    .iter()
                    .chain(
                        entries
                            .iter()
                            .flat_map(|e| e.levels.iter().map(|l| &l.asset)),
                    )
                    .any(|a| a.id == r.asset && r.matches(a))
            })
            .cloned()
            .collect();
        Self {
            entries,
            regions,
            ..Default::default()
        }
    }
    pub(crate) fn validate(&self, doc: &meshes::Document) -> Result<()> {
        let mut names = std::collections::BTreeSet::new();
        let mut representations = std::collections::BTreeSet::new();
        if self.entries.len() > doc.assets.len() {
            return Err(invalid("IGL2 entry count exceeds source"));
        }
        for e in &self.entries {
            let source = doc
                .assets
                .iter()
                .find(|a| a.id == e.source)
                .ok_or_else(|| invalid("IGL2 source missing"))?;
            if !names.insert(&e.source)
                || crate::distant::digest(source) != e.hash
                || e.triangles != source.geometry.triangles.len()
                || !Vec3::from(e.center).is_finite()
                || !e.radius.is_finite()
                || e.radius <= 0.
                || e.levels.is_empty()
                || e.levels.len() > 3
                || source.geometry.positions.iter().any(|p| {
                    Vec3::from(*p).distance(Vec3::from(e.center)) > e.radius * (1. + 1e-5) + 1e-6
                })
            {
                return Err(invalid("Invalid IGL2 source/levels/bounds"));
            }
            let mut threshold = f32::INFINITY;
            for l in &e.levels {
                if !representations.insert(&l.asset.id)
                    || !l.diameter_px.is_finite()
                    || l.diameter_px <= 0.
                    || l.diameter_px >= threshold
                    || l.asset.geometry.triangles.len() >= e.triangles
                    || l.normals.len() != l.asset.geometry.positions.len()
                    || l.normals.iter().any(|n| {
                        !Vec3::from(*n).is_finite()
                            || (Vec3::from(*n).length_squared() - 1.).abs() > 0.001
                    })
                    || doc.assets.iter().any(|a| a.id == l.asset.id)
                {
                    return Err(invalid("Invalid IGL2 representation"));
                }
                threshold = l.diameter_px;
                meshes::Document {
                    objects: Default::default(),
                    assets: vec![l.asset.clone()],
                    instances: vec![],
                }
                .validate()?;
            }
        }
        let mut names = std::collections::BTreeSet::new();
        for r in &self.regions {
            if !names.insert(&r.asset) {
                return Err(invalid("Duplicate visibility region source"));
            }
            let a = doc
                .assets
                .iter()
                .chain(
                    self.entries
                        .iter()
                        .flat_map(|e| e.levels.iter().map(|l| &l.asset)),
                )
                .find(|a| a.id == r.asset)
                .ok_or_else(|| invalid("Visibility region source missing"))?;
            r.validate(a)?;
        }
        Ok(())
    }
    pub(crate) fn compile_regions(&mut self, doc: &meshes::Document) {
        self.regions = doc
            .assets
            .iter()
            .chain(
                self.entries
                    .iter()
                    .flat_map(|e| e.levels.iter().map(|l| &l.asset)),
            )
            .filter_map(RegionSource::compile)
            .collect();
        self.cached_bytes.take();
    }
}
pub fn compile(doc: &meshes::Document, skip: &std::collections::BTreeSet<String>) -> Result<Pack> {
    compiler::compile(doc, skip)
}
