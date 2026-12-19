use crate::physics::Input;
use serde::{Deserialize, Serialize};
use std::fmt;
use subtle::ConstantTimeEq;
/// Version 10 adds the earthwork feed stream. Version 11 sends positions in
/// centimetres and full frames compressed (stream kind 3). Version 12 sends
/// host messages as CBOR and the owner's HUD and locomotion only on change.
/// Version 13 adds the rigid poses of free aerodynamic bodies to frames.
/// Version 14 adds loose earthwork grains to frames. Version 15 adds actor
/// factions. Version 16 adds the live wind emitters. Version 17 adds the
/// tick a client was showing to its program operations (lag compensation).
/// Version 18 replicates authoritative world wind changes.
/// Version 19 binds character selection to an authenticated account.
pub const VERSION: u16 = 19;
pub const OPERATIONS: usize = 16;
pub const RESULTS: usize = 64;
pub const INPUT_TTL_MS: u64 = 250;
pub const RESUME_MS: u64 = 10_000;
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret([u8; 32]);
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}
impl Secret {
    pub(crate) fn new() -> crate::model::Result<Self> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes)
            .map_err(|_| crate::model::invalid("Session entropy unavailable"))?;
        Ok(Self(bytes))
    }
    pub(crate) fn matches(&self, other: &Self) -> bool {
        bool::from(self.0.ct_eq(&other.0))
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub actor: u64,
    pub life: u64,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Movement {
    pub sequence: u64,
    pub life: u64,
    pub input: Input,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Intent {
    /// Press (or release) a program control slot of the session's actor. The host resolves it as a local `use` would, aimed at
    /// `target` or `point` when given.
    Program {
        slot: u8,
        #[serde(default)]
        release: bool,
        #[serde(default)]
        target: Option<Target>,
        #[serde(default)]
        point: Option<[f32; 3]>,
        /// Protocol 8: aim inputs for the program's aim sources. A direction
        /// the game gives, the client's view and its pointer ray.
        #[serde(default)]
        direction: Option<[f32; 3]>,
        #[serde(default)]
        view: Option<crate::programs::aim::Ray>,
        #[serde(default)]
        pointer: Option<crate::programs::aim::Ray>,
        /// Protocol 8: update the aim of the slot's live execution instead of
        /// pressing it (a beam steered by the camera).
        #[serde(default)]
        steer: bool,
        /// Protocol 17: the host tick the client was drawing when the player
        /// pressed (lag compensation rewinds the actors its rays hit).
        #[serde(default)]
        seen: Option<u64>,
    },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub id: u64,
    pub life: u64,
    pub intent: Intent,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Status {
    Received,
    Queued,
    Rejected {
        reason: Rejection,
    },
    /// A program operation entered the host's programs queue; its outcome
    /// shows in the owner's program HUD and events.
    Accepted,
}
impl Status {
    pub fn terminal(&self) -> bool {
        matches!(self, Self::Rejected { .. } | Self::Accepted)
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    UnknownSession,
    OldConnection,
    StaleLife,
    Sequence,
    Capacity,
    ExpiredResult,
    Target,
    InvalidOperation,
    Unavailable,
    SlowConsumer,
    WorldChanged,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OperationResult {
    pub id: u64,
    pub tick: u64,
    pub status: Status,
}
fn alive_default() -> bool {
    true
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Welcome {
    pub version: u16,
    pub world: u64,
    pub session: u64,
    pub connection: u64,
    pub actor: Target,
    pub secret: Secret,
    pub last_operation: u64,
    pub results: Vec<OperationResult>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnerView {
    pub actor: Target,
    pub tick: u64,
    pub input_ack: u64,
    pub position: [f32; 3],
    #[serde(default = "alive_default")]
    pub alive: bool,
    /// The program HUD of the owned actor (bars, slots, cooldowns, charges,
    /// statuses, inventory) in scenes with programs. Protocol 12: only when it
    /// changed since the last one sent on this connection (and so for
    /// `locomotion`); absent, the client keeps the one it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub programs: Option<serde_json::Value>,
    /// Protocol 9: the owned actor's walk, sneak and run speeds, so the client
    /// can draw it ahead of the snapshots along its own held input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locomotion: Option<crate::model::Locomotion>,
}

/// Protocol 12: the owner's HUD travels with its time fields as absolute
/// ticks, so it only changes when something really happens. `tick` keys equal
/// to the view's tick become 0, and `cooldown_left` and `left` become the tick
/// they end at.
pub fn hud_to_wire(value: &mut serde_json::Value, tick: u64) {
    hud_walk(value, &|key, v| match key {
        "tick" if v == tick => 0,
        "cooldown_left" | "left" if v > 0 => v.saturating_add(tick),
        _ => v,
    });
}
/// Undoes `hud_to_wire` for the client's current owner tick.
pub fn hud_from_wire(value: &mut serde_json::Value, tick: u64) {
    hud_walk(value, &|key, v| match key {
        "tick" if v == 0 => tick,
        "cooldown_left" | "left" if v > 0 => v.saturating_sub(tick),
        _ => v,
    });
}
fn hud_walk(value: &mut serde_json::Value, f: &dyn Fn(&str, u64) -> u64) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                if let Some(n) = v.as_u64() {
                    *v = f(key, n).into();
                } else {
                    hud_walk(v, f);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for v in items {
                hud_walk(v, f);
            }
        }
        _ => {}
    }
}
