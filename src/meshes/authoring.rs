//! Mesh queries and candidate edits. The session owns revision checks,
//! transaction history and the choice to select a modeling result.
use super::{Document, Edit, MAX_TICK};
use crate::{
    mesh_material_domain,
    mesh_modeling::Report,
    mesh_topology::{Reference, Selection, Topology},
    model::{Result, Scene, invalid},
};
use serde_json::{Value, json};

pub(crate) struct PreparedEdit {
    scene: Scene,
    report: Option<Report>,
}

impl PreparedEdit {
    pub(crate) fn prepare(source: &Scene, edit: Edit) -> Result<Self> {
        let mut scene = source.clone();
        let report = scene.plants.apply_mesh_report(edit, &mut scene.meshes)?;
        scene.plants.rebuild_connections(&mut scene.meshes)?;
        scene.validate()?;
        Ok(Self { scene, report })
    }

    pub(crate) fn preview(self) -> Value {
        let mut data = json!({"meshes":self.scene.meshes,"plants":self.scene.plants});
        if let Some(report) = self.report {
            data["modeling_report"] = json!(report);
        }
        data
    }

    pub(crate) fn into_modeling(self) -> Result<(Scene, Report)> {
        let report = self
            .report
            .ok_or_else(|| invalid("Expected a component modeling operation"))?;
        Ok((self.scene, report))
    }
}

impl Document {
    pub(crate) fn inspect_meshes(&self, tick: u64) -> Value {
        let assets = self
            .assets
            .iter()
            .map(|asset| {
                json!({
                    "id": asset.id,
                    "vertices": asset.geometry.positions.len(),
                    "triangles": asset.geometry.triangles.len(),
                    "bones": asset.rig.as_ref().map_or(0, |rig| rig.bones.len()),
                    "clips": asset.clips.iter().map(|clip| &clip.id).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        let mut data = json!({
            "tick": tick,
            "limits": {
                "assets": null, "instances": null,
                "asset_vertices": u32::MAX, "asset_triangles": u32::MAX,
                "total_vertices": null, "total_triangles": null, "draw_triangles": null,
                "basis": "host memory and active device resource limits; u32 mesh indices",
            },
            "objects": self.objects,
            "instances": self.instances,
        });
        data["assets"] = Value::Array(assets);
        data
    }

    fn topology(&self, asset: &str) -> Result<Topology> {
        Topology::inspect(&self.asset(asset)?.geometry)
    }

    pub(crate) fn canonicalize_selection(&self, mut selection: Selection) -> Result<Selection> {
        selection.components = self
            .topology(&selection.asset)?
            .canonicalize(&selection.components)?;
        Ok(selection)
    }

    pub(crate) fn inspect_topology(&self, asset: &str, reference: Reference) -> Result<Value> {
        let topology = self.topology(asset)?;
        Ok(json!({"asset":asset,"reference":reference,"topology":topology}))
    }

    pub(crate) fn inspect_islands(&self, asset: &str, reference: Reference) -> Result<Value> {
        let islands = self.islands(asset)?;
        Ok(json!({"asset":asset,"reference":reference,"topology":islands}))
    }

    pub(crate) fn inspect_boundaries(&self, asset: &str, reference: Reference) -> Result<Value> {
        let boundaries = crate::mesh_bridge::boundaries(&self.asset(asset)?.geometry)?;
        Ok(json!({"asset":asset,"reference":reference,"boundaries":boundaries}))
    }

    pub(crate) fn inspect_material_domain(
        &self,
        asset: &str,
        reference: Reference,
        faces: Option<&[u32]>,
        options: &mesh_material_domain::Options,
    ) -> Result<Value> {
        let report = mesh_material_domain::inspect(&self.asset(asset)?.geometry, faces, options)?;
        Ok(json!({"asset":asset,"reference":reference,"report":report}))
    }

    pub(crate) fn inspect_normals(
        &self,
        instance: &str,
        reference: Reference,
        tick: u64,
        faces: Option<&[u32]>,
        sample_limit: u8,
    ) -> Result<Value> {
        let report = crate::mesh_normals::inspect(self, instance, tick, faces, sample_limit)?;
        Ok(json!({"instance":instance,"reference":reference,"report":report}))
    }

    pub(crate) fn inspect_pose(
        &self,
        instance: &str,
        tick: Option<u64>,
        current_tick: u64,
    ) -> Result<Value> {
        // Only explicit queries have a horizon. A continuous session may be older.
        if tick.is_some_and(|t| t > u64::from(MAX_TICK)) {
            return Err(invalid(format!(
                "Mesh pose query tick must be <={MAX_TICK}"
            )));
        }
        Ok(json!({"pose":self.pose(instance,tick.unwrap_or(current_tick))?}))
    }
}
