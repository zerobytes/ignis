//! Native vegetation authoring; a validated bake and its source commit together.
use super::*;
use crate::{
    botany::{self as b, ManualPolicy as Policy, Operation as Op, Recipe, bake},
    engine::SceneEdit,
    meshes,
};
use glam::DVec3;

impl Service {
    fn botanical_moss_layer_update(
        &mut self,
        prefix: &str,
        settings: Option<b::moss_layer::Layer>,
        preview: bool,
        policy: Policy,
    ) -> Result<Value> {
        if self.engine.playing || self.remote_client() {
            return Err(invalid(
                "Pause the local editor before changing moss layers",
            ));
        }
        let old = self.botanical_recipe(prefix)?;
        let mut next = old.clone();
        next.version = next.version.max(b::VERSION);
        next.settings.moss_layer = settings;
        if next.settings.moss_layer.is_some()
            && let Some(p) = &mut next.settings.surface
        {
            p.moss = None;
        }
        next.validate()?;
        if old.settings.moss_layer.as_ref().is_some_and(|m|m.world.is_some()) {
            if preview {return Err(invalid("Apply world moss settings, then run explicit world preparation"));}
            if next.settings.moss_layer.as_ref().is_none_or(|m|m.world.is_none()) {
                return Err(invalid("Return to local moss mode before removing the layer"));
            }
            for p in &mut next.settings.moss_layer.as_mut().unwrap().world.as_mut().unwrap().prepared {p.stale=true;}
            let mut recipes=self.engine.scene.botany.clone();
            recipes.retain(|r|r.prefix!=prefix);recipes.push(next);
            let result=self.engine.execute(Command::EditScene{edits:vec![SceneEdit::SetBotany{recipes}]}.into())?;
            self.botany.revision=None;
            return Ok(json!({"edit":result,"preparation_required":true,"generation_performed":false}));
        }
        if let Some(profile) = &old.settings.surface
            && let Some(p) = &self
                .engine
                .scene
                .meshes
                .asset(&old.parts()[0])?
                .material
                .procedural
        {
            b::surface::remember_field(profile, p)?;
        }
        if !b::moss_layer::Layer::geometry_eq(
            old.settings.moss_layer.as_ref(),
            next.settings.moss_layer.as_ref(),
        ) || old.settings.surface != next.settings.surface
        {
            return if preview {
                self.botany_command(&Op::Preview {
                    recipe: Box::new(next),
                    policy,
                })
            } else {
                self.botanical_publish(next, policy)
            };
        }
        let Some(layer) = &next.settings.moss_layer else {
            return Ok(json!({"world_changed":false,"geometry_rebuilt":false}));
        };
        let id = format!("{prefix}_moss_layer");
        let mut asset = self.engine.scene.meshes.asset(&id)?.clone();
        let mut expected = old.settings.moss_layer.as_ref().unwrap().material()?;
        expected.shadows = old.settings.shadows;
        let bark = &self.engine.scene.meshes.asset(&next.parts()[0])?.material;
        let mut attached = expected.clone();
        b::moss_layer::inherit_support(&mut attached, bark);
        if asset.material != expected && asset.material != attached {
            return Err(invalid(
                "Source-owned moss material was edited independently; undo or configure its layer material",
            ));
        }
        asset.material = layer.material()?;
        asset.material.shadows = next.settings.shadows;
        b::moss_layer::inherit_support(&mut asset.material, bark);
        if preview {
            let mut overlay = self.engine.scene.meshes.clone();
            overlay.apply(meshes::Edit::PutAsset { asset })?;
            overlay.validate()?;
            self.botany.basis = Some(self.botanical_basis(prefix));
            self.botany.overlay = Some(overlay);
            self.botany.preview = Some(next);
            self.botany.physics = None;
            self.botany.revision = Some(self.engine.revision);
            return Ok(json!({"preview":true,"geometry_rebuilt":false,"bark_changed":false}));
        }
        let mut recipes = self.engine.scene.botany.clone();
        recipes.retain(|r| r.prefix != prefix);
        recipes.push(next);
        let result = self.engine.execute(
            Command::EditScene {
                edits: vec![
                    SceneEdit::Mesh {
                        edit: meshes::Edit::PutAsset { asset },
                    },
                    SceneEdit::SetBotany { recipes },
                ],
            }
            .into(),
        )?;
        self.engine.botany_lods.remove(prefix);
        self.botany.preview = None;
        self.botany.overlay = None;
        self.botany.physics = None;
        self.botany.revision = None;
        Ok(
            json!({"edit":result,"geometry_rebuilt":false,"bark_changed":false,"world_changed":true}),
        )
    }
    /// Appearance-only revisions retain source geometry and addresses exactly.
    fn botanical_surface_update(
        &mut self,
        mut recipe: Recipe,
        preview: bool,
        policy: Policy,
    ) -> Result<Value> {
        let old = self.botanical_recipe(&recipe.prefix)?;
        let old_moss = old.settings.surface.as_ref().and_then(|s| s.moss.as_ref());
        let next_moss = recipe
            .settings
            .surface
            .as_ref()
            .and_then(|s| s.moss.as_ref());
        let geometry_changed = !crate::materials::moss::Moss::geometry_eq(old_moss, next_moss);
        if recipe.settings.surface.is_none()
            || (old.settings.surface.is_none() && policy == Policy::Discard)
        {
            return if preview {
                self.botany_command(&Op::Preview {
                    recipe: Box::new(recipe),
                    policy,
                })
            } else {
                self.botanical_publish(recipe, policy)
            };
        }
        if self.engine.playing || self.remote_client() {
            return Err(invalid(
                "Pause the local editor before changing source appearance",
            ));
        }
        if old.settings.surface.is_none() {
            recipe = self.botanical_preserve(recipe, policy)?;
        }
        recipe.validate()?;
        let mut asset = self.engine.scene.meshes.asset(&recipe.parts()[0])?.clone();
        if let Some(previous) = &old.settings.surface {
            let current = asset.material.procedural.as_ref().ok_or_else(|| {
                invalid(
                    "Source appearance binding was replaced; undo the independent material edit",
                )
            })?;
            let mut template = current.recipe.clone();
            template.anatomy = None;
            let domain = current
                .recipe
                .anatomy
                .as_ref()
                .ok_or_else(|| invalid("Source appearance domain was replaced"))?;
            if template != previous.material
                || domain.evolution != previous.evolution
                || domain.blend_m != previous.blend_m
                || domain.diagnostic != previous.diagnostic
                || domain.continuous_frames != previous.continuous_frames
                || domain.moss != previous.moss
            {
                return Err(invalid(
                    "Source-owned appearance was edited independently; change its botanical profile or undo",
                ));
            }
            b::surface::remember_field(previous, current)?;
        } else {
            let positions = asset.geometry.positions.clone();
            std::sync::Arc::make_mut(&mut asset.geometry).material_coordinates = Some(positions);
        }
        if geometry_changed {
            return if preview {
                self.botany_command(&Op::Preview {
                    recipe: Box::new(recipe),
                    policy,
                })
            } else {
                self.botanical_publish(recipe, policy)
            };
        }
        let shadows = asset.material.shadows;
        asset.material = crate::materials::Material {
            procedural: Some(std::sync::Arc::new(b::surface::compile_material(&recipe)?)),
            shadows,
            ..Default::default()
        };
        if preview {
            let mut overlay = self.engine.scene.meshes.clone();
            overlay.apply(meshes::Edit::PutAsset { asset })?;
            overlay.validate()?;
            self.botany.basis = Some(self.botanical_basis(&recipe.prefix));
            self.botany.overlay = Some(overlay);
            self.botany.preview = Some(recipe);
            self.botany.physics = None;
            self.botany.revision = Some(self.engine.revision);
            return Ok(json!({"preview":true,"world_changed":false,"geometry_rebuilt":false}));
        }
        let mut recipes = self.engine.scene.botany.clone();
        recipes.retain(|r| r.prefix != recipe.prefix);
        recipes.push(recipe.clone());
        let result = self.engine.execute(
            Command::EditScene {
                edits: vec![
                    SceneEdit::Mesh {
                        edit: meshes::Edit::PutAsset { asset },
                    },
                    SceneEdit::SetBotany { recipes },
                ],
            }
            .into(),
        )?;
        self.engine.botany_lods.remove(&recipe.prefix);
        self.botany.preview = None;
        self.botany.overlay = None;
        self.botany.physics = None;
        self.botany.revision = None;
        Ok(
            json!({"edit":result,"world_changed":true,"geometry_rebuilt":false,"derived_lods_invalidated":true}),
        )
    }
    fn botanical_recipe(&self, prefix: &str) -> Result<Recipe> {
        self.engine
            .scene
            .botany
            .iter()
            .find(|r| r.prefix == prefix)
            .cloned()
            .ok_or_else(|| invalid("Botanical recipe not found"))
    }
    /// Recover vertex edits against the previous semantic bake, never by nearest point.
    fn botanical_preserve(&self, mut next: Recipe, policy: Policy) -> Result<Recipe> {
        next.validate()?;
        if policy == Policy::Discard {
            next.manual.clear();
        }
        let Some(old) = self
            .engine
            .scene
            .botany
            .iter()
            .find(|r| r.prefix == next.prefix)
        else {
            if next.all_parts().iter().any(|id| {
                self.engine.scene.meshes.assets.iter().any(|a| &a.id == id)
                    || self
                        .engine
                        .scene
                        .meshes
                        .instances
                        .iter()
                        .any(|i| &i.id == id)
            }) {
                return Err(invalid(
                    "Prefix already owns meshes; choose a new botanical prefix",
                ));
            }
            return Ok(next);
        };
        if policy == Policy::Discard {
            return Ok(next);
        }
        if old.settings.cable_network != next.settings.cable_network && !old.manual.is_empty() {
            return Err(invalid(
                "Changing structural cord topology cannot remap sculpted points; explicitly discard sculpture or cancel",
            ));
        }
        let baseline = bake::compile(old)?;
        let mut recovered = old.manual.clone();
        for part in 0..2 {
            let id = &old.parts()[part];
            let current = self.engine.scene.meshes.asset(id)?;
            let reference = &baseline.document.assets[part];
            if old.settings.surface.is_some() && current.material != reference.material {
                return Err(invalid(
                    "Source-owned appearance was edited independently; edit the botanical surface profile or undo",
                ));
            }
            if current.rig != reference.rig
                || current.clips != reference.clips
                || current.material != reference.material
                    && (policy != Policy::Preserve || current.material.procedural.is_none())
                || current.shading != reference.shading
                || current.geometry.triangles != reference.geometry.triangles
                || current.geometry.positions.len() != reference.geometry.positions.len()
                || current.geometry.material_coordinates != reference.geometry.material_coordinates
            {
                return Err(invalid(
                    "Manual topology/material/rig edit cannot be transported; use explicit discard or undo",
                ));
            }
            let instance = self
                .engine
                .scene
                .meshes
                .instances
                .iter()
                .find(|i| &i.id == id)
                .ok_or_else(|| invalid("Botanical instance missing"))?;
            let mut expected=baseline.document.instances[part].clone();
            if old.settings.moss_layer.as_ref().is_some_and(|m|m.world.is_some()) {
                let wood=self.engine.scene.meshes.instances.iter().find(|i|i.id==old.parts()[0]).ok_or_else(||invalid("Botanical wood instance missing"))?;
                if b::moss_world::Placement::of(instance)!=b::moss_world::Placement::of(wood) {
                    return Err(invalid("Move wood and foliage together before editing a world-placed plant"));
                }
                b::moss_world::Placement::of(instance).apply(&mut expected);
                expected.color=instance.color;
            }
            if instance != &expected {
                return Err(invalid(
                    "Manual instance transform/color cannot be transported; undo or explicitly discard",
                ));
            }
            if baseline.vertices[part].is_empty()
                && current.geometry.positions != reference.geometry.positions
            {
                return Err(invalid(
                    "Empty botanical placeholder has manual geometry; undo or explicitly discard",
                ));
            }
            for ((point, reference), binding) in current
                .geometry
                .positions
                .iter()
                .zip(&reference.geometry.positions)
                .zip(&baseline.vertices[part])
            {
                let delta = DVec3::from_array(point.map(f64::from))
                    - DVec3::from_array(reference.map(f64::from));
                if delta.length_squared() > 1e-18 {
                    if policy == Policy::Reject {
                        return Err(invalid("Manual botanical sculpt present"));
                    }
                    let d = baseline.poses[binding.organ].at(binding.u).local(delta);
                    let prior = recovered.entry(binding.key.clone()).or_insert([0.; 3]);
                    *prior = (DVec3::from_array(*prior) + d).to_array();
                }
            }
        }
        for part in 2..baseline.document.assets.len() {
            let reference = &baseline.document.assets[part];
            if reference.id.ends_with("_moss_layer") && old.settings.moss_layer.as_ref().is_some_and(|m|m.world.is_some()) {
                // Placement-owned world coatings are saved with the scene, not
                // transported as edits of the reusable botanical source.
                continue;
            }
            let current = self.engine.scene.meshes.asset(&reference.id)?;
            let mut comparison = current.clone();
            if policy == Policy::Preserve
                && current.material.procedural.is_some()
                && !reference.id.ends_with("_moss_layer")
            {
                comparison.material = reference.material.clone();
            }
            if comparison != *reference
                || !self
                    .engine
                    .scene
                    .meshes
                    .instances
                    .iter()
                    .any(|i| i == &baseline.document.instances[part])
            {
                return Err(invalid(
                    "Manual derived botanical geometry/material edits cannot be transported",
                ));
            }
        }
        if policy == Policy::Reject && !recovered.is_empty() {
            return Err(invalid("Manual botanical offsets present"));
        }
        for (key, offset) in recovered {
            next.manual.insert(key, offset);
        }
        Ok(next)
    }
    /// Generator-authored materials are independent, validated appearance primaries.
    /// Preserve their shared recipes/maps while the botanical kernel rebuilds geometry.
    pub(super) fn botanical_materials(
        &self,
        mut document: meshes::Document,
        policy: Policy,
    ) -> meshes::Document {
        if policy == Policy::Preserve {
            for asset in &mut document.assets {
                if asset.id.ends_with("_moss_layer") {
                    continue;
                }
                if let Some(current) = self
                    .engine
                    .scene
                    .meshes
                    .assets
                    .iter()
                    .find(|a| a.id == asset.id)
                    && current.material.procedural.is_some()
                    && current
                        .material
                        .procedural
                        .as_ref()
                        .is_none_or(|p| p.recipe.anatomy.is_none())
                    && asset
                        .material
                        .procedural
                        .as_ref()
                        .is_none_or(|p| p.recipe.anatomy.is_none())
                {
                    let season_color = asset.material.season_color;
                    let shadows = asset.material.shadows;
                    asset.material = current.material.clone();
                    asset.material.shadows = shadows;
                    asset.material.season_color = season_color;
                }
            }
        }
        document
    }
    fn botanical_merge(
        &self,
        document: meshes::Document,
        policy: Policy,
    ) -> Result<meshes::Document> {
        let document = self.botanical_materials(document, policy);
        let mut merged = self.engine.scene.meshes.clone();
        if let Some(first) = document.assets.first()
            && let Some(old) = self
                .engine
                .scene
                .botany
                .iter()
                .find(|r| r.parts()[0] == first.id)
        {
            for id in old.all_parts() {
                if !document.assets.iter().any(|a| a.id == id) {
                    merged.apply(meshes::Edit::RemoveInstance { id: id.clone() })?;
                    merged.apply(meshes::Edit::RemoveAsset { id })?;
                }
            }
        }
        for asset in document.assets {
            merged.apply(meshes::Edit::PutAsset { asset })?;
        }
        for instance in document.instances {
            merged.apply(meshes::Edit::PutInstance { instance })?;
        }
        merged.validate()?;
        Ok(merged)
    }
    fn botanical_publish(&mut self, recipe: Recipe, policy: Policy) -> Result<Value> {
        self.botanical_publish_prepared(recipe, policy, None, None)
    }
    fn botanical_publish_prepared(
        &mut self,
        mut recipe: Recipe,
        policy: Policy,
        prepared: Option<(Recipe, bake::Compiled)>,
        render_sidecar: Option<&str>,
    ) -> Result<Value> {
        if self.engine.playing || self.remote_client() {
            return Err(invalid(
                "Pause the local editor before publishing vegetation",
            ));
        }
        recipe.validate()?;
        recipe.version = b::VERSION;
        let mut recipe = self.botanical_preserve(recipe, policy)?;
        if let Some(world)=recipe.settings.moss_layer.as_mut().and_then(|m|m.world.as_mut()) {
            for p in &mut world.prepared {p.stale=true;}
        }
        let mut compiled = match prepared {
            Some((source, compiled)) if source == recipe => compiled,
            _ => bake::compile(&recipe)?,
        };
        if recipe.settings.moss_layer.as_ref().is_some_and(|m|m.world.is_some())
            && let Some(wood)=self.engine.scene.meshes.instances.iter().find(|i|i.id==recipe.parts()[0]) {
                let placement=b::moss_world::Placement::of(wood);
                for i in &mut compiled.document.instances {placement.apply(i);}
            }
        compiled.document = self.botanical_materials(compiled.document, policy);
        let render_package = self.prepare_plant_package(&recipe,&compiled.document,&compiled,render_sidecar);
        let lod_settings = self
            .engine
            .botany_lods
            .packs
            .iter()
            .find(|p| p.stored.prefix == recipe.prefix && p.stored.settings.regenerate_on_edit)
            .map(|p| p.stored.settings.clone());
        let derived_lods = lod_settings.map(|settings| {
            b::lod::compile_prepared(&recipe, &compiled.document, settings, &compiled)
        });
        let (minimum, maximum) = compiled
            .document
            .assets
            .iter()
            .flat_map(|a| a.geometry.positions.iter())
            .map(|p| {
                DVec3::from_array(p.map(f64::from))
                    + DVec3::from_array(recipe.settings.position.map(f64::from))
            })
            .fold(
                (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
        let report = json!({"development":b::development::state(&recipe)?,"bounds_min":minimum.to_array(),"bounds_max":maximum.to_array(),"organs":compiled.poses.len(),"vertices":compiled.document.assets.iter().map(|a|a.geometry.positions.len()).sum::<usize>(),"triangles":compiled.document.assets.iter().map(|a|a.geometry.triangles.len()).sum::<usize>(),"junctions":compiled.joints});
        let mut recipes = self.engine.scene.botany.clone();
        recipes.retain(|r| r.prefix != recipe.prefix);
        recipes.push(recipe.clone());
        let mut edits: Vec<_> = compiled
            .document
            .assets
            .into_iter()
            .map(|asset| SceneEdit::Mesh {
                edit: meshes::Edit::PutAsset { asset },
            })
            .collect();
        if let Some(old) = self
            .engine
            .scene
            .botany
            .iter()
            .find(|r| r.prefix == recipe.prefix)
        {
            for id in old.all_parts() {
                if !recipe.all_parts().contains(&id) {
                    edits.push(SceneEdit::Mesh {
                        edit: meshes::Edit::RemoveInstance { id: id.clone() },
                    });
                    edits.push(SceneEdit::Mesh {
                        edit: meshes::Edit::RemoveAsset { id },
                    });
                }
            }
        }
        edits.extend(
            compiled
                .document
                .instances
                .into_iter()
                .map(|instance| SceneEdit::Mesh {
                    edit: meshes::Edit::PutInstance { instance },
                }),
        );
        edits.push(SceneEdit::SetBotany { recipes });
        let result = self.engine.execute(Command::EditScene { edits }.into())?;
        let render_report=match render_package {
            Ok(pack)=>{let report=pack.inspect();let d=std::sync::Arc::make_mut(&mut self.engine.mesh_lods);d.botanical.retain(|p|p.prefix!=recipe.prefix);d.botanical.push(pack);report},
            Err(e)=>{std::sync::Arc::make_mut(&mut self.engine.mesh_lods).botanical.retain(|p|p.prefix!=recipe.prefix);json!({"fallback":"full_source","generation_error":e.message})}
        };
        let lod_report = match derived_lods {
            Some(Ok(pack)) => {
                let report = pack.inspect(&self.engine.scene.meshes);
                self.engine.botany_lods.insert(pack);
                Some(report)
            }
            Some(Err(error)) => {
                self.engine.botany_lods.remove(&recipe.prefix);
                Some(json!({"fallback":"full_source","generation_error":error.message}))
            }
            None => None,
        };
        if self.botany.selected.as_ref() != Some(&recipe.prefix) {
            self.botany.organ = None;
        }
        self.botany.selected = Some(recipe.prefix);
        self.botany.revision = None;
        self.botany.preview = None;
        self.botany.overlay = None;
        self.botany.physics = None;
        Ok(
            json!({"revision":result["revision"],"compiled":report,"source_embedded":true,"manual_points":recipe.manual.len(),"lods":lod_report,"render_package":render_report}),
        )
    }
    fn botanical_basis(&self, prefix: &str) -> (Option<Recipe>, meshes::Document) {
        let recipe = self
            .engine
            .scene
            .botany
            .iter()
            .find(|r| r.prefix == prefix)
            .cloned();
        let mut document = meshes::Document::default();
        for id in recipe
            .as_ref()
            .map(|r| r.all_parts())
            .unwrap_or_else(|| vec![format!("{prefix}_wood"), format!("{prefix}_leaves")])
        {
            document.assets.extend(
                self.engine
                    .scene
                    .meshes
                    .assets
                    .iter()
                    .filter(|a| a.id == id)
                    .cloned(),
            );
            document.instances.extend(
                self.engine
                    .scene
                    .meshes
                    .instances
                    .iter()
                    .filter(|i| i.id == id)
                    .cloned(),
            );
        }
        (recipe, document)
    }
    pub(super) fn refresh_botany(&mut self) -> Result<()> {
        if self.botany.revision == Some(self.engine.revision) || self.botany.revision.is_none() {
            return Ok(());
        }
        let prefix = self
            .botany
            .preview
            .as_ref()
            .map(|r| r.prefix.as_str())
            .or_else(|| {
                self.botany
                    .physics
                    .as_ref()
                    .map(|p| p.recipe.prefix.as_str())
            });
        if let Some(prefix) = prefix
            && self.botany.basis.as_ref() == Some(&self.botanical_basis(prefix))
        {
            let parts = self
                .botany
                .preview
                .as_ref()
                .map(|r| r.all_parts())
                .unwrap_or_else(|| vec![format!("{prefix}_wood"), format!("{prefix}_leaves")]);
            if let Some(old) = &self.botany.overlay {
                let mut document = meshes::Document::default();
                document
                    .assets
                    .extend(old.assets.iter().filter(|a| parts.contains(&a.id)).cloned());
                document.instances.extend(
                    old.instances
                        .iter()
                        .filter(|i| parts.contains(&i.id))
                        .cloned(),
                );
                self.botany.overlay = Some(self.botanical_merge(document, Policy::Preserve)?);
                self.botany.revision = Some(self.engine.revision);
                return Ok(());
            }
        }
        self.botany.preview = None;
        self.botany.physics = None;
        self.botany.overlay = None;
        self.botany.revision = None;
        self.botany.basis = None;
        Ok(())
    }
    /// A session that opted into scene wind samples the simulation's live
    /// field: world wind and gameplay emitters, as of now.
    fn botanical_wind(&self, session: &mut b::dynamics::Session) -> Result<()> {
        if !session.settings.use_scene_wind {
            return Ok(());
        }
        session.set_wind_field(
            self.engine.simulation.wind.field.clone(),
            self.engine.simulation.tick as f64 / 60.,
        )
    }
    pub(super) fn advance_botany(&mut self, ticks: u32) -> Result<()> {
        self.refresh_botany()?;
        let prepared = if let Some(session) = &self.botany.physics
            && session.playing
            && self.botany.revision == Some(self.engine.revision)
        {
            let mut candidate = session.clone();
            self.botanical_wind(&mut candidate)?;
            candidate.step(
                ticks
                    .checked_mul(2)
                    .filter(|v| *v <= 3600)
                    .ok_or_else(|| invalid("Botanical playing step exceeds1800 engine ticks"))?,
            )?;
            let overlay = self.botanical_merge(candidate.document(), Policy::Preserve)?;
            Some((candidate, overlay))
        } else {
            None
        };
        self.engine.advance(ticks)?;
        if let Some((candidate, overlay)) = prepared {
            self.botany.physics = Some(candidate);
            self.botany.overlay = Some(overlay);
        }
        Ok(())
    }
    pub(super) fn botany_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::PreparePlanetEnvironment{runtime_path,environment_path}=>{
                if self.engine.playing || self.remote_client(){return Err(invalid("Pause before preparing landmark packages"));}
                let config:crate::planet::runtime::Config=self.read(runtime_path)?;
                let packs=crate::planet::environment::prepare_plant_packages(&self.root,environment_path,&config)?;
                let mut reports=vec![];
                for(path,pack)in packs {let bytes=pack.encode()?;let destination=self.write(&path,&bytes)?;reports.push(json!({"path":destination,"bytes":bytes.len(),"package":pack.inspect()}));}
                Ok(json!({"prepared":reports,"source_geometry_unchanged":true,"world_changed":false}))
            }
            Op::Seasons {action} => self.botanical_seasons(action),
            Op::DescribeSpecies { prefix } => {
                let recipe = self.botanical_recipe(prefix)?;
                let profile = b::species::infer(&recipe)?;
                Ok(json!({"profile":profile,"individual":recipe.individual,
                    "inferred_from_authored_source":recipe.individual.is_none(),
                    "inference_limit":"Statistical starting profile; manual sculpture, scars, history and authored paths are not species rules",
                    "world_changed":false}))
            }
            Op::SaveSpecies { prefix, path } => {
                if !path.ends_with(".ignis-species") {
                    return Err(invalid("Species profile requires .ignis-species suffix"));
                }
                let profile = b::species::infer(&self.botanical_recipe(prefix)?)?;
                let bytes = serde_json::to_vec(&profile).map_err(io_error)?;
                if bytes.len() > b::species::MAX_PROFILE_BYTES {
                    return Err(invalid("Species profile exceeds4MiB"));
                }
                let output = self.write(path, &bytes)?;
                Ok(json!({"path":output,"bytes":bytes.len(),"world_changed":false}))
            }
            Op::LoadSpecies {
                path,
                prefix,
                seed,
                age_years,
                position,
                preview,
            } => {
                if !path.ends_with(".ignis-species") {
                    return Err(invalid("Species profile requires .ignis-species suffix"));
                }
                let mut bytes = vec![];
                std::fs::File::open(self.resolve(path)?)
                    .map_err(io_error)?
                    .take((b::species::MAX_PROFILE_BYTES + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map_err(io_error)?;
                if bytes.len() > b::species::MAX_PROFILE_BYTES {
                    return Err(invalid("Species profile exceeds4MiB"));
                }
                let profile = serde_json::from_slice(&bytes).map_err(io_error)?;
                self.botany_command(&Op::GenerateIndividual {
                    profile,
                    prefix: prefix.clone(),
                    seed: *seed,
                    age_years: *age_years,
                    position: *position,
                    preview: *preview,
                })
            }
            Op::NewIndividual {
                source_prefix,
                prefix,
                seed,
                age_years,
                position,
                preview,
            } => {
                let source = self.botanical_recipe(source_prefix)?;
                let profile = Box::new(b::species::infer(&source)?);
                self.botany_command(&Op::GenerateIndividual {
                    profile,
                    prefix: prefix.clone(),
                    seed: *seed,
                    age_years: *age_years,
                    position: *position,
                    preview: *preview,
                })
            }
            Op::GenerateIndividual {
                profile,
                prefix,
                seed,
                age_years,
                position,
                preview,
            } => {
                if self.engine.scene.botany.iter().any(|r| r.prefix == *prefix) {
                    return Err(invalid(
                        "Choose an unused prefix for the new individual; existing plants are preserved",
                    ));
                }
                let (recipe, compiled) =
                    profile.prepare(prefix.clone(), *seed, *age_years, *position)?;
                let identity = json!({"species":profile.id,"seed":seed,"age_years":age_years,"rule_count":profile.rules.len(),"organ_count":recipe.source.organs.len(),"all_paths_generated":true});
                let mut report = if *preview {
                    self.botany_command(&Op::Preview {
                        recipe: Box::new(recipe),
                        policy: Policy::Preserve,
                    })?
                } else {
                    self.botanical_publish_prepared(
                        recipe.clone(),
                        Policy::Preserve,
                        Some((recipe, compiled)),
                        None,
                    )?
                };
                report["individual"] = identity;
                Ok(report)
            }
            Op::SetShadows { prefix, shadows } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                recipe.version = b::VERSION;
                recipe.settings.shadows = *shadows;
                self.botanical_publish(recipe, Policy::Preserve)
            }
            Op::CompileLods { prefix, settings } => {
                if self.engine.playing || self.botany.preview.is_some() {
                    return Err(invalid(
                        "Pause and close botanical preview before compiling LODs",
                    ));
                }
                let recipe = self.botanical_recipe(prefix)?;
                let pack = b::lod::compile(&recipe, &self.engine.scene.meshes, settings.clone())?;
                let result = pack.inspect(&self.engine.scene.meshes);
                self.engine.botany_lods.insert(pack);
                self.engine.view_revision += 1;
                Ok(result)
            }
            Op::PreviewLod { prefix, level } => {
                self.engine.botany_lods.preview(prefix, *level)?;
                self.engine.view_revision += 1;
                Ok(self.engine.botany_lods.inspect(&self.engine.scene.meshes))
            }
            Op::SetRepresentationPolicy {prefix,maximum_diameter_px} => {
                let source=self.engine.mesh_lods.botanical.iter().find(|p|p.prefix==*prefix).ok_or_else(||invalid("Plant package not prepared"))?;
                let mut candidate=(**source).clone();candidate.limits_px= *maximum_diameter_px;candidate.validate()?;
                self.write(&format!("artifacts/plant-render/{prefix}.ignis-plant-render"),&candidate.encode()?)?;
                let report=candidate.inspect();let d=std::sync::Arc::make_mut(&mut self.engine.mesh_lods);d.botanical.retain(|p|p.prefix!=*prefix);d.botanical.push(std::sync::Arc::new(candidate));self.engine.view_revision+=1;Ok(report)
            }
            Op::InspectRepresentations {prefix} => Ok(self.engine.mesh_lods.botanical.iter().find(|p|p.prefix==*prefix&&p.matches(self.engine.simulation.planet.as_ref().map_or(&self.engine.scene.meshes,|w|&w.meshes))).map(|p|p.inspect()).unwrap_or(json!({"ready":false,"fallback":"full_source"}))),
            Op::PrepareRepresentations {prefix} => self.botanical_publish(self.botanical_recipe(prefix)?,Policy::Preserve),
            Op::ExportImpostorAtlas {prefix,path} => {
                if !path.ends_with(".png") {return Err(invalid("Impostor atlas export requires a .png path"));}
                let pack=self.engine.mesh_lods.botanical.iter().find(|p|p.prefix==*prefix).ok_or_else(||invalid("No prepared plant package with that prefix"))?;
                let image=pack.impostor.as_ref().ok_or_else(||invalid("Plant package has no image atlas"))?;
                let side=image.atlas_px();
                let texels=(side*side) as usize;
                let colour=&image.albedo[..texels*4];
                let normal:Vec<u8>=image.surface[..texels*4].chunks_exact(4).zip(colour.chunks_exact(4)).flat_map(|(s,c)|{
                    // Octahedral normal in RG back to a unit vector, shown as RGB.
                    // Stored as world x and z; y (up) is recovered, as in the shader.
                    let (x,z)=(f32::from(s[0])/127.5-1.,f32::from(s[1])/127.5-1.);
                    let y=1.-x.abs()-z.abs();
                    let (x,z)=if y<0.{((1.-z.abs())*x.signum(),(1.-x.abs())*z.signum())}else{(x,z)};
                    let n=glam::Vec3::new(x,y,z).normalize_or_zero();
                    [((n.x*0.5+0.5)*255.) as u8,((n.y*0.5+0.5)*255.) as u8,((n.z*0.5+0.5)*255.) as u8,c[3]]
                }).collect();
                let encode=|pixels:&[u8]|->Result<Vec<u8>>{
                    let mut bytes=vec![];
                    let mut e=png::Encoder::new(&mut bytes,side,side);
                    e.set_color(png::ColorType::Rgba);e.set_depth(png::BitDepth::Eight);
                    e.write_header().map_err(|e|invalid(e.to_string()))?.write_image_data(pixels).map_err(|e|invalid(e.to_string()))?;
                    Ok(bytes)
                };
                let normal_path=format!("{}_normal.png",path.trim_end_matches(".png"));
                let a=self.write(path,&encode(colour)?)?;
                let b=self.write(&normal_path,&encode(&normal)?)?;
                Ok(json!({"colour":a,"normal":b,"atlas_px":side,"frames":u32::from(image.grid).pow(2),"frame_px":image.frame_px,"layout":"hemi_octahedral","world_changed":false}))
            }
            Op::PreviewRepresentation {prefix,level} => {
                if level.is_some_and(|l|l>5){return Err(invalid("Plant representation level 0..5 (5 is the near level)"));}
                let p=std::sync::Arc::make_mut(&mut self.engine.mesh_lods).botanical.iter_mut().find(|p|p.prefix==*prefix).ok_or_else(||invalid("Plant render package not prepared"))?;
                std::sync::Arc::make_mut(p).preview= *level;self.engine.view_revision+=1;Ok(p.inspect())
            }
            Op::InspectLods => Ok(self.engine.botany_lods.inspect(&self.engine.scene.meshes)),
            Op::SetLodsEnabled { prefix, enabled } => {
                self.engine.botany_lods.set_enabled(prefix, *enabled)?;
                self.engine.view_revision += 1;
                Ok(self.engine.botany_lods.inspect(&self.engine.scene.meshes))
            }
            Op::ClearLods { prefix } => {
                self.engine.botany_lods.remove(prefix);
                self.engine.view_revision += 1;
                Ok(json!({"cleared":prefix}))
            }
            Op::SaveLods { prefix, path } => {
                if !path.ends_with(".ignis-botany-lods") {
                    return Err(invalid("LOD sidecar requires .ignis-botany-lods"));
                }
                let p = self
                    .engine
                    .botany_lods
                    .packs
                    .iter()
                    .find(|p| p.stored.prefix == *prefix)
                    .ok_or_else(|| invalid("Compile botanical LODs first"))?;
                if !p.matches(&self.engine.scene.meshes) {
                    return Err(invalid(
                        "Botanical LODs are stale; regenerate before saving",
                    ));
                }
                let bytes = serde_json::to_vec(&p.stored).map_err(io_error)?;
                if bytes.len() > b::MAX_SOURCE_BYTES {
                    return Err(invalid("Botanical LOD sidecar exceeds resource budget"));
                }
                let output = self.write(path, &bytes)?;
                Ok(json!({"path":output,"bytes":bytes.len()}))
            }
            Op::LoadLods { prefix, path } => {
                if !path.ends_with(".ignis-botany-lods") {
                    return Err(invalid("LOD sidecar requires .ignis-botany-lods"));
                }
                let input = self.resolve(path)?;
                if std::fs::metadata(&input).map_err(io_error)?.len() > b::MAX_SOURCE_BYTES as u64 {
                    return Err(invalid("Botanical LOD sidecar exceeds resource budget"));
                }
                let bytes = std::fs::read(input).map_err(io_error)?;
                if bytes.len() > b::MAX_SOURCE_BYTES {
                    return Err(invalid("Botanical LOD sidecar exceeds resource budget"));
                }
                let stored = serde_json::from_slice(&bytes).map_err(io_error)?;
                let recipe = self.botanical_recipe(prefix)?;
                self.engine
                    .botany_lods
                    .load(stored, &recipe, &self.engine.scene.meshes)?;
                self.engine.view_revision += 1;
                Ok(self.engine.botany_lods.inspect(&self.engine.scene.meshes))
            }
            Op::AdoptLiving {
                prefix,
                timing,
                born,
            } => {
                let old = self.botanical_recipe(prefix)?;
                let plant = b::growth::authored::adopt(&old, timing, *born)?;
                self.botanical_publish(plant.bound_recipe()?, Policy::Preserve)
            }
            Op::SetCableNetwork {
                prefix,
                settings,
                preview,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                recipe.version = recipe.version.max(21);
                recipe.settings.cable_network = settings.clone();
                if *preview {
                    self.botany_command(&Op::Preview {
                        recipe: Box::new(recipe),
                        policy: *policy,
                    })
                } else {
                    self.botanical_publish(recipe, *policy)
                }
            }
            Op::InspectCableNetwork {
                prefix,
                include_graph,
            } => {
                let recipe = self.botanical_recipe(prefix)?;
                b::cable_network::inspect(&recipe, *include_graph)
            }
            Op::ClearWorldMoss {prefixes}=>self.clear_world_moss(prefixes),
            Op::SetWorldMossEnvironment {prefixes,environment}=>self.set_world_moss_environment(prefixes,environment),
            Op::PrepareWorldMoss {targets}=>self.prepare_world_moss(targets),
            Op::InspectWorldMoss {prefixes,require_ready}=>self.inspect_world_moss(prefixes,*require_ready),
            Op::SetMossLayer {
                prefix,
                settings,
                preview,
                policy,
            } => self.botanical_moss_layer_update(prefix, settings.clone(), *preview, *policy),
            Op::InspectMossLayer { prefix } => {
                let active = self.botany.preview.as_ref().filter(|r| r.prefix == *prefix);
                let recipe = active
                    .cloned()
                    .map_or_else(|| self.botanical_recipe(prefix), Ok)?;
                let document = if active.is_some() {
                    self.botany
                        .overlay
                        .as_ref()
                        .unwrap_or(&self.engine.scene.meshes)
                } else {
                    &self.engine.scene.meshes
                };
                b::moss_layer::inspect(&recipe, document)
            }
            Op::SetMoss {
                prefix,
                settings,
                preview,
                policy,
            } => {
                let recipe = self.botanical_recipe(prefix)?;
                let mut profile = recipe.settings.surface.clone().ok_or_else(|| {
                    invalid("Configure a source-owned bark surface before adding moss")
                })?;
                profile.moss = settings.clone();
                self.botany_command(&Op::SetSurface {
                    prefix: prefix.clone(),
                    settings: Some(profile),
                    preview: *preview,
                    policy: *policy,
                })
            }
            Op::InspectMoss { prefix } => {
                let active = self.botany.preview.as_ref().filter(|r| r.prefix == *prefix);
                let recipe = active
                    .cloned()
                    .map_or_else(|| self.botanical_recipe(prefix), Ok)?;
                if recipe.settings.surface.is_none() {
                    return Err(invalid("Moss inspection requires a source-owned surface"));
                }
                let moss = recipe
                    .settings
                    .surface
                    .as_ref()
                    .and_then(|s| s.moss.as_ref());
                let meshes = if active.is_some() {
                    self.botany
                        .overlay
                        .as_ref()
                        .unwrap_or(&self.engine.scene.meshes)
                } else {
                    &self.engine.scene.meshes
                };
                let asset = meshes.asset(&recipe.parts()[0])?;
                let g = &asset.geometry;
                let rest = g.material_coordinates.as_ref().unwrap_or(&g.positions);
                let masks: Vec<f64> = rest
                    .iter()
                    .map(|p| moss.map_or(0., |m| m.sample(glam::Vec3::from(*p), 0.).mask) as f64)
                    .collect();
                let mut area = 0.;
                let mut coated = 0.;
                let mut max_offset: f64 = 0.;
                for (p, q) in rest.iter().zip(&g.positions) {
                    max_offset =
                        max_offset.max(glam::Vec3::from(*p).distance(glam::Vec3::from(*q)) as f64);
                }
                for t in &g.triangles {
                    let p = t.map(|i| glam::DVec3::from_array(rest[i as usize].map(f64::from)));
                    let a = (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
                    area += a;
                    coated += a
                        * (masks[t[0] as usize] + masks[t[1] as usize] + masks[t[2] as usize])
                        / 3.;
                }
                Ok(
                    json!({"settings":moss,"wood_vertices":rest.len(),"rest_area_m2":area,"sampled_area_fraction":if area>0. {coated/area} else {0.},"maximum_vertex_offset_m":max_offset,"offset_measure":"uncoated material coordinates; tuft shoot height is separate","geometry_resolution":"source coating plus optional generated tufts; no automatic substrate tessellation","world_changed":false}),
                )
            }
            Op::SetSurface {
                prefix,
                settings,
                preview,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                if let Some(old) = &recipe.settings.surface
                    && old
                        .renewals
                        .iter()
                        .any(|e| settings.as_ref().is_none_or(|p| !p.renewals.contains(e)))
                {
                    return Err(invalid(
                        "Surface renewal history cannot be dropped; use undo",
                    ));
                }
                recipe.version = recipe.version.max(
                    if settings
                        .as_ref()
                        .and_then(|s| s.moss.as_ref())
                        .is_some_and(|m| m.granules.is_some())
                    {
                        26
                    } else if settings
                        .as_ref()
                        .and_then(|s| s.moss.as_ref())
                        .is_some_and(|m| m.tufts.is_some())
                    {
                        25
                    } else if settings
                        .as_ref()
                        .and_then(|s| s.moss.as_ref())
                        .is_some_and(|m| m.leaflet_contrast > 0.)
                    {
                        24
                    } else if settings.as_ref().is_some_and(|s| s.moss.is_some()) {
                        23
                    } else if settings.as_ref().is_some_and(|s| s.continuous_frames) {
                        22
                    } else {
                        20
                    },
                );
                recipe.settings.surface = settings.clone();
                self.botanical_surface_update(recipe, *preview, *policy)
            }
            Op::RenewSurface {
                prefix,
                event,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                if !recipe
                    .source
                    .organs
                    .iter()
                    .any(|o| o.id == event.organ && matches!(o.shape, b::Shape::Axis { .. }))
                {
                    return Err(invalid(
                        "A new surface renewal requires an existing woody organ",
                    ));
                }
                let surface = recipe.settings.surface.as_mut().ok_or_else(|| {
                    invalid("Configure source appearance before recording a surface renewal")
                })?;
                surface.renewals.push(event.clone());
                self.botanical_surface_update(recipe, false, *policy)
            }
            Op::InspectSurface { prefix, points } => {
                if points.len() > 256
                    || points
                        .iter()
                        .flatten()
                        .any(|v| !v.is_finite() || v.abs() > 1e8)
                {
                    return Err(invalid(
                        "Surface inspection requires at most256 finite plant-local points within1e8m",
                    ));
                }
                let recipe = self.botanical_recipe(prefix)?;
                let material = self
                    .engine
                    .scene
                    .meshes
                    .asset(&recipe.parts()[0])?
                    .material
                    .procedural
                    .as_ref()
                    .ok_or_else(|| invalid("No procedural surface"))?;
                let domain = material
                    .recipe
                    .anatomy
                    .as_ref()
                    .ok_or_else(|| invalid("No anatomical surface domain"))?;
                let probes:Vec<_>=points.iter().map(|p|{let hits=domain.hits(glam::Vec3::from(*p));json!({"point":p,"sample":material.sample_rest(*p,0.),"regions":hits.iter().map(|h|{let s=&domain.segments[h.segment];json!({"organ":s.organ,"group":s.group,"distance":h.distance,"organ_age_years":s.age[0]+(s.age[1]-s.age[0])*h.t,"surface_age_years":s.surface_age[0]+(s.surface_age[1]-s.surface_age[0])*h.t})}).collect::<Vec<_>>()})}).collect();
                Ok(
                    json!({"segments":domain.segments.len(),"storage_bytes":domain.storage_words()*16,"renewals":recipe.settings.surface.as_ref().map(|s|&s.renewals),"probes":probes,"world_changed":false}),
                )
            }
            Op::SetWoodDetails {
                prefix,
                details,
                preview,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                b::wood_details::preserve_losses(recipe.wood_details.as_ref(), details.as_ref())?;
                recipe.version = recipe.version.max(12);
                recipe.wood_details = details.clone();
                if recipe.living.is_none()
                    && recipe.source.development.is_some()
                    && let Some(d) = &recipe.wood_details
                {
                    recipe.settings.age_years = Some(d.age_years);
                }
                if *preview {
                    self.botany_command(&Op::Preview {
                        recipe: Box::new(recipe),
                        policy: *policy,
                    })
                } else {
                    self.botanical_publish(recipe, *policy)
                }
            }
            Op::LoseBranch {
                prefix,
                organ,
                cause,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                b::wood_details::record_loss(&mut recipe, organ, *cause, None)?;
                if let Some(plant) = &mut recipe.living
                    && plant.production.sites.contains_key(organ)
                {
                    plant.production.remove_site(organ).map_err(invalid)?;
                    recipe.source = plant.recipe()?.source;
                }
                self.botanical_publish(recipe, *policy)
            }
            Op::CreateLiving { definition, born } => {
                if self
                    .engine
                    .scene
                    .botany
                    .iter()
                    .any(|r| r.prefix == definition.prefix)
                {
                    return Err(invalid("Living prefix already exists"));
                }
                let plant = b::growth::Plant::new(definition.clone(), *born)?;
                self.botanical_publish(plant.bound_recipe()?, Policy::Preserve)
            }
            Op::Living { prefix, action } => {
                let mut old = self.botanical_recipe(prefix)?;
                let mut details = old.wood_details.clone();
                let mut plant = old
                    .living
                    .clone()
                    .ok_or_else(|| invalid("Recipe is not a living plant"))?;
                plant.validate()?;
                match action {
                    b::growth::Action::Inspect => {
                        return Ok(
                            json!({"plant":plant,"attached":b::seasons::attached(&old)?}),
                        );
                    }
                    b::growth::Action::SetWoodVolume { profile } => {
                        if !(6..=8).contains(&plant.definition.version) {
                            return Err(invalid(
                                "This volume binding requires sequoia grammar6/7/8",
                            ));
                        }
                        profile.validate()?;
                        plant.definition.version = if profile.continuous { 8 } else { 7 };
                        plant.definition.wood_volume = Some(profile.clone());
                        plant.validate()?;
                    }
                    b::growth::Action::SetContinuous { profile } => {
                        if plant.definition.version < 2 {
                            return Err(invalid("Independent growth requires a broadleaf tree"));
                        }
                        profile.validate()?;
                        if plant.definition.version < 5 {
                            plant.definition.version = 4;
                        }
                        plant.definition.stature = None;
                        plant.definition.continuous = Some(profile.clone());
                        plant
                            .definition
                            .foliage
                            .get_or_insert_with(Default::default);
                        plant.validate()?;
                    }
                    b::growth::Action::SetStature { stature } => {
                        if plant.definition.version >= 4 {
                            return Err(invalid("Use independent growth controls for grammar4"));
                        }
                        if plant.definition.version < 2 {
                            return Err(invalid("Stature applies to broadleaf grammars2/3"));
                        }
                        stature.validate()?;
                        plant.definition.version = 3;
                        plant.definition.stature = Some(stature.clone());
                        plant.validate()?;
                    }
                    b::growth::Action::Advance { time } => {
                        details = b::wood_details::advance(&old, &mut plant, *time)?;
                    }
                    b::growth::Action::Harvest { fruit } => {
                        if plant.production.harvested.len() >= b::growth::MAX_HARVESTED {
                            return Err(invalid("Harvest history budget exceeded"));
                        }
                        if old.settings.phenology.as_ref().is_some_and(|b|b.profile.flowering.is_some()) {
                            if !b::seasons::attached(&old)?.iter().any(|(id,stage)|id==fruit&&*stage==b::lifecycle::Stage::RipeFruit){return Err(invalid("Seasonal fruit is not ripe/attached"));}
                            let binding=old.settings.phenology.as_mut().unwrap();
                            if binding.harvested.len()>=b::growth::MAX_HARVESTED{return Err(invalid("Seasonal harvest history budget exceeded"));}
                            binding.harvested.insert(fruit.clone());
                        }else{
                            plant.production.harvest(&plant.definition.schedule, fruit.clone()).map_err(invalid)?;
                        }
                    }
                    b::growth::Action::Prune { site } => {
                        if old.wood_details.is_some()
                            && old.source.organs.iter().any(|o| o.id == *site)
                        {
                            let mut marked = old.clone();
                            b::wood_details::record_site_loss(
                                &mut marked,
                                site,
                                b::wood_details::Cause::Pruning,
                            )?;
                            details = marked.wood_details;
                        }
                        plant.production.remove_site(site).map_err(invalid)?;
                    }
                }
                let mut next = plant.bound_recipe()?;
                next.wood_details = details;
                next.version = next
                    .version
                    .max(old.version)
                    .max(if next.wood_details.is_some() { 12 } else { 8 });
                next.settings = old.settings;
                next.edits = old.edits;
                next.manual = old.manual;
                self.botanical_publish(next, Policy::Preserve)
            }
            Op::PreviewLivingAge { prefix, time } => {
                if self.engine.playing || self.remote_client() {
                    return Err(invalid("Pause the local editor before living age preview"));
                }
                let old = self.botanical_recipe(prefix)?;
                let saved = old
                    .living
                    .as_ref()
                    .ok_or_else(|| invalid("Recipe is not a living plant"))?;
                // Recorded history is causal; future previews simulate the same advance.
                // Backward comparisons still do not replay arbitrary harvest/sculpt history.
                let forward = old.wood_details.is_some() && *time >= saved.production.plant.time;
                let mut plant = if forward {
                    saved.clone()
                } else {
                    b::growth::Plant::new(saved.definition.clone(), saved.production.plant.born)?
                };
                let details = if forward {
                    b::wood_details::advance(&old, &mut plant, *time)?
                } else {
                    plant.advance(*time)?;
                    old.wood_details.clone()
                };
                let mut recipe = plant.bound_recipe()?;
                recipe.settings = old.settings.clone();
                recipe.wood_details = details;
                if recipe.wood_details.is_some() {
                    recipe.version = recipe.version.max(old.version).max(12);
                }
                if forward {
                    recipe.edits = old.edits.clone();
                    recipe.manual = old.manual.clone();
                    recipe = self.botanical_preserve(recipe, Policy::Preserve)?;
                }
                recipe.validate()?;
                let history_applied = recipe.wood_details.is_some();
                let compiled = bake::compile(&recipe)?;
                let overlay = self.botanical_merge(compiled.document, Policy::Preserve)?;
                self.botany.basis = Some(self.botanical_basis(prefix));
                self.botany.overlay = Some(overlay);
                self.botany.preview = Some(recipe);
                self.botany.physics = None;
                self.botany.revision = Some(self.engine.revision);
                Ok(
                    json!({"preview":true,"time":time,"world_changed":false,"interventions_applied":false,"history_applied":history_applied}),
                )
            }
            Op::Inspect => Ok(
                json!({"open":self.botany.open,"selected":self.botany.selected,"organ":self.botany.organ,"preview":self.botany.preview.is_some()&&self.botany.revision==Some(self.engine.revision),"recipes":self.engine.scene.botany,"physics":self.botany.physics.as_ref().filter(|_|self.botany.revision==Some(self.engine.revision)).map(|p|p.inspect())}),
            ),
            Op::Open { open, prefix } => {
                if let Some(p) = prefix {
                    self.botanical_recipe(p)?;
                    if self.botany.selected.as_ref() != Some(p) {
                        self.botany.organ = None;
                    }
                    self.botany.selected = Some(p.clone());
                }
                self.botany.open = *open;
                if *open {
                    self.character_editor.open = false;
                }
                Ok(json!({"open":open}))
            }
            Op::Preview { recipe, policy } => {
                if self.engine.playing || self.remote_client() {
                    return Err(invalid("Pause the local editor before botanical preview"));
                }
                let recipe = self.botanical_preserve((**recipe).clone(), *policy)?;
                let compiled = bake::compile(&recipe)?;
                let overlay = self.botanical_merge(compiled.document, *policy)?;
                self.botany.basis = Some(self.botanical_basis(&recipe.prefix));
                self.botany.overlay = Some(overlay);
                self.botany.preview = Some(recipe);
                self.botany.physics = None;
                self.botany.revision = Some(self.engine.revision);
                Ok(json!({"preview":true,"revision":self.engine.revision,"world_changed":false}))
            }
            Op::CancelPreview => {
                self.botany.preview = None;
                self.botany.overlay = None;
                self.botany.physics = None;
                self.botany.revision = None;
                Ok(json!({"world_changed":false}))
            }
            Op::Publish { recipe, policy } => self.botanical_publish((**recipe).clone(), *policy),
            Op::SelectOrgan { prefix, organ } => {
                let recipe = self.botanical_recipe(prefix)?;
                if organ
                    .as_ref()
                    .is_some_and(|id| !recipe.source.organs.iter().any(|o| &o.id == id))
                {
                    return Err(invalid("Unknown botanical organ"));
                }
                self.botany.selected = Some(prefix.clone());
                self.botany.organ = organ.clone();
                Ok(json!({"organ":organ,"world_changed":false}))
            }
            Op::SetRoots {
                prefix,
                stem,
                settings,
                preview,
                policy,
            } => {
                let recipe = b::roots::configure_with_policy(
                    &self.botanical_recipe(prefix)?,
                    stem,
                    settings.clone(),
                    *policy,
                )?;
                if *preview {
                    self.botany_command(&Op::Preview {
                        recipe: Box::new(recipe),
                        policy: *policy,
                    })
                } else {
                    self.botanical_publish(recipe, *policy)
                }
            }
            Op::SetAge {
                prefix,
                age_years,
                vigor,
                preview,
                policy,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                recipe.settings.age_years = Some(*age_years);
                if let Some(d) = &mut recipe.wood_details {
                    d.age_years = *age_years;
                }
                if let Some(vigor) = vigor {
                    recipe.settings.vigor = *vigor;
                }
                if *preview {
                    self.botany_command(&Op::Preview {
                        recipe: Box::new(recipe),
                        policy: *policy,
                    })
                } else {
                    self.botanical_publish(recipe, *policy)
                }
            }
            Op::EditOrgan {
                prefix,
                organ,
                edit,
            } => {
                let mut recipe = self.botanical_recipe(prefix)?;
                if edit.junction_refinement.is_some() {
                    recipe.version = recipe.version.max(11);
                }
                if edit.junction_flow.is_some() {
                    recipe.version = recipe.version.max(13);
                }
                if let Some(profile) = &edit.wood_bundle {
                    recipe.version = recipe.version.max(profile.required_version());
                }
                if edit.wood_surface.is_some() {
                    recipe.version = recipe.version.max(10);
                }
                if edit.blade_surface.is_some() {
                    recipe.version = recipe.version.max(18);
                }
                if edit.snap_to_parent || !edit.radius_profile.is_empty() {
                    recipe.version = recipe.version.max(19);
                }
                recipe.edits.insert(organ.clone(), edit.clone());
                self.botanical_publish(recipe, Policy::Preserve)
            }
            Op::Save { prefix, path } => {
                if !path.ends_with(".ignis-botany") {
                    return Err(invalid("Botanical source requires .ignis-botany suffix"));
                }
                let mut recipe =
                    self.botanical_preserve(self.botanical_recipe(prefix)?, Policy::Preserve)?;
                let world_mode=recipe.settings.moss_layer.as_mut().and_then(|m|m.world.as_mut());
                let needs_world_prepare=world_mode.is_some();
                if let Some(world)=world_mode {world.prepared.clear();}
                bake::compile(&recipe)?;
                let bytes = serde_json::to_vec(&recipe).map_err(io_error)?;
                if bytes.len() > b::MAX_SOURCE_BYTES {
                    return Err(invalid("Botanical source exceeds32MiB"));
                }
                let output = self.write(path, &bytes)?;
                let package=if let Some(pack)=self.engine.mesh_lods.botanical.iter().find(|p|p.prefix==*prefix&&p.matches(&self.engine.scene.meshes)) {Some(self.write(&format!("{path}.ignis-plant-render"),&pack.encode()?)?)}else{None};
                Ok(json!({"path":output,"bytes":bytes.len(),"needs_world_prepare":needs_world_prepare,"render_package":package,"world_changed":false}))
            }
            Op::PrepareSourceLevels { sources } => {
                if sources.is_empty() || sources.len() > 1024 {
                    return Err(invalid("Source levels need 1..1024 sources"));
                }
                let mut report = vec![];
                let mut packs = vec![];
                for path in sources {
                    if !path.ends_with(".ignis-botany") {
                        return Err(invalid("Botanical source requires .ignis-botany suffix"));
                    }
                    let mut bytes = vec![];
                    std::fs::File::open(self.resolve(path)?)
                        .map_err(io_error)?
                        .take((b::MAX_SOURCE_BYTES + 1) as u64)
                        .read_to_end(&mut bytes)
                        .map_err(io_error)?;
                    if bytes.len() > b::MAX_SOURCE_BYTES {
                        return Err(invalid("Botanical source is too large"));
                    }
                    let recipe: Recipe = serde_json::from_slice(&bytes).map_err(io_error)?;
                    recipe.validate()?;
                    match b::source_levels::pack(&recipe, &self.engine.scene.meshes) {
                        Ok(p) => {
                            report.push(json!({"path": path, "pack": p.inspect()}));
                            packs.push(std::sync::Arc::new(p));
                        }
                        Err(e) => report.push(json!({"path": path, "fallback": "full_source", "reason": e.message})),
                    }
                }
                let d = std::sync::Arc::make_mut(&mut self.engine.mesh_lods);
                d.generated.retain(|p| !packs.iter().any(|n| n.owner == p.owner));
                let prepared = packs.len();
                d.generated.extend(packs);
                self.engine.view_revision += 1;
                Ok(json!({"prepared": prepared, "sources": report, "world_changed": false}))
            }
            Op::Load { path, publish } => {
                if !path.ends_with(".ignis-botany") {
                    return Err(invalid("Botanical source requires .ignis-botany suffix"));
                }
                let mut bytes = vec![];
                std::fs::File::open(self.resolve(path)?)
                    .map_err(io_error)?
                    .take((b::MAX_SOURCE_BYTES + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map_err(io_error)?;
                if bytes.len() > b::MAX_SOURCE_BYTES {
                    return Err(invalid("Botanical source exceeds32MiB"));
                }
                let mut recipe: Recipe = serde_json::from_slice(&bytes).map_err(io_error)?;
                if let Some(world)=recipe.settings.moss_layer.as_mut().and_then(|m|m.world.as_mut()) {world.prepared.clear();}
                recipe.validate()?;
                if *publish {
                    self.botanical_publish_prepared(recipe, Policy::Preserve,None,Some(&format!("{path}.ignis-plant-render")))
                } else {
                    bake::compile(&recipe)?;
                    Ok(json!({"recipe":recipe,"world_changed":false}))
                }
            }
            Op::Physics { prefix, action } => {
                if self.botanical_recipe(prefix)?.living.is_some() {
                    return Err(invalid(
                        "Living reproductive geometry is not supported by the authoring physics session",
                    ));
                }
                use b::dynamics::Action as A;
                if self.remote_client() || self.network_host.is_some() {
                    return Err(invalid("Botanical simulation is a local authoring session"));
                }
                let recipe = self.botanical_recipe(prefix)?;
                if recipe
                    .all_parts()
                    .iter()
                    .any(|id| self.engine.scene.collision_meshes.contains(id))
                {
                    return Err(invalid(
                        "Disable static botanical mesh collision before previewing deformation",
                    ));
                }
                if matches!(action, A::Reset) {
                    self.botany.physics = None;
                    self.botany.overlay = None;
                    self.botany.revision = None;
                    return Ok(json!({"reset":true}));
                }
                if matches!(action, A::Inspect) {
                    return self
                        .botany
                        .physics
                        .as_ref()
                        .filter(|s| {
                            s.recipe.prefix == *prefix
                                && self.botany.revision == Some(self.engine.revision)
                        })
                        .map(|s| s.inspect())
                        .ok_or_else(|| invalid("No current botanical physical session"));
                }
                if recipe.settings.moss_layer.as_ref().is_some_and(|m|m.world.is_some()) {
                    return Err(invalid("World moss is a prepared static snapshot; return to local moss before a botanical deformation session"));
                }
                let mut session = if let A::Start { settings } = action {
                    let recipe = self.botanical_preserve(recipe, Policy::Preserve)?;
                    let compiled = bake::compile(&recipe)?;
                    b::dynamics::Session::new(recipe, compiled, settings.clone())?
                } else {
                    self.botany
                        .physics
                        .as_ref()
                        .filter(|s| {
                            s.recipe.prefix == *prefix
                                && self.botany.revision == Some(self.engine.revision)
                        })
                        .cloned()
                        .ok_or_else(|| {
                            invalid(
                                "Start a botanical physical session at the current scene revision",
                            )
                        })?
                };
                self.botanical_wind(&mut session)?;
                match action {
                    A::Step { ticks } => session.step(*ticks)?,
                    A::Grow { age } => session.grow(*age)?,
                    A::Prune { organ } => session.prune(organ)?,
                    A::Play { playing } => session.playing = *playing,
                    _ => {}
                }
                let result = session.inspect();
                let overlay = self.botanical_merge(session.document(), Policy::Preserve)?;
                self.botany.basis = Some(self.botanical_basis(prefix));
                self.botany.physics = Some(session);
                self.botany.overlay = Some(overlay);
                self.botany.preview = None;
                self.botany.revision = Some(self.engine.revision);
                Ok(result)
            }
        }
    }
}
