//! Explicit transactional world preparation. Never called from a frame update.
use super::*;
use crate::{
    botany::{self as b, moss_world as w},
    engine::SceneEdit,
    meshes,
};
use std::collections::BTreeSet;

impl Service {
    fn world_moss_editor(&self) -> Result<()> {
        if self.engine.playing
            || self.remote_client()
            || self.engine.planet_active()
            || self.botany.preview.is_some()
            || self.botany.physics.is_some()
        {
            return Err(invalid(
                "Prepare world moss in the paused local editor, with botanical preview/physics closed",
            ));
        }
        Ok(())
    }
    pub(super) fn set_world_moss_environment(
        &mut self,
        prefixes: &[String],
        environment: &w::Environment,
    ) -> Result<Value> {
        self.world_moss_editor()?;
        environment.validate()?;
        let mut recipes = self.engine.scene.botany.clone();
        let mut changed = vec![];
        for r in &mut recipes {
            if !prefixes.is_empty() && !prefixes.contains(&r.prefix) {
                continue;
            }
            let Some(layer) = &mut r.settings.moss_layer else {
                continue;
            };
            let world = layer.world.get_or_insert_with(Default::default);
            if world.environment != *environment {
                for p in &mut world.prepared {
                    if p.target.environment.is_none() {
                        p.stale = true;
                    }
                }
            }
            world.environment = environment.clone();
            r.version = b::VERSION;
            r.validate()?;
            changed.push(r.prefix.clone());
        }
        if changed.is_empty() || prefixes.iter().any(|p| !changed.contains(p)) {
            return Err(invalid(
                "Select existing botanical sources with a moss layer",
            ));
        }
        let result = self.engine.execute(
            Command::EditScene {
                edits: vec![SceneEdit::SetBotany { recipes }],
            }
            .into(),
        )?;
        self.botany.revision = None;
        Ok(
            json!({"edit":result,"configured":changed,"generation_performed":false,
            "next_step":"prepare_world_moss after final placement"}),
        )
    }
    pub(super) fn prepare_world_moss(&mut self, requested: &[w::Target]) -> Result<Value> {
        self.world_moss_editor()?;
        let mut targets = requested.to_vec();
        if targets.is_empty() {
            for r in &self.engine.scene.botany {
                targets.extend(w::targets(r, &self.engine.scene.meshes)?);
            }
        }
        let mut selected = BTreeSet::new();
        if targets
            .iter()
            .any(|t| !selected.insert(t.wood_instance.clone()))
        {
            return Err(invalid("Prepare each wood instance once per batch"));
        }
        let mut document = self.engine.scene.meshes.clone();
        let mut recipes = self.engine.scene.botany.clone();
        let mut hashes = w::Hashes::default();
        let mut edits = vec![];
        let mut reports = vec![];
        for target in targets {
            let index = recipes
                .iter()
                .position(|r| r.prefix == target.prefix)
                .ok_or_else(|| invalid("Botanical source missing for world moss target"))?;
            let recipe = recipes[index].clone();
            let input = w::inputs(&recipe, &document, &target, &mut hashes)?;
            let previous = recipe
                .settings
                .moss_layer
                .as_ref()
                .and_then(|m| m.world.as_ref())
                .and_then(|w| {
                    w.prepared
                        .iter()
                        .find(|p| p.target.wood_instance == target.wood_instance)
                });
            if let Some(p) = previous
                && w::ready(p, &input, &document, &mut hashes)?
            {
                reports.push(json!({"target":target,"cache":"ready","geometry_generated":false}));
                continue;
            }
            let canonical = input.coating == format!("{}_moss_layer", target.prefix);
            if !canonical
                && previous.is_none()
                && (document.assets.iter().any(|a| a.id == input.coating)
                    || document.instances.iter().any(|i| i.id == input.coating))
            {
                return Err(invalid("Derived moss identifier is already in use"));
            }
            // Reuse persistent derived geometry only after its stored result is
            // confirmed intact. Wood and foliage assets are never replaced.
            let mut cached = None;
            'cache: for r in &recipes {
                if let Some(world) = r
                    .settings
                    .moss_layer
                    .as_ref()
                    .and_then(|m| m.world.as_ref())
                {
                    for p in &world.prepared {
                        if p.geometry_key != input.geometry_key {
                            continue;
                        }
                        if let Some(a) = document.assets.iter().find(|a| a.id == p.coating)
                            && hashes.result(a)? == p.result_key
                        {
                            cached = Some(a.clone());
                            break 'cache;
                        }
                    }
                }
            }
            let generated = cached.is_none();
            let mut asset = if let Some(asset) = cached {
                asset
            } else {
                let mut local = recipe.clone();
                local.settings.moss_layer = Some(input.layer.clone());
                b::bake::compile_static_moss(
                    &local,
                    &input.wood,
                    input.foliage.as_deref(),
                    input.placement.scale,
                )?
            };
            asset.id = input.coating.clone();
            asset.material = input.layer.material()?;
            asset.material.shadows = recipe.settings.shadows;
            let instance = meshes::Instance {
                id: input.coating.clone(),
                asset: input.coating.clone(),
                position: input.placement.position,
                rotation: input.placement.rotation,
                scale: input.placement.scale,
                color: [1.; 3],
                playback: None,
                attachment: None,
            };
            document.apply(meshes::Edit::PutAsset {
                asset: asset.clone(),
            })?;
            document.apply(meshes::Edit::PutInstance {
                instance: instance.clone(),
            })?;
            let prepared = w::Prepared {
                stale: false,
                target: target.clone(),
                coating: input.coating.clone(),
                placement: input.placement,
                input_key: input.input_key,
                geometry_key: input.geometry_key,
                source_key: input.source_key,
                result_key: hashes.result(&asset)?,
            };
            let r = &mut recipes[index];
            r.version = b::VERSION;
            let world = r
                .settings
                .moss_layer
                .as_mut()
                .unwrap()
                .world
                .as_mut()
                .unwrap();
            world
                .prepared
                .retain(|p| p.target.wood_instance != target.wood_instance);
            world.prepared.push(prepared);
            world
                .prepared
                .sort_by(|a, b| a.target.wood_instance.cmp(&b.target.wood_instance));
            edits.push(SceneEdit::Mesh {
                edit: meshes::Edit::PutAsset { asset },
            });
            edits.push(SceneEdit::Mesh {
                edit: meshes::Edit::PutInstance { instance },
            });
            reports.push(json!({"target":target,"coating":input.coating,
                "cache":if generated{"generated"}else{"geometry_reused"},"geometry_generated":generated}));
        }
        if edits.is_empty() {
            return Ok(
                json!({"placements":reports,"world_changed":false,"runtime_generation":false}),
            );
        }
        let coated: BTreeSet<_> = reports
            .iter()
            .filter_map(|r| r["coating"].as_str().and(r["target"]["prefix"].as_str()))
            .map(str::to_owned)
            .collect();
        edits.push(SceneEdit::SetBotany { recipes });
        let result = self.engine.execute(Command::EditScene { edits }.into())?;
        self.botany.revision = None;
        for r in &self.engine.scene.botany {
            if r.settings
                .moss_layer
                .as_ref()
                .is_some_and(|m| m.world.is_some())
            {
                self.engine.botany_lods.remove(&r.prefix);
            }
        }
        // The coat is part of the plant's levels: regenerate its render package
        // against the placed coating, offline, as publication does.
        let mut packages = vec![];
        for prefix in coated {
            let Some(recipe) = self
                .engine
                .scene
                .botany
                .iter()
                .find(|r| r.prefix == prefix)
                .cloned()
            else {
                continue;
            };
            let document = self.engine.scene.meshes.clone();
            let package = b::bake::compile(&recipe)
                .and_then(|full| self.prepare_plant_package(&recipe, &document, &full, None));
            let lods = std::sync::Arc::make_mut(&mut self.engine.mesh_lods);
            lods.botanical.retain(|p| p.prefix != prefix);
            packages.push(match package {
                Ok(pack) => {
                    let report = pack.inspect();
                    lods.botanical.push(pack);
                    report
                }
                Err(e) => {
                    json!({"prefix":prefix,"fallback":"full_source","generation_error":e.message})
                }
            });
        }
        self.engine.view_revision += 1;
        Ok(
            json!({"edit":result,"placements":reports,"render_packages":packages,"wood_and_foliage_preserved":true,"runtime_generation":false}),
        )
    }
    pub(super) fn clear_world_moss(&mut self, prefixes: &[String]) -> Result<Value> {
        self.world_moss_editor()?;
        let mut document = self.engine.scene.meshes.clone();
        let mut recipes = self.engine.scene.botany.clone();
        let mut hashes = w::Hashes::default();
        let mut edits = vec![];
        let mut changed = vec![];
        for r in &mut recipes {
            if !prefixes.is_empty() && !prefixes.contains(&r.prefix) {
                continue;
            }
            let Some(world) = r
                .settings
                .moss_layer
                .as_ref()
                .and_then(|m| m.world.as_ref())
                .cloned()
            else {
                continue;
            };
            let target = w::canonical(r);
            let input = w::inputs(r, &document, &target, &mut hashes)?;
            r.settings.moss_layer.as_mut().unwrap().world = None;
            let mut asset =
                b::bake::compile_static_moss(r, &input.wood, input.foliage.as_deref(), 1.)?;
            asset.material.shadows = r.settings.shadows;
            let instance = meshes::Instance {
                id: asset.id.clone(),
                asset: asset.id.clone(),
                position: input.placement.position,
                rotation: input.placement.rotation,
                scale: input.placement.scale,
                color: [1.; 3],
                playback: None,
                attachment: None,
            };
            edits.push(SceneEdit::Mesh {
                edit: meshes::Edit::PutAsset { asset },
            });
            edits.push(SceneEdit::Mesh {
                edit: meshes::Edit::PutInstance { instance },
            });
            for p in world.prepared {
                if p.coating == input.coating {
                    continue;
                }
                if document.instances.iter().any(|i| i.id == p.coating) {
                    document.apply(meshes::Edit::RemoveInstance {
                        id: p.coating.clone(),
                    })?;
                    edits.push(SceneEdit::Mesh {
                        edit: meshes::Edit::RemoveInstance {
                            id: p.coating.clone(),
                        },
                    });
                }
                if document.assets.iter().any(|a| a.id == p.coating)
                    && !document.instances.iter().any(|i| i.asset == p.coating)
                {
                    document.apply(meshes::Edit::RemoveAsset {
                        id: p.coating.clone(),
                    })?;
                    edits.push(SceneEdit::Mesh {
                        edit: meshes::Edit::RemoveAsset { id: p.coating },
                    });
                }
            }
            changed.push(r.prefix.clone());
        }
        if changed.is_empty() {
            return Ok(json!({"world_changed":false}));
        }
        edits.push(SceneEdit::SetBotany { recipes });
        let result = self.engine.execute(Command::EditScene { edits }.into())?;
        self.botany.revision = None;
        Ok(json!({"edit":result,"local_mode_restored":changed,"wood_and_foliage_preserved":true}))
    }
    pub(super) fn inspect_world_moss(
        &self,
        prefixes: &[String],
        require_ready: bool,
    ) -> Result<Value> {
        let result = w::inspect(&self.engine.scene, prefixes)?;
        if require_ready && result["ready"] != true {
            return Err(invalid(
                "World moss preparation is pending; prepare changed placements before exporting the world",
            ));
        }
        Ok(result)
    }
}
