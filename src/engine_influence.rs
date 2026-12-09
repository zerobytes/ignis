use super::*;
use crate::influence::Operation as Op;
impl Engine {
    pub(crate) fn influence_command(&mut self, operation: &Op) -> Result<Value> {
        let authoring = |engine: &Self| -> Result<()> {
            if engine.playing || engine.planet_active() {
                return Err(invalid(
                    "Pause the ordinary scene before authoring influence",
                ));
            }
            Ok(())
        };
        let runtime = |engine: &Self| -> Result<()> {
            if engine.planet_active() || !engine.simulation.influence.is_active() {
                return Err(invalid(
                    "Influence operations require an ordinary scene with an influence document",
                ));
            }
            Ok(())
        };
        match operation {
            Op::Inspect => Ok(self.simulation.inspect_influence()),
            Op::Replace { document } => {
                authoring(self)?;
                self.apply_edits(std::iter::once(SceneEdit::SetInfluence {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_influence())
            }
            Op::Upsert {
                natures,
                bars,
                profiles,
                holders,
                stages,
            } => {
                authoring(self)?;
                let mut document = (*self.scene.influence).clone();
                document.upsert(natures, bars, profiles, holders, stages);
                self.apply_edits(std::iter::once(SceneEdit::SetInfluence {
                    document: std::sync::Arc::new(document),
                }))?;
                Ok(self.simulation.inspect_influence())
            }
            Op::Apply { packet, dry_run } => {
                runtime(self)?;
                self.runtime_input_open()?;
                let result = self.simulation.apply_influence(packet, *dry_run)?;
                if !*dry_run {
                    self.record_runtime(RuntimeCommand::Influence {
                        operation: operation.clone(),
                    });
                }
                Ok(result)
            }
            Op::Fire {
                holder,
                emitter,
                target,
                dry_run,
            } => {
                runtime(self)?;
                self.runtime_input_open()?;
                let result = self
                    .simulation
                    .fire_influence(holder, emitter, target, *dry_run)?;
                if !*dry_run {
                    self.record_runtime(RuntimeCommand::Influence {
                        operation: operation.clone(),
                    });
                }
                Ok(result)
            }
            Op::Bars { holder } => Ok(self.simulation.inspect_influence_bars(holder.as_ref())),
            Op::Receipts { after } => {
                let r = &self.simulation.influence;
                Ok(json!({
                    "receipts": r.receipts.iter().filter(|x| x.packet > *after).collect::<Vec<_>>(),
                    "last": r.packets,
                    "dropped": r.dropped_receipts,
                    "tick": self.simulation.tick,
                }))
            }
            Op::Events { after, kinds } => {
                let r = &self.simulation.influence;
                Ok(json!({
                    "events": r.events.iter()
                        .filter(|e| e.sequence > *after && (kinds.is_empty() || kinds.contains(&e.kind)))
                        .collect::<Vec<_>>(),
                    "last": r.sequence,
                    "dropped": r.dropped_events,
                    "tick": self.simulation.tick,
                }))
            }
        }
    }
}
