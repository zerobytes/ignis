//! Live cues (version 13): program events turned into particles, sounds and
//! animation labels, plus the HUD view of an actor. Cosmetic only.
use super::*;
use crate::programs::cues::{CueAt, MAX_LIVE};

/// Cue records kept for clients: enough for hundreds of players casting at
/// once. Each client is sent the ones near it (network relevance).
pub(crate) const LOG: usize = 2048;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct CuePlayed {
    pub sequence: u64,
    /// Index in the document's cues.
    pub cue: usize,
    pub tick: u64,
    pub actor: String,
    pub position: [f32; 3],
    /// Particles play until this tick.
    pub until: u64,
    /// The program event it answered.
    pub event: u64,
}

impl Simulation {
    /// Match the events since the last call against the cues.
    pub(super) fn step_cues(&mut self) {
        let d = self.programs.document.clone();
        if d.cues.is_empty() {
            return;
        }
        let tick = self.tick;
        let after = self.programs.cue_cursor;
        let events: Vec<pg::Event> = self
            .programs
            .events
            .iter()
            .filter(|e| e.sequence > after)
            .cloned()
            .collect();
        if let Some(last) = events.last() {
            self.programs.cue_cursor = last.sequence;
        }
        for e in &events {
            for (ci, c) in d.cues.iter().enumerate() {
                if !c.on.matches(e) {
                    continue;
                }
                let actor_at = self.entity_position(&e.actor);
                let places: Vec<(String, Vec3)> = match c.at {
                    CueAt::Point => e
                        .point
                        .map(Vec3::from)
                        .or(actor_at)
                        .map(|p| vec![(e.actor.clone(), p)])
                        .unwrap_or_default(),
                    CueAt::Actor => actor_at
                        .map(|p| vec![(e.actor.clone(), p)])
                        .unwrap_or_default(),
                    CueAt::Targets => e
                        .targets
                        .iter()
                        .take(8)
                        .filter_map(|t| self.entity_position(t).map(|p| (t.clone(), p)))
                        .collect(),
                };
                for (actor, at) in places {
                    self.play_cue(ci, e, actor, at);
                }
            }
        }
        // Particles that finished leave the drawn set.
        let live = |c: &CuePlayed| tick < c.until;
        let before = self.programs.cues_playing;
        self.programs.cues_playing = self.programs.cue_log.iter().filter(|c| live(c)).count();
        if self.programs.cues_playing != before
            || self.programs.cue_particles.is_none() && before > 0
        {
            self.programs.cue_particles_dirty = true;
        }
        if self.programs.cue_particles_dirty {
            self.rebuild_cue_particles();
        }
    }

    fn play_cue(&mut self, ci: usize, e: &pg::Event, actor: String, at: Vec3) {
        let d = self.programs.document.clone();
        let c = &d.cues[ci];
        let tick = self.tick;
        let start = e.tick.min(tick);
        let mut until = start;
        if let Some(src) = c
            .particles
            .as_ref()
            .and_then(|p| self.scene.particles.sources.iter().find(|s| s.id == *p))
        {
            let life = src
                .emitters
                .iter()
                .map(|m| u64::from(m.delay_ticks) + u64::from(m.lifetime_ticks[1]))
                .max()
                .unwrap_or(0);
            until = start + u64::from(src.duration_ticks) + life;
        }
        if let Some(sound) = c.sound.as_ref().and_then(|s| {
            self.definitions()
                .avatar_audio
                .sounds
                .iter()
                .position(|x| x.id == *s)
        }) && let Some((instance, life)) = self.reference_for_presentation(&actor)
        {
            if self.presentation.voices.len() < crate::npc_presentation::VOICES {
                self.presentation
                    .voices
                    .push(crate::npc_presentation::Voice {
                        instance,
                        life,
                        sound: sound as u8,
                        started: start,
                        position: at.to_array(),
                    });
            } else {
                self.presentation.dropped_voices += 1;
            }
        }
        self.programs.cue_sequence += 1;
        let played = CuePlayed {
            sequence: self.programs.cue_sequence,
            cue: ci,
            tick: start,
            actor,
            position: at.to_array(),
            until,
            event: e.sequence,
        };
        if until > tick {
            self.programs.cue_particles_dirty = true;
        }
        self.programs.cue_log.push_back(played);
        while self.programs.cue_log.len() > LOG {
            // A cue pushed out while still playing is lost to clients.
            if self
                .programs
                .cue_log
                .pop_front()
                .is_some_and(|c| tick < c.until)
            {
                self.programs.dropped_cues += 1;
            }
        }
    }

    /// The scene's particles plus one placement per playing cue.
    fn rebuild_cue_particles(&mut self) {
        self.programs.cue_particles_dirty = false;
        let tick = self.tick;
        let d = self.programs.document.clone();
        let mut doc = (*self.scene.particles).clone();
        // The host draws at most MAX_LIVE cue particles, the newest.
        let playing: Vec<_> = self
            .programs
            .cue_log
            .iter()
            .rev()
            .filter(|c| tick < c.until)
            .take(MAX_LIVE)
            .collect();
        for c in playing.into_iter().rev() {
            let def = &d.cues[c.cue];
            let Some(source) = &def.particles else {
                continue;
            };
            let Ok(position) =
                crate::world_space::Position::normalize(crate::world_space::Coordinates {
                    cell: [0; 3],
                    offset: c.position.map(f64::from),
                })
            else {
                continue;
            };
            doc.instances.push(crate::particles::Placement {
                id: format!("cue_{}", c.sequence),
                source: source.clone(),
                seed: c.sequence as u32,
                position,
                rotation: [0., 0., 0., 1.],
                scale: def.scale,
                tint: [1.; 4],
                start_tick: c.tick,
                enabled: true,
            });
        }
        self.programs.cue_particles = if doc.instances.len() == self.scene.particles.instances.len()
        {
            None
        } else {
            Some(Arc::new(doc))
        };
    }

    /// The particles to draw: the scene's, with the playing cues when any.
    pub(crate) fn cue_particles(&self) -> Option<&Arc<crate::particles::Document>> {
        self.programs.cue_particles.as_ref()
    }

    /// Content version 17: how each cue looks and sounds on clients.
    pub(crate) fn cue_looks(&self) -> Vec<crate::network::content::CueLook> {
        let sounds = &self.definitions().avatar_audio.sounds;
        self.programs
            .document
            .cues
            .iter()
            .map(|c| crate::network::content::CueLook {
                particles: c.particles.clone(),
                scale: c.scale,
                sound: c
                    .sound
                    .as_ref()
                    .and_then(|s| sounds.iter().position(|x| x.id == *s))
                    .map(|i| i as u8),
                animation: c.animation.clone(),
            })
            .collect()
    }

    /// Protocol 9: cues still playing particles or started in the last
    /// second (sequence, cue, tick, until, position), oldest first.
    pub(crate) fn replicated_cues(&self) -> Vec<(u64, usize, u64, u64, [f32; 3])> {
        let tick = self.tick;
        self.programs
            .cue_log
            .iter()
            .filter(|c| tick < c.until || c.tick + crate::network::replica::CUE_WINDOW >= tick)
            .map(|c| (c.sequence, c.cue, c.tick, c.until.max(c.tick), c.position))
            .collect()
    }

    pub(crate) fn inspect_cues(&self, after: u64) -> Json {
        let d = &self.programs.document;
        json!({
            "cues": self.programs.cue_log.iter().filter(|c| c.sequence > after).map(|c| {
                let def = &d.cues[c.cue];
                json!({"sequence": c.sequence, "cue": def.id, "tick": c.tick, "actor": c.actor,
                       "position": c.position, "until": c.until, "event": c.event,
                       "particles": def.particles, "sound": def.sound, "animation": def.animation})
            }).collect::<Vec<_>>(),
            "last": self.programs.cue_sequence,
            "playing": self.programs.cue_log.iter().filter(|c| self.tick < c.until).count(),
            "dropped": self.programs.dropped_cues,
            "tick": self.tick,
        })
    }

    /// What a HUD shows for an actor: bars, the programs it may use with
    /// their cooldowns and charges, statuses with time left, the inventory.
    pub(crate) fn hud(&self, actor: &str) -> Json {
        let tick = self.tick;
        let holder = crate::influence::HolderRef::Entity(actor.to_string());
        let bars: Vec<Json> = self
            .scene
            .influence
            .bars
            .iter()
            .filter_map(|b| {
                let (level, capacity) = self.influence_level_capacity(&holder, &b.id)?;
                Some(json!({"bar": b.id, "level": level, "capacity": capacity}))
            })
            .collect();
        let d = &self.programs.document;
        let state = self.programs.actors.get(actor);
        let mut seen = BTreeSet::new();
        let programs: Vec<Json> = self
            .loadout(actor)
            .into_iter()
            .filter(|g| seen.insert(g.program))
            .enumerate()
            .map(|(k, g)| {
                let def = &d.programs[g.program];
                let ready = state.map_or(0, |s| {
                    let mut at = s.global.max(s.ready.get(&g.program).copied().unwrap_or(0));
                    for t in &def.tags {
                        at = at.max(s.tags.get(t).copied().unwrap_or(0));
                    }
                    at
                });
                let charges = def.charges.map(|c| {
                    state
                        .and_then(|s| s.charges.get(&g.program))
                        .map_or(c.max, |x| x.0)
                });
                // The control slot, or without controls the loadout order
                // (as `control_slot` resolves it).
                let slot = match self
                    .programs
                    .by_entity
                    .controls
                    .get(self.grant_entity(actor))
                {
                    Some(&i) => self.programs.document.controls[i]
                        .slots
                        .iter()
                        .position(|s| *s == def.id)
                        .map(|i| i + 1),
                    None => Some(k + 1),
                };
                // Range (the source's when it sets one) and decision roles,
                // so a client, a HUD or a bot can choose targets for it.
                let range = g
                    .source
                    .as_ref()
                    .and_then(|s| d.source(s))
                    .and_then(|s| s.params.range)
                    .unwrap_or(def.range);
                let roles = def.decision.as_ref().map_or(&[][..], |x| &x.roles[..]);
                json!({"program": def.id, "source": g.source, "origin": g.origin, "slot": slot,
                       "cooldown_left": ready.saturating_sub(tick),
                       "cooldown": def.cooldown.ticks, "charges": charges,
                       "range": range, "roles": roles,
                       "blocked": self.program_blocked(actor, def)})
            })
            .collect();
        let statuses: Vec<Json> = self
            .statuses_of(actor)
            .map(|(s, def)| {
                json!({"status": def.id, "stacks": s.stacks,
                       "left": s.until.saturating_sub(tick), "tags": def.tags, "tint": def.tint})
            })
            .collect();
        json!({"actor": actor, "tick": tick, "bars": bars, "programs": programs,
               "statuses": statuses, "inventory": self.inspect_inventory(actor),
               "kick": self.view_kick(actor)})
    }
}
