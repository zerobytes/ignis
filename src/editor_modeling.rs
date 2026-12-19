//! Native/MCP modeling session boundary. Geometry and validation remain in the shared engine.
use crate::{
    mesh_modeling::{Operation, Report},
    mesh_topology::{Components, Reference, Selection},
    meshes,
    model::{Result, Scene, invalid},
    service::Service,
};

fn modeling_asset<'a>(service: &'a Service, instance: &str) -> Result<&'a str> {
    if service.engine.playing {
        return Err(invalid("Pause simulation before component modeling"));
    }
    let i = service
        .engine
        .scene
        .meshes
        .instances
        .iter()
        .find(|i| i.id == instance)
        .ok_or_else(|| invalid("Modeling mesh instance not found"))?;
    if i.playback.is_some() || i.attachment.is_some() {
        return Err(invalid(
            "Edit the rest mesh without active animation/attachment before modeling",
        ));
    }
    Ok(&i.asset)
}

fn edit(asset: &str, reference: &Reference, operation: &Operation) -> meshes::Edit {
    meshes::Edit::ModelSelection {
        asset: asset.to_owned(),
        reference: reference.clone(),
        operation: operation.clone(),
    }
}

pub fn preview(
    service: &Service,
    instance: &str,
    reference: &Reference,
    operation: &Operation,
) -> Result<(Scene, Report)> {
    let asset = modeling_asset(service, instance)?;
    service
        .engine
        .prepare_modeling(edit(asset, reference, operation))
}

pub fn execute(
    service: &mut Service,
    instance: &str,
    reference: &Reference,
    operation: &Operation,
    preview_only: bool,
) -> Result<serde_json::Value> {
    if preview_only {
        let (scene, report) = preview(service, instance, reference, operation)?;
        return Ok(serde_json::json!({"scene":scene,"modeling_report":report}));
    }
    let asset = modeling_asset(service, instance)?.to_owned();
    let report = service
        .engine
        .apply_modeling(edit(&asset, reference, operation))?;
    let mut data = service.engine.modeling_response(&report);
    service.select_mesh(Some(instance.into()))?;
    service.engine.select_mesh_components(Some(Selection {
        asset,
        reference: service.engine.mesh_reference(),
        components: Components::Faces {
            indices: report.selected_faces,
        },
    }))?;
    data["selection"] = serde_json::to_value(service.engine.selected_mesh_components())
        .expect("selection serializes");
    Ok(data)
}
