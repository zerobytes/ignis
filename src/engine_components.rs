//! `components {operation}`: registered kinds, inspection and runtime changes;
//! `extension {name, params}`: registered commands.
use super::*;
use crate::components::Operation as Op;
impl Engine {
    pub(crate) fn components_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Kinds => Ok(json!({"kinds": crate::components::registry().inspect()})),
            Op::Inspect { entity } => self.simulation.inspect_components(entity.as_deref()),
            Op::Set {
                entity,
                component,
                value,
            } => self.change_component(operation, entity, component, Some(value.clone())),
            Op::Remove { entity, component } => {
                self.change_component(operation, entity, component, None)
            }
        }
    }
    pub(crate) fn extension_command(&mut self, name: &str, params: &Value) -> Result<Value> {
        // The registry lock is not held while the command runs.
        let kind = crate::extensions::registry().get(name)?;
        if !kind.recorded() {
            // Engine commands it issues record themselves.
            return kind.execute(self, params);
        }
        self.runtime_input_open()?;
        // Recorded as itself: what it issues is not recorded again.
        let outer = std::mem::replace(&mut self.replaying_runtime, true);
        let result = kind.execute(self, params);
        self.replaying_runtime = outer;
        let out = result?;
        self.record_runtime(RuntimeCommand::Extension {
            name: name.to_string(),
            params: params.clone(),
        });
        Ok(out)
    }
    fn change_component(
        &mut self,
        operation: &Op,
        entity: &str,
        component: &str,
        value: Option<Value>,
    ) -> Result<Value> {
        if self.planet_active() && component != crate::contact_force::NAME {
            return Err(invalid("Components change in the ordinary scene"));
        }
        self.runtime_input_open()?;
        self.simulation.apply_component(entity, component, value)?;
        self.record_runtime(RuntimeCommand::Components {
            operation: operation.clone(),
        });
        Ok(json!({"entity": entity, "component": component,
            "value": self.simulation.component(entity, component),
            "tick": self.simulation.tick}))
    }
}
