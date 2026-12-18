//! Programs that run by themselves: passives started while granted, reactions
//! to influence receipts, statuses and media (with a deterministic chance),
//! marks and data listeners. Each tick reads what happened since the last
//! one, so a reaction to a reaction waits a tick; a scene-wide budget per
//! tick bounds loops.
use super::*;
use crate::programs::automatic::{
    self as auto, ListenerActor, MAX_CHAIN, MAX_REACTIONS_PER_TICK, MarkShare, ReactionOn,
    StatusRole,
};
use crate::programs::{AimKind, AimSource};

/// One reason to react.
struct Trigger {
    holder: String,
    other: Option<String>,
    key: String,
    /// Chain of what caused it (0 when no automatic program did).
    chain: u8,
    matches: Box<dyn Fn(&ReactionOn) -> bool>,
}

impl Simulation {
    /// Passives, reactions; queues their activations for this tick.
    pub(super) fn program_automatic(&mut self) {
        self.programs.automatic_this_tick = 0;
        let d = self.programs.document.clone();
        let has = |f: &dyn Fn(&pg::Activation) -> bool| d.programs.iter().any(|p| f(&p.activation));
        if has(&|a| matches!(a, pg::Activation::Passive { .. })) {
            self.program_passives();
        }
        if d.programs.iter().any(|p| p.pushback.is_some()) {
            self.cast_pushback();
        }
        if has(&|a| matches!(a, pg::Activation::Reaction)) {
            self.program_reactions();
        } else {
            self.programs.receipt_cursor = self.influence.packets;
            self.programs.reaction_cursor = self.programs.sequence;
            self.programs.death_cursor = self.deaths_seen();
        }
    }

    fn deaths_seen(&self) -> u64 {
        self.vitality.state.dropped_deaths + self.vitality.state.deaths.len() as u64
    }

    /// Damage since the last tick delays the casts of programs with pushback.
    fn cast_pushback(&mut self) {
        let cursor = self.programs.receipt_cursor;
        let mut hits: BTreeMap<String, u32> = BTreeMap::new();
        for r in self
            .influence
            .receipts
            .iter()
            .filter(|r| r.packet > cursor && !r.dry_run)
        {
            let damaged = r
                .components
                .iter()
                .any(|c| c.polarity == crate::influence::Polarity::Subtract && c.applied > 0);
            if let Some(t) = r.target.strip_prefix("entity:").filter(|_| damaged) {
                *hits.entry(t.to_string()).or_default() += 1;
            }
        }
        if hits.is_empty() {
            return;
        }
        for e in self.programs.executions.iter_mut() {
            let Some(n) = hits.get(&e.actor) else {
                continue;
            };
            let Some(pb) = self.programs.effective[e.program].pushback else {
                continue;
            };
            if let Mode::Charging { since } = &mut e.mode {
                let add = (pb.ticks * n).min(pb.max_ticks.saturating_sub(e.pushed));
                *since += u64::from(add);
                e.pushed += add;
            }
        }
    }

    fn actors_with_programs(&self) -> Vec<String> {
        self.scene
            .entities
            .iter()
            .filter(|e| self.actor_slot_by_id(&e.id).is_some())
            .map(|e| e.id.clone())
            .collect()
    }

    fn program_passives(&mut self) {
        let d = self.programs.document.clone();
        let passive = |i: usize| matches!(d.programs[i].activation, pg::Activation::Passive { .. });
        // Most actors draw their programs from grants alone: index those once
        // and build the full loadout only for actors with other sources.
        let mut granted: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for g in &d.grants {
            for p in &g.programs {
                if let Some(i) = d
                    .programs
                    .iter()
                    .position(|x| x.id == *p)
                    .filter(|i| passive(*i))
                {
                    granted.entry(g.entity.as_str()).or_default().push(i);
                }
            }
        }
        let mut sourced: BTreeSet<&str> =
            self.programs.equipped.keys().map(String::as_str).collect();
        for s in &self.programs.statuses {
            let def = &d.statuses[s.status];
            if !def.sources.is_empty() || def.form.as_ref().is_some_and(|f| f.replace_loadout) {
                sourced.insert(s.target.as_str());
            }
        }
        let held = !d.objects.is_empty();
        let mut now = BTreeSet::new();
        let candidates: Vec<String> = if held {
            self.actors_with_programs()
        } else {
            let mut c: BTreeSet<&str> = granted.keys().copied().collect();
            c.extend(sourced.iter().copied());
            c.extend(
                self.programs
                    .spawned
                    .iter()
                    .filter(|(_, t)| granted.contains_key(t.as_str()))
                    .map(|(e, _)| e.as_str()),
            );
            c.into_iter().map(str::to_owned).collect()
        };
        for actor in candidates {
            if self.actor_slot_by_id(&actor).is_none() {
                continue;
            }
            if self
                .actor_slot_by_id(&actor)
                .is_some_and(|a| self.vitality.dead(a as usize))
            {
                continue;
            }
            if held || sourced.contains(actor.as_str()) {
                for g in self.loadout(&actor) {
                    if passive(g.program) {
                        now.insert((actor.clone(), g.program));
                    }
                }
            } else if let Some(list) = granted.get(self.grant_entity(&actor)) {
                for p in list {
                    now.insert((actor.clone(), *p));
                }
            }
        }
        let before = std::mem::take(&mut self.programs.passives);
        for (actor, program) in before.difference(&now) {
            if let Some(i) = self
                .programs
                .executions
                .iter()
                .position(|e| e.actor == *actor && e.base == *program && e.mode != Mode::Done)
            {
                self.programs.executions[i].mode = Mode::Done;
                let e = e_clone(&self.programs.executions[i]);
                self.program_event(EventKind::Cancelled, &e, |ev| {
                    ev.reason = Some("revoked".into())
                });
            }
        }
        let tick = self.tick;
        for (actor, program) in now.difference(&before) {
            self.programs.pending.push(Request::Activate {
                actor: actor.clone(),
                program: *program,
                target: None,
                point: None,
                direction: None,
                aim: Some(AimSource {
                    kind: AimKind::Passive,
                    actor: None,
                    tick: Some(tick),
                }),
                chain: 0,
                inputs: Default::default(),
            });
        }
        self.programs.passives = now;
    }

    fn program_reactions(&mut self) {
        let mut triggers: Vec<Trigger> = Vec::new();
        let entity = |s: &str| s.strip_prefix("entity:").map(str::to_string);
        // Influence received and dealt since the last tick.
        let cursor = self.programs.receipt_cursor;
        for r in self
            .influence
            .receipts
            .iter()
            .filter(|r| r.packet > cursor && !r.dry_run)
        {
            let comps: Vec<(crate::influence::Polarity, Vec<String>, i64)> = r
                .components
                .iter()
                .map(|c| (c.polarity, c.natures.clone(), c.applied))
                .collect();
            let target = entity(&r.target);
            let instigator = r.instigator.as_deref().and_then(entity);
            let sum = move |polarity: crate::influence::Polarity, natures: &[String]| -> i64 {
                comps
                    .iter()
                    .filter(|c| c.0 == polarity && auto::nature_matches(natures, &c.1))
                    .map(|c| c.2)
                    .sum()
            };
            let sum = std::rc::Rc::new(sum);
            let chain = self
                .programs
                .chain_packets
                .get(&r.packet)
                .copied()
                .unwrap_or(0);
            // Bars that reached zero (posture broken).
            for b in r.bars.iter().filter(|b| b.before > 0 && b.after <= 0) {
                let Some(h) = entity(&b.holder) else {
                    continue;
                };
                let bar = b.bar.clone();
                triggers.push(Trigger {
                    other: instigator.clone().filter(|i| *i != h),
                    holder: h,
                    key: format!("z{}.{}", r.packet, b.bar),
                    chain,
                    matches: Box::new(move |on| match on {
                        ReactionOn::BarZeroed { bar: want } => {
                            want.as_ref().is_none_or(|w| *w == bar)
                        }
                        _ => false,
                    }),
                });
            }
            if let Some(t) = &target {
                let s = sum.clone();
                triggers.push(Trigger {
                    holder: t.clone(),
                    other: instigator.clone().filter(|i| i != t),
                    key: format!("p{}", r.packet),
                    chain,
                    matches: Box::new(move |on| match on {
                        ReactionOn::Received {
                            polarity,
                            natures,
                            min_amount,
                        } => s(*polarity, natures) >= (*min_amount).max(1),
                        _ => false,
                    }),
                });
            }
            if let (Some(i), Some(t)) = (&instigator, &target)
                && i != t
            {
                let s = sum.clone();
                triggers.push(Trigger {
                    holder: i.clone(),
                    other: Some(t.clone()),
                    key: format!("p{}", r.packet),
                    chain,
                    matches: Box::new(move |on| match on {
                        ReactionOn::Dealt {
                            polarity,
                            natures,
                            min_amount,
                        } => s(*polarity, natures) >= (*min_amount).max(1),
                        _ => false,
                    }),
                });
            }
        }
        self.programs.receipt_cursor = self.influence.packets;
        self.programs.chain_packets.clear();
        // Deaths since the last tick: the killer's kill, the victim's death.
        let seen = self.deaths_seen();
        let first = self
            .programs
            .death_cursor
            .max(self.vitality.state.dropped_deaths);
        for k in first..seen {
            let d = self.vitality.state.deaths[(k - self.vitality.state.dropped_deaths) as usize];
            let id = |slot: u16| self.actors.id(&self.scene, slot).to_string();
            let (victim, killer) = (id(d.actor), id(d.source));
            let attitude = (d.source != d.actor)
                .then(|| self.actors.attitude(d.source, d.actor));
            if d.source != d.actor {
                triggers.push(Trigger {
                    holder: killer.clone(),
                    other: Some(victim.clone()),
                    key: format!("k{k}"),
                    chain: 0,
                    matches: Box::new(move |on| match on {
                        ReactionOn::Killed { relation } => {
                            relation.is_none_or(|r| Some(r) == attitude)
                        }
                        _ => false,
                    }),
                });
            }
            triggers.push(Trigger {
                holder: victim,
                other: (d.source != d.actor).then_some(killer),
                key: format!("d{k}"),
                chain: 0,
                matches: Box::new(|on| matches!(on, ReactionOn::Died {})),
            });
        }
        self.programs.death_cursor = seen;
        // Statuses applied since the last tick.
        let cursor = self.programs.reaction_cursor;
        for ev in self
            .programs
            .events
            .iter()
            .filter(|e| e.sequence > cursor && e.kind == EventKind::StatusApplied)
        {
            let Some(id) = ev.status.clone() else {
                continue;
            };
            let tags = self
                .programs
                .document
                .status(&id)
                .map(|s| s.tags.clone())
                .unwrap_or_default();
            let target = ev.actor.clone();
            let instigator = ev.targets.first().cloned();
            let chain = self
                .programs
                .chain_events
                .get(&ev.sequence)
                .copied()
                .unwrap_or(0);
            for role in [StatusRole::Target, StatusRole::Instigator] {
                let (holder, other) = match role {
                    StatusRole::Target => (Some(target.clone()), instigator.clone()),
                    StatusRole::Instigator => (instigator.clone(), Some(target.clone())),
                };
                let Some(holder) = holder else {
                    continue;
                };
                let (id, tags) = (id.clone(), tags.clone());
                triggers.push(Trigger {
                    other: other.filter(|o| *o != holder),
                    holder,
                    key: format!("s{}", ev.sequence),
                    chain,
                    matches: Box::new(move |on| match on {
                        ReactionOn::Status {
                            status,
                            tags: want,
                            role: r,
                        } => {
                            *r == role
                                && status.as_ref().is_none_or(|s| *s == id)
                                && (want.is_empty() || want.iter().any(|w| tags.contains(w)))
                        }
                        _ => false,
                    }),
                });
            }
        }
        self.programs.reaction_cursor = self.programs.sequence;
        self.programs.chain_events.clear();
        // Reaction programs per holder, from the loadout now.
        let mut programs: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut reactions_of = |sim: &Simulation, holder: &str| -> Vec<usize> {
            programs
                .entry(holder.to_string())
                .or_insert_with(|| {
                    sim.loadout(holder)
                        .into_iter()
                        .map(|g| g.program)
                        .filter(|p| sim.programs.document.programs[*p].reaction.is_some())
                        .collect()
                })
                .clone()
        };
        // Media entered and left by holders of medium reactions.
        let media = self.mechanics.document.media.clone();
        // A mixture already has contacts for the carrier and each component.
        // Keep the original single water slot for plain simulated water.
        let water_tags = self
            .earthwork
            .document
            .simulated_water()
            .filter(|w| w.liquids.is_empty())
            .map(|w| w.medium.tags.clone());
        if !media.is_empty() || water_tags.is_some() || !self.fluids.tags.is_empty() {
            let mut inside_now: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for actor in self.actors_with_programs() {
                let wants = reactions_of(self, &actor).into_iter().any(|p| {
                    matches!(
                        self.programs.document.programs[p]
                            .reaction
                            .as_ref()
                            .map(|r| &r.on),
                        Some(ReactionOn::EnteredMedium { .. } | ReactionOn::LeftMedium { .. })
                    )
                });
                let Some(at) = self.entity_position(&actor).filter(|_| wants) else {
                    continue;
                };
                let mut now: Vec<usize> = media
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| crate::physics::mechanics::inside(m, at))
                    .map(|(i, _)| i)
                    .collect();
                if water_tags.is_some() && self.earthwork.water_medium(at, 0.).is_some() {
                    now.push(media.len());
                }
                if let Some(ids) = self.fluids.inside.get(&actor) {
                    now.extend(ids.iter().map(|i| media.len() + 1 + *i));
                }
                let before = self
                    .programs
                    .media_inside
                    .get(&actor)
                    .cloned()
                    .unwrap_or_default();
                for (list, entered) in [(&now, true), (&before, false)] {
                    let other = if entered { &before } else { &now };
                    for &m in list.iter().filter(|m| !other.contains(m)) {
                        let tags = match media.get(m) {
                            Some(medium) => medium.tags.clone(),
                            None if m > media.len() => self
                                .fluids
                                .tags
                                .get(m - media.len() - 1)
                                .cloned()
                                .unwrap_or_default(),
                            None => water_tags.clone().unwrap_or_default(),
                        };
                        triggers.push(Trigger {
                            holder: actor.clone(),
                            other: None,
                            key: format!("m{m}{}", if entered { "in" } else { "out" }),
                            chain: 0,
                            matches: Box::new(move |on| {
                                let want = match (on, entered) {
                                    (ReactionOn::EnteredMedium { tags }, true)
                                    | (ReactionOn::LeftMedium { tags }, false) => tags,
                                    _ => return false,
                                };
                                want.is_empty() || want.iter().any(|w| tags.contains(w))
                            }),
                        });
                    }
                }
                inside_now.insert(actor, now);
            }
            self.programs.media_inside = inside_now;
        }
        // Match, roll and queue: one activation per holder and program a tick.
        let tick = self.tick;
        let mut started: BTreeSet<(String, usize)> = BTreeSet::new();
        for t in triggers {
            for p in reactions_of(self, &t.holder) {
                let Some(reaction) = self.programs.document.programs[p].reaction.clone() else {
                    continue;
                };
                if started.contains(&(t.holder.clone(), p)) || !(t.matches)(&reaction.on) {
                    continue;
                }
                if t.chain >= MAX_CHAIN {
                    self.programs.dropped_reactions += 1;
                    continue;
                }
                let id = self.programs.document.programs[p].id.clone();
                let other = t.other.clone().unwrap_or_default();
                if reaction.chance < 1.
                    && auto::roll(&[&t.holder, &id, &other, &t.key], tick) >= reaction.chance
                {
                    continue;
                }
                if !self.take_automatic_budget() {
                    continue;
                }
                started.insert((t.holder.clone(), p));
                self.programs.pending.push(Request::Activate {
                    actor: t.holder.clone(),
                    program: p,
                    target: t.other.clone(),
                    point: None,
                    direction: None,
                    aim: Some(AimSource {
                        kind: AimKind::Reaction,
                        actor: t.other.clone(),
                        tick: Some(tick),
                    }),
                    chain: t.chain + 1,
                    inputs: Default::default(),
                });
            }
        }
    }

    /// One more automatic activation this tick, or false (counted as dropped).
    fn take_automatic_budget(&mut self) -> bool {
        if self.programs.automatic_this_tick >= MAX_REACTIONS_PER_TICK {
            self.programs.dropped_reactions += 1;
            return false;
        }
        self.programs.automatic_this_tick += 1;
        true
    }

    /// Document listeners for a signal: queued for the next tick.
    pub(super) fn signal_listeners(
        &mut self,
        name: &str,
        program: usize,
        emitter: &str,
        delivery: &Delivery,
    ) {
        let from = self.programs.document.programs[program].id.clone();
        let listeners: Vec<pg::DataListener> = self
            .programs
            .document
            .listeners
            .iter()
            .filter(|l| l.signal == name && l.from_program.as_ref().is_none_or(|p| from == *p))
            .cloned()
            .collect();
        let tick = self.tick;
        let chain = self.programs.delivering_chain;
        if !listeners.is_empty() && chain >= MAX_CHAIN {
            self.programs.dropped_reactions += 1;
            return;
        }
        for l in listeners {
            let actor = match &l.actor {
                ListenerActor::Emitter => Some(emitter.to_string()),
                ListenerActor::Target => delivery.targets.first().cloned(),
                ListenerActor::Entity { id } => Some(id.clone()),
            };
            let (Some(actor), Some(p)) = (
                actor,
                self.programs
                    .document
                    .programs
                    .iter()
                    .position(|x| x.id == l.program),
            ) else {
                continue;
            };
            if !self.take_automatic_budget() {
                continue;
            }
            self.programs.pending.push(Request::Activate {
                actor,
                program: p,
                target: delivery.targets.first().cloned(),
                point: Some(delivery.point),
                direction: None,
                aim: Some(AimSource {
                    kind: AimKind::Listener,
                    actor: Some(emitter.to_string()),
                    tick: Some(tick),
                }),
                chain: chain + 1,
                inputs: Default::default(),
            });
        }
    }

    /// Whether `candidate` carries `status`, applied by `by` when given.
    pub(super) fn carries_status(&self, candidate: &str, status: &str, by: Option<&str>) -> bool {
        let d = &self.programs.document;
        self.programs.statuses.iter().any(|s| {
            s.target == candidate
                && d.statuses[s.status].id == status
                && by.is_none_or(|b| s.instigator.as_deref() == Some(b))
        })
    }

    /// Entities revealed to `observer` by mark statuses.
    pub(crate) fn marks_for(&self, observer: &str) -> Json {
        let d = &self.programs.document;
        let observer_slot = self.actor_slot_by_id(observer);
        let marks: Vec<Json> = self
            .programs
            .statuses
            .iter()
            .filter_map(|s| {
                let def = &d.statuses[s.status];
                let mark = def.mark?;
                let instigator = s.instigator.as_deref()?;
                let shared = instigator == observer
                    || (mark.share == MarkShare::Allies
                        && observer_slot
                            .zip(self.actor_slot_by_id(instigator))
                            .is_some_and(|(a, b)| {
                                a == b
                                    || self.actors.attitude(a, b)
                                        == crate::targeting::Attitude::Allied
                            }));
                if !shared || s.target == observer {
                    return None;
                }
                Some(json!({
                    "entity": s.target, "status": def.id, "instigator": instigator,
                    "position": self.entity_position(&s.target).map(|p| p.to_array()),
                    "until": s.until, "evidence": "mark",
                }))
            })
            .collect();
        json!({"observer": observer, "marks": marks, "tick": self.tick})
    }
}
