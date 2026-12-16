//! Explicit public visual package. Never serialize the administrative Scene here.
use crate::{
    engine::Engine,
    meshes::Document,
    model::{Camera, Light, Result, invalid},
};
use serde::{Deserialize, Serialize};
/// Version 18 adds the earthwork document; 19 the world wind field; 20 the
/// collision meshes, which clients predict their own movement on.
/// Version 22 adds cosmetic atmospheric sources, never a grid per tick.
pub const VERSION: u16 = 22;
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    pub version: u16,
    pub world: u64,
    pub camera: Camera,
    pub light: Light,
    pub meshes: Document,
    pub particles: std::sync::Arc<crate::particles::Document>,
    pub distant_meshes: std::sync::Arc<Vec<crate::distant::Pack>>,
    pub consumed: Vec<String>,
    /// Version 17: the sounds cues voice, and how each program cue looks.
    #[serde(default)]
    pub audio: crate::npc_presentation::Audio,
    #[serde(default)]
    pub cues: Vec<CueLook>,
    /// The earthwork document the host's ground started from; changes
    /// follow as earthwork feed messages.
    #[serde(default, skip_serializing_if = "crate::earthwork::document_empty")]
    pub earthwork: std::sync::Arc<crate::earthwork::Document>,
    /// Version 19: the world wind. Small and deterministic, so clients
    /// evaluate it on the replicated clock instead of receiving samples.
    #[serde(default, skip_serializing_if = "crate::wind::Field::is_calm")]
    pub wind: crate::wind::Field,
    #[serde(default, skip_serializing_if = "crate::mist::empty")]
    pub mist: std::sync::Arc<crate::mist::Document>,
    /// Version 20: the mesh instances that are physical surfaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collision_meshes: Vec<String>,
    /// Version 21: the scene's faction relations; with each replicated
    /// actor's faction a client tells allies from hostiles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faction_relations: Vec<crate::targeting::Relation>,
}
/// A program cue as clients play it: particles, sound and label.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CueLook {
    pub particles: Option<String>,
    pub scale: f32,
    /// Index in `audio.sounds`.
    pub sound: Option<u8>,
    pub animation: Option<String>,
}
impl Content {
    pub fn capture(engine: &Engine, world: u64) -> Self {
        Self {
            version: VERSION,
            world,
            camera: engine.scene.camera.clone(),
            light: engine.scene.light.clone(),
            meshes: engine.scene.meshes.clone(),
            particles: engine.scene.particles.clone(),
            distant_meshes: engine.scene.distant_meshes.clone(),
            consumed: engine
                .scene
                .plants
                .connections
                .iter()
                .map(|c| c.child_instance.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect(),
            audio: engine.scene.avatar_audio.clone(),
            cues: engine.simulation.cue_looks(),
            earthwork: engine.simulation.earthwork.document.clone(),
            wind: engine.scene.wind.field.clone(),
            mist: engine.scene.mist.clone(),
            collision_meshes: engine.scene.collision_meshes.clone(),
            faction_relations: engine.scene.faction_relations.clone(),
        }
    }
    /// How an actor of faction `from` regards one of faction `to`; neutral
    /// when either has none.
    pub fn attitude(&self, from: &str, to: &str) -> crate::targeting::Attitude {
        if from.is_empty() || to.is_empty() {
            return crate::targeting::Attitude::Neutral;
        }
        crate::targeting::relation_attitude(&self.faction_relations, from, to)
    }
    pub fn validate(&self, world: u64) -> Result<()> {
        if self.version != VERSION || self.world != world || world == 0 {
            return Err(invalid("Visual content version/world mismatch"));
        }
        self.camera.validate()?;
        if self.faction_relations.len() > crate::targeting::MAX_RELATIONS {
            return Err(invalid("Visual content: at most 64 faction relations"));
        }
        self.light.validate()?;
        self.wind.validate()?;
        self.mist.validate()?;
        self.meshes.validate()?;
        self.particles.validate()?;
        if !self.earthwork.is_empty() {
            self.earthwork.validate(crate::model::SCENE_VERSION)?;
        }
        crate::distant::validate(&self.distant_meshes, &self.meshes)?;
        if self.audio.sounds.len() > 16
            || self.audio.sounds.iter().map(|s| s.samples.len()).sum::<usize>()
                > crate::npc_presentation::RATE as usize * 20
            || self.cues.len() > crate::programs::cues::MAX_CUES
            || self.cues.iter().any(|c| {
                !(c.scale.is_finite() && (0.05..=20.).contains(&c.scale))
                    || c.sound.is_some_and(|s| s as usize >= self.audio.sounds.len())
                    || c.particles.as_ref().is_some_and(|p| !self.particles.sources.iter().any(|s| s.id == *p))
                    || c.animation.as_ref().is_some_and(|a| a.len() > 64)
            })
        {
            return Err(invalid("Invalid cue looks or audio"));
        }
        let mut surfaces = std::collections::BTreeSet::new();
        for id in &self.collision_meshes {
            let static_instance = self.meshes.instances.iter().find(|i| i.id == *id).is_some_and(|i| {
                i.attachment.is_none()
                    && i.playback.is_none()
                    && self.meshes.assets.iter().any(|a| a.id == i.asset && a.rig.is_none())
            });
            if !surfaces.insert(id) || !static_instance {
                return Err(invalid("Invalid collision mesh in visual content"));
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for id in &self.consumed {
            if !ids.insert(id) || !self.meshes.instances.iter().any(|i| i.id == *id) {
                return Err(invalid("Invalid visual mesh mask"));
            }
        }
        Ok(())
    }
    /// Backend-only serialization: never call from the world's mutation section.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate(self.world)?;
        let bytes = serde_json::to_vec(self).map_err(|e| invalid(e.to_string()))?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid("Visual content exceeds8MiB"));
        }
        Ok(bytes)
    }
    pub fn decode(world: u64, bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(invalid("Visual content exceeds8MiB"));
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
        value.validate(world)?;
        Ok(value)
    }
}
