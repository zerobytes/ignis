//! Runtime commands recorded for replays: mechanics actions, program
//! requests, explicit influence packets, component changes and registered
//! commands that declare themselves recorded. Each entry is stamped with the
//! tick it was admitted at (before that tick's step) and replayed through the
//! same command path, so admission rules and results are identical.
use super::*;

/// Recorded runtime commands per replay.
pub const MAX_RUNTIME_INPUTS: usize = 8192;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeCommand {
    Mechanics {
        actions: Vec<crate::mechanics::Action>,
    },
    Programs {
        operation: crate::programs::Operation,
    },
    Influence {
        operation: crate::influence::Operation,
    },
    Components {
        operation: crate::components::Operation,
    },
    /// World wind changes and local emitter commands.
    Wind { operation: crate::wind::Operation },
    /// A registered command that declares itself recorded.
    Extension {
        name: String,
        params: serde_json::Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeInput {
    pub tick: u64,
    pub command: RuntimeCommand,
}

impl PartialEq for crate::programs::Operation {
    fn eq(&self, other: &Self) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}
impl PartialEq for crate::wind::Operation {
    fn eq(&self, other: &Self) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}
impl PartialEq for crate::components::Operation {
    fn eq(&self, other: &Self) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}
impl PartialEq for crate::influence::Operation {
    fn eq(&self, other: &Self) -> bool {
        serde_json::to_value(self).ok() == serde_json::to_value(other).ok()
    }
}

impl Engine {
    /// Recording budget for one more runtime command.
    pub(crate) fn runtime_input_open(&self) -> Result<()> {
        if self.recording() && self.runtime_inputs.len() >= MAX_RUNTIME_INPUTS {
            return Err(invalid(
                "Recording holds at most 8192 runtime commands; reset or use continuous execution",
            ));
        }
        Ok(())
    }
    /// Keeps an admitted command for the replay (recorded execution only).
    pub(crate) fn record_runtime(&mut self, command: RuntimeCommand) {
        if self.recording() && !self.replaying_runtime {
            self.runtime_inputs.push(RuntimeInput {
                tick: self.simulation.tick,
                command,
            });
        }
    }
    /// Runs one recorded command again during reconstruction.
    pub(crate) fn replay_runtime(&mut self, command: &RuntimeCommand) -> Result<()> {
        self.replaying_runtime = true;
        let result = match command {
            RuntimeCommand::Mechanics { actions } => {
                self.mechanics_command(&crate::mechanics::Operation::Act {
                    actions: actions.clone(),
                })
            }
            RuntimeCommand::Programs { operation } => self.programs_command(operation),
            RuntimeCommand::Influence { operation } => self.influence_command(operation),
            RuntimeCommand::Components { operation } => self.components_command(operation),
            RuntimeCommand::Wind { operation } => match operation {
                crate::wind::Operation::Control { .. }
                | crate::wind::Operation::Emit { .. }
                | crate::wind::Operation::Stop { .. } => self.wind_command(operation),
                _ => Err(invalid("Replay requires a gameplay wind command")),
            },
            RuntimeCommand::Extension { name, params } => self.extension_command(name, params),
        };
        self.replaying_runtime = false;
        result.map(|_| ())
    }
    /// Digest of mechanics, influence and program state, for replay checks.
    pub(crate) fn runtime_digest(&self) -> Option<String> {
        let layers = self.simulation.save_layers();
        let history = self.simulation.wind.base.history();
        let mut bytes = Vec::new();
        if history.is_empty() {
            ciborium::ser::into_writer(&layers?, &mut bytes).ok()?;
        } else {
            ciborium::ser::into_writer(
                &(layers, history, &self.simulation.wind.emitters),
                &mut bytes,
            )
            .ok()?;
        }
        let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
        Some(hash.as_ref().iter().map(|b| format!("{b:02x}")).collect())
    }
}
