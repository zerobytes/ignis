//! Automatic persisted render derivatives; never rebuilt from a frame callback.
use super::*;
use crate::botany::{self as b, representations::Pack};
impl Service {
    pub(super) fn prepare_plant_package(
        &self,
        recipe: &b::Recipe,
        doc: &crate::meshes::Document,
        full: &b::bake::Compiled,
        sidecar: Option<&str>,
    ) -> Result<std::sync::Arc<Pack>> {
        let stable = format!(
            "artifacts/plant-render/{}.ignis-plant-render",
            recipe.prefix
        );
        for path in sidecar.into_iter().chain(std::iter::once(stable.as_str())) {
            if let Ok(path) = self.resolve(path)
                && let Ok(file) = std::fs::File::open(path)
            {
                let mut bytes = vec![];
                if file
                    .take((b::representations::MAX_BYTES + 33) as u64)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && let Ok(pack) = Pack::decode(&bytes, doc)
                    && pack.recipe_hash == b::representations::recipe_hash(recipe)?
                {
                    return Ok(std::sync::Arc::new(pack));
                }
            }
        }
        let mut pack = b::representations::compile(recipe, doc, full)?;
        if let Some(previous) = self
            .engine
            .mesh_lods
            .botanical
            .iter()
            .find(|p| p.prefix == recipe.prefix)
        {
            pack.limits_px = previous.limits_px;
        }
        let bytes = pack.encode()?;
        self.write(&stable, &bytes)?;
        Ok(std::sync::Arc::new(pack))
    }
    pub(super) fn save_plant_packages(&self, engine: &Engine, path: &str) -> Result<usize> {
        let mut saved = 0;
        for pack in &engine.mesh_lods.botanical {
            if pack.matches(&engine.scene.meshes) {
                self.write(
                    &format!("{path}.plant-render/{}.ignis-plant-render", pack.prefix),
                    &pack.encode()?,
                )?;
                saved += 1;
            }
        }
        Ok(saved)
    }
    pub(crate) fn load_plant_packages(
        &self,
        scene: &crate::model::Scene,
        scene_path: Option<&str>,
    ) -> Result<Vec<std::sync::Arc<Pack>>> {
        let mut restored = vec![];
        for recipe in &scene.botany {
            let stable = format!(
                "artifacts/plant-render/{}.ignis-plant-render",
                recipe.prefix
            );
            let adjacent = scene_path
                .map(|p| format!("{p}.plant-render/{}.ignis-plant-render", recipe.prefix));
            for path in adjacent
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(stable.as_str()))
            {
                let Ok(path) = self.resolve(path) else {
                    continue;
                };
                let Ok(file) = std::fs::File::open(path) else {
                    continue;
                };
                let mut bytes = vec![];
                if file
                    .take((b::representations::MAX_BYTES + 33) as u64)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && let Ok(p) = Pack::decode(&bytes, &scene.meshes)
                    && p.recipe_hash == b::representations::recipe_hash(recipe)?
                {
                    restored.push(std::sync::Arc::new(p));
                    break;
                }
            }
        }
        Ok(restored)
    }
    pub(crate) fn restore_plant_packages(&mut self) -> Result<usize> {
        if self.engine.planet_active(){return Ok(self.engine.mesh_lods.botanical.len());}
        let packs = self.load_plant_packages(&self.engine.scene, self.scene_path.as_deref())?;
        let count = packs.len();
        std::sync::Arc::make_mut(&mut self.engine.mesh_lods).botanical = packs;
        Ok(count)
    }
}
