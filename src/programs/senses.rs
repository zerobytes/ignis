//! Programs version 3: what programs say to perception and to deciders.
//!
//! Stimuli (sound and sight) that stages, effects and statuses emit; the
//! decision sheet fields AI reads (roles, expected outcomes, evidence it needs
//! to pick a target); movement during charge and channel; interruption;
//! perception modifiers carried by statuses; player control slots; and where
//! an activation's aim came from. Sensors and NPC policies consume these in
//! the migration (docs/design/abilities-work-queue.md, item 7).
use super::{Document, Effect, label};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CONTROL_SLOTS: usize = 10;
pub const MAX_CONTROLS: usize = 64;
/// Stimuli one source may emit per tick, as ability noises.
pub const STIMULI_PER_SOURCE: u8 = 16;
/// Stimuli kept for sensors and inspection.
pub const STIMULI_KEPT: usize = 1024;

fn bounded(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

/// A perceptible emission. Sound is anonymous: listeners learn a point, not
/// who made it. Sight needs a line of view to the point; `reveals` lets an
/// observer that sees it learn the emitter (a muzzle flash), else only the point.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Stimulus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<Sound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sight: Option<Sight>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sound {
    /// Audible radius, metres (0.1..100, like ability noises).
    pub radius: f32,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sight {
    /// Radius within which it draws a look, metres (0.1..200).
    pub radius: f32,
    /// How long it stays visible, ticks (1..600).
    pub ticks: u32,
    #[serde(default)]
    pub reveals: bool,
}
impl Stimulus {
    pub fn validate(&self) -> Result<()> {
        let sound = self.sound.is_none_or(|s| bounded(s.radius, 0.1, 100.));
        let sight = self
            .sight
            .is_none_or(|s| bounded(s.radius, 0.1, 200.) && (1..=600).contains(&s.ticks));
        if (self.sound.is_none() && self.sight.is_none()) || !sound || !sight {
            return Err(invalid(
                "Stimulus: sound {radius 0.1..100} and/or sight {radius 0.1..200, ticks 1..600}",
            ));
        }
        Ok(())
    }
}

/// Knowledge an automatic decider needs before acting on a target. Players
/// aim freely; NPC policies apply it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// A confirmed sighting this tick (the flat abilities' rule).
    #[default]
    VisionCurrent,
    /// A remembered sighting: a point, never a hidden position now.
    Memory,
    /// A heard point.
    Sound,
    /// A radio report.
    Report,
    /// Only the caster itself.
    SelfOnly,
    /// A target revealed by a mark status (version 5).
    Mark,
}

/// What a program is for, as the game declares it; deciders score with it and
/// never infer hidden effects.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// `offense`, `heal`, `control`, `mobility`, `defense`, `utility` or game labels.
    #[serde(default)]
    pub roles: Vec<String>,
    /// Declared outcomes (`dano_fogo`, `atordoa`…), labels.
    #[serde(default)]
    pub expects: Vec<String>,
    #[serde(default)]
    pub evidence: Evidence,
}
impl Decision {
    fn validate(&self) -> Result<()> {
        if self.roles.len() > 8
            || self.expects.len() > 8
            || !self.roles.iter().chain(&self.expects).all(|l| label(l))
        {
            return Err(invalid("Decision: roles<=8 and expects<=8 labels"));
        }
        Ok(())
    }
}

/// Movement while charging or channelling.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CastMovement {
    #[default]
    Free,
    /// Moving faster than this (m/s, horizontal) cancels.
    Interrupt { speed_tolerance: f32 },
    /// The caster cannot move.
    Lock,
}
impl CastMovement {
    pub fn is_free(&self) -> bool {
        *self == Self::Free
    }
}

/// Multipliers a status puts on its carrier's perception (1 = unchanged, 0..10).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Perception {
    /// Distance at which others can see the carrier (invisibility < 1).
    #[serde(default = "one")]
    pub seen_range: f32,
    /// Speed at which others confirm the carrier (camouflage < 1).
    #[serde(default = "one")]
    pub recognition: f32,
    /// The carrier's own vision range (blindness 0).
    #[serde(default = "one")]
    pub sight_range: f32,
    /// The carrier's own hearing range (deafness 0).
    #[serde(default = "one")]
    pub hearing_range: f32,
    /// Radius of sounds the carrier emits, steps and stimuli (stealth < 1).
    #[serde(default = "one")]
    pub sound_emitted: f32,
}
fn one() -> f32 {
    1.
}
impl Default for Perception {
    fn default() -> Self {
        Self {
            seen_range: 1.,
            recognition: 1.,
            sight_range: 1.,
            hearing_range: 1.,
            sound_emitted: 1.,
        }
    }
}
impl Perception {
    pub fn validate(&self) -> Result<()> {
        let ok = [
            self.seen_range,
            self.recognition,
            self.sight_range,
            self.hearing_range,
            self.sound_emitted,
        ]
        .iter()
        .all(|v| bounded(*v, 0., 10.));
        if !ok {
            return Err(invalid("Perception multipliers are 0..10"));
        }
        Ok(())
    }
    pub fn combine(self, o: Self) -> Self {
        Self {
            seen_range: self.seen_range * o.seen_range,
            recognition: self.recognition * o.recognition,
            sight_range: self.sight_range * o.sight_range,
            hearing_range: self.hearing_range * o.hearing_range,
            sound_emitted: self.sound_emitted * o.sound_emitted,
        }
    }
}

/// Player control slots of an entity: slot 1 is the first program.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Controls {
    pub entity: String,
    pub slots: Vec<String>,
}

/// Where an activation's aim came from. Recorded on the execution and its
/// `activated` event; an NPC policy uses it to require the evidence it froze.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AimSource {
    pub kind: AimKind,
    /// The observed actor, for vision and memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Tick of the observation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<u64>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AimKind {
    /// The player's cursor or camera.
    Cursor,
    /// The editor or player selection.
    Selection,
    Vision,
    Memory,
    Sound,
    Report,
    /// An MCP client or a game rule.
    Script,
    /// A passive starting by itself (version 5).
    Passive,
    /// A reaction; `actor` is the other party.
    Reaction,
    /// A data listener; `actor` is the signal's emitter.
    Listener,
}

/// Screen position of a player's aim.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub x: f32,
    pub y: f32,
    pub width: u32,
    pub height: u32,
}

/// Uses version-3 pieces.
pub fn uses(d: &Document) -> bool {
    !d.controls.is_empty()
        || d.statuses
            .iter()
            .any(|s| s.perception.is_some() || s.stimulus.is_some())
        || d.programs.iter().any(|p| {
            p.decision.is_some()
                || !p.cast_movement.is_free()
                || !p.interruptible
                || p.stages.iter().any(|s| {
                    s.stimulus.is_some()
                        || s.effects.iter().any(|e| {
                            matches!(e, Effect::Stimulus { .. } | Effect::Interrupt { .. })
                        })
                })
        })
}

pub fn validate(d: &Document, scene: &crate::model::Scene) -> Result<()> {
    if d.controls.len() > MAX_CONTROLS {
        return Err(invalid("At most 64 control entries"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for c in &d.controls {
        if !seen.insert(c.entity.as_str())
            || !(scene.entities.iter().any(|e| e.id == c.entity)
                || scene.npc_templates.iter().any(|t| t.id == c.entity))
            || c.slots.is_empty()
            || c.slots.len() > MAX_CONTROL_SLOTS
            || c.slots.iter().any(|p| d.program(p).is_none())
        {
            return Err(invalid(format!(
                "Controls {}: one per known entity, 1..10 known programs",
                c.entity
            )));
        }
    }
    for s in &d.statuses {
        if let Some(p) = &s.perception {
            p.validate()?;
        }
        if let Some(x) = &s.stimulus {
            x.validate()?;
        }
    }
    for p in &d.programs {
        if let Some(x) = &p.decision {
            x.validate()?;
        }
        if let CastMovement::Interrupt { speed_tolerance } = p.cast_movement
            && !bounded(speed_tolerance, 0., 50.)
        {
            return Err(invalid(format!(
                "Program {}: cast speed_tolerance 0..50 m/s",
                p.id
            )));
        }
        for s in &p.stages {
            if let Some(x) = &s.stimulus {
                x.validate()?;
            }
        }
    }
    Ok(())
}
