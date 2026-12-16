//! Programs: abilities as graphs of stages (layer L4).
//!
//! A program says when to act (activation and triggers), where (selectors),
//! how the action travels (carriers) and what it does on arrival (effects),
//! then what happens next (the next stages). A fireball, a grenade, a rifle
//! round, a chain heal, life steal and a fishing hook are the same pieces with
//! different parameters. Bar changes go through the influence pipeline, so they
//! leave influence receipts with `cause: ability`.
//!
//! Carriers, effects and query shapes are registered by name in
//! [`registry`]; documents refer to them by name and validation fails on
//! unknown names.
//!
//! Contract: `docs/programs.md`. Design: `docs/design/abilities-architecture.md`.
use crate::influence::{EmittedComponent, Value};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

pub mod aim;
pub mod automatic;
pub mod cues;
pub mod fields;
pub mod items;
pub mod registry;
pub mod senses;
pub mod sources;
pub mod vehicles;
pub use automatic::{
    DataListener, ListenerActor, Mark, MarkShare, Reaction, ReactionOn, StatusRole,
};
pub use senses::{
    AimKind, AimSource, CastMovement, Controls, Cursor, Decision, Evidence, Perception, Sight,
    Sound, Stimulus,
};
pub use sources::{
    BarRequirement, Blocks, Defense, DefenseKind, FactionChange, Flee, Form, Heading, Loadout,
    Modifier, Motion, Mover,
    ObjectRef, ObjectSource, ParameterSet, Patch, PatchKind, PatchOp, PostureCost, Pulse, Requires,
    Source, Stacking, Status,
};

/// Version 2 adds sources, patches, statuses, objects, loadouts, program
/// requirements and the status, dispel and displace effects. Version 3 adds
/// stimuli, decision fields, cast movement, interruption, perception
/// modifiers and player control slots.
pub const VERSION: u16 = 29;
pub const SCENE_VERSION: u32 = 142;
pub const MAX_PROGRAMS: usize = 64;
pub const MAX_STAGES: usize = 16;
pub const MAX_EFFECTS: usize = 8;
pub const MAX_NEXT: usize = 8;
pub const MAX_COSTS: usize = 8;
pub const MAX_GRANTS: usize = 4096;
/// Live executions in the world (passives included).
pub const MAX_EXECUTIONS: usize = 4096;
/// Live stage runs in the world.
pub const MAX_RUNS: usize = 8192;
/// Live runs one program may keep (`budget.max_live`).
pub const MAX_LIVE_PER_PROGRAM: usize = 2048;
/// Stage firings per tick in the world; extra firings are dropped and counted.
pub const MAX_FIRINGS_PER_TICK: usize = 4096;
/// Targets a query may pick (32 before version 24).
pub const MAX_TARGETS: usize = 255;
pub const MAX_TARGETS_V23: usize = 32;
pub const EVENTS: usize = 1024;
pub const MAX_PENDING: usize = 1024;
pub const MAX_RANGE: f32 = 2000.;

fn version() -> u16 {
    VERSION
}
fn yes() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn depth() -> u8 {
    8
}
fn live() -> u16 {
    32
}
fn runs() -> u16 {
    64
}
fn range() -> f32 {
    100.
}
fn max_targets() -> u8 {
    16
}
fn one() -> f64 {
    1.
}

/// Scene-level document. Empty by default and omitted from saved scenes when empty.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default = "version")]
    pub version: u16,
    #[serde(default)]
    pub programs: Vec<Program>,
    /// Which entities may activate which programs (the character source).
    #[serde(default)]
    pub grants: Vec<Grant>,
    /// Version 2: what grants programs and with which parameters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<Patch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<Status>,
    /// Grabbed objects that grant a source to the holder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ObjectSource>,
    /// Initial equipment per actor.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loadouts: Vec<Loadout>,
    /// Version 3: player control slots per entity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<Controls>,
    /// Version 5: "signal X → program Y" listeners.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listeners: Vec<DataListener>,
    /// Version 10: field kinds, how they react to each other, and the ones the
    /// scene starts with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<fields::FieldDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_rules: Vec<fields::FieldRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placed_fields: Vec<fields::PlacedField>,
    /// Version 12: items, the inventories actors start with, and the
    /// structures the `build` effect places.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<items::ItemDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventories: Vec<items::InventoryDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structures: Vec<items::StructureDef>,
    /// Version 13: presentation played on program events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues: Vec<cues::Cue>,
    /// Version 26: threat tables: NPCs with automatic targeting pick the
    /// actor that built the most threat on them (damage, and healing on
    /// whoever they fight), and taunts force them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threat: Option<ThreatRules>,
    /// Version 27: rays of activations that say which tick their client was
    /// showing hit the actors where they stood then, up to this far back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_compensation: Option<LagCompensation>,
    /// Version 28: dead actors' bodies draw a look every `every_ticks`
    /// (NPCs that see one investigate it); carried away, they stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corpses: Option<CorpseRules>,
    /// Version 29: vehicles, with seats, a drive and an optional route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vehicles: Vec<vehicles::Vehicle>,
}
/// How dead bodies are noticed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CorpseRules {
    pub sight: senses::Sight,
    /// 1..600 ticks between looks.
    pub every_ticks: u32,
}
/// How far back the host rewinds actors for a client's shot.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LagCompensation {
    /// Ticks kept and rewound at most, 1..60 (12 at 60 Hz is 200 ms).
    pub max_ticks: u16,
}
/// A ray that goes through what it hits while it has power left.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Penetration {
    /// Areal density the ray goes through, kg/m² (density × thickness:
    /// 10 cm of wood at 600 kg/m³ costs 60), 0..100000.
    pub power: f32,
    /// kg/m³ of what has no `density` (characters, static walls); 1000.
    #[serde(default = "water_density")]
    pub default_density: f32,
    /// Hits delivered at most, 1..16.
    #[serde(default = "eight")]
    pub max_hits: u8,
}
fn water_density() -> f32 {
    1000.
}
fn eight() -> u8 {
    8
}
/// How threat is built and read.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThreatRules {
    /// NPC entities or NPC templates that pick by threat; every NPC with
    /// automatic targeting when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub npcs: Vec<String>,
    /// Threat per unit healed on an actor an NPC fights, split among those
    /// NPCs (0..10).
    #[serde(default = "half")]
    pub healing: f64,
    /// A new target needs this share more threat than the current one
    /// (0.1: 110%), 0..10.
    #[serde(default = "threat_margin")]
    pub switch_margin: f32,
    /// Influence attribute of the actor that multiplies the threat it
    /// builds (a tank stance); 1 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<String>,
}
fn half() -> f64 {
    0.5
}
fn threat_margin() -> f32 {
    0.1
}
impl Default for Document {
    fn default() -> Self {
        Self {
            version: VERSION,
            programs: vec![],
            grants: vec![],
            sources: vec![],
            patches: vec![],
            statuses: vec![],
            objects: vec![],
            loadouts: vec![],
            controls: vec![],
            listeners: vec![],
            fields: vec![],
            field_rules: vec![],
            placed_fields: vec![],
            items: vec![],
            inventories: vec![],
            structures: vec![],
            cues: vec![],
            threat: None,
            lag_compensation: None,
            corpses: None,
            vehicles: Vec::new(),
        }
    }
}
pub fn document_empty(d: &Arc<Document>) -> bool {
    d.is_empty()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub entity: String,
    pub programs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub id: String,
    /// Free labels; tag cooldowns block every program carrying the tag.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub activation: Activation,
    /// Costs paid by phase, each with optional fallbacks.
    #[serde(default)]
    pub costs: Vec<Cost>,
    /// Version 12: items taken from the caster's inventory by phase, all or
    /// nothing with the costs (arrows, reagents).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumes: Vec<items::ItemCost>,
    #[serde(default)]
    pub cooldown: Cooldown,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<Charges>,
    #[serde(default)]
    pub budget: Budget,
    /// Maximum distance from the caster to an explicit target or point, metres.
    #[serde(default = "range")]
    pub range: f32,
    /// Status tags the caster must (or must not) carry.
    #[serde(default, skip_serializing_if = "Requires::is_empty")]
    pub requires: Requires,
    /// What the program is for and the evidence a decider needs (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
    /// Movement while charging or channelling (version 3).
    #[serde(default, skip_serializing_if = "CastMovement::is_free")]
    pub cast_movement: CastMovement,
    /// Whether an `interrupt` effect may stop its charge or channel (version 3).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub interruptible: bool,
    /// The event a `reaction` program answers (version 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaction: Option<Reaction>,
    /// Version 24: damage taken while charging or casting delays the release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushback: Option<Pushback>,
    /// Stages. Roots are the stages no other stage names in `next`; they fire on
    /// activation phases (`start`, `release`, `pulse`, `recast`).
    pub stages: Vec<Stage>,
}

/// Cast pushback: each damaging packet the caster takes while charging adds
/// `ticks` to the time left (a hold loses that much charge), at most
/// `max_ticks` per activation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pushback {
    pub ticks: u32,
    pub max_ticks: u32,
}

/// How the caster drives the program.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Activation {
    /// Fires `start` stages at once.
    #[default]
    Press,
    /// Charges while held; `release` (or `max_ticks`) fires `release` stages with
    /// `charge` = held / max in 0..1. Released before `min_ticks` cancels.
    Hold {
        #[serde(default)]
        min_ticks: u32,
        max_ticks: u32,
    },
    /// Fires `start` once, then `pulse` stages every `pulse_ticks` until
    /// `max_ticks`, a cancel or an unpaid pulse cost.
    Channel { pulse_ticks: u32, max_ticks: u32 },
    /// On until activated again (or an unpaid pulse cost); `pulse` stages every
    /// `pulse_ticks`.
    Toggle { pulse_ticks: u32 },
    /// Fires `start`; activating again within `window_ticks` fires `recast`
    /// stages, up to `max_recasts` times.
    Recast {
        window_ticks: u32,
        #[serde(default = "one_u8")]
        max_recasts: u8,
    },
    /// Version 5: runs by itself while granted: `start` once (granted again,
    /// once more), then `pulse` stages every `pulse_ticks` when nonzero.
    /// Cannot be activated by hand.
    Passive {
        #[serde(default)]
        pulse_ticks: u32,
    },
    /// Version 5: `start` stages run when the program's `reaction` happens to
    /// its holder. Cannot be activated by hand.
    Reaction,
    /// Version 7: a combo. The first press fires `start`; each press within
    /// `window_ticks` of the last fires the next step's `combo {step}` stages
    /// (2..`steps`). After the last step, or when the window closes, the next
    /// press starts over (and pays the cooldown).
    Combo { window_ticks: u32, steps: u8 },
    /// Version 16: a fixed cast. `start` stages fire at once; after `ticks`
    /// the `release` stages fire by themselves (charge 1). Releasing by hand
    /// does nothing; a cancel or an interrupt stops it.
    Cast { ticks: u32 },
}
/// What an owner tells its summons.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SummonOrder {
    /// Their own objectives decide.
    #[default]
    Free,
    /// Keep within 2.5 m of the owner.
    Follow,
    /// Hold the spot where the order found them.
    Stay,
    /// Always know where `target` is (as a mark) and close in on it when idle;
    /// back to following once it dies or leaves.
    Attack { target: String },
}

fn one_u32() -> u32 {
    1
}
fn one_u8() -> u8 {
    1
}

#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Start,
    Release,
    Pulse,
    Recast,
}

/// Units taken from one of the caster's influence bars (owned bars or the
/// vitality/resource adapters). Fallbacks are tried in order when the caster
/// cannot pay the first.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    #[serde(default)]
    pub phase: Phase,
    pub bar: String,
    pub units: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback: Vec<Alternative>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    pub bar: String,
    pub units: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cooldown {
    /// This program, from its activation.
    #[serde(default)]
    pub ticks: u32,
    /// Every program of the caster, from this activation.
    #[serde(default)]
    pub global_ticks: u32,
    /// Programs carrying these tags, from this activation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagCooldown>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TagCooldown {
    pub tag: String,
    pub ticks: u32,
}

/// Stored uses: one is spent per activation and one returns every `recharge_ticks`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Charges {
    pub max: u8,
    pub recharge_ticks: u32,
}

/// Limits of one execution.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// Longest chain of stages (root = 1).
    #[serde(default = "depth")]
    pub max_depth: u8,
    /// Stage runs alive at once (bodies in flight, volumes, chains).
    #[serde(default = "live")]
    pub max_live: u16,
    /// Stage firings over the whole execution.
    #[serde(default = "runs")]
    pub max_runs: u16,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            max_depth: depth(),
            max_live: live(),
            max_runs: runs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub id: String,
    #[serde(default)]
    pub when: Trigger,
    #[serde(default)]
    pub select: Selector,
    #[serde(default)]
    pub carrier: Carrier,
    /// Applied to the targets of every delivery of this stage, in order.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Stages armed when this one fires; each waits for its own trigger on what
    /// this stage carries.
    #[serde(default)]
    pub next: Vec<String>,
    /// Emitted where and when the stage fires (a cast sound, a muzzle flash).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stimulus: Option<Stimulus>,
    /// Version 17: where the stage points (camera, direction, actor, cursor,
    /// socket, last known, intercept, impact normal or reflection, or a
    /// registered source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<aim::Aim>,
    /// Version 17: resolve the aim again at every firing with the latest
    /// inputs, and home point bodies on a followed actor. Frozen otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub follow: bool,
}

/// When a stage fires. Activation triggers are for root stages; the others are
/// for stages armed by a parent and refer to what the parent carries.
/// What an impact must have hit.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Hit {
    #[default]
    Any,
    /// An NPC, player or anything with vitality.
    Actor,
    /// Anything else: ground, walls, props.
    Surface,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    #[default]
    Start,
    Release,
    Pulse,
    Recast,
    /// Version 7: step `step` (2..) of a combo activation.
    Combo {
        step: u8,
    },
    /// The parent's body hit something (`hit`: anything, an actor, or a
    /// surface that is not an actor).
    Impact {
        #[serde(default)]
        min_speed: f32,
        #[serde(default)]
        hit: Hit,
    },
    /// The parent's body entered a medium carrying one of `tags` (any when empty).
    EnteredMedium {
        #[serde(default)]
        tags: Vec<String>,
    },
    LeftMedium {
        #[serde(default)]
        tags: Vec<String>,
    },
    /// The parent's body expired (lifetime).
    Expired,
    /// The parent's body's fuse fired.
    Fuse,
    CameToRest,
    /// Right after each delivery of the parent (its effects already applied).
    After,
    /// A `signal` effect with this name in the same execution.
    Event {
        name: String,
    },
    /// Checked every tick after arming: fires once `value >= at_least`, or is
    /// dropped after `within_ticks`.
    Condition {
        value: Value,
        at_least: f64,
        within_ticks: u32,
    },
}
impl Trigger {
    pub fn phase(&self) -> Option<Phase> {
        match self {
            Self::Start => Some(Phase::Start),
            Self::Release => Some(Phase::Release),
            Self::Pulse => Some(Phase::Pulse),
            Self::Recast | Self::Combo { .. } => Some(Phase::Recast),
            _ => None,
        }
    }
}

/// Where a stage acts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Selector {
    /// What the parent delivered (point, direction, targets); the activation for roots.
    #[default]
    Inherit,
    Caster,
    /// The activation's target actor.
    Target,
    /// The activation's point (or the target's position).
    Point,
    /// From the caster along the activation's direction, no targets.
    Direction,
    /// Actors inside a registered shape around a centre.
    Query {
        shape: Shape,
        #[serde(default)]
        center: Center,
        #[serde(default)]
        filter: Filter,
    },
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Center {
    #[default]
    Inherit,
    Caster,
    Target,
    Point,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    /// Caster's attitude towards the candidate; any when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<crate::targeting::Attitude>,
    #[serde(default)]
    pub include_caster: bool,
    /// Nearest first.
    #[serde(default = "max_targets")]
    pub max_targets: u8,
    /// Version 5: only candidates carrying this status (a mark).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// With `status`: only when the caster applied it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub status_by_caster: bool,
    /// Version 16: only dead actors (a resurrection's corpses).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dead: bool,
    /// Version 16: only candidates with a clear line from the query's center
    /// (bodies that block vision stop it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub line_of_sight: bool,
    /// Version 18: only candidates carrying this entity component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// Version 24: only candidates whose facing angle to the caster is in
    /// `[min, max]` degrees (0 the caster is in front of them, 180 behind:
    /// `[120, 180]` reaches only backs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing_degrees: Option<[f32; 2]>,
    /// Version 24: only candidates whose vitality share is in `[min, max]`
    /// (0..1; `[0, 0.2]` finds who can be executed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<[f32; 2]>,
    /// Version 25: only the caster's own summons and tamed beasts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summoned_by_caster: bool,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            relation: None,
            include_caster: false,
            max_targets: max_targets(),
            status: None,
            status_by_caster: false,
            dead: false,
            line_of_sight: false,
            component: None,
            facing_degrees: None,
            health: None,
            summoned_by_caster: false,
        }
    }
}

/// Query shapes. Built-ins are registered under these names; `custom` reaches
/// any registered shape. Directions come from the selection (the caster's aim).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Sphere {
        radius: f32,
    },
    /// Apex at the centre, opening along the direction.
    Cone {
        length: f32,
        angle_degrees: f32,
    },
    /// Oriented by the horizontal direction.
    Box {
        half_extents: [f32; 3],
    },
    /// Between two radii, within a height band.
    Ring {
        inner: f32,
        outer: f32,
        half_height: f32,
    },
    /// A segment from the centre along the direction, with a radius.
    Line {
        length: f32,
        radius: f32,
    },
    /// A segment centred on the centre along the direction, with a radius.
    Capsule {
        length: f32,
        radius: f32,
    },
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
impl Shape {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Sphere { .. } => "sphere",
            Self::Cone { .. } => "cone",
            Self::Box { .. } => "box",
            Self::Ring { .. } => "ring",
            Self::Line { .. } => "line",
            Self::Capsule { .. } => "capsule",
            Self::Custom { name, .. } => name,
        }
    }
}

/// How the action travels. Built-ins are registered under these names.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Carrier {
    /// Delivers to the selection now.
    #[default]
    Instant,
    /// Hitscan from the caster along the direction; delivers at the first hit.
    Ray {
        range: f32,
        /// Origin offset from the caster's centre (eyes, muzzle).
        #[serde(default)]
        offset: [f32; 3],
        /// Version 27: goes through what it hits, one delivery per hit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        penetration: Option<Penetration>,
    },
    /// A mechanics thrown body (point or rigid template), optionally on a rope.
    /// Its impacts are deliveries; its other events fire armed stages.
    Body {
        /// Mechanics body template.
        template: String,
        /// m/s; may read `charge`.
        speed: Value,
        #[serde(default)]
        offset: [f32; 3],
        /// Raises the horizontal aim by this angle (a lob).
        #[serde(default)]
        pitch_degrees: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rope: Option<RopeSpec>,
        /// Version 4: bodies launched at once, 1..16, fanned over `spread_degrees`.
        #[serde(default = "one_u8", skip_serializing_if = "is_one_u8")]
        count: u8,
        #[serde(default, skip_serializing_if = "is_zero_f32")]
        spread_degrees: f32,
        /// Version 6: random deviation of each body's aim, degrees (0..45),
        /// from the execution's random stream.
        #[serde(default, skip_serializing_if = "is_zero_f32")]
        scatter_degrees: f32,
        /// Version 9: a fixed body facing the aim (a wall), rigid templates only.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fixed: bool,
        /// Version 8: more scatter, degrees, as a value read at each launch
        /// (recoil and aiming statuses change the attribute it reads).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scatter: Option<Value>,
        /// Version 4: guided flight (point templates only).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guidance: Option<Guidance>,
        /// Version 4: stimuli along the flight and at every impact.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flight_stimulus: Option<FlightStimulus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        impact_stimulus: Option<Stimulus>,
    },
    /// Version 4: a hit volume carried along a path for a window of ticks (a
    /// blade's swing between two animation events). Each target is hit once.
    Sweep {
        path: SweepPath,
        /// Hit radius around the path, metres (to entity centres).
        radius: f32,
        /// Window after the stage fires, ticks.
        #[serde(default)]
        start_ticks: u32,
        end_ticks: u32,
        #[serde(default)]
        filter: Filter,
    },
    /// A persistent volume at the selection point that pulses on whoever is inside.
    Volume {
        shape: Shape,
        every_ticks: u32,
        pulses: u32,
        #[serde(default)]
        filter: Filter,
        /// Version 9: a trap. It checks every `every_ticks` for `pulses`
        /// checks, and delivers only when someone the filter accepts is inside.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trap: Option<Trap>,
    },
    /// A volume that follows the caster (or the selection's first target).
    Aura {
        shape: Shape,
        every_ticks: u32,
        pulses: u32,
        #[serde(default)]
        on_target: bool,
        #[serde(default)]
        filter: Filter,
    },
    /// Delivers to the first selected target, then jumps to the nearest new
    /// target within `radius`, `jumps` times; `magnitude` starts at 1 and is
    /// multiplied by `falloff` at each jump.
    Chain {
        jumps: u8,
        radius: f32,
        #[serde(default = "one")]
        falloff: f64,
        #[serde(default)]
        delay_ticks: u32,
        #[serde(default)]
        filter: Filter,
    },
    /// Launches a mechanics assembly (blade and chain, bola, nunchaku). Every
    /// part's impact is a delivery. With `tether`, a link of that template
    /// holds the part to the caster (a kusarigama chain in the hand); `reel`
    /// effects pull it in.
    Assembly {
        assembly: String,
        /// m/s for every part; may read `charge`.
        speed: Value,
        #[serde(default)]
        offset: [f32; 3],
        #[serde(default)]
        pitch_degrees: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tether: Option<Tether>,
    },
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
impl Carrier {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Instant => "instant",
            Self::Ray { .. } => "ray",
            Self::Body { .. } => "body",
            Self::Sweep { .. } => "sweep",
            Self::Assembly { .. } => "assembly",
            Self::Volume { .. } => "volume",
            Self::Aura { .. } => "aura",
            Self::Chain { .. } => "chain",
            Self::Custom { name, .. } => name,
        }
    }
}

fn is_one_u8(v: &u8) -> bool {
    *v == 1
}
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.
}
fn one_f32() -> f32 {
    1.
}

/// Guided flight of a point body (version 4).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Guidance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homing: Option<HomingSpec>,
    /// Entities it passes through before stopping, 0..16.
    #[serde(default)]
    pub pierce: u8,
    /// Surfaces it bounces off, 0..16.
    #[serde(default)]
    pub bounce: u8,
    /// Speed kept after a bounce, 0..1.
    #[serde(default = "one_f32")]
    pub restitution: f32,
    /// Flies back to the caster after this many ticks (or at the first wall);
    /// removed when it arrives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_after_ticks: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HomingSpec {
    /// `target`: the selection's first target, frozen at cast and followed;
    /// `point`: the selection point.
    #[serde(default)]
    pub to: HomingTo,
    /// Maximum turn, degrees per second (0..3600).
    pub turn_degrees_per_second: f32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum HomingTo {
    #[default]
    Target,
    Point,
}

/// A stimulus repeated along a flight.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FlightStimulus {
    pub stimulus: Stimulus,
    pub every_ticks: u32,
}

/// A volume that waits for someone to step in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Trap {
    /// Checks before it can fire (arming time, in checks).
    #[serde(default)]
    pub arm_checks: u32,
    /// Deliveries before it is spent, 1..32.
    #[serde(default = "one_u8")]
    pub uses: u8,
}

/// Where a sweep's volume is each tick.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SweepPath {
    /// An arc around the caster, from one yaw to another relative to the aim
    /// (positive turns +Z toward +X), at `reach` metres and `height` above its
    /// centre.
    Arc {
        from_degrees: f32,
        to_degrees: f32,
        reach: f32,
        #[serde(default)]
        height: f32,
    },
    /// A socket of the caster (a hand), turned with the aim.
    Socket { name: String },
    /// A mechanics body (an assembly part such as a nunchaku head).
    Body { id: String },
}

/// A link from the caster (a socket, or its centre) to one part of a launched assembly.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tether {
    /// Mechanics link template.
    pub template: String,
    pub part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    /// Line available to pay out; defaults to the template's maximum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RopeSpec {
    /// Mechanics rope template.
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f32>,
}

/// What a stage does on arrival. Built-ins are registered under these names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// One influence packet per target (damage, healing, any bar) through the
    /// influence pipeline; causer is the carried body or the caster, instigator
    /// the caster.
    Influence { components: Vec<EmittedComponent> },
    /// Pushes targets with physics bodies, N·s.
    Impulse {
        strength: Value,
        #[serde(default)]
        direction: PushDirection,
    },
    /// Reels the rope of the body launched by `stage` in this execution (m/s,
    /// positive shortens).
    Reel { stage: String, speed: f32 },
    /// A named execution event; armed `event` stages with the name fire.
    Signal { name: String },
    /// Applies a status to every target (the caster with a `caster` selector).
    Status {
        status: String,
        /// Overrides the status duration; may read params and charge.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticks: Option<Value>,
    },
    /// Removes the targets' statuses carrying any of these tags (version 16:
    /// at most `max` of them per target, newest first).
    Dispel {
        tags: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<u8>,
    },
    /// Version 16: brings dead targets back with `units` of vitality (all of
    /// it when absent) and a new life. Living targets are untouched.
    Revive {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Value>,
    },
    /// Moves the caster or the targets: teleport, dash, push, pull, swap.
    Displace {
        #[serde(default)]
        who: Mover,
        motion: Motion,
    },
    /// Emits a stimulus at the delivery point (an impact, an explosion).
    Stimulus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sound: Option<Sound>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sight: Option<Sight>,
    },
    /// Stops the targets' interruptible charges and channels.
    Interrupt {},
    /// Version 12: `count` of an item into each target's inventory (loot,
    /// gathering, crafting); what does not fit is lost and reported.
    Give {
        item: String,
        #[serde(default = "one_u32")]
        count: u32,
    },
    /// Version 12: a structure of the document at the delivery point, snapped
    /// to its grid and facing the aim, paid from the caster's inventory;
    /// refused when the spot is taken or the materials are missing.
    Build { structure: String },
    /// Version 10: a field of the document at the delivery point (fire, smoke).
    Field {
        field: String,
        /// Overrides the field's lifetime.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticks: Option<u32>,
    },
    /// Version 9: spawns `count` actors from an NPC template around the
    /// delivery point, on the caster's side, for `ticks`. They are removed when
    /// the time runs out, when they die or when the caster dies; past `limit`
    /// live summons of the program, the oldest go.
    Summon {
        template: String,
        #[serde(default = "one_u8")]
        count: u8,
        ticks: u32,
        #[serde(default)]
        limit: u8,
    },
    /// Version 8: moves units between two of each target's influence bars,
    /// at most `amount` (all that fits when absent) and never past the
    /// receiving bar's capacity: a reload from the reserve into the magazine.
    Transfer {
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Value>,
    },
    /// Version 18: sets an entity component on each target (`value`), or
    /// removes it (no `value`); validated by the component's kind.
    Component {
        component: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<serde_json::Value>,
    },
    /// Version 23: a wind emitter on the caster, on each target or at the
    /// delivery point (a blower, a downwash, a shock wave, a smoke ring).
    Wind(WindEffect),
    /// Version 25: takes the targets' statuses carrying any of `tags` (at
    /// most `max` per target, newest first) and gives them to the caster
    /// with the time they had left (steal a buff).
    Steal {
        tags: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<u8>,
    },
    /// Version 25: adds `change_ticks` to the time left on the targets'
    /// cooldowns (negative shortens; a large negative resets) of these
    /// programs, or of all of them when empty.
    Cooldown {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        programs: Vec<String>,
        change_ticks: Value,
    },
    /// Version 25: NPC targets join the caster's side as its summons (they
    /// take its faction and its orders); after `ticks`, or when the caster
    /// dies, they go back to their own faction. Forever when absent; past
    /// `limit` tamed by this program, the oldest go back first.
    Tame {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticks: Option<u32>,
        #[serde(default)]
        limit: u8,
    },
    /// Version 26: NPC targets must attack the caster for `ticks`, and the
    /// caster's threat on them rises to the top of their table.
    Taunt { ticks: u32 },
    /// Version 29: each target gets into the nearest vehicle within its
    /// enter range that has a free seat: `vehicle` and `seat` narrow it
    /// down, else the first free seat in order.
    Board {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vehicle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<String>,
    },
    /// Version 29: each target gets out of its vehicle.
    Alight {},
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
/// Where a wind effect's emitter sits.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindAttach {
    /// At the delivery point, pointing along the delivery direction.
    #[default]
    Point,
    /// On the caster, following it.
    Caster,
    /// On each target, following it.
    Targets,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WindEffect {
    pub shape: crate::wind::emitters::Shape,
    #[serde(default)]
    pub attach: WindAttach,
    /// Entity frame (caster or target): offset and direction (forward -Z).
    #[serde(default)]
    pub offset: [f64; 3],
    #[serde(default = "wind_forward")]
    pub direction: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    #[serde(default = "wind_fade")]
    pub fade_seconds: f64,
}
fn wind_forward() -> [f64; 3] {
    [0., 0., -1.]
}
fn wind_fade() -> f64 {
    0.25
}
impl WindEffect {
    /// The emitter this effect starts, with `id` and `anchor`.
    pub fn emitter(
        &self,
        id: String,
        anchor: crate::wind::emitters::Anchor,
    ) -> crate::wind::emitters::Emitter {
        crate::wind::emitters::Emitter {
            id,
            shape: self.shape.clone(),
            anchor,
            duration_seconds: self.duration_seconds,
            fade_seconds: self.fade_seconds,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let anchor = match self.attach {
            WindAttach::Point => crate::wind::emitters::Anchor::default(),
            _ => crate::wind::emitters::Anchor::Entity {
                entity: "check".into(),
                socket: None,
                offset: self.offset,
                direction: self.direction,
            },
        };
        self.emitter("check".into(), anchor).validate()
    }
}
impl Effect {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Influence { .. } => "influence",
            Self::Impulse { .. } => "impulse",
            Self::Reel { .. } => "reel",
            Self::Signal { .. } => "signal",
            Self::Status { .. } => "status",
            Self::Dispel { .. } => "dispel",
            Self::Displace { .. } => "displace",
            Self::Stimulus { .. } => "stimulus",
            Self::Interrupt { .. } => "interrupt",
            Self::Transfer { .. } => "transfer",
            Self::Revive { .. } => "revive",
            Self::Summon { .. } => "summon",
            Self::Field { .. } => "field",
            Self::Give { .. } => "give",
            Self::Build { .. } => "build",
            Self::Component { .. } => "component",
            Self::Wind(_) => "wind",
            Self::Steal { .. } => "steal",
            Self::Cooldown { .. } => "cooldown",
            Self::Tame { .. } => "tame",
            Self::Taunt { .. } => "taunt",
            Self::Board { .. } => "board",
            Self::Alight {} => "alight",
            Self::Custom { name, .. } => name,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PushDirection {
    /// Away from the delivery point (explosions).
    #[default]
    Away,
    /// Along the selection's direction.
    Along,
    Up,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Programs, grants, registry names, live executions and recent events.
    Inspect,
    /// Replace the authored document (paused scene; resets the runtime like other scene edits).
    Replace { document: Arc<Document> },
    /// Show or hide the editor's programs panel (editor service only).
    Open { open: bool },
    /// Insert or replace one entry of a collection, by its `id` (by `entity`
    /// for grants, loadouts, controls and inventories); the whole document is
    /// validated against the scene before it is applied (paused scene).
    Put {
        collection: Collection,
        value: serde_json::Value,
    },
    /// Remove one entry of a collection by its key; refused when what is left
    /// does not validate (a program still granted, a status still used).
    Remove { collection: Collection, id: String },
    /// Validate a document against the scene without applying it: the first
    /// problem, or none.
    Check { document: Arc<Document> },
    /// Insert or replace programs by ID and grants by entity.
    Upsert {
        #[serde(default)]
        programs: Vec<Program>,
        #[serde(default)]
        grants: Vec<Grant>,
    },
    /// Queue an activation for the next tick.
    Activate {
        actor: String,
        program: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<[f32; 3]>,
        /// Where the aim came from (version 3 bookkeeping, any document).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aim: Option<AimSource>,
        /// The view ray (camera position and forward) for `camera` aims.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<aim::Ray>,
        /// The pointer ray (through the cursor) for `cursor` aims.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pointer: Option<aim::Ray>,
        /// Version 27: the host tick the client was showing (lag
        /// compensation rewinds the actors its rays hit to it).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen_tick: Option<u64>,
    },
    /// Update the aim inputs of an actor's live execution of a program (a held
    /// beam steered by the camera, a channel following the cursor). Stages
    /// with `follow` read them at their next firing.
    Aim {
        actor: String,
        program: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<aim::Ray>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pointer: Option<aim::Ray>,
    },
    /// Release a held activation.
    Release { actor: String, program: String },
    /// Stop a charging, channelled, toggled or recast-waiting execution.
    Cancel { actor: String, program: String },
    /// Execution events with sequence greater than `after`.
    Events {
        #[serde(default)]
        after: u64,
    },
    /// Version 13: cues played with sequence greater than `after` (particles,
    /// sounds and animation labels for clients).
    Cues {
        #[serde(default)]
        after: u64,
    },
    /// Version 13: what a HUD shows for an actor: bars, programs with
    /// cooldown left and charges, statuses with time left, the inventory.
    Hud { actor: String },
    /// Version 12: the actor's inventory and equipped items.
    Inventory { actor: String },
    /// Version 12: add (or with a negative count, take) items, a game rule;
    /// applied next tick.
    Give {
        actor: String,
        item: String,
        count: i32,
    },
    /// Order the actor's live summons (or one of them): follow it, stay where
    /// they are, attack a target, or act freely; applied next tick.
    Order {
        actor: String,
        order: SummonOrder,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summon: Option<String>,
    },
    /// Version 20: put `count` of a carried item on the ground in front of the
    /// actor, as its `world` body; applied next tick.
    Drop {
        actor: String,
        item: String,
        #[serde(default = "one_u32")]
        count: u32,
    },
    /// Version 20: pick up a loose item within 2 m (that body, or the nearest);
    /// what does not fit stays on the ground. Applied next tick.
    Pick {
        actor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
    },
    /// Version 12: equip a carried item with a source in a slot (none empties
    /// it); applied next tick.
    EquipItem {
        actor: String,
        slot: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<String>,
    },
    /// Put a source in a loadout slot (none empties it); applied next tick.
    Equip {
        actor: String,
        slot: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// Apply a status to an actor (a game rule, a trap); applied next tick.
    ApplyStatus {
        target: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instigator: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ticks: Option<u32>,
    },
    /// Remove an actor's statuses with this ID; applied next tick.
    RemoveStatus { target: String, status: String },
    /// An actor's loadout now: granted programs with their source and origin,
    /// statuses and the patches in effect.
    Loadout { actor: String },
    /// Version 26: an NPC's threat table, highest first, and who taunts it.
    Threat { npc: String },
    /// Version 29: an actor gets into a vehicle (the nearest in range when
    /// absent) at a seat (the first free when absent); applied next tick.
    Board {
        actor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vehicle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<String>,
    },
    /// Version 29: an actor gets out of its vehicle; applied next tick.
    Alight { actor: String },
    /// Version 29: vehicles, their seats and who sits in them.
    Vehicles,
    /// A player control slot (1..10): press activates the slot's program, with
    /// the selection as target and the cursor (or the camera) as point and
    /// direction; `release` releases a held one. Recorded as the resolved
    /// activation.
    Use {
        actor: String,
        slot: u8,
        #[serde(default)]
        release: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cursor: Option<Cursor>,
        /// A direction the game gives (its arrow, a stick), for `direction` aims.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<[f32; 3]>,
    },
    /// Cancel every live charge, channel, toggle and recast of an actor.
    Stop { actor: String },
    /// Decision sheet of a program for an actor, without side effects: the
    /// effective program after source parameters and patches, range, costs and
    /// whether they can be paid, cooldown, charges, blocks, roles, expected
    /// outcomes and the evidence a decider needs.
    Sheet { actor: String, program: String },
    /// Stimuli with sequence greater than `after`.
    Stimuli {
        #[serde(default)]
        after: u64,
    },
    /// Perception multipliers the actor's statuses put on it now.
    Perception { actor: String },
    /// Entities revealed to the observer by mark statuses (version 5).
    Marks { observer: String },
}

/// The keyed collections of a programs document that `put` and `remove` edit.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Collection {
    Programs,
    Grants,
    Sources,
    Patches,
    Statuses,
    Loadouts,
    Controls,
    Fields,
    Items,
    Inventories,
    Structures,
    Cues,
}
impl Collection {
    pub const ALL: [Self; 12] = [
        Self::Programs,
        Self::Grants,
        Self::Sources,
        Self::Patches,
        Self::Statuses,
        Self::Loadouts,
        Self::Controls,
        Self::Fields,
        Self::Items,
        Self::Inventories,
        Self::Structures,
        Self::Cues,
    ];
    /// The document field holding it.
    pub fn field(self) -> &'static str {
        match self {
            Self::Programs => "programs",
            Self::Grants => "grants",
            Self::Sources => "sources",
            Self::Patches => "patches",
            Self::Statuses => "statuses",
            Self::Loadouts => "loadouts",
            Self::Controls => "controls",
            Self::Fields => "fields",
            Self::Items => "items",
            Self::Inventories => "inventories",
            Self::Structures => "structures",
            Self::Cues => "cues",
        }
    }
    /// The key of an entry.
    pub fn key(self) -> &'static str {
        match self {
            Self::Grants | Self::Loadouts | Self::Controls | Self::Inventories => "entity",
            _ => "id",
        }
    }
    /// The entries of the collection as JSON, in document order.
    pub fn entries(self, d: &Document) -> Vec<serde_json::Value> {
        serde_json::to_value(d)
            .ok()
            .and_then(|v| v.get(self.field()).cloned())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }
    /// The document with `value` put in place of the entry with its key (or
    /// appended), or with the entry `remove` taken out.
    pub fn edited(
        self,
        d: &Document,
        value: Option<serde_json::Value>,
        remove: Option<&str>,
    ) -> Result<Document> {
        let mut doc = serde_json::to_value(d).map_err(|e| invalid(e.to_string()))?;
        let key = self.key();
        let list = doc
            .as_object_mut()
            .expect("a document is an object")
            .entry(self.field())
            .or_insert_with(|| serde_json::Value::Array(vec![]));
        let list = list.as_array_mut().expect("collections are arrays");
        if let Some(v) = value {
            let Some(k) = v.get(key).and_then(|k| k.as_str()).map(str::to_owned) else {
                return Err(invalid(format!(
                    "A {} entry needs a string `{key}`",
                    self.field()
                )));
            };
            match list
                .iter()
                .position(|e| e.get(key).and_then(|x| x.as_str()) == Some(k.as_str()))
            {
                Some(i) => list[i] = v,
                None => list.push(v),
            }
        }
        if let Some(k) = remove {
            let before = list.len();
            list.retain(|e| e.get(key).and_then(|x| x.as_str()) != Some(k));
            if list.len() == before {
                return Err(invalid(format!("No {} entry {k}", self.field())));
            }
        }
        serde_json::from_value(doc).map_err(|e| invalid(format!("{}: {e}", self.field())))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Activated,
    Rejected,
    Released,
    Cancelled,
    Pulse,
    Stage,
    Delivered,
    Signal,
    Finished,
    BudgetExceeded,
    Equipped,
    StatusApplied,
    StatusRemoved,
    StatusRefused,
    Displaced,
    /// Version 10: a field appeared or went out (`stage`: the field;
    /// `reason`: placed, effect, rule, expired or a rule's tags).
    FieldCreated,
    FieldRemoved,
    /// Version 12: an inventory changed (`stage`: the item; `value`: how many;
    /// `reason`: give, consume, build, operation or full when it did not fit).
    ItemGained,
    ItemLost,
    /// Version 12: a structure was placed (`stage`: the structure; `reason`:
    /// its mechanics body).
    Built,
    /// Version 9: a summon came (`targets`: the new actors) or went
    /// (`reason`: expired, died, owner_gone or limit).
    Summoned,
    Dismissed,
    /// An owner ordered its summons (follow, stay, attack, free).
    Ordered,
    /// Version 7: a defensive status changed a delivery (`reason`: evaded,
    /// parried or blocked; `targets`: the attacker).
    Defended,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Event {
    pub sequence: u64,
    pub tick: u64,
    pub kind: EventKind,
    pub execution: u64,
    pub program: String,
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<[f32; 3]>,
    /// Units applied (delivered), charge (released) or magnitude (stage).
    #[serde(default)]
    pub value: f64,
    /// Influence packets resolved by this delivery.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packets: Vec<u64>,
    /// The source that granted the program (activations).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The status of status events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Where the aim came from (activations that said).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<AimSource>,
    /// The execution's random seed (activations, version 6 documents).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

// ---------------------------------------------------------------- validation

pub(crate) fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
fn bounded(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}
const TICKS: u32 = 3_600_000;

impl Document {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn program(&self, id: &str) -> Option<&Program> {
        self.programs.iter().find(|p| p.id == id)
    }
    pub fn granted(&self, entity: &str, program: &str) -> bool {
        self.grants
            .iter()
            .any(|g| g.entity == entity && g.programs.iter().any(|p| p == program))
    }
    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }
    pub fn patch(&self, id: &str) -> Option<&Patch> {
        self.patches.iter().find(|s| s.id == id)
    }
    pub fn status(&self, id: &str) -> Option<&Status> {
        self.statuses.iter().find(|s| s.id == id)
    }
    /// Uses version-2 pieces.
    /// Version-12 items: definitions, inventories, structures, item costs,
    /// the give and build effects.
    pub fn uses_items(&self) -> bool {
        items::uses(self)
            || self.programs.iter().flat_map(|p| &p.stages).any(|s| {
                s.effects
                    .iter()
                    .any(|e| matches!(e, Effect::Give { .. } | Effect::Build { .. }))
            })
    }
    /// Version-14 form colliders.
    pub fn uses_form_colliders(&self) -> bool {
        self.statuses
            .iter()
            .any(|s| s.form.as_ref().is_some_and(|f| f.collider))
    }
    /// Version-11 movement: pull, swing, ride and release motions, gravity statuses.
    pub fn uses_movement(&self) -> bool {
        self.statuses.iter().any(|s| s.gravity_multiplier != 1.)
            || self
                .programs
                .iter()
                .flat_map(|p| &p.stages)
                .flat_map(|s| &s.effects)
                .any(|e| {
                    matches!(
                        e,
                        Effect::Displace {
                            motion: Motion::Pull { .. }
                                | Motion::Swing { .. }
                                | Motion::Ride { .. }
                                | Motion::Release {},
                            ..
                        }
                    )
                })
    }
    /// Version 21: a ride the rider steers.
    pub fn steers(&self) -> bool {
        self.programs
            .iter()
            .flat_map(|p| &p.stages)
            .flat_map(|s| &s.effects)
            .any(|e| {
                matches!(
                    e,
                    Effect::Displace {
                        motion: Motion::Ride { steer: true, .. },
                        ..
                    }
                )
            })
    }
    /// Version-10 fields: definitions, rules, placed fields or the field effect.
    pub fn uses_fields(&self) -> bool {
        fields::uses(self)
            || self
                .programs
                .iter()
                .flat_map(|p| &p.stages)
                .any(|s| s.effects.iter().any(|e| matches!(e, Effect::Field { .. })))
    }
    /// Version-16 pieces: fixed casts, revivals, dead or line-of-sight
    /// filters, capped dispels and bar requirements.
    pub fn uses_v16(&self) -> bool {
        self.programs.iter().any(|p| {
            matches!(p.activation, Activation::Cast { .. })
                || !p.requires.bars.is_empty()
                || p.stages.iter().any(|s| {
                    matches!(&s.select, Selector::Query { filter, .. } if filter.dead || filter.line_of_sight)
                        || s.effects.iter().any(|e| {
                            matches!(e, Effect::Revive { .. } | Effect::Dispel { max: Some(_), .. })
                        })
                })
        })
    }
    /// Version-24 combat readings: facing, health and speed values, angle
    /// and health filters, over 32 targets, kill and death reactions,
    /// defense arcs and cast pushback.
    pub fn uses_v24(&self) -> bool {
        let programs = serde_json::to_value(&self.programs).unwrap_or_default();
        let statuses = serde_json::to_value(&self.statuses).unwrap_or_default();
        crate::influence::value::json_uses_state(&programs)
            || crate::influence::value::json_uses_state(&statuses)
            || self
                .statuses
                .iter()
                .any(|s| s.defense.as_ref().is_some_and(|d| d.arc_degrees.is_some()))
            || self.programs.iter().any(|p| {
                p.pushback.is_some()
                    || matches!(
                        p.reaction.as_ref().map(|r| &r.on),
                        Some(ReactionOn::Killed { .. } | ReactionOn::Died { .. })
                    )
            })
            || json_filters_v24(&programs)
    }
    /// Version-27 networked shooting: lag compensation, penetrating rays and
    /// the penetration reading.
    pub fn uses_v27(&self) -> bool {
        let programs = serde_json::to_value(&self.programs).unwrap_or_default();
        self.lag_compensation.is_some()
            || crate::influence::value::json_uses_penetration(&programs)
            || crate::influence::value::json_uses_penetration(
                &serde_json::to_value(&self.statuses).unwrap_or_default(),
            )
            || self.programs.iter().flat_map(|p| &p.stages).any(|s| {
                matches!(
                    &s.carrier,
                    Carrier::Ray {
                        penetration: Some(_),
                        ..
                    }
                )
            })
    }
    /// Version-29 vehicles: vehicles, board and alight effects.
    pub fn uses_v29(&self) -> bool {
        vehicles::uses(self)
            || self
                .programs
                .iter()
                .flat_map(|p| &p.stages)
                .flat_map(|s| &s.effects)
                .any(|e| matches!(e, Effect::Board { .. } | Effect::Alight {}))
    }
    /// Version-28 bodies: carry and throw motions, the carried mover, corpse
    /// rules.
    pub fn uses_v28(&self) -> bool {
        self.corpses.is_some()
            || self
                .programs
                .iter()
                .flat_map(|p| &p.stages)
                .flat_map(|s| &s.effects)
                .any(|e| {
                    matches!(
                        e,
                        Effect::Displace {
                            motion: Motion::Carry { .. } | Motion::Throw { .. },
                            ..
                        } | Effect::Displace {
                            who: Mover::Carried,
                            ..
                        }
                    )
                })
    }
    /// Version-25 control: fear and faction statuses, steal, cooldown and
    /// tame effects, the own-summons filter.
    pub fn uses_v25(&self) -> bool {
        self.statuses
            .iter()
            .any(|s| s.flee.is_some() || s.faction.is_some())
            || self.programs.iter().flat_map(|p| &p.stages).any(|s| {
                s.effects.iter().any(|e| {
                    matches!(
                        e,
                        Effect::Steal { .. } | Effect::Cooldown { .. } | Effect::Tame { .. }
                    )
                })
            })
            || json_summoned_filter(&serde_json::to_value(&self.programs).unwrap_or_default())
    }
    /// Version-18 entity components: query filters and the `component` effect.
    pub fn uses_components(&self) -> bool {
        self.programs.iter().flat_map(|p| &p.stages).any(|s| {
            matches!(&s.select, Selector::Query { filter, .. } if filter.component.is_some())
                || s.effects.iter().any(|e| matches!(e, Effect::Component { .. }))
        })
    }
    /// Version-9 summons, traps and fixed bodies (walls).
    pub fn uses_summons(&self) -> bool {
        self.programs.iter().flat_map(|p| &p.stages).any(|s| {
            matches!(&s.carrier, Carrier::Body { fixed: true, .. })
                || matches!(&s.carrier, Carrier::Volume { trap: Some(_), .. })
                || s.effects.iter().any(|e| matches!(e, Effect::Summon { .. }))
        })
    }
    /// Version-8 shooting: bar transfers (reloads) and scatter values.
    pub fn uses_shooting(&self) -> bool {
        self.programs.iter().flat_map(|p| &p.stages).any(|s| {
            matches!(
                &s.carrier,
                Carrier::Body {
                    scatter: Some(_),
                    ..
                }
            ) || s
                .effects
                .iter()
                .any(|e| matches!(e, Effect::Transfer { .. }))
        })
    }
    /// Version-7 melee: combos, defensive statuses, bar-zeroed reactions.
    pub fn uses_melee(&self) -> bool {
        self.statuses.iter().any(|s| s.defense.is_some())
            || self.programs.iter().any(|p| {
                matches!(p.activation, Activation::Combo { .. })
                    || matches!(
                        p.reaction.as_ref().map(|r| &r.on),
                        Some(ReactionOn::BarZeroed { .. })
                    )
            })
    }
    /// Version-6 values (curves, random, chance, geometry) or body scatter.
    pub fn uses_rich_values(&self) -> bool {
        let programs = serde_json::to_value(&self.programs).unwrap_or_default();
        let statuses = serde_json::to_value(&self.statuses).unwrap_or_default();
        crate::influence::value::json_uses_rich(&programs)
            || crate::influence::value::json_uses_rich(&statuses)
            || self.programs.iter().flat_map(|p| &p.stages).any(|s| {
                matches!(&s.carrier, Carrier::Body { scatter_degrees, .. } if *scatter_degrees != 0.)
            })
    }
    /// Version-4 carriers: sweeps, several bodies, guidance, flight stimuli.
    pub fn uses_flight(&self) -> bool {
        self.programs
            .iter()
            .flat_map(|p| &p.stages)
            .any(|s| match &s.carrier {
                Carrier::Sweep { .. } => true,
                Carrier::Body {
                    count,
                    spread_degrees,
                    guidance,
                    flight_stimulus,
                    impact_stimulus,
                    ..
                } => {
                    *count != 1
                        || *spread_degrees != 0.
                        || guidance.is_some()
                        || flight_stimulus.is_some()
                        || impact_stimulus.is_some()
                }
                _ => false,
            })
    }
    pub fn uses_sources(&self) -> bool {
        !self.sources.is_empty()
            || !self.patches.is_empty()
            || !self.statuses.is_empty()
            || !self.objects.is_empty()
            || !self.loadouts.is_empty()
            || self.programs.iter().any(|p| {
                !p.requires.is_empty()
                    || p.stages.iter().any(|s| {
                        s.effects.iter().any(|e| {
                            matches!(
                                e,
                                Effect::Status { .. }
                                    | Effect::Dispel { .. }
                                    | Effect::Displace { .. }
                            )
                        })
                    })
            })
    }
    /// Merge by ID (later entries replace earlier ones); grants by entity.
    pub fn upsert(&mut self, programs: &[Program], grants: &[Grant]) {
        for p in programs {
            match self.programs.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.programs.push(p.clone()),
            }
        }
        for g in grants {
            match self.grants.iter_mut().find(|x| x.entity == g.entity) {
                Some(x) => *x = g.clone(),
                None => self.grants.push(g.clone()),
            }
        }
    }
    pub fn validate(&self, scene: &crate::model::Scene) -> Result<()> {
        let npc_programs = scene.entities.iter().any(|e| {
            e.npc
                .as_ref()
                .and_then(|n| n.objectives.as_ref())
                .is_some_and(|os| {
                    os.iter()
                        .any(|o| matches!(o.action, crate::objectives::Action::UseProgram { .. }))
                })
        });
        if self.is_empty() {
            if npc_programs {
                return Err(invalid(
                    "NPC use_program objectives need programs version 15",
                ));
            }
            return Ok(());
        }
        if scene.version < SCENE_VERSION {
            return Err(invalid("Programs require scene142"));
        }
        if !(1..=VERSION).contains(&self.version)
            || (self.version < 2 && self.uses_sources())
            || (self.version < 3 && senses::uses(self))
            || (self.version < 4 && self.uses_flight())
            || (self.version < 5 && automatic::uses(self))
            || (self.version < 6 && self.uses_rich_values())
            || (self.version < 7 && self.uses_melee())
            || (self.version < 8 && self.uses_shooting())
            || (self.version < 9 && self.uses_summons())
            || (self.version < 10 && self.uses_fields())
            || (self.version < 11 && self.uses_movement())
            || (self.version < 12 && self.uses_items())
            || (self.version < 13 && cues::uses(self))
            || (self.version < 14 && self.uses_form_colliders())
            || (self.version < 15 && npc_programs)
            || (self.version < 16 && self.uses_v16())
            || (self.version < 17 && aim::uses(self))
            || (self.version < 18 && self.uses_components())
            || (self.version < 19 && self.fields.iter().any(|f| f.blocks_vision))
            || (self.version < 20 && self.items.iter().any(|i| i.world.is_some()))
            || (self.version < 21 && self.steers())
            || (self.version < 22 && self.statuses.iter().any(|s| s.kick.is_some()))
            || (self.version < 23
                && self
                    .programs
                    .iter()
                    .flat_map(|p| &p.stages)
                    .any(|s| s.effects.iter().any(|e| matches!(e, Effect::Wind(_)))))
            || (self.version < 24 && self.uses_v24())
            || (self.version < 25 && self.uses_v25())
            || (self.version < 27 && self.uses_v27())
            || (self.version < 28 && self.uses_v28())
            || (self.version < 29 && self.uses_v29())
            || self.corpses.as_ref().is_some_and(|c| {
                !(1..=600).contains(&c.every_ticks)
                    || Stimulus {
                        sound: None,
                        sight: Some(c.sight),
                    }
                    .validate()
                    .is_err()
            })
            || self
                .lag_compensation
                .as_ref()
                .is_some_and(|l| !(1..=60).contains(&l.max_ticks))
            || (self.version < 26
                && (self.threat.is_some()
                    || self
                        .programs
                        .iter()
                        .flat_map(|p| &p.stages)
                        .any(|s| s.effects.iter().any(|e| matches!(e, Effect::Taunt { .. })))))
            || self.programs.len() > MAX_PROGRAMS
            || self.grants.len() > MAX_GRANTS
        {
            return Err(invalid(
                "Programs version1..4 (sources, patches, statuses and their effects need 2; stimuli, decision, cast movement, interruption, perception and controls need 3; sweeps, multiple bodies, guidance and flight stimuli need 4; passives, reactions, marks, status filters and listeners need 5; curves, random, chance, distance and hit height values and body scatter need 6; combos, defenses and bar-zeroed reactions need 7; transfers and scatter values need 8; summons, traps and fixed bodies need 9; fields need 10; pull, swing, ride, release and gravity need 11; items, inventories, structures, consumes, give and build need 12; cues need 13; form colliders need 14; NPC use_program objectives need 15; aim sources and follow need 17; component filters and effects need 18; vision-blocking fields need 19; items with a world body need 20; steered rides need 21; view kicks need 22; wind effects need 23; facing, health and speed readings, angle and health filters, more than 32 targets, kill and death reactions, defense arcs and cast pushback need 24; fear, faction statuses, steal, cooldown and tame effects and the own-summons filter need 25; threat rules and taunts need 26; lag compensation, ray penetration and the penetration reading need 27; lag compensation keeps 1..60 ticks; carry and throw motions, the carried mover and corpse rules need 28; corpses look every 1..600 ticks; vehicles and the board and alight effects need 29), programs<=64, grants<=1024",
            ));
        }
        let mut ids = BTreeSet::new();
        for p in &self.programs {
            if !ids.insert(p.id.as_str()) {
                return Err(invalid(format!("Program {}: duplicate ID", p.id)));
            }
            p.validate(scene)?;
        }
        let mut entities = BTreeSet::new();
        for g in &self.grants {
            if !entities.insert(g.entity.as_str())
                || !(scene.entities.iter().any(|e| e.id == g.entity)
                    || scene.npc_templates.iter().any(|t| t.id == g.entity))
                || g.programs.len() > MAX_PROGRAMS
                || g.programs.iter().any(|p| self.program(p).is_none())
            {
                return Err(invalid(format!(
                    "Grant {}: one per known entity or NPC template, known programs",
                    g.entity
                )));
            }
        }
        if let Some(t) = &self.threat
            && (t.npcs.len() > 64
                || t.npcs.iter().any(|n| {
                    !scene
                        .entities
                        .iter()
                        .chain(&scene.npc_templates)
                        .any(|e| e.id == *n && e.npc.is_some())
                })
                || !(t.healing.is_finite() && (0. ..=10.).contains(&t.healing))
                || !(t.switch_margin.is_finite() && (0. ..=10.).contains(&t.switch_margin))
                || t.attribute.as_ref().is_some_and(|a| !label(a)))
        {
            return Err(invalid(
                "Threat: at most 64 known NPC entities or templates, healing0..10, switch_margin0..10, a label attribute",
            ));
        }
        sources::validate(self, scene)?;
        senses::validate(self, scene)?;
        fields::validate(self, scene)?;
        items::validate(self, scene)?;
        vehicles::validate(self, scene)?;
        cues::validate(self, scene)?;
        automatic::validate(self)
    }
}

impl Program {
    pub fn stage(&self, id: &str) -> Option<usize> {
        self.stages.iter().position(|s| s.id == id)
    }
    /// Stages no other stage names in `next`.
    pub fn roots(&self) -> Vec<usize> {
        let named: BTreeSet<&str> = self
            .stages
            .iter()
            .flat_map(|s| s.next.iter().map(String::as_str))
            .collect();
        (0..self.stages.len())
            .filter(|&i| !named.contains(self.stages[i].id.as_str()))
            .collect()
    }
    pub fn validate(&self, scene: &crate::model::Scene) -> Result<()> {
        let err = |m: &str| Err(invalid(format!("Program {}: {m}", self.id)));
        let activation_ok = match self.activation {
            Activation::Press => true,
            Activation::Hold {
                min_ticks,
                max_ticks,
            } => (1..=TICKS).contains(&max_ticks) && min_ticks <= max_ticks,
            Activation::Channel {
                pulse_ticks,
                max_ticks,
            } => (1..=TICKS).contains(&pulse_ticks) && (pulse_ticks..=TICKS).contains(&max_ticks),
            Activation::Toggle { pulse_ticks } => (1..=TICKS).contains(&pulse_ticks),
            Activation::Recast {
                window_ticks,
                max_recasts,
            } => (1..=TICKS).contains(&window_ticks) && (1..=16).contains(&max_recasts),
            Activation::Passive { pulse_ticks } => pulse_ticks <= TICKS,
            Activation::Combo {
                window_ticks,
                steps,
            } => (1..=TICKS).contains(&window_ticks) && (2..=8).contains(&steps),
            Activation::Reaction => true,
            Activation::Cast { ticks } => (1..=TICKS).contains(&ticks),
        };
        if !label(&self.id)
            || self.tags.len() > 16
            || !self.tags.iter().all(|t| label(t))
            || !activation_ok
            || self.costs.len() > MAX_COSTS
            || self.cooldown.ticks > TICKS
            || self.cooldown.global_ticks > TICKS
            || self.cooldown.tags.len() > 8
            || self
                .cooldown
                .tags
                .iter()
                .any(|t| !label(&t.tag) || t.ticks > TICKS)
            || self.charges.is_some_and(|c| {
                !(1..=32).contains(&c.max) || !(1..=TICKS).contains(&c.recharge_ticks)
            })
            || !(1..=32).contains(&self.budget.max_depth)
            || !(1..=MAX_LIVE_PER_PROGRAM as u16).contains(&self.budget.max_live)
            || !(1..=1024).contains(&self.budget.max_runs)
            || !bounded(self.range, 0., MAX_RANGE)
            || self.requires.status_tags.len() > 8
            || self.requires.without_tags.len() > 8
            || !self
                .requires
                .status_tags
                .iter()
                .chain(&self.requires.without_tags)
                .all(|t| label(t))
            || self.stages.is_empty()
            || self.stages.len() > MAX_STAGES
        {
            return err(
                "label ID, tags<=16, valid activation ticks, costs<=8, cooldowns<=3600000 ticks, charges1..32, depth1..32, live1..256, runs1..1024, range0..2000m, 1..16 stages",
            );
        }
        if let Some(pb) = self.pushback
            && (!matches!(self.activation, Activation::Hold { .. } | Activation::Cast { .. })
                || !(1..=TICKS).contains(&pb.ticks)
                || !(pb.ticks..=TICKS).contains(&pb.max_ticks))
        {
            return err("pushback needs a hold or cast activation, ticks1.., max_ticks>=ticks");
        }
        if self.requires.bars.len() > 8
            || self.requires.bars.iter().any(|b| {
                !scene.influence.bars.iter().any(|x| x.id == b.bar)
                    || (b.below.is_none() && b.at_least.is_none())
                    || b.below.is_some_and(|v| !(1..=10_000).contains(&v))
                    || b.at_least.is_some_and(|v| v > 10_000)
            })
        {
            return err(
                "requires.bars: up to 8 bars of the scene's influence, each with below (1..10000) and/or at_least (0..10000) basis points",
            );
        }
        let influence = crate::influence::Compiled::new(&scene.influence).ok();
        let bar_ok = |b: &str| {
            influence
                .as_ref()
                .is_some_and(|c| c.bar_index.contains_key(b))
        };
        for c in &self.costs {
            c.units.validate(0)?;
            if !bar_ok(&c.bar) || c.fallback.len() > 4 {
                return err("costs name bars of the scene's influence document, fallbacks<=4");
            }
            for f in &c.fallback {
                f.units.validate(0)?;
                if !bar_ok(&f.bar) {
                    return err("cost fallbacks name influence bars");
                }
            }
        }
        let mut ids = BTreeSet::new();
        for s in &self.stages {
            if !label(&s.id) || !ids.insert(s.id.as_str()) {
                return err("stage IDs are unique labels");
            }
        }
        let roots = self.roots();
        if roots.is_empty() {
            return err("at least one root stage (not named in any next)");
        }
        let reg = registry::registry();
        for (i, s) in self.stages.iter().enumerate() {
            let root = roots.contains(&i);
            let phase = s.when.phase();
            let phase_ok = match phase {
                Some(Phase::Start) => true,
                Some(Phase::Release) => matches!(
                    self.activation,
                    Activation::Hold { .. } | Activation::Cast { .. }
                ),
                Some(Phase::Pulse) => {
                    matches!(
                        self.activation,
                        Activation::Channel { .. } | Activation::Toggle { .. }
                    ) || matches!(self.activation, Activation::Passive { pulse_ticks } if pulse_ticks > 0)
                }
                Some(Phase::Recast) => match (&s.when, self.activation) {
                    (Trigger::Combo { step }, Activation::Combo { steps, .. }) => {
                        (2..=steps).contains(step)
                    }
                    (Trigger::Combo { .. }, _) => false,
                    (_, a) => matches!(a, Activation::Recast { .. } | Activation::Combo { .. }),
                },
                None => true,
            };
            if root != phase.is_some() || !phase_ok {
                return err(&format!(
                    "stage {}: roots use activation triggers allowed by the activation (start; release for hold; pulse for channel/toggle; recast for recast); armed stages use the others",
                    s.id
                ));
            }
            if s.effects.len() > MAX_EFFECTS
                || s.next.len() > MAX_NEXT
                || s.next.iter().any(|n| self.stage(n).is_none())
            {
                return err(&format!("stage {}: effects<=8, next<=8 known stages", s.id));
            }
            match &s.when {
                Trigger::Impact { min_speed, .. } if !bounded(*min_speed, 0., 10000.) => {
                    return err("impact min_speed0..10000");
                }
                Trigger::EnteredMedium { tags } | Trigger::LeftMedium { tags }
                    if tags.len() > 16 =>
                {
                    return err("medium tags<=16");
                }
                Trigger::Event { name } if !label(name) => return err("event names are labels"),
                Trigger::Condition {
                    value,
                    at_least,
                    within_ticks,
                } => {
                    value.validate(0)?;
                    if !at_least.is_finite() || !(1..=TICKS).contains(within_ticks) {
                        return err("condition: finite threshold, within1..3600000 ticks");
                    }
                }
                _ => {}
            }
            if let Selector::Query { shape, filter, .. } = &s.select {
                reg.shape(shape)?;
                if !(1..=MAX_TARGETS as u8).contains(&filter.max_targets) {
                    return err("query max_targets1..255");
                }
                let range_ok = |r: Option<[f32; 2]>, hi: f32| {
                    r.is_none_or(|[a, b]| a.is_finite() && b.is_finite() && 0. <= a && a <= b && b <= hi)
                };
                if !range_ok(filter.facing_degrees, 180.) || !range_ok(filter.health, 1.) {
                    return err("query facing_degrees within 0..180 and health within 0..1, min<=max");
                }
            }
            reg.carrier(&s.carrier, scene)?;
            if let Some(a) = &s.aim {
                reg.aim(a)?;
            }
            if s.follow && s.aim.is_none() {
                return err("follow needs an aim source");
            }
            for e in &s.effects {
                reg.effect(e, scene)?;
                sources::validate_effect(e, scene)?;
                if let Effect::Reel { stage, .. } = e {
                    let ok = self.stage(stage).is_some_and(|k| {
                        matches!(
                            &self.stages[k].carrier,
                            Carrier::Body { rope: Some(_), .. }
                                | Carrier::Assembly {
                                    tether: Some(_),
                                    ..
                                }
                        )
                    });
                    if !ok {
                        return err(
                            "reel names a stage whose body carrier has a rope or whose assembly carrier has a tether",
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

/// Whether a filter anywhere asks for the caster's own summons (version 25).
fn json_summoned_filter(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            m.get("filter")
                .and_then(|f| f.get("summoned_by_caster"))
                .is_some_and(|b| b == true)
                || m.values().any(json_summoned_filter)
        }
        serde_json::Value::Array(a) => a.iter().any(json_summoned_filter),
        _ => false,
    }
}

/// Whether a filter anywhere (queries, volumes, sweeps) uses version 24.
fn json_filters_v24(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            m.get("filter").and_then(|f| f.as_object()).is_some_and(|f| {
                f.contains_key("facing_degrees")
                    || f.contains_key("health")
                    || f
                        .get("max_targets")
                        .and_then(|n| n.as_u64())
                        .is_some_and(|n| n as usize > MAX_TARGETS_V23)
            }) || m.values().any(json_filters_v24)
        }
        serde_json::Value::Array(a) => a.iter().any(json_filters_v24),
        _ => false,
    }
}

pub(crate) fn one_f64() -> f64 {
    one()
}
