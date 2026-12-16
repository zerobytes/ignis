//! In-memory authoring documents. Only the active document runs or renders.
use super::*;
use std::collections::BTreeMap;

pub(crate) struct Documents {
    active: u64,
    next: u64,
    order: Vec<u64>,
    parked: BTreeMap<u64, Document>,
}
impl Default for Documents {
    fn default() -> Self {
        Self {
            active: 1,
            next: 2,
            order: vec![1],
            parked: BTreeMap::new(),
        }
    }
}
struct Document {
    engine: Engine,
    path: Option<String>,
    saved: u64,
    editor: crate::editor::State,
    selected_mesh: Option<String>,
    mesh_view: crate::editor::MeshView,
    transform: crate::editor_transform::Settings,
    character: crate::character_editor::State,
    botany: crate::botany::State,
    wind_open: bool,
    particles_open: bool,
}
#[derive(serde::Serialize)]
pub struct SceneDocument<'a> {
    pub id: u64,
    pub path: Option<&'a str>,
    pub modified: bool,
    pub active: bool,
}
impl SceneDocument<'_> {
    pub fn name(&self) -> &str {
        self.path
            .and_then(|p| p.rsplit('/').next())
            .map(|p| p.strip_suffix(".scene.json").unwrap_or(p))
            .unwrap_or("Sem título")
    }
}
impl Service {
    pub fn active_scene_document(&self) -> u64 {
        self.documents.active
    }
    pub fn scene_documents(&self) -> Vec<SceneDocument<'_>> {
        self.documents
            .order
            .iter()
            .map(|&id| {
                if id == self.documents.active {
                    SceneDocument {
                        id,
                        path: self.scene_path.as_deref(),
                        modified: self.scene_dirty(),
                        active: true,
                    }
                } else {
                    let d = &self.documents.parked[&id];
                    SceneDocument {
                        id,
                        path: d.path.as_deref(),
                        modified: d.saved != d.engine.revision,
                        active: false,
                    }
                }
            })
            .collect()
    }
    pub fn any_scene_dirty(&self) -> bool {
        self.scene_dirty()
            || self
                .documents
                .parked
                .values()
                .any(|d| d.saved != d.engine.revision)
    }
    pub(crate) fn inspect_scene_documents(&self) -> Value {
        json!({"active_document":self.documents.active,"documents":self.scene_documents(),"in_memory":true})
    }
    pub(crate) fn guard_document_switch(&self) -> Result<()> {
        if self.network_active() || self.engine.playing {
            return Err(invalid(
                "Pause simulation and disconnect multiplayer before switching scene documents",
            ));
        }
        if self.documents.next == u64::MAX
            || self.engine.revision == u64::MAX
            || self.editor.revision == u64::MAX
        {
            return Err(invalid("Document revision exhausted"));
        }
        Ok(())
    }
    pub(crate) fn reset_scene_documents(&mut self) {
        self.documents.active = self.documents.next;
        self.documents.next += 1;
        self.documents.order.clear();
        self.documents.order.push(self.documents.active);
        self.documents.parked.clear();
    }
    fn swap_document(&mut self, mut next: Document) -> Document {
        std::mem::swap(&mut self.engine, &mut next.engine);
        std::mem::swap(&mut self.scene_path, &mut next.path);
        std::mem::swap(&mut self.saved_scene_revision, &mut next.saved);
        std::mem::swap(&mut self.editor, &mut next.editor);
        std::mem::swap(&mut self.selected_mesh, &mut next.selected_mesh);
        std::mem::swap(&mut self.mesh_view, &mut next.mesh_view);
        std::mem::swap(&mut self.transform, &mut next.transform);
        std::mem::swap(&mut self.character_editor, &mut next.character);
        std::mem::swap(&mut self.botany, &mut next.botany);
        std::mem::swap(&mut self.wind_panel_open, &mut next.wind_open);
        std::mem::swap(&mut self.particle_panel_open, &mut next.particles_open);
        self.session_revision = self.session_revision.wrapping_add(1);
        next
    }
    fn fresh_document(&self, mut engine: Engine, path: Option<String>) -> Result<Document> {
        if !engine.planet_active() {
            let packs=self.load_plant_packages(&engine.scene,path.as_deref())?;
            let levels=self.load_source_levels(&engine.scene,path.as_deref());
            let d=std::sync::Arc::make_mut(&mut engine.mesh_lods);
            d.botanical=packs;
            d.generated.retain(|p|!p.owner.starts_with("botany:"));
            d.generated.extend(levels);
        }
        if !engine.planet_active() {
            engine.set_execution_mode(self.engine.execution_mode())?;
        }
        let mut editor = self.editor.clone();
        for w in &mut editor.workspaces {
            w.camera = None;
        }
        Ok(Document {
            saved: engine.revision,
            engine,
            path,
            editor,
            selected_mesh: None,
            mesh_view: self.mesh_view,
            transform: self.transform.clone(),
            character: Default::default(),
            botany: Default::default(),
            wind_open: false,
            particles_open: false,
        })
    }
    fn prepare_activation(&self, next: &mut Document) -> Result<()> {
        let revision = self
            .engine
            .revision
            .max(next.engine.revision)
            .checked_add(1)
            .ok_or_else(|| invalid("Document revision exhausted"))?;
        let editor_revision = self
            .editor
            .revision
            .max(next.editor.revision)
            .checked_add(1)
            .ok_or_else(|| invalid("Editor revision exhausted"))?;
        let clean = next.saved == next.engine.revision;
        next.engine.activate_editor_document(revision);
        if clean {
            next.saved = revision;
        }
        next.editor.revision = editor_revision;
        Ok(())
    }
    pub(crate) fn open_scene_document(
        &mut self,
        engine: Engine,
        path: Option<String>,
    ) -> Result<()> {
        self.guard_document_switch()?;
        let mut next = self.fresh_document(engine, path)?;
        self.prepare_activation(&mut next)?;
        let previous = self.swap_document(next);
        self.documents
            .parked
            .insert(self.documents.active, previous);
        self.documents.active = self.documents.next;
        self.documents.next += 1;
        self.documents.order.push(self.documents.active);
        Ok(())
    }
    pub(crate) fn activate_scene_document(&mut self, id: u64) -> Result<Value> {
        if id == self.documents.active {
            return Ok(self.inspect_scene_documents());
        }
        self.guard_document_switch()?;
        let next = self
            .documents
            .parked
            .get(&id)
            .ok_or_else(|| invalid("Scene document is closed or absent"))?;
        self.engine
            .revision
            .max(next.engine.revision)
            .checked_add(1)
            .ok_or_else(|| invalid("Document revision exhausted"))?;
        self.editor
            .revision
            .max(next.editor.revision)
            .checked_add(1)
            .ok_or_else(|| invalid("Editor revision exhausted"))?;
        let mut next = self.documents.parked.remove(&id).unwrap();
        self.prepare_activation(&mut next)?;
        let previous = self.swap_document(next);
        self.documents
            .parked
            .insert(self.documents.active, previous);
        self.documents.active = id;
        Ok(self.inspect_scene_documents())
    }
    pub(crate) fn scene_document_for_path(&self, path: &str) -> Result<Option<u64>> {
        let dest = self.scene_destination(path)?;
        for doc in self.scene_documents() {
            if let Some(p) = doc.path
                && (p == path || self.scene_destination(p).is_ok_and(|p| p == dest))
            {
                return Ok(Some(doc.id));
            }
        }
        Ok(None)
    }
    fn scene_destination(&self, path: &str) -> Result<PathBuf> {
        let dest = self.resolve(path)?;
        if dest.exists() {
            dest.canonicalize().map_err(io_error)
        } else {
            destination_key(&dest)
        }
    }
    pub(crate) fn save_scene_document(&mut self, id: u64, path: Option<&str>) -> Result<Value> {
        let doc = self
            .scene_documents()
            .into_iter()
            .find(|d| d.id == id)
            .ok_or_else(|| invalid("Scene document is closed or absent"))?;
        let path = path
            .or(doc.path)
            .ok_or_else(|| invalid("Choose a scene filename with Save As first"))?
            .to_owned();
        let registration = self
            .project
            .as_ref()
            .filter(|m| !m.scenes.contains(&path))
            .map(|manifest| {
                if !crate::project::valid_scene_path(&path)
                    || manifest.scenes.len() >= crate::project::MAX_SCENES
                {
                    return Err(invalid(
                        "Choose a new scenes/name.scene.json path inside the project",
                    ));
                }
                let mut manifest = manifest.clone();
                manifest.scenes.push(path.clone());
                manifest.validate()?;
                Ok(manifest)
            })
            .transpose()?;
        if self
            .scene_document_for_path(&path)?
            .is_some_and(|other| other != id)
        {
            return Err(invalid(
                "Another open scene document owns this path; save that document instead",
            ));
        }
        let engine = if id == self.documents.active {
            &self.engine
        } else {
            &self.documents.parked[&id].engine
        };
        if engine.planet_active() {
            return Err(invalid(
                "Planet runtime authoring must be saved through its own source workflow",
            ));
        }
        let plant_packages=self.save_plant_packages(engine,&path)?;
        let dest = self.write_scene_document(&path, &engine.scene, registration.is_some())?;
        let revision = engine.revision;
        if let Some(manifest) = registration {
            if let Err(error) = self.write(crate::project::FILE, &document_bytes(&manifest)?) {
                let _ = std::fs::remove_file(&dest);
                return Err(error);
            }
            self.project = Some(manifest);
        }
        if id == self.documents.active {
            self.scene_path = Some(path);
            self.saved_scene_revision = self.engine.revision;
        } else {
            let doc = self.documents.parked.get_mut(&id).unwrap();
            doc.path = Some(path);
            doc.saved = doc.engine.revision;
        }
        self.content_revision = self.content_revision.wrapping_add(1);
        Ok(json!({"path":dest,"revision":revision,"document":id,"saved":"authoring_scene","plant_packages":plant_packages}))
    }
    pub(crate) fn close_scene_document(&mut self, id: u64, discard: bool) -> Result<Value> {
        self.guard_document_switch()?;
        let modified = self
            .scene_documents()
            .into_iter()
            .find(|d| d.id == id)
            .ok_or_else(|| invalid("Scene document is closed or absent"))?
            .modified;
        if modified && !discard {
            return Err(invalid(
                "Scene has unsaved changes; save it or explicitly discard before closing",
            ));
        }
        if id == self.documents.active {
            if let Some(&other) = self
                .documents
                .order
                .iter()
                .rev()
                .find(|&&other| other != id)
            {
                self.activate_scene_document(other)?;
                self.documents.parked.remove(&id);
            } else {
                let engine = Engine::new(crate::project::initial_scene("Sem título")?)?;
                let mut next = self.fresh_document(engine, None)?;
                self.prepare_activation(&mut next)?;
                self.swap_document(next);
                self.reset_scene_documents();
                return Ok(self.inspect_scene_documents());
            }
        } else {
            self.documents.parked.remove(&id);
        }
        self.documents.order.retain(|&other| other != id);
        Ok(self.inspect_scene_documents())
    }
}
