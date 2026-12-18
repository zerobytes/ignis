//! Publish a generated rig and any attached meshes in one undoable edit.
use super::{Asset, Attachment, Edit, Instance, Playback};
use crate::{
    engine::{Engine, SceneEdit},
    model::{Result, invalid},
};
use glam::{Quat, Vec3};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Publish {
    /// New asset and instance identifier. Existing names are protected.
    pub(crate) id: String,
    pub(crate) expected_revision: u64,
}

pub(crate) fn prepare(
    engine: &Engine,
    publish: &Option<Publish>,
    position: [f32; 3],
) -> Result<()> {
    if let Some(p) = publish {
        engine.guard(Some(p.expected_revision))?;
        if engine.playing || engine.planet_active() {
            return Err(invalid("Pause an ordinary scene to publish meshes"));
        }
        let doc = &engine.scene.meshes;
        if doc.assets.iter().any(|a| a.id == p.id) || doc.instances.iter().any(|a| a.id == p.id) {
            return Err(invalid("Choose a new asset and instance id"));
        }
    }
    let origin = Vec3::from(position);
    if !origin.is_finite() || origin.abs().max_element() > 9990. {
        return Err(invalid("Invalid mesh origin"));
    }
    Ok(())
}

pub(crate) fn publish_tinted(
    engine: &mut Engine,
    assets: Vec<Asset>,
    position: [f32; 3],
    tint: [f32; 3],
) -> Result<()> {
    let mut edits = Vec::with_capacity(assets.len() * 2);
    let parent = assets
        .first()
        .ok_or_else(|| invalid("Expected a generated mesh"))?
        .id
        .clone();
    for (index, asset) in assets.into_iter().enumerate() {
        let doc = &engine.scene.meshes;
        if doc.assets.iter().any(|a| a.id == asset.id)
            || doc.instances.iter().any(|i| i.id == asset.id)
        {
            return Err(invalid(format!(
                "Asset or instance already exists: {}",
                asset.id
            )));
        }
        let instance = Instance {
            id: asset.id.clone(),
            asset: asset.id.clone(),
            position: if index == 0 { position } else { [0.; 3] },
            rotation: Quat::IDENTITY.into(),
            scale: 1.,
            color: if index == 0 && asset.material.procedural.is_none() {
                tint
            } else {
                [1.; 3]
            },
            attachment: (index != 0).then(|| Attachment {
                parent: parent.clone(),
                bone: None,
            }),
            playback: asset.clips.first().map(|clip| Playback {
                clip: clip.id.clone(),
                offset_ticks: 0,
                looping: false,
            }),
        };
        edits.push(SceneEdit::Mesh {
            edit: Edit::PutAsset { asset },
        });
        edits.push(SceneEdit::Mesh {
            edit: Edit::PutInstance { instance },
        });
    }
    engine.apply_edits(edits.into_iter())
}
