//! What programs say to perception and to deciders, at runtime.
//!
//! Stimuli go to a bounded queue with a per-source quota, which NPC sensors
//! read. Cast movement cancels or locks charges
//! and channels; `interrupt` stops interruptible ones. The decision sheet
//! reads everything without changing state.
use super::*;
use crate::programs::{Evidence, Perception, Stimulus, senses};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StimulusKind {
    Sound,
    Sight,
}

/// One perceptible emission. `emitter` is for self-filtering and quotas; a
/// sensor may learn it only when `reveals` is set and it sees the point.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct StimulusRecord {
    pub sequence: u64,
    pub tick: u64,
    pub kind: StimulusKind,
    pub position: [f32; 3],
    pub radius: f32,
    /// Last tick it can be perceived.
    pub until: u64,
    pub emitter: String,
    pub reveals: bool,
    /// `program.stage` or `status:id`.
    pub origin: String,
}

impl Simulation {
    /// Perception multipliers an actor's statuses put on it now.
    pub(crate) fn perception_of(&self, actor: &str) -> Perception {
        self.statuses_of(actor)
            .filter_map(|(_, d)| d.perception)
            .fold(Perception::default(), Perception::combine)
    }

    /// Queue a stimulus; false when the source's quota for this tick is spent
    /// or the sound is muffled to nothing. Sounds within 2 m of the emitter
    /// take its `sound_emitted` multiplier.
    pub(crate) fn emit_stimulus(
        &mut self,
        s: &Stimulus,
        at: Vec3,
        emitter: &str,
        origin: String,
    ) -> bool {
        let used = self
            .programs
            .stimulus_counts
            .get(emitter)
            .copied()
            .unwrap_or(0);
        if used >= senses::STIMULI_PER_SOURCE {
            self.programs.dropped_stimuli += 1;
            return false;
        }
        let tick = self.tick;
        // Stealth muffles what the emitter makes on itself (a cast, a step), not
        // an explosion it caused elsewhere.
        let muffle = match self.entity_position(emitter) {
            Some(p) if p.distance(at) <= 2. => self.perception_of(emitter).sound_emitted,
            _ => 1.,
        };
        let mut records = Vec::new();
        if let Some(sound) = s.sound {
            let radius = sound.radius * muffle;
            if radius >= 0.1 {
                records.push((StimulusKind::Sound, radius, tick, false));
            }
        }
        if let Some(sight) = s.sight {
            records.push((
                StimulusKind::Sight,
                sight.radius,
                tick + u64::from(sight.ticks),
                sight.reveals,
            ));
        }
        if records.is_empty() {
            return false;
        }
        *self
            .programs
            .stimulus_counts
            .entry(emitter.to_string())
            .or_insert(0) += 1;
        for (kind, radius, until, reveals) in records {
            if self.programs.stimuli.len() == senses::STIMULI_KEPT {
                self.programs.stimuli.pop_front();
                self.programs.dropped_stimuli += 1;
            }
            self.programs.stimulus_sequence += 1;
            self.programs.stimuli.push_back(StimulusRecord {
                sequence: self.programs.stimulus_sequence,
                tick,
                kind,
                position: at.to_array(),
                radius,
                until,
                emitter: emitter.to_string(),
                reveals,
                origin: origin.clone(),
            });
        }
        true
    }

    /// Version 28: every `every_ticks`, each dead actor's body draws a look
    /// where it lies now (carried away out of sight, nobody sees it).
    pub(super) fn corpse_looks(&mut self) {
        let Some(rules) = self.programs.document.corpses.clone() else {
            return;
        };
        if !self.tick.is_multiple_of(u64::from(rules.every_ticks)) {
            return;
        }
        let stimulus = Stimulus {
            sound: None,
            sight: Some(rules.sight),
        };
        let dead: Vec<(String, Vec3)> = self
            .actors
            .actors
            .iter()
            .enumerate()
            .filter(|(a, _)| self.vitality.dead(*a))
            .filter_map(|(_, &index)| {
                let id = &self.scene.entities[index as usize].id;
                Some((id.clone(), self.entity_position(id)?))
            })
            .collect();
        for (id, at) in dead {
            self.emit_stimulus(&stimulus, at, &id, "corpse".to_string());
        }
    }

    /// Actors locked by their own charge or channel.
    pub(crate) fn cast_locks(&self) -> Vec<&str> {
        self.programs
            .executions
            .iter()
            .filter(|e| matches!(e.mode, Mode::Charging { .. } | Mode::Channel { .. }))
            .filter(|e| self.programs.effective[e.program].cast_movement == pg::CastMovement::Lock)
            .map(|e| e.actor.as_str())
            .collect()
    }

    /// Horizontal speed an actor is moving at, m/s.
    pub(crate) fn actor_speed(&self, actor: &str) -> f32 {
        if let Some(c) = self.character_controllers.get(actor) {
            return glam::Vec2::from(c.requested_velocity).length();
        }
        self.handles.get(actor).map_or(0., |&h| {
            let v = self.bodies[h].linvel();
            (v.x * v.x + v.z * v.z).sqrt()
        })
    }

    /// Charges and channels whose caster moves too fast are cancelled.
    pub(super) fn cast_movement(&mut self) {
        for i in 0..self.programs.executions.len() {
            let e = &self.programs.executions[i];
            if !matches!(e.mode, Mode::Charging { .. } | Mode::Channel { .. }) {
                continue;
            }
            let pg::CastMovement::Interrupt { speed_tolerance } =
                self.programs.effective[e.program].cast_movement
            else {
                continue;
            };
            if self.actor_speed(&e.actor) <= speed_tolerance {
                continue;
            }
            self.programs.executions[i].mode = Mode::Done;
            let snapshot = e_clone(&self.programs.executions[i]);
            self.program_event(EventKind::Cancelled, &snapshot, |ev| {
                ev.reason = Some("moved".into())
            });
        }
    }

    /// Stop the targets' interruptible charges and channels; protected ones
    /// are reported. Returns how many stopped.
    pub(super) fn interrupt(&mut self, caster: &str, targets: &[String]) -> f64 {
        let mut stopped = 0.;
        for i in 0..self.programs.executions.len() {
            let e = &self.programs.executions[i];
            if !targets.contains(&e.actor)
                || e.actor == caster
                || !matches!(e.mode, Mode::Charging { .. } | Mode::Channel { .. })
            {
                continue;
            }
            let snapshot = e_clone(e);
            if self.programs.effective[e.program].interruptible {
                self.programs.executions[i].mode = Mode::Done;
                self.program_event(EventKind::Cancelled, &snapshot, |ev| {
                    ev.reason = Some(format!("interrupted:{caster}"))
                });
                stopped += 1.;
            } else {
                self.program_event(EventKind::Rejected, &snapshot, |ev| {
                    ev.reason = Some(format!("protected_from:{caster}"))
                });
            }
        }
        stopped
    }

    /// Document programs with a live charge, channel, toggle or recast window.
    pub(crate) fn live_programs(&self, actor: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .programs
            .executions
            .iter()
            .filter(|e| e.actor == actor && e.mode != Mode::Done)
            .map(|e| self.programs.document.programs[e.base].id.clone())
            .collect();
        out.dedup();
        out
    }

    /// Program in an actor's control slot (1-based): the document's controls,
    /// else the loadout order.
    pub(crate) fn control_slot(&self, actor: &str, slot: u8) -> Option<String> {
        let d = &self.programs.document;
        let k = usize::from(slot).checked_sub(1)?;
        if let Some(c) = self
            .programs
            .by_entity
            .controls
            .get(self.grant_entity(actor))
            .map(|&i| &d.controls[i])
        {
            return c.slots.get(k).cloned();
        }
        let mut seen = Vec::new();
        for g in self.loadout(actor) {
            if !seen.contains(&g.program) {
                seen.push(g.program);
            }
        }
        seen.get(k).map(|&p| d.programs[p].id.clone())
    }

    /// The decision sheet: what a decider may know before trying, with no
    /// side effects (patched variants are applied here, not registered).
    pub(crate) fn program_sheet(&self, actor: &str, base: usize) -> crate::model::Result<Json> {
        let d = self.programs.document.clone();
        let grant = self.grant_for(actor, base);
        let params = grant
            .as_ref()
            .and_then(|g| g.source.as_ref())
            .and_then(|s| d.source(s))
            .map(|s| s.params.clone())
            .unwrap_or_default();
        let patches = self.patches_for(actor, base);
        let list: Vec<&pg::Patch> = patches.iter().filter_map(|p| d.patch(p)).collect();
        let mut def = pg::sources::apply(&d.programs[base], &list)?;
        if let Some(t) = params.cooldown_ticks {
            def.cooldown.ticks = t;
        }
        if let Some(r) = params.range {
            def.range = r;
        }
        let tick = self.tick;
        let holder = HolderRef::Entity(actor.to_string());
        let attributes = (
            self.influence_attributes(&holder),
            None::<BTreeMap<String, f64>>,
        );
        let cx = self.value_context(
            &attributes,
            [1., 1., 0.],
            None,
            None,
            &params,
            self.caster_geometry(actor),
            None,
        );
        // Costs by phase, each option with whether it can be paid now.
        let costs: Vec<Json> = def
            .costs
            .iter()
            .map(|c| {
                let options: Vec<Json> = std::iter::once((&c.bar, &c.units))
                    .chain(c.fallback.iter().map(|f| (&f.bar, &f.units)))
                    .map(|(bar, units)| {
                        let units = value::units(units.eval(&cx));
                        let level = self.influence_level(&holder, bar);
                        json!({"bar": bar, "units": units, "level": level,
                            "affordable": level.is_some_and(|l| l >= units)})
                    })
                    .collect();
                json!({"phase": c.phase, "options": options})
            })
            .collect();
        let affordable = costs.iter().all(|c| {
            c["options"]
                .as_array()
                .is_some_and(|o| o.iter().any(|x| x["affordable"] == true))
        });
        let state = self.programs.actors.get(actor);
        let ready_at = state.map_or(tick, |s| {
            let mut at = s.global.max(s.ready.get(&base).copied().unwrap_or(0));
            for t in &def.tags {
                at = at.max(s.tags.get(t).copied().unwrap_or(0));
            }
            at
        });
        let charges = def.charges.map(|c| {
            state
                .and_then(|s| s.charges.get(&base))
                .map_or(c.max, |x| x.0)
        });
        let blocked = self.program_blocked(actor, &def);
        let natures = |comp: &crate::influence::EmittedComponent| {
            comp.natures_param
                .as_ref()
                .and_then(|n| params.natures.get(n))
                .unwrap_or(&comp.natures)
                .clone()
        };
        let roots = def.roots();
        let stages: Vec<Json> = def
            .stages
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let effects: Vec<Json> = s
                    .effects
                    .iter()
                    .map(|e| match e {
                        pg::Effect::Influence { components } => json!({"influence": components
                            .iter()
                            .map(|c| json!({"natures": natures(c), "polarity": c.polarity,
                                "bar": c.bar, "amount": c.amount.eval(&cx)}))
                            .collect::<Vec<_>>()}),
                        pg::Effect::Status { status, .. } => json!({"status": status}),
                        pg::Effect::Dispel { tags, max } => json!({"dispel": tags, "max": max}),
                        pg::Effect::Revive { .. } => json!({"revive": true}),
                        pg::Effect::Displace { who, motion } => {
                            json!({"displace": {"who": who, "motion": motion}})
                        }
                        other => json!({"effect": other.registered_name()}),
                    })
                    .collect();
                json!({"id": s.id, "root": roots.contains(&i), "when": s.when,
                    "select": s.select, "carrier": s.carrier.registered_name(),
                    "effects": effects, "stimulus": s.stimulus})
            })
            .collect();
        let decision = def.decision.clone().unwrap_or_default();
        Ok(json!({
            "actor": actor,
            "program": def.id,
            "granted": grant.is_some(),
            "source": grant.as_ref().and_then(|g| g.source.clone()),
            "origin": grant.as_ref().map(|g| g.origin.clone()),
            "patches": patches,
            "params": params,
            "tags": def.tags,
            "activation": def.activation,
            "range": def.range,
            "costs": costs,
            "affordable": affordable,
            "cooldown": {"ticks": def.cooldown.ticks, "ready_at": ready_at,
                "ready": tick >= ready_at},
            "charges": charges,
            "blocked": blocked,
            "usable": grant.is_some() && affordable && tick >= ready_at
                && charges != Some(0) && blocked.is_none(),
            "roles": decision.roles,
            "expects": decision.expects,
            "evidence": decision.evidence,
            "self_only": decision.evidence == Evidence::SelfOnly,
            "cast_movement": def.cast_movement,
            "interruptible": def.interruptible,
            "stages": stages,
            "tick": tick,
        }))
    }

    pub(crate) fn inspect_stimuli(&self, after: u64) -> Json {
        let r = &self.programs;
        json!({
            "stimuli": r.stimuli.iter().filter(|s| s.sequence > after).collect::<Vec<_>>(),
            "last": r.stimulus_sequence,
            "dropped": r.dropped_stimuli,
            "tick": self.tick,
        })
    }

    /// Where a sweep's volume is at fraction `t` of its window.
    pub(super) fn sweep_point(
        &self,
        actor: &str,
        path: &crate::programs::SweepPath,
        aim: Vec3,
        t: f32,
    ) -> Option<Vec3> {
        use crate::programs::SweepPath;
        let flat = Vec3::new(aim.x, 0., aim.z).normalize_or(Vec3::Z);
        let yaw = glam::Quat::from_rotation_arc(Vec3::Z, flat);
        match path {
            SweepPath::Arc {
                from_degrees,
                to_degrees,
                reach,
                height,
            } => {
                let at = self.entity_position(actor)?;
                let a = (from_degrees + (to_degrees - from_degrees) * t).to_radians();
                Some(at + glam::Quat::from_rotation_y(a) * flat * *reach + Vec3::Y * *height)
            }
            SweepPath::Socket { name } => {
                let at = self.entity_position(actor)?;
                let s = self.scene.mechanics.socket(actor, name)?;
                Some(at + yaw * Vec3::from(s.offset))
            }
            SweepPath::Body { id } => self.mechanics_body(id).map(|b| b.0),
        }
    }

    /// Flight stimuli of the runs' bodies that are due this tick.
    pub(super) fn flight_stimuli(&mut self) {
        let tick = self.tick;
        let mut due = vec![];
        for r in &mut self.programs.runs {
            let Persist::Flight {
                stimulus: Some(f), ..
            } = &r.persist
            else {
                continue;
            };
            if tick < r.next {
                continue;
            }
            r.next = tick + u64::from(f.every_ticks);
            due.push((r.execution, r.stage, r.bodies.clone(), f.stimulus.clone()));
        }
        for (execution, stage, bodies, stimulus) in due {
            let Some(e) = self.programs.executions.iter().find(|e| e.id == execution) else {
                continue;
            };
            let actor = e.actor.clone();
            let p = &self.programs.effective[e.program];
            let origin = format!("{}.{}.flight", p.id, p.stages[stage].id);
            for b in bodies {
                if let Some((at, _, _)) = self.mechanics_body(&b) {
                    self.emit_stimulus(&stimulus, at, &actor, origin.clone());
                }
            }
        }
    }

    /// The impact stimulus of run `ri`, if its carrier has one.
    pub(super) fn impact_stimulus(&mut self, ri: usize, at: Vec3) {
        let r = &self.programs.runs[ri];
        let Persist::Flight {
            impact: Some(stimulus),
            ..
        } = &r.persist
        else {
            return;
        };
        let stimulus = stimulus.clone();
        let Some(e) = self
            .programs
            .executions
            .iter()
            .find(|e| e.id == r.execution)
        else {
            return;
        };
        let actor = e.actor.clone();
        let p = &self.programs.effective[e.program];
        let origin = format!("{}.{}.impact", p.id, p.stages[r.stage].id);
        self.emit_stimulus(&stimulus, at, &actor, origin);
    }
}
