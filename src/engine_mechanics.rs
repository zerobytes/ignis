use super::*;
use crate::mechanics::Operation as Op;
impl Engine {
    pub(crate) fn mechanics_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect => Ok(self.simulation.inspect_mechanics()),
            Op::Replace { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring mechanics",
                    ));
                }
                self.apply_edits(std::iter::once(SceneEdit::SetMechanics {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_mechanics())
            }
            Op::Act { actions } => {
                if self.planet_active() || !self.simulation.mechanics.is_active() {
                    return Err(invalid(
                        "Mechanics actions require an ordinary scene with a mechanics document",
                    ));
                }
                if actions.is_empty() || actions.len() > crate::mechanics::MAX_ACTIONS_PER_TICK {
                    return Err(invalid("Mechanics act requires1..64 actions"));
                }
                self.runtime_input_open()?;
                let document = self.simulation.mechanics.document.clone();
                for action in actions {
                    action.validate(&document, &self.scene)?;
                }
                // All-or-nothing admission.
                let before = self.simulation.mechanics.pending.len();
                let total = self.simulation.mechanics.actions_total;
                for action in actions {
                    if let Err(error) = self.simulation.queue_mechanics(action.clone()) {
                        self.simulation.mechanics.pending.truncate(before);
                        self.simulation.mechanics.actions_total = total;
                        return Err(error);
                    }
                }
                self.record_runtime(RuntimeCommand::Mechanics {
                    actions: actions.clone(),
                });
                Ok(
                    json!({"queued":actions.len(),"apply_tick":self.simulation.tick + 1,
                    "last_event":self.simulation.mechanics.sequence}),
                )
            }
            Op::Events { after, filter } => {
                let events = self
                    .simulation
                    .mechanics
                    .events_after(*after, filter.as_ref());
                Ok(
                    json!({"events":events,"last":self.simulation.mechanics.sequence,
                    "dropped":self.simulation.mechanics.dropped,"tick":self.simulation.tick}),
                )
            }
        }
    }
}
