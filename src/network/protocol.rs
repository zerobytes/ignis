use crate::physics::Input;
use serde::{Deserialize, Serialize};
use std::fmt;
use subtle::ConstantTimeEq;
/// Version 10 adds the earthwork feed stream. Version 11 sends positions in
/// centimetres and full frames compressed (stream kind 3).
pub const VERSION: u16 = 11;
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
    /// statuses, inventory) in scenes with programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub programs: Option<serde_json::Value>,
    /// Protocol 9: the owned actor's walk, sneak and run speeds, so the client
    /// can draw it ahead of the snapshots along its own held input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locomotion: Option<crate::model::Locomotion>,
}
