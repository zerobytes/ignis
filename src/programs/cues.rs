//! Cues (version 13): presentation bound to program events. When an event
//! matches a cue, the engine plays the cue's particle source where it
//! happened, starts its sound on the nearest actor, and reports the
//! animation label for clients to drive. Cues are cosmetic: they never
//! change the simulation.
use super::{Document, EventKind, label};
use crate::model::{Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CUES: usize = 64;
/// Cue particles the host draws at once (the newest); the replicated cue log
/// keeps more for clients.
pub const MAX_LIVE: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub id: String,
    pub on: CueOn,
    #[serde(default)]
    pub at: CueAt,
    /// A particle source of the scene, played once from the event's tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particles: Option<String>,
    /// Size factor of the particles (0.05..20).
    #[serde(default = "one")]
    pub scale: f32,
    /// A sound of the scene's avatar audio, voiced by the event's actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// A label for clients (an animation clip, a camera shake, a HUD flash).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
}
fn one() -> f32 {
    1.
}

/// Host and replica supply their own event position and select live cues.
/// The same event identity determines the particle seed and emission clock.
pub(crate) fn particle_placement(
    source: Option<&str>,
    scale: f32,
    sequence: u64,
    tick: u64,
    position: [f32; 3],
) -> Option<crate::particles::Placement> {
    let source = source?;
    let position = crate::world_space::Position::normalize(crate::world_space::Coordinates {
        cell: [0; 3],
        offset: position.map(f64::from),
    })
    .ok()?;
    let mut placement =
        crate::particles::Placement::new(format!("cue_{sequence}"), source.to_owned(), position);
    placement.seed = sequence as u32;
    placement.scale = scale;
    placement.start_tick = tick;
    Some(placement)
}

/// Which events: the kind, and optionally the program, stage, status and
/// reason they must carry.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CueOn {
    pub event: EventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
impl CueOn {
    pub fn matches(&self, e: &super::Event) -> bool {
        e.kind == self.event
            && self.program.as_ref().is_none_or(|p| *p == e.program)
            && self
                .stage
                .as_ref()
                .is_none_or(|s| e.stage.as_ref() == Some(s))
            && self
                .status
                .as_ref()
                .is_none_or(|s| e.status.as_ref() == Some(s))
            && self
                .reason
                .as_ref()
                .is_none_or(|r| e.reason.as_ref() == Some(r))
    }
}

/// Where a cue plays.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CueAt {
    /// The event's point, else its actor.
    #[default]
    Point,
    /// The event's actor.
    Actor,
    /// Each of the event's targets (at most 8).
    Targets,
}

pub(super) fn uses(d: &Document) -> bool {
    !d.cues.is_empty()
}

pub(super) fn validate(d: &Document, scene: &Scene) -> Result<()> {
    if d.cues.len() > MAX_CUES {
        return Err(invalid("Programs: cues<=64"));
    }
    for (i, c) in d.cues.iter().enumerate() {
        let ok = label(&c.id)
            && !d.cues[..i].iter().any(|x| x.id == c.id)
            && c.on.program.as_ref().is_none_or(|p| d.program(p).is_some())
            && c.on.status.as_ref().is_none_or(|s| d.status(s).is_some())
            && [&c.on.stage, &c.on.reason]
                .iter()
                .all(|x| x.as_ref().is_none_or(|v| !v.is_empty() && v.len() <= 120))
            && c.particles
                .as_ref()
                .is_none_or(|p| scene.particles.sources.iter().any(|s| s.id == *p))
            && c.scale.is_finite()
            && (0.05..=20.).contains(&c.scale)
            && c.sound
                .as_ref()
                .is_none_or(|s| scene.avatar_audio.sounds.iter().any(|x| x.id == *s))
            && c.animation.as_ref().is_none_or(|a| label(a))
            && (c.particles.is_some() || c.sound.is_some() || c.animation.is_some());
        if !ok {
            return Err(invalid(format!(
                "Cue {}: unique label, known program and status, a particle source and a sound of the scene, scale0.05..20, a label animation, at least one of particles, sound or animation",
                c.id
            )));
        }
    }
    Ok(())
}
