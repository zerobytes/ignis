//! `components {operation}`: registered kinds, inspection and runtime changes.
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
    fn change_component(
        &mut self,
        operation: &Op,
        entity: &str,
        component: &str,
        value: Option<Value>,
    ) -> Result<Value> {
        if self.planet_active() {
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
