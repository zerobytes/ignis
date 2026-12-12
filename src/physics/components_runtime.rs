//! Entity components as the simulation sees them: authored values from the
//! scene with runtime overrides on top.
use super::Simulation;
use crate::model::{Result, invalid};
use serde_json::{Value, json};
use std::collections::BTreeMap;

impl Simulation {
    fn component_entity(&self, entity: &str) -> Option<&crate::model::Entity> {
        self.definitions().entities.iter().find(|e| e.id == entity)
    }
    /// The value of a component on an entity now.
    pub fn component(&self, entity: &str, name: &str) -> Option<Value> {
        let e = self.component_entity(entity)?;
        self.components.get(e, name).cloned()
    }
    /// Every component an entity carries now; `None` for an unknown entity.
    pub fn components_of(&self, entity: &str) -> Option<BTreeMap<String, Value>> {
        self.component_entity(entity)
            .map(|e| self.components.all(e))
    }
    /// Sets (`Some`) or removes (`None`) a component, validated first.
    pub fn apply_component(
        &mut self,
        entity: &str,
        name: &str,
        value: Option<Value>,
    ) -> Result<()> {
        let scene = self.scene.definitions();
        let e = scene
            .entities
            .iter()
            .find(|e| e.id == entity)
            .ok_or_else(|| invalid(format!("Unknown entity {entity}")))?;
        self.components.apply(e, scene, name, value)
    }
    pub fn inspect_components(&self, entity: Option<&str>) -> Result<Value> {
        let entities = &self.definitions().entities;
        let mut out = serde_json::Map::new();
        for e in entities {
            if entity.is_some_and(|id| id != e.id) {
                continue;
            }
            let all = self.components.all(e);
            if !all.is_empty() || entity.is_some() {
                out.insert(e.id.clone(), json!(all));
            }
        }
        if let Some(id) = entity
            && out.is_empty()
        {
            return Err(invalid(format!("Unknown entity {id}")));
        }
        Ok(
            json!({"tick": self.tick, "entities": out, "changes": self.components.changes,
            "kinds": crate::components::registry().names()}),
        )
    }
}
