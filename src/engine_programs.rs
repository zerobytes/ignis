use super::*;
use crate::programs::Operation as Op;
impl Engine {
    pub(crate) fn programs_command(&mut self, operation: &Op) -> Result<Value> {
        let authoring = |engine: &Self| -> Result<()> {
            if engine.playing || engine.planet_active() {
                return Err(invalid(
                    "Pause the ordinary scene before authoring programs",
                ));
            }
            Ok(())
        };
        match operation {
            Op::Inspect => Ok(self.simulation.inspect_programs()),
            Op::Replace { document } => {
                authoring(self)?;
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_programs())
            }
            Op::Upsert { programs, grants } => {
                authoring(self)?;
                let mut document = (*self.scene.programs).clone();
                document.upsert(programs, grants);
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: std::sync::Arc::new(document),
                }))?;
                Ok(self.simulation.inspect_programs())
            }
            Op::Adapt { definition } => {
                let d = self
                    .scene
                    .ability_catalog
                    .abilities
                    .iter()
                    .find(|d| d.id == *definition)
                    .ok_or_else(|| invalid(format!("Unknown ability definition {definition}")))?;
                Ok(json!({"program": crate::programs::adapt(d)}))
            }
            Op::Activate {
                actor,
                program,
                target,
                ..
            } if self.scene.programs.program(program).is_none() => {
                // Legacy adapter: a flat definition granted to the actor runs on
                // the existing executor, in its grant slot.
                let slot = self
                    .scene
                    .entities
                    .iter()
                    .find(|e| e.id == *actor)
                    .and_then(|e| e.abilities.as_ref())
                    .and_then(|l| l.grants.iter().position(|g| g == program))
                    .ok_or_else(|| {
                        invalid(format!(
                            "{program} is neither a program nor an ability granted to {actor}"
                        ))
                    })?;
                let a = self.actor_slot(actor)?;
                let t = target
                    .as_deref()
                    .map(|id| self.actor_slot(id))
                    .transpose()?;
                let mut queued = self.queue_ability(
                    a,
                    crate::abilities::Operation::Activate {
                        slot: (slot + 1) as u8,
                        target: t,
                    },
                )?;
                queued["adapter"] = json!("legacy");
                Ok(queued)
            }
            Op::Loadout { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                Ok(self.simulation.inspect_loadout(actor))
            }
            Op::Activate { .. }
            | Op::Release { .. }
            | Op::Cancel { .. }
            | Op::Equip { .. }
            | Op::ApplyStatus { .. }
            | Op::RemoveStatus { .. } => {
                if self.planet_active() {
                    return Err(invalid("Programs run in the ordinary scene"));
                }
                self.runtime_input_open()?;
                let queued = self.simulation.queue_program(operation)?;
                self.record_runtime(RuntimeCommand::Programs {
                    operation: operation.clone(),
                });
                Ok(queued)
            }
            Op::Events { after } => {
                let r = &self.simulation.programs;
                Ok(json!({
                    "events": r.events.iter().filter(|e| e.sequence > *after).collect::<Vec<_>>(),
                    "last": r.sequence,
                    "dropped": r.dropped_events,
                    "tick": self.simulation.tick,
                }))
            }
        }
    }
}
