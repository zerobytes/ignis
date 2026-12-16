//! Sources (layer L5): where the ability to act comes from and which
//! parameters it brings, plus the statuses that grant, block and transform.
//!
//! A **source** grants programs and injects a parameter set into their values
//! (a rifle grants `atirar` with its damage, natures, rate and range). It may
//! also carry **patches**, declared changes to another program (a talent that
//! widens the fireball's explosion). Sources reach an actor through the
//! actor's loadout: equipped in a slot, held in a hand (a grabbed object
//! whose template, assembly or entity names a source), or granted by an active
//! **status**. A status with a **form** replaces the loadout while it lasts.
//!
//! Contract: `docs/programs.md`. Design: `docs/design/abilities-architecture.md` (L5).
use super::{Effect, Program, label};
use crate::influence::EmittedComponent;
use crate::model::{Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SOURCES: usize = 64;
pub const MAX_PATCHES: usize = 64;
pub const MAX_STATUSES: usize = 64;
pub const MAX_OBJECTS: usize = 64;
/// One per equipped actor, like grants: a raid equips every combatant.
pub const MAX_LOADOUTS: usize = super::MAX_GRANTS;
pub const MAX_PATCH_OPS: usize = 16;
pub const MAX_PARAMS: usize = 32;
pub const MAX_SLOTS: usize = 16;
/// Live status instances in the world.
pub const MAX_STATUS_INSTANCES: usize = 2048;
pub const MAX_MOTIONS: usize = 256;

/// Values a source injects into the programs it grants.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ParameterSet {
    /// Read by `{"kind": "param", "name": ...}` values (damage, speed, radius).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, f64>,
    /// Read by influence components with `natures_param` (a weapon's damage types).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub natures: BTreeMap<String, Vec<String>>,
    /// Replaces the program's own cooldown (rate of fire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_ticks: Option<u32>,
    /// Replaces the program's range, metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<f32>,
}
impl ParameterSet {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    /// Free label for tools and interfaces: character, item, weapon, form, talent, mount, zone.
    #[serde(default = "item")]
    pub kind: String,
    /// Programs granted while the source is active.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<String>,
    #[serde(default, skip_serializing_if = "ParameterSet::is_empty")]
    pub params: ParameterSet,
    /// Patches applied to the actor's programs while the source is active.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<String>,
}
fn item() -> String {
    "item".into()
}

/// A declared change to one program.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub id: String,
    pub program: String,
    pub ops: Vec<PatchOp>,
}

/// One change. `path` is a JSON pointer inside the program, or inside the
/// stage named by `stage` (`/select/shape/radius`, `/cooldown/ticks`,
/// `/effects/0/components/0/amount`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PatchOp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub path: String,
    #[serde(default)]
    pub op: PatchKind,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PatchKind {
    /// Replace the value at the path.
    #[default]
    Set,
    /// Add a number to the number at the path.
    Add,
    /// Multiply the number at the path. A value object (`{"kind": ...}`) at the
    /// path becomes a product with the factor.
    Multiply,
    /// Append to the array at the path (another effect, another next stage).
    Append,
}

/// What a grabbed object grants to whoever holds it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ObjectSource {
    pub object: ObjectRef,
    pub source: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectRef {
    /// Mechanics bodies of this template.
    Template { id: String },
    /// Parts of instances of this assembly.
    Assembly { id: String },
    /// A scene entity.
    Entity { id: String },
}

/// Initial loadout of an actor: a source per slot. `equip` changes it at run time.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Loadout {
    pub entity: String,
    pub slots: BTreeMap<String, String>,
}

/// A temporary package of modifiers, tags, schedules and rules, on one actor.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub id: String,
    /// `controle.atordoar`, `forma`; immunity, dispel and program requirements read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub duration_ticks: u32,
    #[serde(default)]
    pub stacking: Stacking,
    /// Attribute changes while active, per stack.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<Modifier>,
    #[serde(default, skip_serializing_if = "Blocks::is_empty")]
    pub blocks: Blocks,
    /// Movement speed factor (slow < 1); the lowest active factor wins.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub speed_multiplier: f32,
    /// Version 11: gravity factor on the holder's character controller (0
    /// floats, 0.2 glides or swims, 1 normal), 0..2; the lowest wins. It also
    /// scales the fastest fall.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub gravity_multiplier: f32,
    /// Statuses carrying one of these tags are refused while this one lasts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub immune_tags: Vec<String>,
    /// A schedule: influence components every `every_ticks` on the holder
    /// (damage or healing over time), instigated by whoever applied it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulse: Option<Pulse>,
    /// Sources active while the status lasts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
    /// Drawn colour of the holder while active (a stunned glow).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 3]>,
    /// Perception multipliers on the holder (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perception: Option<super::Perception>,
    /// Emitted at the holder when applied (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stimulus: Option<super::Stimulus>,
    /// Version 5: reveals the holder to whoever applied it (or its allies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<super::Mark>,
    /// Version 7: block, parry or evasion while it lasts (its duration is the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defense: Option<Defense>,
    /// Version 22: each application kicks the target's view (recoil).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kick: Option<Kick>,
    /// Version 25: the holder runs away from whoever applied it (fear), its
    /// own movement and orders taken away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flee: Option<Flee>,
    /// Version 25: the holder counts as another faction while it lasts
    /// (a disguise, a charm); attitudes, targeting and NPC hostility follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction: Option<FactionChange>,
}
/// Fear: run from the instigator at `speed` m/s.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Flee {
    pub speed: f32,
}
/// Which faction a status gives its holder.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FactionChange {
    /// The faction of whoever applied it (charm, mind control).
    Instigator,
    /// A faction label of the scene (a guard's uniform).
    Named { faction: String },
}
/// A view kick: degrees added to the player camera's pitch (up) and yaw
/// (right), plus a yaw drawn in ±`yaw_spread` from the tick and actor, coming
/// back in `recovery_ticks` (a half-life).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Kick {
    #[serde(default)]
    pub pitch_degrees: f32,
    #[serde(default)]
    pub yaw_degrees: f32,
    #[serde(default)]
    pub yaw_spread: f32,
    #[serde(default = "kick_recovery")]
    pub recovery_ticks: u32,
}
fn kick_recovery() -> u32 {
    8
}
fn one() -> f32 {
    1.
}
fn is_one(v: &f32) -> bool {
    *v == 1.
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Stacking {
    /// Applying again restarts the duration.
    #[default]
    Refresh,
    /// Applying again adds a stack (up to `max`) and restarts the duration.
    Stack { max: u8 },
    /// Applying again does nothing while it lasts.
    Ignore,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    pub attribute: String,
    #[serde(default)]
    pub add: f64,
    #[serde(default = "one_f64")]
    pub multiply: f64,
}
fn one_f64() -> f64 {
    1.
}

/// Tag-driven control.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Blocks {
    /// No program and no movement (stun); live executions are cancelled.
    #[serde(default)]
    pub all: bool,
    /// Programs carrying one of these tags (silence).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub program_tags: Vec<String>,
    /// No movement (root).
    #[serde(default)]
    pub movement: bool,
}
impl Blocks {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pulse {
    pub every_ticks: u32,
    pub components: Vec<EmittedComponent>,
}

/// What a defensive status does to programs' influence that subtracts.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Defense {
    pub kind: DefenseKind,
    /// Only these natures (prefix match); any when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub natures: Vec<String>,
    /// Only against programs with one of these tags; any when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub against_tags: Vec<String>,
    /// Block: share of the amount stopped, 0..1.
    #[serde(default = "one_f64")]
    pub reduce: f64,
    /// Block: the stopped amount, times `factor`, subtracts from this bar of
    /// the defender (posture).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posture: Option<PostureCost>,
    /// Parry: status applied to the attacker (staggered).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riposte_status: Option<String>,
    /// Removed after it defends once.
    #[serde(default)]
    pub consume: bool,
    /// Version 24: only attackers within this arc in front of the holder,
    /// degrees (180: the front half; a shield wall); any direction when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc_degrees: Option<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DefenseKind {
    /// Reduces by `reduce`; the stopped part costs posture.
    Block,
    /// Stops it all and staggers the attacker.
    Parry,
    /// Invulnerability frames: stops it all.
    Evade,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PostureCost {
    pub bar: String,
    /// Influence nature the posture damage carries.
    pub nature: String,
    #[serde(default = "one_f64")]
    pub factor: f64,
}

/// Metamorphosis: another representation and loadout while the status lasts.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// Drawn size, metres; the collider keeps its size unless `collider`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 3]>,
    /// The collider takes `size` too (version 14): the form is refused
    /// where it does not fit, and the actor keeps it until its own size
    /// fits again. Feet stay where they were.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collider: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 3]>,
    /// Only this status's sources (and other forms') grant programs while it lasts.
    #[serde(default = "yes")]
    pub replace_loadout: bool,
}
fn yes() -> bool {
    true
}

/// Requirements a caster must meet, read from its active statuses.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    /// The caster must carry a status with each of these tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_tags: Vec<String>,
    /// The caster must carry no status with any of these tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_tags: Vec<String>,
    /// Version 16: levels of the caster's influence bars (hunger below a
    /// mark before eating, mana above one before a big spell).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bars: Vec<BarRequirement>,
}
/// A bar level the caster needs, as basis points of the bar's capacity.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BarRequirement {
    pub bar: String,
    /// Level must be below this share (1..10000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<u16>,
    /// Level must be at least this share (0..10000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least: Option<u16>,
}
impl Requires {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// Who a displacement moves.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mover {
    #[default]
    Caster,
    Targets,
    /// Version 28: the actors the caster carries (to throw or drop them).
    Carried,
}

/// Direction of a dash, push or pull.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Heading {
    /// Along the selection's direction (a dash forward).
    #[default]
    Along,
    /// Away from the delivery point (a push).
    Away,
    /// Towards the delivery point.
    Towards,
    /// Towards the caster (a pull).
    ToCaster,
}

/// How an actor is moved. Works on dynamic bodies, character controllers and
/// kinematic NPCs alike.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion {
    /// Instantly to the delivery point (or `distance` along the direction
    /// when given), standing on ground within `max_drop` and not inside
    /// anything; otherwise the nearest valid spot back along the way, or
    /// refused.
    Teleport {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distance: Option<crate::influence::Value>,
        #[serde(default = "drop")]
        max_drop: f32,
    },
    /// Moved over `ticks` ticks by `distance` metres, stopping at obstacles.
    Dash {
        #[serde(default)]
        heading: Heading,
        distance: crate::influence::Value,
        ticks: u32,
    },
    /// Caster and first target trade places.
    Swap,
    /// Version 11: along a straight line until standing on the delivery
    /// point, `stop_distance` short of it (negative: past it, onto a ledge),
    /// over `ticks` (a grappling hook). Climbs edges up to a metre; stops at
    /// other obstacles.
    Pull {
        ticks: u32,
        #[serde(default = "one_f32")]
        stop_distance: f32,
    },
    /// Version 11: a pendulum under the delivery point (the anchor), from
    /// where the mover hangs through the bottom to the same height on the
    /// far side along the aim, over `ticks`. Climbs edges up to a metre;
    /// stops at other obstacles.
    Swing { ticks: u32 },
    /// Version 11: carried sitting on top of the first target (a mount),
    /// moved by `offset`, for `ticks`, or until a `release`, the mount's
    /// death or its removal.
    Ride {
        ticks: u32,
        #[serde(default)]
        offset: [f32; 3],
        /// Version 21: the rider's player input drives the mount at the
        /// mount's NPC speed (scaled by the rider's run/walk ratio).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        steer: bool,
    },
    /// Version 11: ends the movers' program motions (dismount, let go).
    Release {},
    /// Version 28: carried by the caster (an actor or a body, alive or
    /// dead): on top of it, then `offset` in its facing frame (x right, y up,
    /// z forward), for `ticks` or until a `release`, a throw or the
    /// carrier's death.
    Carry {
        ticks: u32,
        #[serde(default)]
        offset: [f32; 3],
    },
    /// Version 28: thrown along the aim raised by `pitch_degrees` at
    /// `speed` m/s, flying under gravity until it hits something or `ticks`
    /// pass.
    Throw {
        speed: crate::influence::Value,
        #[serde(default)]
        pitch_degrees: f32,
        #[serde(default = "throw_ticks")]
        ticks: u32,
    },
}
fn throw_ticks() -> u32 {
    180
}
fn one_f32() -> f32 {
    1.
}

fn drop() -> f32 {
    3.
}

pub(super) fn validate(d: &super::Document, scene: &Scene) -> Result<()> {
    if d.sources.len() > MAX_SOURCES
        || d.patches.len() > MAX_PATCHES
        || d.statuses.len() > MAX_STATUSES
        || d.objects.len() > MAX_OBJECTS
        || d.loadouts.len() > MAX_LOADOUTS
    {
        return Err(invalid(
            "Programs: sources, patches, statuses and objects <=64 each, loadouts <=4096",
        ));
    }
    let influence = crate::influence::Compiled::new(&scene.influence).ok();
    let mut ids = BTreeSet::new();
    for p in &d.patches {
        let ok = label(&p.id)
            && ids.insert(p.id.as_str())
            && !p.ops.is_empty()
            && p.ops.len() <= MAX_PATCH_OPS
            && p.ops
                .iter()
                .all(|o| o.path.starts_with('/') && o.path.len() <= 200);
        let Some(program) = d.program(&p.program).filter(|_| ok) else {
            return Err(invalid(format!(
                "Patch {}: unique label, a known program, 1..16 ops with JSON pointer paths",
                p.id
            )));
        };
        // Each patch alone must leave a valid program.
        apply(program, std::slice::from_ref(&p))?.validate(scene)?;
    }
    let mut ids = BTreeSet::new();
    for s in &d.sources {
        let ok = label(&s.id)
            && ids.insert(s.id.as_str())
            && label(&s.kind)
            && s.programs.len() <= super::MAX_PROGRAMS
            && s.programs.iter().all(|p| d.program(p).is_some())
            && s.patches.len() <= 16
            && s.patches.iter().all(|p| d.patch(p).is_some())
            && s.params.values.len() <= MAX_PARAMS
            && s.params.natures.len() <= MAX_PARAMS
            && s.params
                .values
                .iter()
                .all(|(k, v)| label(k) && v.is_finite() && v.abs() <= 1e12)
            && s.params.cooldown_ticks.is_none_or(|t| t <= 3_600_000)
            && s.params
                .range
                .is_none_or(|r| r.is_finite() && (0. ..=super::MAX_RANGE).contains(&r));
        if !ok {
            return Err(invalid(format!(
                "Source {}: unique label, known programs and patches, <=32 finite params, cooldown<=3600000 ticks, range0..2000m",
                s.id
            )));
        }
        for (k, natures) in &s.params.natures {
            let valid = label(k)
                && influence
                    .as_ref()
                    .is_some_and(|c| !natures.is_empty() && c.natures.mask(natures).is_ok());
            if !valid {
                return Err(invalid(format!(
                    "Source {}: param natures name registered influence natures",
                    s.id
                )));
            }
        }
    }
    let mut ids = BTreeSet::new();
    for s in &d.statuses {
        let tags_ok = |t: &[String]| t.len() <= 16 && t.iter().all(|x| label(x));
        let ok = label(&s.id)
            && ids.insert(s.id.as_str())
            && tags_ok(&s.tags)
            && tags_ok(&s.immune_tags)
            && tags_ok(&s.blocks.program_tags)
            && (1..=3_600_000).contains(&s.duration_ticks)
            && match s.stacking {
                Stacking::Stack { max } => (1..=32).contains(&max),
                _ => true,
            }
            && s.modifiers.len() <= 16
            && s.modifiers.iter().all(|m| {
                label(&m.attribute)
                    && m.add.is_finite()
                    && m.add.abs() <= 1e9
                    && m.multiply.is_finite()
                    && (0. ..=1000.).contains(&m.multiply)
            })
            && s.speed_multiplier.is_finite()
            && (0. ..=10.).contains(&s.speed_multiplier)
            && s.gravity_multiplier.is_finite()
            && (0. ..=2.).contains(&s.gravity_multiplier)
            && s.sources.len() <= 8
            && s.sources.iter().all(|x| d.source(x).is_some())
            && s.form.as_ref().is_none_or(|f| {
                f.size
                    .is_none_or(|v| v.iter().all(|x| x.is_finite() && (0.05..=50.).contains(x)))
                    && f.color.is_none_or(colour)
                    && (!f.collider
                        || f.size
                            .is_some_and(|v| v.iter().all(|x| (0.1..=4.).contains(x))))
            })
            && s.tint.is_none_or(colour)
            && s.flee.is_none_or(|f| f.speed.is_finite() && (0. ..=50.).contains(&f.speed))
            && s.faction.as_ref().is_none_or(|f| match f {
                FactionChange::Instigator => true,
                FactionChange::Named { faction } => crate::targeting::known_faction(scene, faction),
            });
        if !ok {
            return Err(invalid(format!(
                "Status {}: unique label, tags<=16, duration1..3600000 ticks, stack max1..32, modifiers<=16 with multiply0..1000, speed0..10, known sources<=8, size0.05..50m (a form collider needs a size of 0.1..4m), colours0..1, flee speed0..50, a faction of the scene",
                s.id
            )));
        }
        if let Some(f) = &s.defense {
            let known = |n: &[String]| {
                influence
                    .as_ref()
                    .is_some_and(|c| n.iter().all(|x| c.natures.index(x).is_some()))
            };
            let ok = f.natures.len() <= 16
                && known(&f.natures)
                && f.against_tags.len() <= 16
                && f.against_tags.iter().all(|t| label(t))
                && f.reduce.is_finite()
                && (0. ..=1.).contains(&f.reduce)
                && f.posture.as_ref().is_none_or(|p| {
                    p.factor.is_finite()
                        && (0. ..=100.).contains(&p.factor)
                        && known(std::slice::from_ref(&p.nature))
                        && influence
                            .as_ref()
                            .is_some_and(|c| c.bar_index.contains_key(&p.bar))
                })
                && f.riposte_status
                    .as_ref()
                    .is_none_or(|r| r != &s.id && d.statuses.iter().any(|x| &x.id == r))
                && f.arc_degrees
                    .is_none_or(|a| a.is_finite() && (1. ..=360.).contains(&a));
            if !ok {
                return Err(invalid(format!(
                    "Status {}: defense natures and posture nature/bar registered in influence, reduce0..1, posture factor0..100, against_tags<=16, riposte_status another known status, arc_degrees1..360",
                    s.id
                )));
            }
        }
        if let Some(k) = &s.kick
            && !([k.pitch_degrees, k.yaw_degrees].iter().all(|v| v.is_finite() && v.abs() <= 30.)
                && k.yaw_spread.is_finite()
                && (0. ..=30.).contains(&k.yaw_spread)
                && (1..=600).contains(&k.recovery_ticks))
        {
            return Err(invalid(format!(
                "Status {}: kick pitch and yaw ±30°, spread 0..30°, recovery 1..600 ticks",
                s.id
            )));
        }
        if let Some(p) = &s.pulse {
            let c = influence.as_ref().ok_or_else(|| {
                invalid(format!(
                    "Status {}: pulses need an influence document",
                    s.id
                ))
            })?;
            if !(1..=3_600_000).contains(&p.every_ticks)
                || p.components.is_empty()
                || p.components.len() > crate::influence::MAX_COMPONENTS
            {
                return Err(invalid(format!(
                    "Status {}: pulse every1..3600000 ticks, 1..16 components",
                    s.id
                )));
            }
            for comp in &p.components {
                c.natures.mask(&comp.natures)?;
                comp.amount.validate(0)?;
            }
        }
    }
    for o in &d.objects {
        let known = match &o.object {
            ObjectRef::Template { id } => scene.mechanics.template(id).is_some(),
            ObjectRef::Assembly { id } => scene.mechanics.assemblies.iter().any(|a| a.id == *id),
            ObjectRef::Entity { id } => scene.entities.iter().any(|e| e.id == *id),
        };
        if !known || d.source(&o.source).is_none() {
            return Err(invalid(
                "Object sources name a known mechanics template, assembly or entity and a known source",
            ));
        }
    }
    let mut entities = BTreeSet::new();
    let known: BTreeSet<&str> = scene.entities.iter().map(|e| e.id.as_str()).collect();
    for l in &d.loadouts {
        let ok = entities.insert(l.entity.as_str())
            && known.contains(l.entity.as_str())
            && l.slots.len() <= MAX_SLOTS
            && l.slots
                .iter()
                .all(|(k, v)| label(k) && d.source(v).is_some());
        if !ok {
            return Err(invalid(format!(
                "Loadout {}: one per known entity, <=16 label slots with known sources",
                l.entity
            )));
        }
    }
    Ok(())
}
fn colour(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v))
}

/// The program with patches applied in order. Fails on a missing path, a
/// wrong type or a result that does not parse as a program.
pub fn apply(program: &Program, patches: &[&Patch]) -> Result<Program> {
    if patches.is_empty() {
        return Ok(program.clone());
    }
    let mut v = serde_json::to_value(program).map_err(|e| invalid(e.to_string()))?;
    for p in patches {
        for op in &p.ops {
            let pointer = match &op.stage {
                Some(stage) => {
                    let i = program
                        .stage(stage)
                        .ok_or_else(|| invalid(format!("Patch {}: unknown stage {stage}", p.id)))?;
                    format!("/stages/{i}{}", op.path)
                }
                None => op.path.clone(),
            };
            let bad = || invalid(format!("Patch {}: cannot {:?} at {pointer}", p.id, op.op));
            match op.op {
                PatchKind::Set => {
                    // Setting a missing leaf of an existing object adds it.
                    let (parent, leaf) = pointer.rsplit_once('/').ok_or_else(bad)?;
                    let target = if parent.is_empty() {
                        Some(&mut v)
                    } else {
                        v.pointer_mut(parent)
                    };
                    match target.ok_or_else(bad)? {
                        serde_json::Value::Object(o) => {
                            o.insert(leaf.to_string(), op.value.clone());
                        }
                        serde_json::Value::Array(a) => {
                            let i: usize = leaf.parse().map_err(|_| bad())?;
                            *a.get_mut(i).ok_or_else(bad)? = op.value.clone();
                        }
                        _ => return Err(bad()),
                    }
                }
                PatchKind::Add | PatchKind::Multiply => {
                    let factor = op.value.as_f64().ok_or_else(bad)?;
                    let target = v.pointer_mut(&pointer).ok_or_else(bad)?;
                    *target = match (op.op, &*target) {
                        (PatchKind::Add, serde_json::Value::Number(n)) => {
                            number(n.as_f64().ok_or_else(bad)? + factor)
                        }
                        (PatchKind::Multiply, serde_json::Value::Number(n)) => {
                            number(n.as_f64().ok_or_else(bad)? * factor)
                        }
                        // A value expression: wrap it.
                        (PatchKind::Multiply, serde_json::Value::Object(o))
                            if o.contains_key("kind") =>
                        {
                            serde_json::json!({"kind": "product", "terms": [target.clone(), {"kind": "literal", "value": factor}]})
                        }
                        (PatchKind::Add, serde_json::Value::Object(o))
                            if o.contains_key("kind") =>
                        {
                            serde_json::json!({"kind": "sum", "terms": [target.clone(), {"kind": "literal", "value": factor}]})
                        }
                        _ => return Err(bad()),
                    };
                }
                PatchKind::Append => {
                    let target = v.pointer_mut(&pointer).ok_or_else(bad)?;
                    target
                        .as_array_mut()
                        .ok_or_else(bad)?
                        .push(op.value.clone());
                }
            }
        }
    }
    let out: Program = serde_json::from_value(v)
        .map_err(|e| invalid(format!("Patched program {}: {e}", program.id)))?;
    if out.id != program.id {
        return Err(invalid(format!(
            "Patched program {}: patches keep the ID",
            program.id
        )));
    }
    Ok(out)
}
fn number(v: f64) -> serde_json::Value {
    // Keep integers integral so tick and count fields still parse.
    if v.fract() == 0. && v.abs() < 9e15 {
        serde_json::json!(v as i64)
    } else {
        serde_json::json!(v)
    }
}

/// Effects referring to statuses must name known ones.
pub(super) fn validate_effect(effect: &Effect, scene: &Scene) -> Result<()> {
    if let Effect::Give { item, count } = effect
        && (!scene.programs.items.iter().any(|i| i.id == *item)
            || !(1..=super::items::MAX_STACK).contains(count))
    {
        return Err(invalid(format!(
            "Give effect {item}: an item of the document, count1..9999"
        )));
    }
    if let Effect::Build { structure } = effect
        && !scene.programs.structures.iter().any(|s| s.id == *structure)
    {
        return Err(invalid(format!(
            "Build effect {structure}: a structure of the document"
        )));
    }
    if let Effect::Field { field, ticks } = effect
        && (!scene.programs.fields.iter().any(|f| f.id == *field)
            || ticks.is_some_and(|t| !(1..=3_600_000).contains(&t)))
    {
        return Err(invalid(format!(
            "Field effect {field}: a field of the document, ticks1..3600000"
        )));
    }
    if let Effect::Status { status, .. } = effect
        && scene.programs.status(status).is_none()
    {
        return Err(invalid(format!("Unknown status {status}")));
    }
    Ok(())
}
