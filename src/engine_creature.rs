//! Creature commands and the per-actor creature presentation drawn each frame.
use super::*;
use crate::creature::{Compiled, Document, Operation as Op, runtime};
use glam::Vec3;
use std::{collections::BTreeMap, sync::Arc};

/// Visual-only state: compiled documents and per-actor pipeline state. Not
/// part of checkpoints, replays or saves; it is rebuilt from physical state.
#[derive(Default)]
pub struct Presentation {
    compiled: BTreeMap<String, (Signature, Arc<Compiled>)>,
    actors: BTreeMap<String, (String, runtime::State)>,
    reports: BTreeMap<String, Value>,
    /// Hair rope motion carried between render frames.
    hair: crate::meshes::HairMotions,
}
#[derive(PartialEq)]
struct Signature(usize, Vec<usize>);
fn signature(document: &Arc<Document>, assets: &[crate::meshes::Asset]) -> Signature {
    let mut parts = Vec::new();
    for a in assets
        .iter()
        .filter(|a| a.id == document.asset || document.attachments.iter().any(|x| x.asset == a.id))
    {
        parts.push(Arc::as_ptr(&a.geometry) as usize);
        parts.extend(a.rig.as_ref().map(|r| Arc::as_ptr(r) as usize));
        parts.extend(a.clips.iter().map(|c| Arc::as_ptr(c) as usize));
    }
    Signature(Arc::as_ptr(document) as usize, parts)
}

impl Engine {
    /// Adds or replaces an imported character asset (an undoable scene edit).
    pub(crate) fn put_creature_asset(&mut self, asset: crate::meshes::Asset) -> Result<()> {
        if self.playing || self.planet_active() {
            return Err(invalid("Pause the ordinary scene before importing assets"));
        }
        self.apply_edits(std::iter::once(SceneEdit::Mesh {
            edit: crate::meshes::Edit::PutAsset { asset },
        }))?;
        Ok(())
    }
    pub(crate) fn creature_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect => {
                let actors: Vec<_> = self
                    .scene
                    .entities
                    .iter()
                    .chain(&self.scene.npc_templates)
                    .filter_map(|e| {
                        e.creature
                            .as_ref()
                            .map(|c| json!({"entity": e.id, "creature": c}))
                    })
                    .collect();
                Ok(json!({
                    "registered": crate::creature::registry::registry().names(),
                    "creatures": self.scene.creatures,
                    "actors": actors,
                }))
            }
            Op::Template { name } => crate::creature::template(name),
            Op::RigSummary { asset } => {
                crate::creature::rig_summary(self.scene.meshes.asset(asset)?)
            }
            Op::Validate { document } => {
                let compiled = document.compile(&self.scene.meshes.assets)?;
                Ok(json!({
                    "valid": true,
                    "parts": compiled.parts.iter().map(|p| json!({
                        "id": p.id, "kind": p.kind, "bones": p.bones.len(),
                        "limb": p.limb.as_ref().map(|l| json!({
                            "support": l.support,
                            "pole": l.chain.pole,
                            "sole_offset": l.chain.sole_offset,
                        })),
                        "behaviors": p.behaviors.len(),
                    })).collect::<Vec<_>>(),
                    "gaits": compiled.gaits.iter().map(|g| json!({
                        "name": g.name, "speed": g.speed, "stride": g.stride, "contacts": g.contacts.len(),
                    })).collect::<Vec<_>>(),
                    "height_asset_units": compiled.height,
                }))
            }
            Op::Put { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring creatures",
                    ));
                }
                self.apply_edits(std::iter::once(SceneEdit::PutCreature {
                    document: Arc::new((**document).clone()),
                }))?;
                Ok(json!({"creature": document.id, "revision": self.revision}))
            }
            Op::Remove { id } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring creatures",
                    ));
                }
                self.apply_edits(std::iter::once(SceneEdit::RemoveCreature {
                    id: id.clone(),
                }))?;
                Ok(json!({"removed": id, "revision": self.revision}))
            }
            Op::Derive {
                creature,
                id,
                asset,
                proportions,
            } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring creatures",
                    ));
                }
                let source = self
                    .scene
                    .creatures
                    .iter()
                    .find(|c| c.id == *creature)
                    .ok_or_else(|| invalid(format!("Unknown creature {creature}")))?;
                let compiled = source.compile(&self.scene.meshes.assets)?;
                let derived = crate::creature::proportions::derive(
                    &compiled,
                    &self.scene.meshes.assets,
                    id,
                    asset,
                    proportions,
                )?;
                derived.document.compile(
                    &derived
                        .assets
                        .iter()
                        .chain(&self.scene.meshes.assets)
                        .cloned()
                        .collect::<Vec<_>>(),
                )?;
                let ids: Vec<String> = derived.assets.iter().map(|a| a.id.clone()).collect();
                let height = derived.document.reference_height;
                let mut edits: Vec<SceneEdit> = derived
                    .assets
                    .into_iter()
                    .map(|asset| SceneEdit::Mesh {
                        edit: crate::meshes::Edit::PutAsset { asset },
                    })
                    .collect();
                edits.push(SceneEdit::PutCreature {
                    document: Arc::new(derived.document),
                });
                self.apply_edits(edits.into_iter())?;
                Ok(
                    json!({"creature": id, "assets": ids, "reference_height": height, "revision": self.revision}),
                )
            }
            Op::Groom { body, asset, groom } => {
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause the ordinary scene before authoring creatures"));
                }
                let source = self
                    .scene
                    .meshes
                    .assets
                    .iter()
                    .find(|a| a.id == *body)
                    .ok_or_else(|| invalid(format!("Unknown body asset {body}")))?;
                let (hair, mut report) = crate::creature::groom::grow(source, asset, groom)?;
                let mut scene = self.staged_edits(std::iter::once(SceneEdit::Mesh {
                    edit: crate::meshes::Edit::PutAsset { asset: hair },
                }))?;
                // Files keep the recipe, not the strands.
                let recipe = crate::creature::groom::Recipe {
                    asset: asset.clone(),
                    body: body.clone(),
                    groom: (**groom).clone(),
                    material: None,
                };
                match scene.grooms.iter_mut().find(|r| r.asset == *asset) {
                    Some(r) => *r = recipe,
                    None => scene.grooms.push(recipe),
                }
                scene.version = scene.version.max(if groom.wind_response > 0. {
                    crate::creature::groom::WIND_SCENE_VERSION
                } else {
                    crate::creature::groom::SCENE_VERSION
                });
                self.replace(scene)?;
                report["recipe_stored"] = serde_json::json!(true);
                Ok(report)
            }
            Op::ImportGltf { .. } => Err(invalid(
                "glTF import reads project files: use the editor service",
            )),
            Op::Report { entity } => {
                // Drawing a frame advances the presentation to this tick.
                let _ = self.render_frame();
                let p = self.creatures.lock().unwrap_or_else(|e| e.into_inner());
                p.reports
                    .get(entity)
                    .cloned()
                    .ok_or_else(|| invalid(format!("No creature presentation for {entity}")))
            }
        }
    }

    /// Animates and skins every visible creature actor. Returns the entity
    /// indices drawn, whose placeholder boxes are then omitted.
    pub(crate) fn append_creatures(
        &self,
        frame: &mut crate::render::RenderFrame,
        meshes: &crate::meshes::Document,
        hidden: Option<usize>,
    ) -> Vec<usize> {
        let scene = self.simulation.definitions();
        if scene.creatures.is_empty() {
            return vec![];
        }
        let mut p = self.creatures.lock().unwrap_or_else(|e| e.into_inner());
        let p = &mut *p;
        let clock = self.simulation.tick as f64 * f64::from(FIXED_DT);
        let mut drawn = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        std::mem::swap(&mut p.hair, &mut frame.meshes.hair_motion);
        for (index, e) in scene.entities.iter().enumerate() {
            let Some(creature) = &e.creature else {
                continue;
            };
            if e.visible == Some(false)
                || hidden.is_some_and(|h| self.simulation.actors.entity(h as u16) == index)
            {
                continue;
            }
            let Some(document) = scene.creatures.iter().find(|c| c.id == *creature) else {
                continue;
            };
            let sig = signature(document, &self.scene.meshes.assets);
            let compiled = match p.compiled.get(creature) {
                Some((s, c)) if *s == sig => c.clone(),
                _ => match document.compile(&self.scene.meshes.assets) {
                    Ok(c) => {
                        let c = Arc::new(c);
                        p.compiled.insert(creature.clone(), (sig, c.clone()));
                        c
                    }
                    Err(_) => continue,
                },
            };
            let Some((base, height, grounded, velocity)) = self.simulation.creature_body(&e.id)
            else {
                continue;
            };
            let Some(asset) = meshes.assets.iter().position(|a| a.id == document.asset) else {
                continue;
            };
            let life = self
                .simulation
                .actors
                .entity_reference(index)
                .map_or(0, |_| {
                    self.simulation.vitality.state.lives
                        [self.simulation.actors.slot(index) as usize]
                });
            let npc = self.simulation.npcs.get(&e.id);
            let heading = npc
                .filter(|_| velocity.x.hypot(velocity.z) < 0.1)
                .map(|n| -n.facing_degrees.to_radians());
            let input = runtime::Input {
                life,
                clock,
                base,
                velocity,
                grounded,
                height,
                heading,
                look: None,
                signals: BTreeMap::new(),
                mode: self
                    .simulation
                    .drive_modes
                    .get(self.simulation.actors.slot(index) as usize)
                    .copied()
                    .unwrap_or_default(),
            };
            let entry = p
                .actors
                .entry(e.id.clone())
                .or_insert_with(|| (creature.clone(), runtime::State::default()));
            if entry.0 != *creature {
                *entry = (creature.clone(), runtime::State::default());
            }
            let id = e.id.clone();
            let mut ground = |from: Vec3, d: f32| self.simulation.creature_ground(&id, from, d);
            let out = runtime::animate(&compiled, &mut entry.1, &input, &mut ground);
            let attachments: Vec<_> = compiled
                .attachments
                .iter()
                .filter_map(|(a, bone)| {
                    meshes
                        .assets
                        .iter()
                        .position(|x| x.id == *a)
                        .map(|i| (i, *bone))
                })
                .collect();
            let actor = self
                .simulation
                .actors
                .entity_reference(index)
                .map_or(index as u64, |r| r.instance);
            if frame
                .meshes
                .append_creature(
                    meshes,
                    asset,
                    &out.locals,
                    out.world,
                    e.color,
                    actor,
                    &attachments,
                )
                .is_ok()
            {
                drawn.push(index);
                let hair: Vec<_> = frame
                    .meshes
                    .hair_motion
                    .tips(actor)
                    .into_iter()
                    .map(|(a, tip, strands)| json!({"asset": meshes.assets[a].id, "strands": strands, "mean_tip": tip}))
                    .collect();
                p.reports.insert(e.id.clone(), json!({"tick": self.simulation.tick, "state": out.report, "events": out.events, "hair": hair, "hair_wind_samples": frame.meshes.hair_motion.wind_samples}));
            }
            seen.insert(e.id.clone());
        }
        std::mem::swap(&mut p.hair, &mut frame.meshes.hair_motion);
        p.actors.retain(|id, _| seen.contains(id));
        p.reports.retain(|id, _| seen.contains(id));
        drawn
    }
}
