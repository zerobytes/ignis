use super::*;
use crate::granular::document::{self as g, Operation as Op};
impl Engine {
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
