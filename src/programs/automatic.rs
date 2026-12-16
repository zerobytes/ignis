//! Programs that run by themselves (version 5): passives, reactions with a
//! chance, marks that reveal a status holder, and data listeners that turn a
//! signal into a program run.
use super::*;
use crate::influence::Polarity;

/// Reaction activations started per tick in the whole scene; the rest are
/// dropped and counted.
pub const MAX_REACTIONS_PER_TICK: usize = 32;
pub const MAX_LISTENERS: usize = 64;
/// Automatic links allowed in a row: a reaction (1) may answer what another
/// reaction did (2); nothing answers that.
pub const MAX_CHAIN: u8 = 2;

/// What a `reaction` program answers to. The holder is the actor that has the
/// program in its loadout.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReactionOn {
    /// Influence the holder received (damage by default). Its target is the
    /// instigator.
    Received {
        #[serde(default = "subtract")]
        polarity: Polarity,
        /// Any of these natures (prefix match: `fogo` covers `fogo.brasa`); any when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        natures: Vec<String>,
        /// Applied units summed over the matching components.
        #[serde(default = "one_i64")]
        min_amount: i64,
    },
    /// Influence the holder instigated (an on-hit proc). Its target is the one hit.
    Dealt {
        #[serde(default = "subtract")]
        polarity: Polarity,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        natures: Vec<String>,
        #[serde(default = "one_i64")]
        min_amount: i64,
    },
    /// A status applied to the holder (`role: target`) or by it (`instigator`);
    /// the target is the other party.
    Status {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
        #[serde(default)]
        role: StatusRole,
    },
    /// The holder's centre entered a mechanics medium carrying one of `tags`
    /// (any when empty).
    EnteredMedium {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    LeftMedium {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    /// Version 7: one of the holder's influence bars reached zero (posture
    /// broken); any bar when absent. Its target is whoever caused it.
    BarZeroed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bar: Option<String>,
    },
    /// Version 24: the holder killed an actor (the last hit). Its target is
    /// the one that died.
    Killed {
        /// Only victims the holder sees with this attitude; any when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relation: Option<crate::targeting::Attitude>,
    },
    /// Version 24: the holder died. Its target is the killer; the program
    /// runs from the body (a death curse, an explosion).
    Died {},
}
fn subtract() -> Polarity {
    Polarity::Subtract
}
fn one_i64() -> i64 {
    1
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StatusRole {
    #[default]
    Target,
    Instigator,
}

/// The reaction of a `reaction` program.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Reaction {
    pub on: ReactionOn,
    /// Probability per matching event, 0..1 (a proc). Rolled from the tick,
    /// holder, program and event, so replays roll the same.
    #[serde(default = "one")]
    pub chance: f64,
}

/// A status that reveals its holder: whoever it is shared with sees it as
/// confirmed evidence labelled `mark`, never as omniscience.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    #[serde(default)]
    pub share: MarkShare,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MarkShare {
    /// Only whoever applied it.
    #[default]
    Instigator,
    /// The instigator and everyone allied to it.
    Allies,
}

/// Game data: "signal X → program Y". Any execution's `signal` effect named
/// `signal` starts `program` for the chosen actor on the next tick, granted or
/// not (the listener is the authority).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DataListener {
    pub id: String,
    pub signal: String,
    /// Only signals from this program (any when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_program: Option<String>,
    pub program: String,
    #[serde(default)]
    pub actor: ListenerActor,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ListenerActor {
    /// The actor whose execution sent the signal.
    #[default]
    Emitter,
    /// The first target of the signal's delivery.
    Target,
    Entity {
        id: String,
    },
}

/// A deterministic roll in 0..1 from the given parts (splitmix64 over FNV-1a).
pub fn roll(parts: &[&str], tick: u64) -> f64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.bytes().chain([0xff]) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    let mut z = h ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Whether a nature matches a filter entry (equal, or under it).
pub fn nature_matches(filter: &[String], natures: &[String]) -> bool {
    filter.is_empty()
        || natures.iter().any(|n| {
            filter.iter().any(|f| {
                n == f
                    || n.strip_prefix(f.as_str())
                        .is_some_and(|r| r.starts_with('.'))
            })
        })
}

pub fn uses(d: &Document) -> bool {
    !d.listeners.is_empty()
        || d.statuses.iter().any(|s| s.mark.is_some())
        || d.programs.iter().any(|p| {
            p.reaction.is_some()
                || matches!(
                    p.activation,
                    Activation::Passive { .. } | Activation::Reaction
                )
                || p.decision
                    .as_ref()
                    .is_some_and(|d| d.evidence == Evidence::Mark)
                || p.stages.iter().any(|s| match &s.select {
                    Selector::Query { filter, .. } => filter.status.is_some(),
                    _ => false,
                })
        })
}

pub fn validate(d: &Document) -> Result<()> {
    for p in &d.programs {
        let reaction = matches!(p.activation, Activation::Reaction);
        let ok = reaction == p.reaction.is_some()
            && p.reaction.as_ref().is_none_or(|r| {
                r.chance.is_finite()
                    && (0. ..=1.).contains(&r.chance)
                    && match &r.on {
                        ReactionOn::Received {
                            natures,
                            min_amount,
                            ..
                        }
                        | ReactionOn::Dealt {
                            natures,
                            min_amount,
                            ..
                        } => natures.len() <= 16 && (0..=1_000_000_000).contains(min_amount),
                        ReactionOn::Status { status, tags, .. } => {
                            status.as_ref().is_none_or(|s| d.status(s).is_some())
                                && tags.len() <= 16
                        }
                        ReactionOn::EnteredMedium { tags } | ReactionOn::LeftMedium { tags } => {
                            tags.len() <= 16
                        }
                        ReactionOn::BarZeroed { bar } => bar.as_ref().is_none_or(|b| label(b)),
                        ReactionOn::Killed { .. } | ReactionOn::Died {} => true,
                    }
            });
        if !ok {
            return Err(invalid(format!(
                "Program {}: `reaction` is required by, and only allowed with, the reaction activation; chance 0..1; known status; at most 16 natures or tags",
                p.id
            )));
        }
    }
    if d.listeners.len() > MAX_LISTENERS {
        return Err(invalid("At most 64 listeners"));
    }
    let mut ids = std::collections::BTreeSet::new();
    for l in &d.listeners {
        let actor_ok = match &l.actor {
            ListenerActor::Entity { id } => !id.is_empty(),
            _ => true,
        };
        if !ids.insert(l.id.as_str())
            || !label(&l.id)
            || !label(&l.signal)
            || d.program(&l.program).is_none()
            || l.from_program
                .as_ref()
                .is_some_and(|p| d.program(p).is_none())
            || !actor_ok
        {
            return Err(invalid(format!(
                "Listener {}: unique label ID, label signal, known programs",
                l.id
            )));
        }
    }
    Ok(())
}
