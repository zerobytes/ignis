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
    /// Read the same opted-in source from any gameplay system.
    pub fn contact_emitter(&self, id: &str) -> crate::contact_force::Emitter {
        self.component_entity(id)
            .map(|e| crate::contact_force::Emitter::read(&self.components, e))
            .unwrap_or_default()
    }
    pub fn contact_force(&self, id: &str) -> Option<crate::contact_force::Sample> {
        self.contact_emitter(id).sample(
            self.position(id)?.into(),
            self.velocity_for_presentation(id).into(),
        )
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
    /// Runs the registered systems of a phase; their time goes to the
    /// profile's `extensions` phase.
    pub(crate) fn extension_systems(
        &mut self,
        phase: crate::extensions::SystemPhase,
        at: std::time::Instant,
    ) -> std::time::Instant {
        let systems = crate::extensions::systems(phase);
        if systems.is_empty() {
            return at;
        }
        for s in systems {
            s.step(self);
        }
        self.tick_profile.record(9, at)
    }
    /// Validates a mechanics action against the live world and queues it
    /// for the next tick (what `mechanics act` does), for game systems.
    pub fn act(&mut self, action: crate::mechanics::Action) -> Result<()> {
        if !self.mechanics.is_active() {
            return Err(invalid(
                "Mechanics actions need a scene with a mechanics document",
            ));
        }
        action.validate(&self.mechanics.document, self.definitions())?;
        self.queue_mechanics(action)
    }
    /// Mechanics events (impacts, media, ropes, links) with a sequence after
    /// `after`, oldest first: what a game system listens to. Keep the last
    /// sequence read in a component so replays read the same events.
    pub fn mechanics_events_after(&self, after: u64) -> Vec<crate::mechanics::Event> {
        self.mechanics
            .events
            .iter()
            .filter(|e| e.sequence > after)
            .cloned()
            .collect()
    }
}
