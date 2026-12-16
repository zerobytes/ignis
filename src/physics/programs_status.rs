//! Sources, loadouts, statuses and displacement of the programs runtime.
//!
//! Each tick, before the program step: statuses expire and pulse; their
//! attribute modifiers are merged into influence. Activations read the
//! actor's loadout (character grants, equipped slots, held objects, statuses,
//! or only a form's sources), its blocks and requirements, and run the
//! program patched by the actor's active sources. Forced motions (dash, push,
//! pull) and slows are applied just before characters move.
use super::*;
use crate::influence::{CauseKind, HolderRef, registry::RawComponent, runtime::Packet, value};
use crate::programs::{self as pg, EventKind, Heading, Mover, ObjectRef, registry::Move};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct StatusInstance {
    pub id: u64,
    /// Index in the document's statuses.
    pub status: usize,
    pub target: String,
    pub instigator: Option<String>,
    pub stacks: u8,
    pub since: u64,
    pub until: u64,
    pub next_pulse: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MotionState {
    pub actor: String,
    /// Horizontal velocity, m/s.
    pub velocity: Vec3,
    pub until: u64,
    /// Version 11: a path the actor is placed along instead of driven.
    #[serde(default)]
    pub path: Option<Path>,
}

impl MotionState {
    /// Version 28: carried by someone.
    pub(crate) fn carried(&self) -> bool {
        matches!(&self.path, Some(Path { kind: PathKind::Carry { .. }, .. }))
    }
    /// Version 28: who carries it.
    fn holder(&self) -> Option<String> {
        match &self.path {
            Some(Path {
                kind: PathKind::Carry { holder, .. },
                ..
            }) => Some(holder.clone()),
            _ => None,
        }
    }
    /// Version 28: set down on the ground when it ends (carried or thrown).
    fn dropped(&self) -> bool {
        matches!(
            &self.path,
            Some(Path {
                kind: PathKind::Carry { .. } | PathKind::Ballistic { .. },
                ..
            })
        )
    }
}

/// Where a path motion puts its actor at each tick.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Path {
    pub since: u64,
    pub ticks: u32,
    pub kind: PathKind,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum PathKind {
    Line {
        from: Vec3,
        to: Vec3,
    },
    /// Angles from straight down, in the vertical plane along `along`;
    /// `side` is the part of the offset outside that plane.
    Swing {
        anchor: Vec3,
        along: Vec3,
        side: Vec3,
        radius: f32,
        from: f32,
        to: f32,
    },
    Ride {
        mount: String,
        offset: Vec3,
        /// Version 21: the rider's input drives the mount.
        #[serde(default)]
        steer: bool,
    },
    /// Version 28: carried on top of `holder`, then `offset` in its facing
    /// frame (x right, y up, z forward).
    Carry {
        holder: String,
        offset: Vec3,
    },
    /// Version 28: thrown, under gravity from `from` at `velocity`.
    Ballistic {
        from: Vec3,
        velocity: Vec3,
    },
}
impl Path {
    /// Position at `tick`, eased like a pendulum; None for rides.
    fn at(&self, tick: u64) -> Option<Vec3> {
        let t = ((tick.saturating_sub(self.since) + 1) as f32 / self.ticks.max(1) as f32).min(1.);
        let ease = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
        match &self.kind {
            PathKind::Line { from, to } => Some(from.lerp(*to, ease)),
            PathKind::Swing {
                anchor,
                along,
                side,
                radius,
                from,
                to,
            } => {
                let a = from + (to - from) * ease;
                Some(*anchor + *along * (a.sin() * radius) - Vec3::Y * (a.cos() * radius) + *side)
            }
            PathKind::Ride { .. } | PathKind::Carry { .. } => None,
            PathKind::Ballistic { from, velocity } => {
                let t = (tick.saturating_sub(self.since) + 1) as f32 * FIXED_DT;
                Some(*from + *velocity * t - Vec3::Y * (4.905 * t * t))
            }
        }
    }
}

/// Drawn size and colour overrides of an entity.
pub(crate) type Visual = (Option<[f32; 3]>, Option<[f32; 3]>);

/// One program an actor may activate now, and where it comes from.
#[derive(Clone, Debug)]
pub(crate) struct Granted {
    pub program: usize,
    pub source: Option<String>,
    pub origin: String,
}

impl Simulation {
    fn status_def(&self, i: usize) -> &pg::Status {
        &self.programs.document.statuses[i]
    }
    /// Active statuses of an actor, oldest first.
    pub(crate) fn statuses_of<'a>(
        &'a self,
        actor: &'a str,
    ) -> impl Iterator<Item = (&'a StatusInstance, &'a pg::Status)> + 'a {
        self.programs
            .statuses
            .iter()
            .filter(move |s| s.target == actor)
            .map(|s| (s, self.status_def(s.status)))
    }
    pub(super) fn status_tags(&self, actor: &str) -> Vec<String> {
        self.statuses_of(actor)
            .flat_map(|(_, d)| d.tags.iter().cloned())
            .collect()
    }

    /// Sources an actor holds through grabbed objects: (source, origin).
    fn held_sources(&self, actor: &str) -> Vec<(String, String)> {
        let d = &self.programs.document;
        if d.objects.is_empty() {
            return vec![];
        }
        let mut out = Vec::new();
        for (object, template, assembly) in self.held_objects(actor) {
            for o in &d.objects {
                let hit = match &o.object {
                    ObjectRef::Template { id } => template.as_deref() == Some(id),
                    ObjectRef::Assembly { id } => assembly.as_deref() == Some(id),
                    ObjectRef::Entity { id } => template.is_none() && *id == object,
                };
                if hit {
                    out.push((o.source.clone(), format!("held:{object}")));
                }
            }
        }
        out
    }

    /// Every active source of an actor with its origin, highest priority first:
    /// forms (which replace the rest), statuses, held objects, slots.
    pub(crate) fn active_sources(&self, actor: &str) -> (Vec<(String, String)>, bool) {
        let mut forms = Vec::new();
        let mut statuses = Vec::new();
        for (_, d) in self.statuses_of(actor) {
            let into = if d.form.as_ref().is_some_and(|f| f.replace_loadout) {
                &mut forms
            } else {
                &mut statuses
            };
            for src in &d.sources {
                into.push((src.clone(), format!("status:{}", d.id)));
            }
        }
        // Newest form first.
        forms.reverse();
        let replaced = self
            .statuses_of(actor)
            .any(|(_, d)| d.form.as_ref().is_some_and(|f| f.replace_loadout));
        let mut out = forms;
        out.extend(statuses);
        out.extend(self.held_sources(actor));
        if let Some(slots) = self.programs.equipped.get(actor) {
            for (slot, src) in slots {
                out.push((src.clone(), format!("slot:{slot}")));
            }
        }
        (out, replaced)
    }

    /// Programs an actor may activate now. A form keeps only its own grants.
    pub(crate) fn loadout(&self, actor: &str) -> Vec<Granted> {
        let d = &self.programs.document;
        let (sources, replaced) = self.active_sources(actor);
        let mut out = Vec::new();
        for (src, origin) in &sources {
            // Under a form only the forms' own sources grant programs.
            if replaced
                && !self.statuses_of(actor).any(|(_, s)| {
                    format!("status:{}", s.id) == *origin
                        && s.form.as_ref().is_some_and(|f| f.replace_loadout)
                })
            {
                continue;
            }
            let Some(source) = d.source(src) else {
                continue;
            };
            for p in &source.programs {
                if let Some(i) = d.programs.iter().position(|x| x.id == *p) {
                    out.push(Granted {
                        program: i,
                        source: Some(src.clone()),
                        origin: origin.clone(),
                    });
                }
            }
        }
        if !replaced {
            let own = self.programs.by_entity.grants.get(self.grant_entity(actor));
            for g in own.into_iter().flatten().map(|&i| &d.grants[i]) {
                for p in &g.programs {
                    if let Some(i) = d.programs.iter().position(|x| x.id == *p) {
                        out.push(Granted {
                            program: i,
                            source: None,
                            origin: "character".into(),
                        });
                    }
                }
            }
        }
        out
    }
    pub(crate) fn grant_for(&self, actor: &str, program: usize) -> Option<Granted> {
        self.loadout(actor)
            .into_iter()
            .find(|g| g.program == program)
    }
    /// Patches of the actor's sources (forms, statuses, held, slots, all of
    /// them: talents stay in a form) that target the program, in document order.
    pub(super) fn patches_for(&self, actor: &str, program: usize) -> Vec<String> {
        let d = &self.programs.document;
        let id = &d.programs[program].id;
        let (sources, _) = self.active_sources(actor);
        let named: BTreeSet<&str> = sources
            .iter()
            .filter_map(|(s, _)| d.source(s))
            .flat_map(|s| s.patches.iter().map(String::as_str))
            .collect();
        d.patches
            .iter()
            .filter(|p| p.program == *id && named.contains(p.id.as_str()))
            .map(|p| p.id.clone())
            .collect()
    }

    /// The effective program index for a document program and patches; patched
    /// variants are built, validated and compiled once.
    pub(crate) fn program_variant(
        &mut self,
        base: usize,
        patches: &[String],
    ) -> crate::model::Result<usize> {
        if patches.is_empty() {
            return Ok(base);
        }
        let key = (base, patches.to_vec());
        if let Some(k) = self.programs.variants.iter().position(|v| *v == key) {
            return Ok(self.programs.document.programs.len() + k);
        }
        if self.programs.variants.len() >= pg::MAX_PROGRAMS {
            return Err(crate::model::invalid("At most 64 patched program variants"));
        }
        let d = self.programs.document.clone();
        let list: Vec<&pg::Patch> = patches.iter().filter_map(|p| d.patch(p)).collect();
        let program = pg::sources::apply(&d.programs[base], &list)?;
        program.validate(&self.scene)?;
        let compiled = self.compile_program(&program)?;
        self.programs.effective.push(program);
        self.programs.compiled.push(compiled);
        self.programs.variants.push(key);
        Ok(self.programs.effective.len() - 1)
    }
    /// Restores a saved runtime: variants are rebuilt in their saved order first.
    pub(crate) fn restore_programs(&mut self, saved: Runtime) -> crate::model::Result<()> {
        for (base, patches) in saved.variants.clone() {
            if base >= self.programs.document.programs.len() {
                return Err(crate::model::invalid(
                    "Saved programs do not match the scene",
                ));
            }
            self.program_variant(base, &patches)?;
        }
        self.programs.restore(saved)?;
        self.restore_forms();
        Ok(())
    }

    /// Why an actor's statuses or requirements stop this program, if they do.
    pub(crate) fn program_blocked(&self, actor: &str, program: &pg::Program) -> Option<String> {
        for (_, s) in self.statuses_of(actor) {
            if s.blocks.all {
                return Some(format!("blocked:{}", s.id));
            }
            if program
                .tags
                .iter()
                .any(|t| s.blocks.program_tags.contains(t))
            {
                return Some(format!("blocked:{}", s.id));
            }
        }
        let tags = self.status_tags(actor);
        if program
            .requires
            .status_tags
            .iter()
            .any(|t| !tags.contains(t))
            || program
                .requires
                .without_tags
                .iter()
                .any(|t| tags.contains(t))
        {
            return Some("requirement".into());
        }
        let holder = HolderRef::Entity(actor.to_string());
        for b in &program.requires.bars {
            let Some((level, capacity)) = self.influence_level_capacity(&holder, &b.bar) else {
                return Some("requirement".into());
            };
            let share = (level.max(0) as i128 * 10_000 / capacity.max(1) as i128) as i64;
            if b.below.is_some_and(|v| share >= i64::from(v))
                || b.at_least.is_some_and(|v| share < i64::from(v))
            {
                return Some("requirement".into());
            }
        }
        None
    }

    pub(crate) fn push_program_event(&mut self, mut event: pg::Event) {
        let r = &mut self.programs;
        if r.events.len() == pg::EVENTS {
            r.events.pop_front();
            r.dropped_events += 1;
        }
        r.sequence += 1;
        event.sequence = r.sequence;
        r.events.push_back(event);
    }
    fn status_event(
        &mut self,
        kind: EventKind,
        target: &str,
        status: &str,
        reason: Option<String>,
        instigator: Option<&str>,
    ) {
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind,
            execution: 0,
            program: String::new(),
            actor: target.to_string(),
            stage: None,
            reason,
            targets: instigator.iter().map(|s| s.to_string()).collect(),
            point: None,
            value: 0.,
            packets: vec![],
            source: None,
            status: Some(status.to_string()),
            aim: None,
            seed: None,
        });
        if self.programs.delivering_chain > 0 {
            let sequence = self.programs.sequence;
            let chain = self.programs.delivering_chain;
            self.programs.chain_events.insert(sequence, chain);
        }
    }

    /// Apply a status (stacking and immunity rules); stuns cancel live executions.
    pub(crate) fn apply_status(
        &mut self,
        target: &str,
        status: usize,
        instigator: Option<&str>,
        ticks: Option<u32>,
    ) -> bool {
        let def = self.status_def(status).clone();
        let alive = self
            .actor_slot_by_id(target)
            .is_some_and(|a| !self.vitality.dead(a as usize));
        if !alive {
            return false;
        }
        let immune = self
            .statuses_of(target)
            .find(|(_, s)| s.immune_tags.iter().any(|t| def.tags.contains(t)))
            .map(|(_, by)| by.id.clone());
        if let Some(by) = immune {
            let reason = Some(format!("immune:{by}"));
            self.status_event(
                EventKind::StatusRefused,
                target,
                &def.id,
                reason,
                instigator,
            );
            return false;
        }
        let tick = self.tick;
        let until = tick + u64::from(ticks.unwrap_or(def.duration_ticks));
        if let Some(existing) = self
            .programs
            .statuses
            .iter_mut()
            .find(|s| s.target == target && s.status == status)
        {
            match def.stacking {
                pg::Stacking::Ignore => return false,
                pg::Stacking::Refresh => existing.until = until,
                pg::Stacking::Stack { max } => {
                    existing.stacks = (existing.stacks + 1).min(max);
                    existing.until = until;
                }
            }
            existing.instigator = instigator.map(str::to_string);
            let stacks = existing.stacks;
            self.status_event(
                EventKind::StatusApplied,
                target,
                &def.id,
                Some(format!("stacks:{stacks}")),
                instigator,
            );
        } else {
            if let Some(size) = def
                .form
                .as_ref()
                .filter(|f| f.collider)
                .and_then(|f| f.size)
                && self.actor_size(target) != Some(size)
                && !self.form_fits(target, size)
            {
                self.status_event(
                    EventKind::StatusRefused,
                    target,
                    &def.id,
                    Some("no_space".into()),
                    instigator,
                );
                return false;
            }
            if self.programs.statuses.len() >= pg::sources::MAX_STATUS_INSTANCES {
                self.status_event(
                    EventKind::StatusRefused,
                    target,
                    &def.id,
                    Some("status_budget".into()),
                    instigator,
                );
                return false;
            }
            self.programs.next_status += 1;
            let every = def.pulse.as_ref().map_or(0, |p| u64::from(p.every_ticks));
            self.programs.statuses.push(StatusInstance {
                id: self.programs.next_status,
                status,
                target: target.to_string(),
                instigator: instigator.map(str::to_string),
                stacks: 1,
                since: tick,
                until,
                next_pulse: tick + every,
            });
            self.status_event(EventKind::StatusApplied, target, &def.id, None, instigator);
        }
        if let Some(stimulus) = &def.stimulus
            && let Some(at) = self.entity_position(target)
        {
            let emitter = instigator.unwrap_or(target).to_string();
            self.emit_stimulus(stimulus, at, &emitter, format!("status:{}", def.id));
        }
        if let Some(k) = &def.kick {
            self.kick_view(target, k);
        }
        if def.blocks.all {
            // A stun stops the actor's own motions; being carried goes on.
            self.programs.motions.retain(|m| m.actor != target || m.carried());
            for i in 0..self.programs.executions.len() {
                let e = &self.programs.executions[i];
                if e.actor != target || e.mode == Mode::Done {
                    continue;
                }
                self.programs.executions[i].mode = Mode::Done;
                let snapshot = e_clone(&self.programs.executions[i]);
                self.program_event(EventKind::Cancelled, &snapshot, |ev| {
                    ev.reason = Some(format!("blocked:{}", def.id))
                });
            }
        }
        true
    }
    /// Remove statuses of a target matching a predicate.
    pub(crate) fn remove_statuses(
        &mut self,
        target: &str,
        reason: &str,
        matches: impl Fn(&pg::Status) -> bool,
    ) -> usize {
        let doc = self.programs.document.clone();
        let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.programs.statuses)
            .into_iter()
            .partition(|s| s.target == target && matches(&doc.statuses[s.status]));
        self.programs.statuses = keep;
        for s in &gone {
            self.status_event(
                EventKind::StatusRemoved,
                target,
                &doc.statuses[s.status].id,
                Some(reason.into()),
                None,
            );
        }
        gone.len()
    }

    /// Removes these status instances of `target`; how many went.
    pub(crate) fn remove_status_instances(
        &mut self,
        target: &str,
        reason: &str,
        ids: &[u64],
    ) -> usize {
        let doc = self.programs.document.clone();
        let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.programs.statuses)
            .into_iter()
            .partition(|s| s.target == target && ids.contains(&s.id));
        self.programs.statuses = keep;
        for s in &gone {
            self.status_event(
                EventKind::StatusRemoved,
                target,
                &doc.statuses[s.status].id,
                Some(reason.into()),
                None,
            );
        }
        gone.len()
    }

    /// Expiry and pulses, at the start of the program step.
    pub(crate) fn step_statuses(&mut self) {
        let tick = self.tick;
        let doc = self.programs.document.clone();
        let expired: Vec<(String, usize)> = self
            .programs
            .statuses
            .iter()
            .filter(|s| {
                tick >= s.until
                    || self
                        .actor_slot_by_id(&s.target)
                        .is_none_or(|a| self.vitality.dead(a as usize))
            })
            .map(|s| (s.target.clone(), s.status))
            .collect();
        for (target, status) in expired {
            self.remove_statuses(&target, "expired", |s| s.id == doc.statuses[status].id);
        }
        let due: Vec<usize> = (0..self.programs.statuses.len())
            .filter(|&i| {
                let s = &self.programs.statuses[i];
                doc.statuses[s.status].pulse.is_some() && tick >= s.next_pulse
            })
            .collect();
        for i in due {
            let s = self.programs.statuses[i].clone();
            let pulse = doc.statuses[s.status].pulse.clone().unwrap();
            self.programs.statuses[i].next_pulse += u64::from(pulse.every_ticks);
            self.status_pulse(&s, &doc.statuses[s.status].id, &pulse);
        }
        let dropped: Vec<(String, Option<String>)> = self
            .programs
            .motions
            .iter()
            .filter(|m| tick >= m.until && m.dropped())
            .map(|m| (m.actor.clone(), m.holder()))
            .collect();
        self.programs.motions.retain(|m| tick < m.until);
        for (actor, holder) in dropped {
            self.put_down(&actor, holder.as_deref());
        }
    }
    fn status_pulse(&mut self, s: &StatusInstance, id: &str, pulse: &pg::Pulse) {
        let Some(c) = self.influence.compiled.clone() else {
            return;
        };
        let target = HolderRef::Entity(s.target.clone());
        let caster = s.instigator.as_ref().map(|i| HolderRef::Entity(i.clone()));
        let attributes = (
            caster.as_ref().and_then(|h| self.influence_attributes(h)),
            self.influence_attributes(&target),
        );
        let status_geometry = {
            let mut g = match &s.instigator {
                Some(i) => self.caster_geometry(i),
                None => value::NO_GEOMETRY,
            };
            g[4] = self.health_share(&s.target);
            g
        };
        let cx = value::EmitContext {
            mass: None,
            relative_speed: None,
            causer: attributes.0.as_ref(),
            instigator: attributes.0.as_ref(),
            target: attributes.1.as_ref(),
            program: [0., f64::from(s.stacks), 0.],
            params: None,
            geometry: status_geometry,
            rng: None,
        };
        let raw: Vec<RawComponent> = pulse
            .components
            .iter()
            .filter_map(|comp| {
                Some(RawComponent {
                    amount: value::units(comp.amount.eval(&cx) * f64::from(s.stacks)),
                    natures: c.natures.mask(&comp.natures).ok()?,
                    polarity: comp.polarity,
                    bar: comp.bar.as_ref().and_then(|b| c.bar_index.get(b).copied()),
                })
            })
            .filter(|r| r.amount > 0)
            .collect();
        if raw.is_empty() {
            return;
        }
        let packet = Packet {
            target,
            causer: caster.clone(),
            instigator: caster,
            cause: CauseKind::Ability,
            emitter: Some(format!("status.{id}")),
            components: raw,
            contact: None,
            relative_speed: None,
            depth: 0,
        };
        let bodies = self.influence_bodies(&[]);
        let _ = self.resolve_influence(packet, &bodies, false);
    }

    /// Merge status attribute modifiers into influence for this tick.
    pub(crate) fn apply_status_attributes(&mut self) {
        if !self.influence.is_active() || self.programs.statuses.is_empty() {
            return;
        }
        let doc = self.programs.document.clone();
        let mut targets: Vec<&str> = self
            .programs
            .statuses
            .iter()
            .filter(|s| !doc.statuses[s.status].modifiers.is_empty())
            .map(|s| s.target.as_str())
            .collect();
        targets.sort_unstable();
        targets.dedup();
        let mut merged = Vec::new();
        for t in targets {
            let holder = HolderRef::Entity(t.to_string());
            let mut attrs = self.influence_attributes(&holder).unwrap_or_default();
            for s in self.programs.statuses.iter().filter(|s| s.target == t) {
                for m in &doc.statuses[s.status].modifiers {
                    let v = attrs.entry(m.attribute.clone()).or_insert(0.);
                    for _ in 0..s.stacks {
                        *v = (*v + m.add) * m.multiply;
                    }
                }
            }
            merged.push((holder, attrs));
        }
        for (h, a) in merged {
            self.influence.linked.insert(h, a);
        }
    }

    /// Version 22: add a status's kick to the target's view offset.
    fn kick_view(&mut self, target: &str, k: &pg::sources::Kick) {
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&(target, self.tick), &mut h);
        let u = (std::hash::Hasher::finish(&h) % 10_001) as f32 / 5_000. - 1.;
        let keep = 0.5f32.powf(1. / k.recovery_ticks as f32);
        let e = self.programs.kicks.entry(target.to_string()).or_insert(([0.; 2], keep));
        e.0[0] = (e.0[0] + k.pitch_degrees).clamp(-60., 60.);
        e.0[1] = (e.0[1] + k.yaw_degrees + u * k.yaw_spread).clamp(-60., 60.);
        e.1 = keep;
    }
    /// View kicks come back toward zero.
    pub(super) fn step_kicks(&mut self) {
        self.programs.kicks.retain(|_, (k, keep)| {
            k[0] *= *keep;
            k[1] *= *keep;
            k[0].abs() + k[1].abs() > 0.01
        });
    }
    /// Current view kick of an actor, [pitch, yaw] in degrees.
    pub fn view_kick(&self, actor: &str) -> [f32; 2] {
        self.programs.kicks.get(actor).map_or([0.; 2], |k| k.0)
    }

    /// Actors whose statuses forbid movement (stun, root) or who are being moved.
    pub(crate) fn program_movement_locks(&self) -> crate::actor_set::ActorSet {
        let mut out = crate::actor_set::ActorSet::EMPTY;
        if !self.programs.is_active() {
            return out;
        }
        for s in &self.programs.statuses {
            let def = self.status_def(s.status);
            let b = &def.blocks;
            if (b.all || b.movement || def.flee.is_some())
                && let Some(a) = self.actor_slot_by_id(&s.target)
            {
                out.insert(a as usize);
            }
        }
        for m in &self.programs.motions {
            if let Some(a) = self.actor_slot_by_id(&m.actor) {
                out.insert(a as usize);
            }
        }
        for actor in self.seated() {
            if let Some(a) = self.actor_slot_by_id(actor) {
                out.insert(a as usize);
            }
        }
        for actor in self.cast_locks() {
            if let Some(a) = self.actor_slot_by_id(actor) {
                out.insert(a as usize);
            }
        }
        out
    }

    /// Mounts the given player drives this tick, with their horizontal speed:
    /// steered rides take the rider's input. Called from the player drive.
    pub(crate) fn steered_mount(&self, rider: &str) -> Option<(String, f32)> {
        let m = self.programs.motions.iter().find(|m| m.actor == rider && self.tick < m.until)?;
        let Some(Path {
            kind: PathKind::Ride { mount, steer: true, .. },
            ..
        }) = &m.path
        else {
            return None;
        };
        let speed = self
            .scene
            .entities
            .iter()
            .find(|e| e.id == *mount)?
            .npc
            .as_ref()
            .map_or(3., |n| n.speed);
        Some((mount.clone(), speed))
    }

    /// Forced motions and slows, right before characters move.
    pub(crate) fn apply_program_motion(&mut self) {
        self.step_vehicles();
        let steered = std::mem::take(&mut self.programs.steered);
        for (mount, v) in steered {
            self.drive(&mount, v);
            if let Some(n) = self.npcs.get_mut(&mount) {
                n.face_velocity([v.x, v.z]);
            }
        }
        if !self.programs.is_active()
            || (self.programs.motions.is_empty() && self.programs.statuses.is_empty())
        {
            return;
        }
        self.apply_fear();
        let tick = self.tick;
        let motions = self.programs.motions.clone();
        let mut ended = Vec::new();
        for m in motions.iter().filter(|m| tick < m.until) {
            let Some(path) = &m.path else {
                self.drive(&m.actor, m.velocity);
                continue;
            };
            let goal = match &path.kind {
                PathKind::Carry { holder, offset } => {
                    let alive = self
                        .actor_slot_by_id(holder)
                        .is_none_or(|a| !self.vitality.dead(a as usize));
                    let lift = self.half_height(holder) + self.half_height(&m.actor) + 0.05;
                    let forward = self
                        .actor_facing(holder)
                        .map(|f| Vec3::new(f.x, 0., f.z).normalize_or(Vec3::Z))
                        .unwrap_or(Vec3::Z);
                    let right = Vec3::new(-forward.z, 0., forward.x);
                    self.entity_position(holder).filter(|_| alive).map(|p| {
                        p + Vec3::Y * (lift + offset.y) + right * offset.x + forward * offset.z
                    })
                }
                // Flies until it would overlap something.
                PathKind::Ballistic { .. } => path
                    .at(tick)
                    .filter(|p| self.free_at(&m.actor, *p)),
                PathKind::Ride { mount, offset, .. } => {
                    let alive = self
                        .actor_slot_by_id(mount)
                        .is_none_or(|a| !self.vitality.dead(a as usize));
                    // Sitting on top of the mount, clear of it, then the offset.
                    let lift = self.half_height(mount) + self.half_height(&m.actor) + 0.05;
                    self.entity_position(mount)
                        .filter(|_| alive)
                        .map(|p| p + Vec3::Y * lift + *offset)
                }
                // Climb over edges on the way, up to a metre.
                _ => path.at(tick).and_then(|p| {
                    (1..=11)
                        .map(|k| p + Vec3::Y * (0.1 * k as f32 - 0.05))
                        .find(|q| self.free_at(&m.actor, *q))
                }),
            };
            match goal {
                Some(p) => self.carry(&m.actor, p),
                None => ended.push(m.actor.clone()),
            }
        }
        if !ended.is_empty() {
            let dropped: Vec<(String, Option<String>)> = self
                .programs
                .motions
                .iter()
                .filter(|m| ended.contains(&m.actor) && m.dropped())
                .map(|m| (m.actor.clone(), m.holder()))
                .collect();
            self.programs.motions.retain(|m| !ended.contains(&m.actor));
            for (actor, holder) in dropped {
                self.put_down(&actor, holder.as_deref());
            }
        }
        self.float_bodies();
        let mut slowed: BTreeMap<&str, f32> = BTreeMap::new();
        for s in &self.programs.statuses {
            let f = self.status_def(s.status).speed_multiplier;
            if f < 1. {
                let e = slowed.entry(s.target.as_str()).or_insert(1.);
                *e = e.min(f);
            }
        }
        let slowed: Vec<(String, f32)> = slowed
            .into_iter()
            .filter(|(a, _)| !motions.iter().any(|m| m.actor == *a))
            .map(|(a, f)| (a.to_string(), f))
            .collect();
        for (actor, f) in slowed {
            let Some(&h) = self.handles.get(&actor) else {
                continue;
            };
            if let Some(c) = self.character_controllers.get_mut(&actor)
                && !c.airborne
            {
                c.requested_velocity = [c.requested_velocity[0] * f, c.requested_velocity[1] * f];
                continue;
            }
            let b = &mut self.bodies[h];
            let v = *b.linvel();
            b.set_linvel(vector![v.x * f, v.y, v.z * f], true);
        }
    }
    /// Set an actor's horizontal velocity for this tick, whatever its body.
    pub(super) fn drive_actor(&mut self, actor: &str, v: Vec3) {
        self.drive(actor, v);
    }
    pub(super) fn drive(&mut self, actor: &str, v: Vec3) {
        let Some(&h) = self.handles.get(actor) else {
            return;
        };
        if let Some(c) = self.character_controllers.get_mut(actor)
            && !c.airborne
        {
            c.requested_velocity = [v.x, v.z];
            return;
        }
        let b = &mut self.bodies[h];
        if b.is_dynamic() {
            let y = b.linvel().y;
            b.set_linvel(vector![v.x, y, v.z], true);
        } else if b.is_kinematic() {
            let p = *b.translation() + vector![v.x, 0., v.z] * FIXED_DT;
            b.set_next_kinematic_translation(p);
        }
    }

    /// Version 28: the actors `holder` carries now.
    pub(crate) fn carried_by(&self, holder: &str) -> Vec<String> {
        self.programs
            .motions
            .iter()
            .filter(|m| {
                matches!(&m.path, Some(Path { kind: PathKind::Carry { holder: h, .. }, .. }) if h == holder)
            })
            .map(|m| m.actor.clone())
            .collect()
    }
    /// A carried or thrown actor let go: set down on the ground (a body does
    /// not fall by itself while dead), in front of whoever carried it, else
    /// beside or behind them, else below where it is.
    fn put_down(&mut self, actor: &str, holder: Option<&str>) {
        let Some(at) = self.entity_position(actor) else {
            return;
        };
        let mut spots = Vec::new();
        if let Some(h) = holder
            && let Some(p) = self.entity_position(h)
        {
            let forward = self
                .actor_facing(h)
                .map(|f| Vec3::new(f.x, 0., f.z).normalize_or(Vec3::Z))
                .unwrap_or(Vec3::Z);
            let right = Vec3::new(-forward.z, 0., forward.x);
            let reach = self.actor_size(h).map_or(0.6, |s| s[0].max(s[2])) * 0.5
                + self.actor_size(actor).map_or(0.6, |s| s[0].max(s[2])) * 0.5
                + 0.15;
            for dir in [forward, right, -right, -forward] {
                spots.push(p + dir * reach);
            }
        }
        spots.push(at);
        let found = spots.into_iter().find_map(|p| {
            (0..8).find_map(|k| self.landing(actor, p + Vec3::Y * (0.25 * k as f32), 6.))
        });
        if let Some(centre) = found {
            self.place(actor, centre);
        }
    }

    /// Where an actor could stand at `p`: on ground within `max_drop` below,
    /// overlapping nothing. Returns the body centre.
    pub(super) fn landing(&self, actor: &str, p: Vec3, max_drop: f32) -> Option<Vec3> {
        let &h = self.handles.get(actor)?;
        let collider = *self.bodies[h].colliders().first()?;
        let shape = self.colliders[collider].shared_shape().clone();
        let half = self.actor_size(actor).map_or(0.9, |s| s[1] * 0.5);
        let mechanics = self.mechanics.rapier_bodies();
        let predicate = |_: ColliderHandle, c: &Collider| {
            c.parent().is_none_or(|b| b != h && !mechanics.contains(&b))
        };
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        let from = p + Vec3::Y * (half + 0.5);
        let ray = Ray::new(point![from.x, from.y, from.z], vector![0., -1., 0.]);
        let (_, toi) = query.cast_ray(&ray, half * 2. + 0.5 + max_drop, true)?;
        let ground = from.y - toi;
        let centre = Vec3::new(p.x, ground + half + 0.02, p.z);
        let pose = Isometry::translation(centre.x, centre.y, centre.z);
        if query.intersect_shape(pose, shape.as_ref()).next().is_some() {
            return None;
        }
        Some(centre)
    }
    /// Put an actor at a body centre now.
    /// Whether the actor's collider fits at `centre` (ignoring itself and
    /// mechanics bodies).
    fn free_at(&self, actor: &str, centre: Vec3) -> bool {
        let Some(&h) = self.handles.get(actor) else {
            return false;
        };
        let Some(&collider) = self.bodies[h].colliders().first() else {
            return false;
        };
        let shape = self.colliders[collider].shared_shape().clone();
        let mechanics = self.mechanics.rapier_bodies();
        let predicate = |_: ColliderHandle, c: &Collider| {
            c.parent().is_none_or(|b| b != h && !mechanics.contains(&b))
        };
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        let pose = Isometry::translation(centre.x, centre.y, centre.z);
        query.intersect_shape(pose, shape.as_ref()).next().is_none()
    }
    /// Move along a path without stopping what the actor was doing otherwise.
    pub(super) fn carry(&mut self, actor: &str, centre: Vec3) {
        let Some(&h) = self.handles.get(actor) else {
            return;
        };
        let b = &mut self.bodies[h];
        if b.is_kinematic() {
            b.set_next_kinematic_translation(vector![centre.x, centre.y, centre.z]);
        } else {
            b.set_translation(vector![centre.x, centre.y, centre.z], true);
            b.set_linvel(vector![0., 0., 0.], true);
        }
        if let Some(c) = self.character_controllers.get_mut(actor) {
            c.vertical_velocity = 0.;
        }
    }
    fn half_height(&self, actor: &str) -> f32 {
        self.actor_size(actor).map_or(0.9, |s| s[1] * 0.5)
    }
    /// Gravity statuses on actors that are dynamic bodies (not walking
    /// character controllers): scale their gravity, restore it afterwards.
    fn float_bodies(&mut self) {
        let factors = self.program_gravity();
        let floating = std::mem::take(&mut self.programs.floating);
        let mut kept = BTreeMap::new();
        for (actor, base) in floating {
            if let Some(&h) = self.handles.get(&actor)
                && !factors.get(&actor).is_some_and(|f| !f.is_nan())
            {
                self.bodies[h].set_gravity_scale(base, true);
            } else {
                kept.insert(actor, base);
            }
        }
        for (actor, f) in factors.into_iter().filter(|(_, f)| !f.is_nan()) {
            let walking = self
                .character_controllers
                .get(&actor)
                .is_some_and(|c| c.active && !c.airborne);
            let Some(&h) = self.handles.get(&actor) else {
                continue;
            };
            if walking || !self.bodies[h].is_dynamic() {
                continue;
            }
            let base = *kept
                .entry(actor)
                .or_insert_with(|| self.bodies[h].gravity_scale());
            self.bodies[h].set_gravity_scale(base * f, true);
            let v = *self.bodies[h].linvel();
            let floor = -20. * f.max(0.05);
            if v.y < floor {
                self.bodies[h].set_linvel(vector![v.x, floor, v.z], true);
            }
        }
        self.programs.floating = kept;
    }
    /// The lowest gravity factor of each actor's statuses, where below 1 or above.
    pub(crate) fn program_gravity(&self) -> BTreeMap<String, f32> {
        let mut out: BTreeMap<String, f32> = BTreeMap::new();
        if !self.programs.is_active() {
            return out;
        }
        for s in &self.programs.statuses {
            let g = self.status_def(s.status).gravity_multiplier;
            if g != 1. {
                let e = out.entry(s.target.clone()).or_insert(g);
                *e = e.min(g);
            }
        }
        // Actors carried along a path: the path moves them, not their controller.
        for m in self.programs.motions.iter().filter(|m| m.path.is_some()) {
            out.insert(m.actor.clone(), f32::NAN);
        }
        out
    }
    pub(super) fn place(&mut self, actor: &str, centre: Vec3) {
        let Some(&h) = self.handles.get(actor) else {
            return;
        };
        let b = &mut self.bodies[h];
        b.set_translation(vector![centre.x, centre.y, centre.z], true);
        b.set_linvel(vector![0., 0., 0.], true);
        if b.is_kinematic() {
            b.set_next_kinematic_translation(vector![centre.x, centre.y, centre.z]);
        }
        if let Some(c) = self.character_controllers.get_mut(actor) {
            c.vertical_velocity = 0.;
            c.requested_velocity = [0.; 2];
        }
        if let Some(n) = self.navigation.get_mut(actor) {
            n.idle();
        }
    }
    pub(super) fn displaced(&mut self, actor: &str, kind: &str, from: Vec3, to: Vec3, by: &str) {
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind: EventKind::Displaced,
            execution: 0,
            program: String::new(),
            actor: actor.to_string(),
            stage: None,
            reason: Some(kind.to_string()),
            targets: vec![by.to_string()],
            point: Some(to.to_array()),
            value: f64::from(from.distance(to)),
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }

    /// A displace action of a delivery. Returns false when refused.
    pub(crate) fn displace(
        &mut self,
        caster: &str,
        who: Mover,
        motion: &Move,
        point: Vec3,
        direction: Vec3,
        targets: &[String],
    ) -> bool {
        let movers: Vec<String> = match who {
            Mover::Caster => vec![caster.to_string()],
            Mover::Targets => targets.to_vec(),
            Mover::Carried => self.carried_by(caster),
        };
        let mut moved = false;
        match motion {
            Move::Teleport { distance, max_drop } => {
                for actor in movers {
                    let Some(start) = self.entity_position(&actor) else {
                        continue;
                    };
                    let flat = Vec3::new(direction.x, 0., direction.z).normalize_or(Vec3::Z);
                    let goal = match distance {
                        Some(d) => start + flat * *d,
                        None => point,
                    };
                    // The goal, else the nearest valid spot back towards the start.
                    let span = Vec3::new(goal.x - start.x, 0., goal.z - start.z);
                    let steps = (span.length() / 0.5).ceil().clamp(1., 400.) as usize;
                    let found = (0..steps).find_map(|k| {
                        let p = goal - span * (k as f32 / steps as f32);
                        self.landing(&actor, p, *max_drop)
                    });
                    match found {
                        Some(centre) => {
                            self.place(&actor, centre);
                            self.displaced(&actor, "teleport", start, centre, caster);
                            moved = true;
                        }
                        None => self.displaced(&actor, "teleport_refused", start, start, caster),
                    }
                }
            }
            Move::Dash {
                heading,
                distance,
                ticks,
            } => {
                let caster_at = self.entity_position(caster).unwrap_or(point);
                for actor in movers {
                    if self.programs.motions.len() >= pg::sources::MAX_MOTIONS {
                        break;
                    }
                    if self.statuses_of(&actor).any(|(_, s)| s.blocks.movement) {
                        continue;
                    }
                    let Some(at) = self.entity_position(&actor) else {
                        continue;
                    };
                    let flat = |v: Vec3| Vec3::new(v.x, 0., v.z);
                    let (dir, room) = match heading {
                        Heading::Along => (flat(direction), f32::MAX),
                        Heading::Away => (flat(at - point), f32::MAX),
                        Heading::Towards => {
                            (flat(point - at), (flat(point - at).length() - 1.).max(0.))
                        }
                        Heading::ToCaster => (
                            flat(caster_at - at),
                            (flat(caster_at - at).length() - 1.2).max(0.),
                        ),
                    };
                    let dir = dir.normalize_or(flat(direction).normalize_or(Vec3::Z));
                    let distance = distance.min(room);
                    if distance.abs() < 1e-3 {
                        continue;
                    }
                    let seconds = *ticks as f32 * FIXED_DT;
                    self.programs.motions.retain(|m| m.actor != actor);
                    self.programs.motions.push(MotionState {
                        actor: actor.clone(),
                        velocity: dir * (distance / seconds),
                        until: self.tick + u64::from(*ticks),
                        path: None,
                    });
                    if let Some(n) = self.navigation.get_mut(&actor) {
                        n.idle();
                    }
                    self.displaced(&actor, "dash", at, at + dir * distance, caster);
                    moved = true;
                }
            }
            Move::Carry { ticks, offset } => {
                for actor in movers {
                    if self.programs.motions.len() >= pg::sources::MAX_MOTIONS {
                        break;
                    }
                    // Not oneself, nor whoever carries the caster.
                    if actor == caster || self.carried_by(&actor).iter().any(|a| a == caster) {
                        continue;
                    }
                    let Some(at) = self.entity_position(&actor) else {
                        continue;
                    };
                    self.programs.motions.retain(|m| m.actor != actor);
                    self.programs.motions.push(MotionState {
                        actor: actor.clone(),
                        velocity: Vec3::ZERO,
                        until: self.tick + u64::from(*ticks),
                        path: Some(Path {
                            since: self.tick,
                            ticks: *ticks,
                            kind: PathKind::Carry {
                                holder: caster.to_string(),
                                offset: Vec3::from(*offset),
                            },
                        }),
                    });
                    if let Some(n) = self.navigation.get_mut(&actor) {
                        n.idle();
                    }
                    self.displaced(&actor, "carry", at, at, caster);
                    moved = true;
                }
            }
            Move::Throw {
                speed,
                pitch_degrees,
                ticks,
            } => {
                let flat = Vec3::new(direction.x, 0., direction.z).normalize_or(Vec3::Z);
                let pitch = pitch_degrees.to_radians();
                let velocity = (flat * pitch.cos() + Vec3::Y * pitch.sin()) * *speed;
                for actor in movers {
                    if actor == caster && who != Mover::Caster {
                        continue;
                    }
                    let Some(at) = self.entity_position(&actor) else {
                        continue;
                    };
                    self.programs.motions.retain(|m| m.actor != actor);
                    if self.programs.motions.len() >= pg::sources::MAX_MOTIONS {
                        break;
                    }
                    let path = Path {
                        since: self.tick,
                        ticks: *ticks,
                        kind: PathKind::Ballistic { from: at, velocity },
                    };
                    let end = path.at(self.tick + 30).unwrap_or(at);
                    self.programs.motions.push(MotionState {
                        actor: actor.clone(),
                        velocity: Vec3::ZERO,
                        until: self.tick + u64::from(*ticks),
                        path: Some(path),
                    });
                    if let Some(n) = self.navigation.get_mut(&actor) {
                        n.idle();
                    }
                    self.displaced(&actor, "throw", at, end, caster);
                    moved = true;
                }
            }
            Move::Pull { .. } | Move::Swing { .. } | Move::Ride { .. } => {
                for actor in movers {
                    if self.programs.motions.len() >= pg::sources::MAX_MOTIONS {
                        break;
                    }
                    if self.statuses_of(&actor).any(|(_, s)| s.blocks.movement) {
                        continue;
                    }
                    let Some(at) = self.entity_position(&actor) else {
                        continue;
                    };
                    let (kind, ticks, label) = match motion {
                        Move::Pull { ticks, stop } => {
                            // Arrive standing at the point, `stop` short of it.
                            let half = self.half_height(&actor);
                            let goal = point + Vec3::Y * half;
                            let span = goal - at;
                            let to = goal - span.normalize_or_zero() * stop.min(span.length());
                            (PathKind::Line { from: at, to }, *ticks, "pull")
                        }
                        Move::Swing { ticks } => {
                            let rel = at - point;
                            if rel.y >= -0.2 {
                                self.displaced(&actor, "swing_refused", at, at, caster);
                                continue;
                            }
                            let along =
                                Vec3::new(direction.x, 0., direction.z).normalize_or(Vec3::Z);
                            let forward = rel.dot(along);
                            let side = rel - along * forward - Vec3::Y * rel.y;
                            let radius = glam::Vec2::new(forward, rel.y).length();
                            let from = forward.atan2(-rel.y);
                            let kind = PathKind::Swing {
                                anchor: point,
                                along,
                                side,
                                radius,
                                from,
                                to: from.abs(),
                            };
                            (kind, *ticks, "swing")
                        }
                        Move::Ride {
                            ticks,
                            offset,
                            steer,
                        } => {
                            let Some(mount) = targets.iter().find(|t| **t != actor) else {
                                continue;
                            };
                            let kind = PathKind::Ride {
                                mount: mount.clone(),
                                offset: Vec3::from(*offset),
                                steer: *steer,
                            };
                            (kind, *ticks, "ride")
                        }
                        _ => unreachable!(),
                    };
                    let path = Path {
                        since: self.tick,
                        ticks,
                        kind,
                    };
                    let end = path.at(self.tick + u64::from(ticks)).unwrap_or(at);
                    self.programs.motions.retain(|m| m.actor != actor);
                    self.programs.motions.push(MotionState {
                        actor: actor.clone(),
                        velocity: Vec3::ZERO,
                        until: self.tick + u64::from(ticks),
                        path: Some(path),
                    });
                    if let Some(n) = self.navigation.get_mut(&actor) {
                        n.idle();
                    }
                    self.displaced(&actor, label, at, end, caster);
                    moved = true;
                }
            }
            Move::Release => {
                for actor in movers {
                    let before = self.programs.motions.len();
                    let dropped = self
                        .programs
                        .motions
                        .iter()
                        .find(|m| m.actor == actor && m.dropped())
                        .map(|m| m.holder());
                    self.programs.motions.retain(|m| m.actor != actor);
                    if let Some(holder) = dropped {
                        self.put_down(&actor, holder.as_deref());
                    }
                    if self.programs.motions.len() < before {
                        let at = self.entity_position(&actor).unwrap_or(point);
                        self.displaced(&actor, "release", at, at, caster);
                        moved = true;
                    }
                }
            }
            Move::Swap => {
                let Some(other) = targets.iter().find(|t| *t != caster) else {
                    return false;
                };
                let (Some(a), Some(b)) =
                    (self.entity_position(caster), self.entity_position(other))
                else {
                    return false;
                };
                let other = other.clone();
                self.place(caster, b);
                self.place(&other, a);
                self.displaced(caster, "swap", a, b, caster);
                self.displaced(&other, "swap", b, a, caster);
                moved = true;
            }
        }
        moved
    }

    /// Drawn size and colour of an entity changed by a form or a tint.
    pub(crate) fn entity_visual(&self, id: &str) -> Option<Visual> {
        if self.programs.statuses.is_empty() {
            return None;
        }
        let mut size = None;
        let mut color = None;
        for (_, d) in self.statuses_of(id) {
            if let Some(f) = &d.form {
                size = f.size.or(size);
                color = f.color.or(color);
            }
            if let Some(t) = d.tint {
                color = Some(t);
            }
        }
        (size.is_some() || color.is_some()).then_some((size, color))
    }

    pub(crate) fn inspect_loadout(&self, actor: &str) -> serde_json::Value {
        let d = &self.programs.document;
        let grants: Vec<_> = self
            .loadout(actor)
            .into_iter()
            .map(|g| {
                let patches = self.patches_for(actor, g.program);
                serde_json::json!({
                    "program": d.programs[g.program].id,
                    "source": g.source,
                    "origin": g.origin,
                    "patches": patches,
                })
            })
            .collect();
        let statuses: Vec<_> = self
            .statuses_of(actor)
            .map(|(s, def)| {
                serde_json::json!({"status": def.id, "stacks": s.stacks, "until": s.until,
                    "instigator": s.instigator, "tags": def.tags})
            })
            .collect();
        serde_json::json!({
            "actor": actor,
            "grants": grants,
            "slots": self.programs.equipped.get(actor),
            "statuses": statuses,
            "moving": self.programs.motions.iter().any(|m| m.actor == actor),
            "tick": self.tick,
        })
    }
}
