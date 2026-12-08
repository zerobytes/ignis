use super::*;
use crate::granular::document::{self as g, Operation as Op};
impl Engine {
    pub(crate) fn rocks_command(&mut self, operation: &crate::rocks::Operation) -> Result<Value> {
        use crate::rocks::Operation as R;
        match operation {
            R::Generate { recipe } => {
                let rock = crate::rocks::generate(recipe)?;
                Ok(crate::rocks::summary(recipe, &rock))
            }
            R::Place {
                id,
                recipe,
                position,
                yaw_degrees,
                scale,
                color,
                collision,
                material,
            } => {
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause the ordinary scene before placing rocks"));
                }
                if id.is_empty() || id.len() > 59 {
                    return Err(invalid(
                        "Rock ID must be 1..59 ASCII letters, digits, _ or -",
                    ));
                }
                if !position
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 100_000.)
                    || !yaw_degrees.is_finite()
                    || !scale.is_finite()
                    || !(0.01..=100.).contains(scale)
                    || !color
                        .iter()
                        .all(|c| c.is_finite() && (0. ..=1.).contains(c))
                {
                    return Err(invalid(
                        "Rock placement needs a finite position, yaw, scale 0.01..100 and color 0..1",
                    ));
                }
                let rock = crate::rocks::generate(recipe)?;
                let summary = crate::rocks::summary(recipe, &rock);
                let asset = crate::meshes::Asset {
                    id: format!("rock-{id}"),
                    geometry: std::sync::Arc::new(rock.geometry),
                    shading: if recipe.smooth() {
                        crate::meshes::Shading::Smooth
                    } else {
                        crate::meshes::Shading::Flat
                    },
                    material: material.as_deref().cloned().unwrap_or_default(),
                    rig: None,
                    clips: Vec::new(),
                };
                let instance = crate::meshes::Instance {
                    id: id.clone(),
                    asset: asset.id.clone(),
                    position: *position,
                    rotation: glam::Quat::from_rotation_y(yaw_degrees.to_radians()).to_array(),
                    scale: *scale,
                    color: *color,
                    playback: None,
                    attachment: None,
                };
                self.apply_edits(
                    [
                        SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutAsset { asset },
                        },
                        SceneEdit::Mesh {
                            edit: crate::meshes::Edit::PutInstance { instance },
                        },
                        SceneEdit::SetMeshCollision {
                            instance: id.clone(),
                            enabled: *collision,
                        },
                    ]
                    .into_iter(),
                )?;
                Ok(json!({"placed": id, "rock": summary}))
            }
        }
    }

    pub(crate) fn granular_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect {
                stones,
                region,
                limit,
            } => {
                if let Some(r) = region {
                    r.validate()?;
                }
                if *limit > g::MAX_INSPECT_STONES {
                    return Err(invalid("Granular inspect limit is at most2000 stones"));
                }
                let mut out = self
                    .simulation
                    .inspect_granular(*stones, region.as_ref(), *limit);
                if !self.scene.granular.is_empty() {
                    out["document"] = json!(self.scene.granular);
                }
                Ok(out)
            }
            Op::Replace { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring a granular world",
                    ));
                }
                document.validate(self.scene.version.max(g::SCENE_VERSION))?;
                self.apply_edits(std::iter::once(SceneEdit::SetGranular {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_granular(false, None, 0))
            }
            Op::Act { actions } => {
                if self.planet_active() || !self.simulation.granular.is_active() {
                    return Err(invalid(
                        "Granular actions require an ordinary scene with a granular document",
                    ));
                }
                if let Some(error) = &self.simulation.granular.halted {
                    return Err(invalid(format!(
                        "Granular world halted ({error}); reset the scene"
                    )));
                }
                if actions.is_empty() || actions.len() > g::MAX_ACTIONS_PER_TICK {
                    return Err(invalid("Granular act requires1..64 actions"));
                }
                let document = self.simulation.granular.document.clone();
                for action in actions {
                    action.validate(&document)?;
                }
                // All validated before any is queued.
                self.simulation.queue_granular(actions)?;
                Ok(
                    json!({"queued":actions.len(),"apply_tick":self.simulation.tick + 1,
                    "last_event":self.simulation.mechanics.sequence}),
                )
            }
            Op::Pick { origin, direction } => {
                if !origin.iter().chain(direction).all(|v| v.is_finite())
                    || direction.iter().all(|v| *v == 0.)
                {
                    return Err(invalid("Pick needs a finite origin and nonzero direction"));
                }
                Ok(self.simulation.pick_granular(*origin, *direction))
            }
            Op::Events { after, filter } => {
                let mut filter = filter.clone().unwrap_or_default();
                if filter.subject_tags.is_empty() && filter.subject.is_none() {
                    filter.subject_tags.push("granular".into());
                }
                let events = self
                    .simulation
                    .mechanics
                    .events_after(*after, Some(&filter));
                Ok(
                    json!({"events":events,"last":self.simulation.mechanics.sequence,
                    "dropped":self.simulation.mechanics.dropped,"tick":self.simulation.tick}),
                )
            }
        }
    }
}
