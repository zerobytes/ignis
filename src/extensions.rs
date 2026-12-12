//! Registrable commands: a game adds its own operations to the shared
//! dispatcher, and each one appears as an MCP tool of its own.
//!
//! A command kind is registered by name with a description and a JSON schema
//! of its parameters. `extension {name, params}` runs it through the same
//! dispatcher the window and MCP use; MCP clients also see it in
//! `tools/list` under its own name. Built-in commands use the same registry.
use crate::engine::Engine;
use crate::model::{Result, invalid};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard};

/// A command a game (or the engine) registers.
pub trait CommandKind: Send + Sync {
    /// One line for MCP clients.
    fn description(&self) -> &str;
    /// JSON schema of `params` (an object schema).
    fn schema(&self) -> Value {
        json!({"type": "object"})
    }
    /// Validates `params` before anything changes, then runs.
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value>;
    /// Recorded in replays as itself. Leave `false` when the command only
    /// issues other engine commands (those record themselves); set `true`
    /// when it changes runtime state directly, and keep it deterministic.
    fn recorded(&self) -> bool {
        false
    }
}

/// Reads `params` into a typed value (use `deny_unknown_fields` on it).
pub fn parse<T: serde::de::DeserializeOwned>(params: &Value, command: &str) -> Result<T> {
    let params = if params.is_null() {
        json!({})
    } else {
        params.clone()
    };
    serde_json::from_value(params).map_err(|e| invalid(format!("{command}: {e}")))
}
/// The JSON schema of a parameter type, for `CommandKind::schema`.
pub fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({"type": "object"}))
}

#[derive(Default)]
pub struct Registry {
    commands: BTreeMap<String, Arc<dyn CommandKind>>,
}
/// MCP tool names: letters, digits, `_`, `-` and `.`, 1..64 characters.
fn tool_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}
impl Registry {
    /// Registers a command. Its name is also its MCP tool name, so it must
    /// be a tool name and must not be `engine_command`.
    pub fn command(&mut self, name: &str, kind: Arc<dyn CommandKind>) -> Result<&mut Self> {
        if !tool_name(name) || name == "engine_command" {
            return Err(invalid(format!(
                "Command name {name:?}: 1..64 letters, digits, _ - . and not engine_command"
            )));
        }
        self.commands.insert(name.to_string(), kind);
        Ok(self)
    }
    pub fn get(&self, name: &str) -> Result<Arc<dyn CommandKind>> {
        self.commands
            .get(name)
            .cloned()
            .ok_or_else(|| invalid(format!("Unknown extension command {name}")))
    }
    pub fn names(&self) -> Vec<&str> {
        self.commands.keys().map(String::as_str).collect()
    }
    /// One MCP tool per command, after `engine_command`.
    pub fn tools(&self) -> Vec<Value> {
        self.commands
            .iter()
            .map(|(name, k)| {
                let mut schema = k.schema();
                if schema.get("type").is_none() {
                    schema["type"] = json!("object");
                }
                json!({"name": name, "description": k.description(), "inputSchema": schema,
                    "annotations": {"readOnlyHint": false, "destructiveHint": true,
                        "idempotentHint": false, "openWorldHint": false}})
            })
            .collect()
    }
    fn native() -> Self {
        let mut r = Self::default();
        r.command("ignis.registries", Arc::new(Registries))
            .expect("native command names are valid");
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
/// Register game commands. Call before serving MCP so clients list them.
pub fn register(f: impl FnOnce(&mut Registry) -> Result<()>) -> Result<()> {
    let mut r = cell().write().unwrap_or_else(|e| e.into_inner());
    f(&mut r)
}

/// `ignis.registries`: every registered piece by registry, engine and game alike.
struct Registries;
impl CommandKind for Registries {
    fn description(&self) -> &str {
        "List every registered extension piece: commands, entity components, program shapes, carriers, effects and aim sources, influence pieces and creature pieces"
    }
    fn schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }
    fn execute(&self, _: &mut Engine, params: &Value) -> Result<Value> {
        if params.as_object().is_some_and(|o| !o.is_empty()) {
            return Err(invalid("ignis.registries takes no parameters"));
        }
        Ok(json!({
            "commands": registry().names(),
            "components": crate::components::registry().names(),
            "programs": crate::programs::registry::registry().names(),
            "influence": crate::influence::registry::registry().names(),
            "creature": crate::creature::registry::registry().names(),
        }))
    }
}
