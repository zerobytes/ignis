//! Influence pipeline: how one thing changes the bars of another.
//!
//! Damage, healing, mana recharge, wear, heating and soaking are the same
//! phenomenon with different parameters. A game declares by data its natures
//! (hierarchical tags), its bars (any name, any entity), reception profiles,
//! layers and emitters. A packet of components then goes through an ordered list
//! of registered stages and is applied as one transaction that returns a receipt
//! per component. The engine defines no bar: "health" is only a convention.
//!
//! Contract: `docs/influence.md`. Design: `docs/design/influence-pipeline.md`.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub mod pipeline;
pub mod registry;
pub mod runtime;
pub mod value;

pub use pipeline::{Hooks, Work, Works};
pub use value::Value;

pub const VERSION: u16 = 5;
pub const SCENE_VERSION: u32 = 141;
pub const MAX_NATURES: usize = 128;
pub const MAX_BARS: usize = 64;
pub const MAX_PROFILES: usize = 64;
pub const MAX_PROFILE_BARS: usize = 16;
pub const MAX_HOLDERS: usize = 4096;
pub const MAX_RULES: usize = 64;
pub const MAX_EMITTERS: usize = 16;
pub const MAX_COMPONENTS: usize = 16;
/// Working components of one packet, conversions included.
pub const MAX_WORK: usize = 32;
pub const MAX_THRESHOLDS: usize = 8;
pub const MAX_STAGES: usize = 16;
/// Reflection chains stop at this depth (packet budget).
pub const MAX_DEPTH: u8 = 4;
/// Packets resolved per tick; extra emissions are dropped and counted.
pub const MAX_PACKETS_PER_TICK: usize = 2048;
pub const RECEIPTS: usize = 256;
pub const EVENTS: usize = 1024;
pub const LIMIT: i64 = crate::targeting::LIMIT;
/// Factors are compiled to basis points (1.0 = 10000).
pub const BP: i64 = 10_000;
/// Default order of the transform stages; application, receipt and reactions always follow.
pub const DEFAULT_STAGES: [&str; 5] = ["emitter", "interface", "reception", "routing", "layers"];

fn version() -> u16 {
    VERSION
}
fn one() -> u32 {
    1
}
fn hundred() -> f64 {
    100.
}
fn unit() -> f64 {
    1.
}

#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    /// Damage, drain, wear: the bar goes down.
    #[default]
    Subtract,
    /// Healing, recharge, repair: the bar goes up.
    Add,
}
impl Polarity {
    pub fn sign(self) -> i64 {
        match self {
            Self::Subtract => -1,
            Self::Add => 1,
        }
    }
}

/// Scene-level document. Empty by default and omitted from saved scenes when empty.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default = "version")]
    pub version: u16,
    /// Game-registered natures. Hierarchical by dots: `elemental.ice` requires
    /// `elemental`; a rule on `elemental` covers `elemental.ice` unless a more
    /// specific rule exists.
    #[serde(default)]
    pub natures: Vec<String>,
    #[serde(default)]
    pub bars: Vec<BarDefinition>,
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// Which entities, bodies or media carry which profile.
    #[serde(default)]
    pub holders: Vec<Holder>,
    /// Order of the transform stages by registered name. None uses the engine
    /// default (`emitter`, `interface`, `reception`, `routing`, `layers`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<Vec<String>>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            version: VERSION,
            natures: vec![],
            bars: vec![],
            profiles: vec![],
            holders: vec![],
            stages: None,
        }
    }
}
pub fn document_empty(d: &Arc<Document>) -> bool {
    d.is_empty()
}

/// Where a bar's value lives.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Storage {
    /// Kept by the influence runtime (any entity, body or medium).
    #[default]
    Owned,
    /// Adapter over the actor's existing `vitality` (death and revival keep
    /// their contracts). Capacity, initial and scale come from the vitality
    /// component.
    Vitality,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BarDefinition {
    /// Free name chosen by the game ("health", "durability", "coke_craving").
    pub id: String,
    #[serde(default)]
    pub storage: Storage,
    /// Integer units; required for owned bars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<i64>,
    /// Presentation only: 1250 units with scale 1000 read as 1.25.
    #[serde(default = "one")]
    pub scale: u32,
    /// Change over time (owned bars), applied with saturation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<Rate>,
    /// Values whose crossing emits `threshold_crossed`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thresholds: Vec<Threshold>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    /// Signed units added every `every_ticks` ticks (60 ticks = 1 s).
    pub delta: i64,
    pub every_ticks: u32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Rising,
    Falling,
    #[default]
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    pub id: String,
    pub value: i64,
    #[serde(default)]
    pub direction: Direction,
}

/// What kind of cause produced a packet; emission modifiers can filter by it.
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum CauseKind {
    Contact,
    Pulse,
    EnteredMedium,
    Explicit,
    Ability,
    Reflection,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    /// Bars this profile gives its holders.
    #[serde(default)]
    pub bars: Vec<String>,
    /// Nature to bar. The most specific nature wins; unrouted components go to
    /// `default_bar`, or are discarded and recorded.
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_bar: Option<String>,
    /// Reception table indexed by (nature, polarity).
    #[serde(default)]
    pub reception: Vec<ReceptionRule>,
    /// Modifiers applied when this holder causes or instigates a packet.
    #[serde(default)]
    pub emission: Vec<EmissionModifier>,
    /// Contact factors applied when this holder is hit.
    #[serde(default)]
    pub interface: Vec<InterfaceFactor>,
    /// Bars that intercept components routed to another bar (shield before health).
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// Intrinsic numbers read by values (`hardness`, `cold`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, f64>,
    #[serde(default)]
    pub emitters: Vec<Emitter>,
    /// Version 5: what a mechanics body holder does when one of these bars
    /// reaches zero (a crate splinters, a built wall falls).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<Break>,
}

/// A mechanics body that breaks when `bar` reaches zero: it is removed and,
/// with `fragments`, throws that many bodies of a template outwards.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Break {
    pub bar: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragments: Option<Fragments>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fragments {
    /// Mechanics body template.
    pub template: String,
    /// 1..16, fanned evenly around the body.
    pub count: u8,
    /// m/s outwards and slightly up, 0..50.
    #[serde(default = "two_f32")]
    pub speed: f32,
}
fn two_f32() -> f32 {
    2.
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub nature: String,
    pub bar: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReceptionRule {
    pub nature: String,
    pub polarity: Polarity,
    pub operation: Reception,
}

/// Reception operations. Built-ins are registered under these names in the
/// same registry a game uses; `custom` reaches any registered operation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reception {
    /// Reduces by `percent` (0..100).
    Resist {
        percent: f64,
    },
    /// Increases by `percent` (0..10000).
    Vulnerable {
        percent: f64,
    },
    Immune {},
    /// Moves `percent` of the amount to another nature and/or polarity.
    Convert {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nature: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        polarity: Option<Polarity>,
        #[serde(default = "hundred")]
        percent: f64,
    },
    /// Removes `percent` and sends it back to the instigator (or causer) as a
    /// new packet, within the depth budget.
    Reflect {
        #[serde(default = "hundred")]
        percent: f64,
    },
    /// Version 2: armour from the target's profile attribute `armor`, less the
    /// instigator's (or causer's) attribute `penetration`, keeps
    /// `scale / (scale + armour)` of the amount.
    Armor {
        armor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        penetration: Option<String>,
        #[serde(default = "hundred")]
        scale: f64,
    },
    /// Version 4: keeps the factor in the target's live attribute `target`
    /// (damage taken) times the instigator's (or causer's) `instigator`
    /// (damage dealt); an unset attribute is 1. Statuses change them through
    /// their modifiers.
    Scale {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instigator: Option<String>,
    },
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
impl Reception {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Resist { .. } => "resist",
            Self::Vulnerable { .. } => "vulnerable",
            Self::Immune {} => "immune",
            Self::Convert { .. } => "convert",
            Self::Reflect { .. } => "reflect",
            Self::Armor { .. } => "armor",
            Self::Scale { .. } => "scale",
            Self::Custom { name, .. } => name,
        }
    }
    pub fn params(&self) -> serde_json::Value {
        match self {
            Self::Custom { params, .. } => params.clone(),
            other => {
                let mut v = serde_json::to_value(other).unwrap_or_default();
                if let Some(o) = v.as_object_mut() {
                    o.remove("op");
                }
                v
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EmissionModifier {
    /// Natures affected (with their sub-natures); empty affects every component.
    #[serde(default)]
    pub natures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polarity: Option<Polarity>,
    /// Causes affected; empty affects all.
    #[serde(default)]
    pub causes: Vec<CauseKind>,
    /// Applies when this holder is the causer, the instigator, or both.
    #[serde(default)]
    pub role: Role,
    #[serde(default = "unit")]
    pub multiplier: f64,
    #[serde(default)]
    pub add: i64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Causer,
    Instigator,
    #[default]
    Any,
}

/// Contact factors. Built-ins are registered under these names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InterfaceFactor {
    /// Height band of the contact point relative to the holder's origin
    /// (head, legs). Applies only to packets with a contact point.
    Zone {
        name: String,
        min_height: f32,
        max_height: f32,
        multiplier: f64,
        #[serde(default)]
        natures: Vec<String>,
    },
    /// Scales with relative speed between `min_speed` and `full_speed` (glancing blows).
    Speed {
        min_speed: f32,
        full_speed: f32,
        #[serde(default)]
        natures: Vec<String>,
    },
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
impl InterfaceFactor {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Zone { .. } => "zone",
            Self::Speed { .. } => "speed",
            Self::Custom { name, .. } => name,
        }
    }
    pub fn params(&self) -> serde_json::Value {
        match self {
            Self::Custom { params, .. } => params.clone(),
            other => {
                let mut v = serde_json::to_value(other).unwrap_or_default();
                if let Some(o) = v.as_object_mut() {
                    o.remove("kind");
                }
                v
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// The intercepting bar (shield, vest durability).
    pub bar: String,
    /// The bar it protects (health).
    pub protects: String,
    /// Natures intercepted; empty intercepts all.
    #[serde(default)]
    pub natures: Vec<String>,
    /// Share of each component the layer tries to absorb, percent.
    #[serde(default = "hundred")]
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    pub id: String,
    pub when: Trigger,
    /// Who receives the packet: the other participant or the holder itself.
    #[serde(default)]
    pub target: Target,
    /// The other participant must carry one of these tags (body or medium tags).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_tags: Vec<String>,
    /// Data components. Ignored when `generator` is set.
    #[serde(default)]
    pub components: Vec<EmittedComponent>,
    /// A registered emitter kind (`kinetic_impact`) with its parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<Generator>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Generator {
    pub name: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trigger {
    /// A mechanics `impact` involving the holder.
    Contact {
        #[serde(default)]
        min_speed: f32,
    },
    /// Every `every_ticks`; with `radius`, on every other holder within it.
    Pulse {
        every_ticks: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f32>,
    },
    /// A mechanics `entered_medium` involving the holder (as body or as medium).
    EnteredMedium {},
    /// Only through the `fire` operation.
    Explicit {},
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    #[default]
    Other,
    #[serde(rename = "self")]
    Holder,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EmittedComponent {
    #[serde(default)]
    pub natures: Vec<String>,
    #[serde(default)]
    pub polarity: Polarity,
    pub amount: Value,
    /// Fixes the target bar (mana drain); otherwise routing decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<String>,
    /// Programs: natures taken from the granting source's parameter set under
    /// this name (a weapon's damage types); `natures` when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natures_param: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Subject {
    /// A scene entity (actor or object).
    Entity { id: String },
    /// A mechanics body instance (placed or thrown) by ID.
    Body { id: String },
    /// Every mechanics body whose template carries this tag.
    BodyTag { tag: String },
    /// A mechanics medium.
    Medium { id: String },
    /// Version 3: every actor spawned from this NPC template (generators,
    /// summons) gets this holder's profile when it appears.
    Template { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Holder {
    pub subject: Subject,
    pub profile: String,
    /// Overrides of the profile's attributes for this holder.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, f64>,
}

/// Explicit packet for the `apply` operation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PacketSpec {
    pub target: HolderRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causer: Option<HolderRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instigator: Option<HolderRef>,
    pub components: Vec<ComponentSpec>,
    /// Optional contact point, world space, for interface factors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_speed: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ComponentSpec {
    pub amount: i64,
    #[serde(default)]
    pub natures: Vec<String>,
    #[serde(default)]
    pub polarity: Polarity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum HolderRef {
    Entity(String),
    Body(String),
    Medium(String),
}
impl HolderRef {
    pub fn label(&self) -> String {
        match self {
            Self::Entity(id) => format!("entity:{id}"),
            Self::Body(id) => format!("body:{id}"),
            Self::Medium(id) => format!("medium:{id}"),
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Entity(id) | Self::Body(id) | Self::Medium(id) => id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Natures, stages, registry names, holders with their bars, recent receipts and events.
    Inspect,
    /// Replace the authored document (paused scene; resets the runtime like other scene edits).
    Replace { document: Arc<Document> },
    /// Insert or replace natures, bars, profiles and holders by ID in the current document.
    Upsert {
        #[serde(default)]
        natures: Vec<String>,
        #[serde(default)]
        bars: Vec<BarDefinition>,
        #[serde(default)]
        profiles: Vec<Profile>,
        #[serde(default)]
        holders: Vec<Holder>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stages: Option<Vec<String>>,
    },
    /// Resolve an explicit packet now. `dry_run` returns the receipt without changing bars.
    Apply {
        packet: PacketSpec,
        #[serde(default)]
        dry_run: bool,
    },
    /// Fire a holder's emitter (any trigger) at a target now.
    Fire {
        holder: HolderRef,
        emitter: String,
        target: HolderRef,
        #[serde(default)]
        dry_run: bool,
    },
    /// Bars of one holder, or of all instantiated holders.
    Bars {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        holder: Option<HolderRef>,
    },
    /// Receipts with packet ID greater than `after`.
    Receipts {
        #[serde(default)]
        after: u64,
    },
    /// Events with sequence greater than `after`.
    Events {
        #[serde(default)]
        after: u64,
        #[serde(default)]
        kinds: Vec<EventKind>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    ComponentApplied,
    BarZeroed,
    ThresholdCrossed,
    Reflected,
    Discarded,
    /// Version 5: a mechanics body broke (its break bar reached zero).
    Broke,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Event {
    pub sequence: u64,
    pub tick: u64,
    pub kind: EventKind,
    pub holder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub natures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polarity: Option<Polarity>,
    /// Applied units (component_applied), bar value (threshold, zeroed) or reflected units.
    pub value: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packet: Option<u64>,
}

/// One working component as reported in a receipt.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct ComponentReceipt {
    /// Index of the packet component it came from.
    pub component: u8,
    pub natures: Vec<String>,
    pub polarity: Polarity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<String>,
    pub requested: i64,
    pub after_emitter: i64,
    pub after_interface: i64,
    pub after_reception: i64,
    /// Removed by reception (negative when a vulnerability amplified it).
    pub resisted: i64,
    /// Moved out of this component to a converted one.
    pub converted_out: i64,
    /// True when this component is the result of a conversion.
    pub converted: bool,
    pub reflected: i64,
    pub absorbed: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absorbed_by: Vec<(String, i64)>,
    pub applied: i64,
    /// Beyond the bar's limits (overkill, overheal).
    pub excess: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discarded: Option<pipeline::Discard>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct BarChange {
    pub holder: String,
    pub bar: String,
    pub before: i64,
    pub after: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Receipt {
    pub packet: u64,
    pub tick: u64,
    pub cause: CauseKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emitter: Option<String>,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instigator: Option<String>,
    pub depth: u8,
    pub components: Vec<ComponentReceipt>,
    pub bars: Vec<BarChange>,
    pub dry_run: bool,
}

// ---------------------------------------------------------------- validation

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn nature_label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 120 && s.split('.').all(label)
}
pub(crate) fn finite(v: f64, min: f64, max: f64) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}
pub(crate) fn bp(v: f64) -> i64 {
    (v * BP as f64).round() as i64
}

impl Document {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
    /// Full validation of the document against the scene; compiles every piece.
    pub fn validate(&self, scene: &crate::model::Scene) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        if scene.version < SCENE_VERSION {
            return Err(invalid("Influence requires scene141"));
        }
        if serde_json::to_value(self).is_ok_and(|v| value::json_uses_rich(&v)) {
            return Err(invalid(
                "Influence documents cannot use curves, random, chance or program geometry values; programs version 6 can",
            ));
        }
        let compiled = Compiled::new(self)?;
        for f in self.profiles.iter().flat_map(|p| &p.breaks).filter_map(|b| b.fragments.as_ref()) {
            if !scene.mechanics.body_templates.iter().any(|t| t.id == f.template) {
                return Err(invalid(format!(
                    "Influence break: unknown mechanics body template {}",
                    f.template
                )));
            }
        }
        for h in &self.holders {
            let profile = &compiled.profiles[compiled.profile_index[&h.profile] as usize];
            let entity = match &h.subject {
                Subject::Entity { id } => Some((scene.entities.iter().find(|e| e.id == *id), id)),
                Subject::Template { id } => {
                    Some((scene.npc_templates.iter().find(|e| e.id == *id), id))
                }
                _ => None,
            };
            if let Some((entity, id)) = entity {
                let Some(entity) = entity else {
                    return Err(invalid(format!(
                        "Influence holder: unknown entity or NPC template {id}"
                    )));
                };
                for &b in &profile.bars {
                    match &compiled.bars[b as usize].storage {
                        Storage::Vitality if entity.vitality.is_none() => {
                            return Err(invalid(format!(
                                "Influence holder {id}: bar {} adapts vitality, which the entity lacks",
                                compiled.bars[b as usize].id
                            )));
                        }
                        _ => {}
                    }
                }
            } else {
                for &b in &profile.bars {
                    if compiled.bars[b as usize].storage != Storage::Owned {
                        return Err(invalid(format!(
                            "Influence profile {}: vitality and resource adapters require entity holders",
                            profile.id
                        )));
                    }
                }
            }
        }
        Ok(())
    }
    /// Merge by ID (later entries replace earlier ones).
    pub fn upsert(
        &mut self,
        natures: &[String],
        bars: &[BarDefinition],
        profiles: &[Profile],
        holders: &[Holder],
        stages: &Option<Vec<String>>,
    ) {
        for n in natures {
            if !self.natures.contains(n) {
                self.natures.push(n.clone());
            }
        }
        for b in bars {
            match self.bars.iter_mut().find(|x| x.id == b.id) {
                Some(x) => *x = b.clone(),
                None => self.bars.push(b.clone()),
            }
        }
        for p in profiles {
            match self.profiles.iter_mut().find(|x| x.id == p.id) {
                Some(x) => *x = p.clone(),
                None => self.profiles.push(p.clone()),
            }
        }
        for h in holders {
            match self.holders.iter_mut().find(|x| x.subject == h.subject) {
                Some(x) => *x = h.clone(),
                None => self.holders.push(h.clone()),
            }
        }
        if stages.is_some() {
            self.stages.clone_from(stages);
        }
    }
}

// ---------------------------------------------------------------- compiled form

pub struct CompiledReception {
    pub nature: u16,
    pub polarity: Polarity,
    pub op: Arc<dyn registry::ReceptionOp>,
}
pub struct CompiledEmission {
    pub natures: u128,
    pub polarity: Option<Polarity>,
    pub causes: Vec<CauseKind>,
    pub role: Role,
    pub factor: i64,
    pub add: i64,
}
pub struct CompiledInterface {
    pub op: Arc<dyn registry::InterfaceOp>,
}
#[derive(Clone, Copy)]
pub struct CompiledLayer {
    pub bar: u16,
    pub protects: u16,
    pub natures: u128,
    pub fraction: i64,
}
pub struct CompiledEmitter {
    pub id: String,
    pub when: Trigger,
    pub target: Target,
    pub other_tags: Vec<String>,
    pub generator: Arc<dyn registry::EmitterGenerator>,
}
pub struct CompiledProfile {
    pub id: String,
    pub bars: Vec<u16>,
    pub routes: Vec<(u16, u16)>,
    pub default_bar: Option<u16>,
    pub reception: Vec<CompiledReception>,
    pub emission: Vec<CompiledEmission>,
    pub interface: Vec<CompiledInterface>,
    pub layers: Vec<CompiledLayer>,
    pub attributes: BTreeMap<String, f64>,
    pub emitters: Vec<CompiledEmitter>,
}
impl CompiledProfile {
    pub fn slot(&self, bar: u16) -> Option<usize> {
        self.bars.iter().position(|&b| b == bar)
    }
}
pub struct CompiledHolder {
    pub subject: Subject,
    pub profile: u16,
    pub attributes: BTreeMap<String, f64>,
}

/// Name tables shared by stages, values and the runtime.
pub struct Natures {
    pub names: Vec<String>,
    /// Self plus ancestors, as a mask.
    pub lineage: Vec<u128>,
    pub depth: Vec<u8>,
}
impl Natures {
    pub fn index(&self, name: &str) -> Option<u16> {
        self.names.iter().position(|n| n == name).map(|i| i as u16)
    }
    pub fn mask(&self, names: &[String]) -> Result<u128> {
        names.iter().try_fold(0u128, |m, n| {
            self.index(n)
                .map(|i| m | 1u128 << i)
                .ok_or_else(|| invalid(format!("Unknown nature {n}")))
        })
    }
    /// Does the component (mask) carry `nature` or one of its descendants?
    pub fn covers(&self, nature: u16, component: u128) -> bool {
        (0..self.names.len())
            .any(|i| component & 1u128 << i != 0 && self.lineage[i] & 1u128 << nature != 0)
    }
    /// Filter mask (natures with their sub-natures; 0 = everything) against a component.
    pub fn filter(&self, filter: u128, component: u128) -> bool {
        filter == 0
            || (0..self.names.len())
                .any(|i| component & 1u128 << i != 0 && self.lineage[i] & filter != 0)
    }
    pub fn list(&self, mask: u128) -> Vec<String> {
        (0..self.names.len())
            .filter(|i| mask & 1u128 << i != 0)
            .map(|i| self.names[i].clone())
            .collect()
    }
}

pub struct Compiled {
    pub natures: Natures,
    pub bars: Vec<BarDefinition>,
    pub bar_index: BTreeMap<String, u16>,
    pub profiles: Vec<CompiledProfile>,
    pub profile_index: BTreeMap<String, u16>,
    pub stages: Vec<(String, Arc<dyn registry::Stage>)>,
    pub holders: Vec<CompiledHolder>,
    /// Entity id to its declared holder (lookups ran a linear search per call).
    entity_holders: std::collections::HashMap<String, usize>,
}

/// The compiled form of an empty document: engine stages, no natures or profiles.
pub fn empty() -> &'static Compiled {
    static EMPTY: std::sync::OnceLock<Compiled> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Compiled::new(&Document::default()).expect("default influence document"))
}

impl Compiled {
    pub fn new(d: &Document) -> Result<Self> {
        let templates = d
            .holders
            .iter()
            .any(|h| matches!(h.subject, Subject::Template { .. }));
        let armor = d
            .profiles
            .iter()
            .flat_map(|p| &p.reception)
            .any(|r| matches!(r.operation, Reception::Armor { .. }));
        let scale = d
            .profiles
            .iter()
            .flat_map(|p| &p.reception)
            .any(|r| matches!(r.operation, Reception::Scale { .. }));
        if !(1..=VERSION).contains(&d.version)
            || (d.version < 2 && armor)
            || (d.version < 4 && scale)
            || (d.version < 3 && templates)
            || (d.version < 5 && d.profiles.iter().any(|p| !p.breaks.is_empty()))
            || d.natures.len() > MAX_NATURES
            || d.bars.len() > MAX_BARS
            || d.profiles.len() > MAX_PROFILES
            || d.holders.len() > MAX_HOLDERS
        {
            return Err(invalid(
                "Influence version1..5 (armor needs 2, template holders 3, scale 4, breaks 5), natures<=128, bars<=64, profiles<=64, holders<=4096",
            ));
        }
        // Natures: unique, dotted, parents registered first.
        let mut names: Vec<String> = Vec::new();
        let mut lineage = Vec::new();
        let mut depth = Vec::new();
        for n in &d.natures {
            if !nature_label(n) || names.contains(n) {
                return Err(invalid(format!(
                    "Nature {n}: unique, dotted labels of [A-Za-z0-9_-]"
                )));
            }
            let mut mask = 1u128 << names.len();
            if let Some((parent, _)) = n.rsplit_once('.') {
                let Some(p) = names.iter().position(|x| x == parent) else {
                    return Err(invalid(format!(
                        "Nature {n}: register its parent {parent} before it"
                    )));
                };
                mask |= lineage[p];
            }
            depth.push(n.split('.').count() as u8);
            lineage.push(mask);
            names.push(n.clone());
        }
        let natures = Natures {
            names,
            lineage,
            depth,
        };
        // Bars.
        let mut bar_index = BTreeMap::new();
        for (i, b) in d.bars.iter().enumerate() {
            let owned = b.storage == Storage::Owned;
            let ok = label(&b.id)
                && bar_index.insert(b.id.clone(), i as u16).is_none()
                && (1..=1_000_000).contains(&b.scale)
                && b.thresholds.len() <= MAX_THRESHOLDS
                && if owned {
                    b.capacity.is_some_and(|c| (1..=LIMIT).contains(&c))
                        && b.initial
                            .is_some_and(|v| (0..=b.capacity.unwrap_or(0)).contains(&v))
                } else {
                    b.capacity.is_none() && b.initial.is_none() && b.rate.is_none()
                }
                && b.rate.is_none_or(|r| {
                    r.every_ticks > 0
                        && r.every_ticks <= 3_600_000
                        && r.delta != 0
                        && r.delta.abs() <= LIMIT
                })
                && b.thresholds
                    .iter()
                    .all(|t| label(&t.id) && (0..=LIMIT).contains(&t.value));
            if !ok {
                return Err(invalid(format!(
                    "Bar {}: unique ID, scale1..1000000, owned bars need capacity1..1e12 and initial0..capacity, adapters take capacity/initial/rate from their source, thresholds<=8 within0..1e12",
                    b.id
                )));
            }
        }
        let bar = |name: &str| {
            bar_index
                .get(name)
                .copied()
                .ok_or_else(|| invalid(format!("Unknown bar {name}")))
        };
        let reg = registry::registry();
        // Profiles.
        let mut profile_index = BTreeMap::new();
        let mut profiles = Vec::new();
        for p in &d.profiles {
            if !label(&p.id)
                || profile_index
                    .insert(p.id.clone(), profiles.len() as u16)
                    .is_some()
                || p.bars.len() > MAX_PROFILE_BARS
                || p.routes.len() > MAX_RULES
                || p.reception.len() > MAX_RULES
                || p.emission.len() > MAX_RULES
                || p.interface.len() > MAX_RULES
                || p.layers.len() > MAX_PROFILE_BARS
                || p.emitters.len() > MAX_EMITTERS
                || p.attributes.len() > MAX_RULES
            {
                return Err(invalid(format!(
                    "Profile {}: unique ID, bars<=16, rules<=64 each, layers<=16, emitters<=16",
                    p.id
                )));
            }
            let bars: Vec<u16> = p.bars.iter().map(|b| bar(b)).collect::<Result<_>>()?;
            let set: BTreeSet<u16> = bars.iter().copied().collect();
            if set.len() != bars.len() {
                return Err(invalid(format!("Profile {}: duplicate bar", p.id)));
            }
            if p.breaks.len() > MAX_PROFILE_BARS
                || p.breaks.iter().any(|b| {
                    !p.bars.contains(&b.bar)
                        || b.fragments.as_ref().is_some_and(|f| {
                            !(1..=16).contains(&f.count)
                                || !(0.0..=50.0).contains(&f.speed)
                                || f.template.is_empty()
                        })
                })
            {
                return Err(invalid(format!(
                    "Profile {}: breaks name its own bars; fragments 1..16 of a template at 0..50 m/s",
                    p.id
                )));
            }
            let vitality = bars
                .iter()
                .filter(|&&b| d.bars[b as usize].storage == Storage::Vitality)
                .count();
            if vitality > 1 {
                return Err(invalid(format!(
                    "Profile {}: at most one vitality adapter",
                    p.id
                )));
            }
            let owns = |b: u16| {
                if set.contains(&b) {
                    Ok(b)
                } else {
                    Err(invalid(format!(
                        "Profile {}: bar {} is not one of its bars",
                        p.id, d.bars[b as usize].id
                    )))
                }
            };
            let nature = |n: &str| {
                natures
                    .index(n)
                    .ok_or_else(|| invalid(format!("Profile {}: unknown nature {n}", p.id)))
            };
            let mut routes = Vec::new();
            for r in &p.routes {
                routes.push((nature(&r.nature)?, owns(bar(&r.bar)?)?));
            }
            let default_bar = p
                .default_bar
                .as_deref()
                .map(|b| bar(b).and_then(owns))
                .transpose()?;
            let mut reception = Vec::new();
            let mut keys = BTreeSet::new();
            for r in &p.reception {
                let n = nature(&r.nature)?;
                if !keys.insert((n, r.polarity)) {
                    return Err(invalid(format!(
                        "Profile {}: one reception rule per (nature, polarity)",
                        p.id
                    )));
                }
                let kind = reg
                    .reception(r.operation.registered_name())
                    .ok_or_else(|| {
                        invalid(format!(
                            "Profile {}: unregistered reception operation {}",
                            p.id,
                            r.operation.registered_name()
                        ))
                    })?;
                reception.push(CompiledReception {
                    nature: n,
                    polarity: r.polarity,
                    op: kind.compile(&r.operation.params(), &natures)?,
                });
            }
            let mut emission = Vec::new();
            for e in &p.emission {
                if !finite(e.multiplier, 0., 100.) || e.add.abs() > LIMIT || e.causes.len() > 8 {
                    return Err(invalid(format!(
                        "Profile {}: emission multiplier0..100 and |add|<=1e12",
                        p.id
                    )));
                }
                emission.push(CompiledEmission {
                    natures: natures.mask(&e.natures)?,
                    polarity: e.polarity,
                    causes: e.causes.clone(),
                    role: e.role,
                    factor: bp(e.multiplier),
                    add: e.add,
                });
            }
            let mut interface = Vec::new();
            for f in &p.interface {
                let kind = reg.interface(f.registered_name()).ok_or_else(|| {
                    invalid(format!(
                        "Profile {}: unregistered interface factor {}",
                        p.id,
                        f.registered_name()
                    ))
                })?;
                interface.push(CompiledInterface {
                    op: kind.compile(&f.params(), &natures)?,
                });
            }
            let mut layers = Vec::new();
            for l in &p.layers {
                let layer = CompiledLayer {
                    bar: owns(bar(&l.bar)?)?,
                    protects: owns(bar(&l.protects)?)?,
                    natures: natures.mask(&l.natures)?,
                    fraction: bp(l.percent / 100.),
                };
                if layer.bar == layer.protects || !finite(l.percent, 0., 100.) {
                    return Err(invalid(format!(
                        "Profile {}: a layer protects another bar, percent0..100",
                        p.id
                    )));
                }
                layers.push(layer);
            }
            for (k, v) in &p.attributes {
                if !label(k) || !v.is_finite() {
                    return Err(invalid(format!(
                        "Profile {}: attributes need labels and finite values",
                        p.id
                    )));
                }
            }
            let mut emitters = Vec::new();
            let mut emitter_ids = BTreeSet::new();
            for e in &p.emitters {
                let trigger_ok = match e.when {
                    Trigger::Contact { min_speed } => {
                        min_speed.is_finite() && (0. ..=10_000.).contains(&min_speed)
                    }
                    Trigger::Pulse {
                        every_ticks,
                        radius,
                    } => {
                        (1..=3_600_000).contains(&every_ticks)
                            && radius.is_none_or(|r| r.is_finite() && (0.01..=1000.).contains(&r))
                    }
                    _ => true,
                };
                if !label(&e.id)
                    || !emitter_ids.insert(e.id.as_str())
                    || !trigger_ok
                    || e.other_tags.len() > 16
                    || e.components.len() > MAX_COMPONENTS
                    || e.generator.is_none() && e.components.is_empty()
                    || e.generator.is_some() && !e.components.is_empty()
                {
                    return Err(invalid(format!(
                        "Emitter {}: unique ID, valid trigger, 1..16 components or one generator",
                        e.id
                    )));
                }
                let generator = match &e.generator {
                    Some(g) => reg
                        .emitter(&g.name)
                        .ok_or_else(|| invalid(format!("Unregistered emitter kind {}", g.name)))?
                        .compile(&g.params, &natures, &bar_index)?,
                    None => registry::components_generator(&e.components, &natures, &bar_index)?,
                };
                emitters.push(CompiledEmitter {
                    id: e.id.clone(),
                    when: e.when,
                    target: e.target,
                    other_tags: e.other_tags.clone(),
                    generator,
                });
            }
            profiles.push(CompiledProfile {
                id: p.id.clone(),
                bars,
                routes,
                default_bar,
                reception,
                emission,
                interface,
                layers,
                attributes: p.attributes.clone(),
                emitters,
            });
        }
        // Stages.
        let order: Vec<String> = d
            .stages
            .clone()
            .unwrap_or_else(|| DEFAULT_STAGES.iter().map(|s| s.to_string()).collect());
        let position = |s: &str| order.iter().position(|x| x == s);
        if order.is_empty()
            || order.len() > MAX_STAGES
            || order.iter().collect::<BTreeSet<_>>().len() != order.len()
            || position("routing").is_none()
            || position("layers").is_some_and(|l| l < position("routing").unwrap())
        {
            return Err(invalid(
                "Influence stages: 1..16 unique registered names, including routing; layers after routing",
            ));
        }
        let mut stages = Vec::new();
        for s in &order {
            let stage = reg
                .get_stage(s)
                .ok_or_else(|| invalid(format!("Unregistered influence stage {s}")))?;
            stages.push((s.clone(), stage));
        }
        // Holders.
        let mut holders = Vec::new();
        let mut seen = BTreeSet::new();
        for h in &d.holders {
            let id_ok = match &h.subject {
                Subject::Entity { id }
                | Subject::Body { id }
                | Subject::BodyTag { tag: id }
                | Subject::Medium { id }
                | Subject::Template { id } => !id.is_empty() && id.len() <= 80,
            };
            let Some(&profile) = profile_index.get(&h.profile) else {
                return Err(invalid(format!("Holder: unknown profile {}", h.profile)));
            };
            if !id_ok || !seen.insert(format!("{:?}", h.subject)) {
                return Err(invalid("Holders need unique, non-empty subjects"));
            }
            let mut attributes = profiles[profile as usize].attributes.clone();
            for (k, v) in &h.attributes {
                if !label(k) || !v.is_finite() {
                    return Err(invalid("Holder attributes need labels and finite values"));
                }
                attributes.insert(k.clone(), *v);
            }
            holders.push(CompiledHolder {
                subject: h.subject.clone(),
                profile,
                attributes,
            });
        }
        drop(reg);
        let mut entity_holders = std::collections::HashMap::new();
        for (i, h) in holders.iter().enumerate() {
            if let Subject::Entity { id } = &h.subject {
                entity_holders.entry(id.clone()).or_insert(i);
            }
        }
        Ok(Self {
            natures,
            bars: d.bars.clone(),
            bar_index,
            profiles,
            profile_index,
            stages,
            holders,
            entity_holders,
        })
    }
    pub fn entity_holder(&self, id: &str) -> Option<usize> {
        self.entity_holders.get(id).copied()
    }
    pub fn template_holder(&self, id: &str) -> Option<usize> {
        self.holders
            .iter()
            .position(|h| matches!(&h.subject, Subject::Template { id: x } if x == id))
    }
    pub fn medium_holder(&self, id: &str) -> Option<usize> {
        self.holders
            .iter()
            .position(|h| matches!(&h.subject, Subject::Medium { id: x } if x == id))
    }
    /// Exact body instance first, then the first holder whose tag the body carries.
    pub fn body_holder(&self, id: &str, tags: &[String]) -> Option<usize> {
        self.holders
            .iter()
            .position(|h| matches!(&h.subject, Subject::Body { id: x } if x == id))
            .or_else(|| {
                self.holders.iter().position(
                    |h| matches!(&h.subject, Subject::BodyTag { tag } if tags.contains(tag)),
                )
            })
    }
}
