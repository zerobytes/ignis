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
mod compiler;
mod selection;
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
    #[serde(skip)]
    cached_bytes: std::sync::OnceLock<usize>,
}
impl Pack {
    pub(crate) fn byte_len(&self) -> usize {
        *self.cached_bytes.get_or_init(|| self.encode().len())
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"format":"IGL2","appearance_is_approximate":true,"assets":self.entries.iter().map(|e|serde_json::json!({"asset":e.source,"source_triangles":e.triangles,"levels":e.levels.iter().map(|l|serde_json::json!({"triangles":l.asset.geometry.triangles.len(),"clusters":l.clusters,"maximum_diameter_px":l.diameter_px})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
    }
    pub fn filtered(&self, doc: &meshes::Document) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .filter(|e| {
                    doc.assets
                        .iter()
                        .any(|a| a.id == e.source && crate::distant::digest(a) == e.hash)
                })
                .cloned()
                .collect(),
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
        Ok(())
    }
}
pub fn compile(doc: &meshes::Document, skip: &std::collections::BTreeSet<String>) -> Result<Pack> {
    compiler::compile(doc, skip)
}
