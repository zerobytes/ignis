//! Registrable commands and systems. A game adds its own operations to the
//! shared dispatcher, each one also an MCP tool, and its own per-tick
//! systems at declared phases of the simulation step.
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
    /// Opt in only for commands that never change the world or session.
    fn read_only(&self) -> bool {
        false
    }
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

/// Where in the tick a registered system runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemPhase {
    /// After influence and programs, before actors move.
    AfterPrograms,
    /// After actors (NPCs, players, navigation), before rigid bodies step.
    BeforePhysics,
    /// After rigid bodies, mechanics and granular stones, before triggers.
    AfterPhysics,
    /// Last, after presentation.
    EndOfTick,
}

/// A per-tick system a game (or the engine) registers.
///
/// It runs every tick of every scene, in replays too, so it must be
/// deterministic and keep its state in entity components (saved and
/// replayed), never in itself. Within a phase, systems run in name order.
pub trait SystemKind: Send + Sync {
    fn phase(&self) -> SystemPhase;
    fn description(&self) -> &str {
        ""
    }
    fn step(&self, simulation: &mut crate::physics::Simulation);
}

#[derive(Default)]
pub struct Registry {
    commands: BTreeMap<String, Arc<dyn CommandKind>>,
    systems: BTreeMap<String, Arc<dyn SystemKind>>,
    extensions: BTreeMap<String, Arc<dyn ExtensionKind>>,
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
    /// Declares an extension: its name (the prefix of its pieces, `pesca` for
    /// `pesca.isca`) and its data version, recorded in scenes that use it.
    pub fn extension(&mut self, name: &str, kind: Arc<dyn ExtensionKind>) -> Result<&mut Self> {
        if !tool_name(name) || name.contains('.') || kind.version() == 0 {
            return Err(invalid(format!(
                "Extension {name:?}: a name without dots and a version of 1 or more"
            )));
        }
        self.extensions.insert(name.to_string(), kind);
        Ok(self)
    }
    pub fn extension_kind(&self, name: &str) -> Result<Arc<dyn ExtensionKind>> {
        self.extensions.get(name).cloned().ok_or_else(|| {
            invalid(format!(
                "Scene needs extension {name}, which is not registered"
            ))
        })
    }
    /// Registers a per-tick system.
    pub fn system(&mut self, name: &str, kind: Arc<dyn SystemKind>) -> Result<&mut Self> {
        if !tool_name(name) {
            return Err(invalid(format!(
                "System name {name:?}: 1..64 letters, digits, _ - ."
            )));
        }
        self.systems.insert(name.to_string(), kind);
        HAS_SYSTEMS.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(self)
    }
    /// Systems of a phase, in name order.
    pub fn systems(&self, phase: SystemPhase) -> Vec<Arc<dyn SystemKind>> {
        self.systems
            .values()
            .filter(|s| s.phase() == phase)
            .cloned()
            .collect()
    }
    /// Systems with their phases and descriptions.
    pub fn inspect_systems(&self) -> Value {
        Value::Array(
            self.systems
                .iter()
                .map(
                    |(n, s)| json!({"name": n, "phase": s.phase(), "description": s.description()}),
                )
                .collect(),
        )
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
                    "annotations": {"readOnlyHint": k.read_only(), "destructiveHint": !k.read_only(),
                        "idempotentHint": false, "openWorldHint": false}})
            })
            .collect()
    }
    fn native() -> Self {
        let mut r = Self::default();
        crate::guide::register(&mut r).expect("valid Guide tool names");
        r.command("materials.deform", Arc::new(crate::mechanics::deformable::Deform))
            .expect("valid material tool name");
        crate::anatomy::register(&mut r).expect("valid anatomy tool names");
        r.command("ignis.registries", Arc::new(Registries))
            .expect("native command names are valid");
        r.command("ignis.extensions", Arc::new(Extensions))
            .expect("native command names are valid");
        r.command("ignis.threads", Arc::new(Threads))
            .expect("native command names are valid");
        r.command(
            "ignis.simulation_lod",
            Arc::new(crate::simulation_lod::Inspect),
        )
        .expect("native command names are valid");
        r.command(
            "ignis.replication_estimate",
            Arc::new(crate::network::relevance::Estimate),
        )
        .expect("native command names are valid");
        r
    }
}

/// Set once any system is registered, so a tick without systems skips the lock.
static HAS_SYSTEMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Systems of a phase, or none without taking the registry lock.
pub fn systems(phase: SystemPhase) -> Vec<Arc<dyn SystemKind>> {
    if !HAS_SYSTEMS.load(std::sync::atomic::Ordering::Relaxed) {
        return Vec::new();
    }
    registry().systems(phase)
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
        "List every registered extension piece: commands, systems, entity components, program shapes, carriers, effects and aim sources, influence pieces and creature pieces"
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
            "systems": registry().inspect_systems(),
            "extensions": registry().extensions.iter().map(|(n, k)| (n.clone(), json!(k.version()))).collect::<serde_json::Map<_, _>>(),
            "components": crate::components::registry().names(),
            "programs": crate::programs::registry::registry().names(),
            "influence": crate::influence::registry::registry().names(),
            "creature": crate::creature::registry::registry().names(),
        }))
    }
}

/// `ignis.threads`: reads or sets how many threads the simulation tick
/// splits its per-NPC work across. A speed setting only: the tick gives the
/// same state on any count, so it is not recorded in replays or saves.
struct Threads;
impl CommandKind for Threads {
    fn description(&self) -> &str {
        "Read or set the simulation worker threads (0: one per core, 1: no parallelism); the tick result is identical on any count"
    }
    fn schema(&self) -> Value {
        json!({"type": "object", "properties": {"threads": {"type": "integer", "minimum": 0, "maximum": 256,
            "description": "0 for one per core; omit to only read"}}, "additionalProperties": false})
    }
    fn execute(&self, _: &mut Engine, params: &Value) -> Result<Value> {
        let o = params.as_object().cloned().unwrap_or_default();
        if o.keys().any(|k| k != "threads") {
            return Err(invalid("ignis.threads takes only threads"));
        }
        if let Some(t) = o.get("threads") {
            let t = t
                .as_u64()
                .filter(|t| *t <= 256)
                .ok_or_else(|| invalid("threads: an integer 0..=256"))?;
            crate::parallel::set_threads(t as usize);
        }
        Ok(crate::parallel::inspect())
    }
}

/// `ignis.extensions`: the registered pieces grouped by the extension that
/// declares them, with the scene's recorded versions.
struct Extensions;
impl CommandKind for Extensions {
    fn description(&self) -> &str {
        "Registered extensions with their versions and pieces (commands with schemas, systems by phase, entity components, program, influence and creature pieces), the engine's own pieces, and the extension versions the scene records"
    }
    fn schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        if params.as_object().is_some_and(|o| !o.is_empty()) {
            return Err(invalid("ignis.extensions takes no parameters"));
        }
        Ok(inspect(&engine.scene))
    }
}

/// Every registered piece, grouped by its extension (the name before the
/// first `.` when that is a declared extension) or under `engine`: what the
/// editor's Extensions panel shows and `ignis.extensions` returns.
pub fn inspect(scene: &crate::model::Scene) -> Value {
    let r = registry();
    let declared: Vec<String> = r.extensions.keys().cloned().collect();
    let group = |name: &str| -> String {
        name.split_once('.')
            .map(|(e, _)| e)
            .filter(|e| declared.iter().any(|d| d == e))
            .unwrap_or("engine")
            .to_string()
    };
    let mut groups: BTreeMap<String, serde_json::Map<String, Value>> = BTreeMap::new();
    let mut add = |name: &str, list: &str, entry: Value| {
        let g = groups.entry(group(name)).or_default();
        g.entry(list.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(entry);
    };
    for (n, k) in &r.commands {
        add(n, "commands", json!({"name": n, "description": k.description(), "schema": k.schema(), "recorded": k.recorded()}));
    }
    for (n, s) in &r.systems {
        add(n, "systems", json!({"name": n, "phase": s.phase(), "description": s.description()}));
    }
    if let Value::Object(kinds) = crate::components::registry().inspect() {
        for (n, v) in kinds {
            add(&n, "components", json!({"name": n, "description": v["description"], "schema": v["schema"]}));
        }
    }
    for (registry, names) in [
        ("programs", crate::programs::registry::registry().names()),
        ("influence", crate::influence::registry::registry().names()),
        ("creature", crate::creature::registry::registry().names()),
    ] {
        for (kind, list) in names.as_object().into_iter().flatten() {
            for n in list.as_array().into_iter().flatten().filter_map(Value::as_str) {
                add(n, &format!("{registry}.{kind}"), json!(n));
            }
        }
    }
    let used = used(scene);
    let extensions: Vec<Value> = r
        .extensions
        .iter()
        .map(|(n, k)| {
            json!({"name": n, "version": k.version(), "scene_version": scene.extensions.get(n),
                   "used": used.contains(n), "pieces": groups.remove(n).unwrap_or_default()})
        })
        .collect();
    json!({
        "extensions": extensions,
        "engine": groups.remove("engine").unwrap_or_default(),
        "scene": {"extensions": scene.extensions,
                  "missing": used.iter().filter(|n| !r.extensions.contains_key(*n)).collect::<Vec<_>>()},
    })
}

// ---------------------------------------------------------------- format versions

/// An extension's data format: its version, and how to bring older scenes up.
///
/// A piece belongs to an extension when its name starts with `<extension>.`
/// (`pesca.isca` belongs to `pesca`): entity components and custom program
/// shapes, carriers, effects and aim sources.
pub trait ExtensionKind: Send + Sync {
    /// Current data version, 1 or more.
    fn version(&self) -> u32;
    /// Rewrites a scene written by version `from` (older) into the current
    /// version. The default refuses: such a scene cannot be read.
    fn migrate(&self, from: u32, _scene: &mut crate::model::Scene) -> Result<()> {
        Err(invalid(format!(
            "No migration from version {from} to {}",
            self.version()
        )))
    }
}

/// The extension a piece name belongs to, if any (`pesca` for `pesca.isca`).
pub fn owner(name: &str) -> Option<&str> {
    let kind = crate::components::kind_of(name);
    kind.split_once('.').map(|(e, _)| e)
}

/// Extension names a scene's data uses: component kinds and custom program pieces.
pub fn used(scene: &crate::model::Scene) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for e in scene.entities.iter().chain(&scene.npc_templates) {
        for name in e.components.keys() {
            if let Some(o) = owner(name) {
                out.insert(o.to_string());
            }
        }
    }
    for s in scene.programs.programs.iter().flat_map(|p| &p.stages) {
        let mut names = vec![s.carrier.registered_name()];
        names.extend(s.effects.iter().map(|e| e.registered_name()));
        if let crate::programs::Selector::Query { shape, .. } = &s.select {
            names.push(shape.registered_name());
        }
        if let Some(a) = &s.aim {
            names.push(a.registered_name());
        }
        for n in names {
            if let Some(o) = n.split_once('.').map(|(e, _)| e) {
                out.insert(o.to_string());
            }
        }
    }
    out
}

/// Scene version that adds `Scene.extensions`.
pub const SCENE_VERSION: u32 = 147;

/// Brings a scene's extension data up to the registered versions, before it
/// is validated. A scene from a newer version, or one that needs an
/// extension that is not registered, is refused.
pub fn migrate(scene: &mut crate::model::Scene) -> Result<()> {
    let wanted: Vec<(String, u32)> = scene
        .extensions
        .iter()
        .map(|(n, v)| (n.clone(), *v))
        .collect();
    for (name, from) in wanted {
        let kind = registry().extension_kind(&name)?;
        let to = kind.version();
        if from > to {
            return Err(invalid(format!(
                "Scene data of extension {name} is version {from}; this build has {to}"
            )));
        }
        if from < to {
            kind.migrate(from, scene)
                .map_err(|e| invalid(format!("Extension {name} {from} -> {to}: {}", e.message)))?;
            scene.extensions.insert(name, to);
        }
    }
    Ok(())
}
/// Every recorded extension is registered at exactly that version.
pub fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if scene.extensions.is_empty() {
        return Ok(());
    }
    if scene.version < SCENE_VERSION {
        return Err(invalid("Extension versions require scene147"));
    }
    let r = registry();
    for (name, v) in &scene.extensions {
        let now = r.extension_kind(name)?.version();
        if *v != now {
            return Err(invalid(format!(
                "Scene data of extension {name} is version {v}; this build has {now} (load the scene file to migrate)"
            )));
        }
    }
    Ok(())
}
/// Records the versions of the registered extensions whose data the scene uses.
pub fn stamp(scene: &mut crate::model::Scene) {
    let r = registry();
    for name in used(scene) {
        if let Ok(kind) = r.extension_kind(&name) {
            scene.extensions.insert(name, kind.version());
        }
    }
}
