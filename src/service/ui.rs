use super::*;
use crate::game_ui::{Document, MAX_BYTES, Operation};
impl Service {
    /// HUD bindings of the actor the HUD follows: the local programs `hud`,
    /// or on a remote client the owner's HUD from the host.
    pub(crate) fn hud_bindings(&self) -> Option<Vec<(String, crate::game_ui::Value)>> {
        let actor = self.hud_actor.as_ref()?;
        let hud = if self.remote_client() {
            let shared = self.remote_state().ok()?;
            let state = shared.lock().unwrap();
            state.owner.as_ref()?.programs.clone()?
        } else {
            if !self.engine.simulation.programs.is_active() {
                return None;
            }
            self.engine.simulation.actor_slot_by_id(actor)?;
            self.engine.simulation.hud(actor)
        };
        Some(crate::game_ui::hud::bindings(&hud))
    }
    pub(super) fn ui_command(
        &mut self,
        operation: &Operation,
        revision: Option<u64>,
    ) -> Result<Value> {
        self.game_ui.guard(revision)?;
        match operation {
            Operation::Inspect => {}
            Operation::Replace { document } => self.game_ui.replace(*document.clone())?,
            Operation::Edit { edits } => self.game_ui.edit(edits)?,
            Operation::Undo => self.game_ui.history(false)?,
            Operation::Redo => self.game_ui.history(true)?,
            Operation::Load { path } => {
                let source = self.resolve(path)?;
                if !std::fs::metadata(&source).map_err(io_error)?.is_file() {
                    return Err(invalid("UI document must be a regular file"));
                }
                let file = std::fs::File::open(source).map_err(io_error)?;
                if !file.metadata().map_err(io_error)?.is_file() {
                    return Err(invalid("UI document must be a regular file"));
                }
                let mut bytes = vec![];
                file.take((MAX_BYTES + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map_err(io_error)?;
                if bytes.len() > MAX_BYTES {
                    return Err(invalid("UI file exceeds256 KiB"));
                }
                let d: Document = serde_json::from_slice(&bytes)
                    .map_err(|e| invalid(format!("Invalid UI document: {e}")))?;
                self.game_ui.replace(d)?;
            }
            Operation::Save { path } => {
                let bytes = serde_json::to_vec(self.game_ui.document()).map_err(io_error)?;
                self.write(path, &bytes)?;
            }
            Operation::Hud { actor } => {
                if let Some(a) = actor
                    && !self.remote_client()
                    && self.engine.simulation.actor_slot_by_id(a).is_none()
                {
                    return Err(invalid(format!("{a} is not an actor")));
                }
                self.hud_actor = actor.clone();
                return Ok(json!({"actor": self.hud_actor, "bindings": self.hud_bindings()
                    .map(|b| b.into_iter().collect::<std::collections::BTreeMap<_, _>>())}));
            }
        }
        // Read commands return the document. Mutations return a compact receipt.
        Ok(if matches!(operation, Operation::Inspect) {
            self.game_ui.inspect()
        } else {
            json!({"ui_revision":self.game_ui.revision()})
        })
    }
}
