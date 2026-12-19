//! Registrable entity components: named data a game attaches to an entity
//! (fuel, ball possession, bait on a hook) without editing the engine.
//!
//! A component kind is registered by name and validates its own value; a
//! component is named by its kind, optionally with `:instance`. The
//! scene carries authored values on `Entity.components`; the simulation keeps
//! only runtime overrides (set or removed values), which are saved in native
//! checkpoints, portable saves and replays. Built-in kinds use the same
//! registry a game does.
use crate::model::{Entity, Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard};

/// Scene version that adds `Entity.components`.
pub const SCENE_VERSION: u32 = 146;
/// Components on one entity.
pub const MAX_PER_ENTITY: usize = 32;
/// Serialized size of one component value.
pub const MAX_VALUE_BYTES: usize = 4096;

/// A kind of component, registered by name.
pub trait ComponentKind: Send + Sync {
    /// Checks a value before it is stored, in the scene or at runtime.
    fn validate(&self, value: &Value, entity: &Entity, scene: &Scene) -> Result<()>;
    /// JSON schema of the value, for inspection and MCP clients.
    fn schema(&self) -> Value {
        serde_json::json!({})
    }
    /// One line on what the component means.
    fn description(&self) -> &str {
        ""
    }
}

#[derive(Default)]
pub struct Registry {
    kinds: BTreeMap<String, Arc<dyn ComponentKind>>,
}
impl Registry {
    pub fn kind(&mut self, name: &str, kind: Arc<dyn ComponentKind>) -> &mut Self {
        self.kinds.insert(name.to_string(), kind);
        self
    }
    pub fn get(&self, name: &str) -> Result<&Arc<dyn ComponentKind>> {
        self.kinds
            .get(name)
            .ok_or_else(|| invalid(format!("Unknown component kind {name}")))
    }
    pub fn names(&self) -> Vec<&str> {
        self.kinds.keys().map(String::as_str).collect()
    }
    /// Kinds with their schemas and descriptions.
    pub fn inspect(&self) -> Value {
        Value::Object(
            self.kinds
                .iter()
                .map(|(n, k)| {
                    (
                        n.clone(),
                        serde_json::json!({"schema": k.schema(), "description": k.description()}),
                    )
                })
                .collect(),
        )
    }
    fn native() -> Self {
        let mut r = Self::default();
        r.kind("tags", Arc::new(Tags))
            .kind("number", Arc::new(Number))
            .kind(crate::contact_force::NAME, Arc::new(crate::contact_force::Kind));
        r
    }
}

fn cell() -> &'static RwLock<Registry> {
    static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Registry::native()))
}
pub fn registry() -> RwLockReadGuard<'static, Registry> {
    cell().read().unwrap_or_else(|e| e.into_inner())
}
/// Register game components. Call before loading scenes that use them.
pub fn register(f: impl FnOnce(&mut Registry)) {
    let mut r = cell().write().unwrap_or_else(|e| e.into_inner());
    f(&mut r);
}

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// The kind a component name selects: the part before `:`, so one kind can
/// appear several times (`number:fuel`, `number:score`).
pub fn kind_of(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

/// Checks one value of a named component on an entity.
pub fn check(name: &str, value: &Value, entity: &Entity, scene: &Scene) -> Result<()> {
    if kind_of(name) == crate::contact_force::NAME && name != crate::contact_force::NAME {
        return Err(invalid("An entity has one contact_force component"));
    }
    if !label(name) {
        return Err(invalid(format!(
            "Component names are labels (letters, digits, _ - . :), got {name:?}"
        )));
    }
    if serde_json::to_vec(value).map_or(usize::MAX, |b| b.len()) > MAX_VALUE_BYTES {
        return Err(invalid(format!(
            "Component {name}: value over {MAX_VALUE_BYTES} bytes"
        )));
    }
    registry()
        .get(kind_of(name))?
        .validate(value, entity, scene)
        .map_err(|e| invalid(format!("Component {name} on {}: {}", entity.id, e.message)))
}

/// Validates the authored components of every entity and NPC template.
pub fn validate_scene(scene: &Scene) -> Result<()> {
    for e in scene.entities.iter().chain(&scene.npc_templates) {
        if e.components.is_empty() {
            continue;
        }
        if scene.version < SCENE_VERSION {
            return Err(invalid("Entity components require scene146"));
        }
        if e.components.len() > MAX_PER_ENTITY {
            return Err(invalid(format!(
                "{}: at most {MAX_PER_ENTITY} components",
                e.id
            )));
        }
        for (name, value) in &e.components {
            check(name, value, e, scene)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- runtime

/// Runtime overrides of authored components: a value set while playing, or
/// `None` for one removed. Entities absent here read their authored values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, BTreeMap<String, Option<Value>>>,
    /// Changes admitted since the simulation started.
    #[serde(default)]
    pub changes: u64,
}
impl State {
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty() && self.changes == 0
    }
    /// The value of a component on an entity: its override, else the authored one.
    pub fn get<'a>(&'a self, entity: &'a Entity, name: &str) -> Option<&'a Value> {
        match self.overrides.get(&entity.id).and_then(|o| o.get(name)) {
            Some(v) => v.as_ref(),
            None => entity.components.get(name),
        }
    }
    /// Every component an entity carries now.
    pub fn all(&self, entity: &Entity) -> BTreeMap<String, Value> {
        let mut out = entity.components.clone();
        if let Some(o) = self.overrides.get(&entity.id) {
            for (k, v) in o {
                match v {
                    Some(v) => {
                        out.insert(k.clone(), v.clone());
                    }
                    None => {
                        out.remove(k);
                    }
                }
            }
        }
        out
    }
    /// Sets (`Some`) or removes (`None`) a component, validated first.
    pub fn apply(
        &mut self,
        entity: &Entity,
        scene: &Scene,
        name: &str,
        value: Option<Value>,
    ) -> Result<()> {
        if let Some(v) = &value {
            check(name, v, entity, scene)?;
            let mut now = self.all(entity);
            now.insert(name.to_string(), v.clone());
            if now.len() > MAX_PER_ENTITY {
                return Err(invalid(format!(
                    "{}: at most {MAX_PER_ENTITY} components",
                    entity.id
                )));
            }
        } else {
            registry().get(kind_of(name))?;
        }
        let o = self.overrides.entry(entity.id.clone()).or_default();
        // Back to the authored value: no override needed.
        if value.as_ref() == entity.components.get(name) {
            o.remove(name);
        } else {
            o.insert(name.to_string(), value);
        }
        if o.is_empty() {
            self.overrides.remove(&entity.id);
        }
        self.changes += 1;
        Ok(())
    }
}

/// `components {operation}`.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Registered kinds with their schemas.
    Kinds,
    /// Components of one entity, or of every entity that has any.
    Inspect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
    },
    /// Sets a component while playing or paused (recorded in replays).
    Set {
        entity: String,
        component: String,
        value: Value,
    },
    /// Removes a component (recorded in replays).
    Remove { entity: String, component: String },
}

// ---------------------------------------------------------------- natives

/// `tags`: a list of labels (`["bait", "metal"]`).
struct Tags;
impl ComponentKind for Tags {
    fn validate(&self, value: &Value, _: &Entity, _: &Scene) -> Result<()> {
        let list = value
            .as_array()
            .ok_or_else(|| invalid("a list of labels"))?;
        if list.len() > 32 || !list.iter().all(|t| t.as_str().is_some_and(label)) {
            return Err(invalid("at most 32 labels"));
        }
        Ok(())
    }
    fn schema(&self) -> Value {
        serde_json::json!({"type": "array", "items": {"type": "string"}, "maxItems": 32})
    }
    fn description(&self) -> &str {
        "Labels a game or a program filter reads"
    }
}

/// `number`: one finite number (a counter, a charge, a score).
struct Number;
impl ComponentKind for Number {
    fn validate(&self, value: &Value, _: &Entity, _: &Scene) -> Result<()> {
        value
            .as_f64()
            .filter(|v| v.is_finite())
            .map(|_| ())
            .ok_or_else(|| invalid("a finite number"))
    }
    fn schema(&self) -> Value {
        serde_json::json!({"type": "number"})
    }
    fn description(&self) -> &str {
        "One finite number"
    }
}
