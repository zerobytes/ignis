//! Command responses for parametric profiles. Only preview needs a whole
//! candidate scene to check constraints outside the profile document.
use super::{Document, Edit};
use crate::{
    meshes,
    model::{Result, Scene},
};
use serde_json::{Value, json};

pub(crate) fn preview(scene: &Scene, edit: Edit) -> Result<Value> {
    let mut candidate = scene.clone();
    candidate.plants.apply(edit, &mut candidate.meshes)?;
    candidate
        .plants
        .rebuild_connections(&mut candidate.meshes)?;
    candidate.validate()?;
    Ok(json!({"plants": candidate.plants, "assets": candidate.meshes.assets}))
}

pub(crate) fn definitions(doc: &Document) -> Value {
    let definitions = doc
        .entries
        .iter()
        .map(|e| &e.definition)
        .collect::<Vec<_>>();
    json!({"plants": definitions})
}

pub(crate) fn inspect(doc: &Document, id: &str) -> Result<Value> {
    let entry = doc.entry(id)?;
    let evaluated = entry.evaluate()?;
    Ok(json!({"plant": entry, "report": evaluated.report}))
}

pub(crate) fn sampling(doc: &Document, id: &str, revision: u64) -> Result<Value> {
    let entry = doc.entry(id)?;
    Ok(json!({
        "id": id,
        "revision": revision,
        "sampling": entry.definition.sample()?,
    }))
}

pub(crate) fn connections(doc: &Document, meshes: &meshes::Document) -> Result<Value> {
    Ok(json!({
        "connections": doc.connections,
        "reports": doc.connection_reports(meshes)?,
    }))
}
