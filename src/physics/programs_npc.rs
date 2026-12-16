//! NPCs using programs (Marco 21).
//!
//! Before sensing, the simulation tells perception what each `use_program`
//! objective may know of its program (ready, affordable, range, evidence,
//! dispels, the charge or channel in progress). After sensing, objectives
//! whose decision says go send an activation with the frozen aim; a charge or
//! channel that needs vision is cancelled when the NPC stops seeing its
//! target. A refused activation waits `retry_ticks`.
use super::*;
use crate::targeting::TargetMode as Selection;
use crate::perception::{ProgramOffer, ProgramSense, Source};
use crate::programs::{Center, Evidence, Selector};

/// An NPC objective using a program: index, slot, policy, retry ticks.
type ProgramObjective = (usize, u8, crate::program_policy::ProgramPolicy, u32);

/// A heal target an NPC holds for its support group until `until`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct NpcLease {
    pub group: u16,
    pub target: String,
    pub holder: String,
    pub until: u64,
}

/// An activation an NPC objective sent, waiting for its outcome.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct NpcRequest {
    pub actor: String,
    pub program: String,
    pub objective: u8,
    pub retry_ticks: u32,
}

impl Simulation {
    /// Objectives that use programs, by NPC: index, slot, policy.
    fn program_objectives(&self) -> Vec<(usize, Vec<ProgramObjective>)> {
        let mut out = Vec::new();
        for (index, e) in self.scene.entities.iter().enumerate() {
            let Some(os) = e.npc.as_ref().and_then(|n| n.objectives.as_ref()) else {
                continue;
            };
            let list: Vec<_> = os
                .iter()
                .enumerate()
                .filter_map(|(i, o)| match o.action {
                    crate::objectives::Action::UseProgram {
                        slot,
                        retry_ticks,
                        policy,
                    } => Some((i, slot, policy, retry_ticks)),
                    _ => None,
                })
                .collect();
            if !list.is_empty() {
                out.push((index, list));
            }
        }
        out
    }

    /// What perception may know of every `use_program` objective now.
    pub(crate) fn program_sense(&self) -> Option<ProgramSense> {
        if !self.programs.is_active() {
            return None;
        }
        let objectives = self.program_objectives();
        let mut sense = ProgramSense::default();
        self.sense_stimuli(&mut sense);
        self.summon_marks(&mut sense);
        self.sense_threat(&mut sense);
        sense.veils = self
            .programs
            .fields
            .iter()
            .filter_map(|f| {
                let d = &self.programs.document.fields[f.def];
                d.blocks_vision.then_some((f.center, d.radius, d.height))
            })
            .collect();
        let mut dispels = false;
        for (index, list) in objectives {
            let e = &self.scene.entities[index];
            if self.actor_slot_by_id(&e.id).is_none() {
                continue;
            }
            let count = e
                .npc
                .as_ref()
                .and_then(|n| n.objectives.as_ref())
                .map_or(0, |o| o.len());
            let mut offers = vec![None; count];
            for (i, slot, policy, _) in list {
                let offer = self.program_offer(&e.id, slot);
                dispels |= policy.require_dispel_match;
                offers[i] = offer;
            }
            sense.offers.insert(e.id.clone(), offers);
        }
        let ids: Vec<String> = self
            .actors
            .actors
            .iter()
            .map(|&i| self.scene.entities[i as usize].id.clone())
            .collect();
        if dispels {
            sense.status_tags = ids
                .iter()
                .map(|id| self.status_tags(id).into_iter().collect())
                .collect();
        }
        // Heal targets held by NPC executions that reserve support.
        for e in &self.programs.executions {
            let Some(target) = e.target.as_deref().and_then(|t| self.actor_slot_by_id(t)) else {
                continue;
            };
            let Some(group) = self
                .entity_index(&e.actor)
                .and_then(|i| self.scene.entities[i].npc.as_ref())
                .and_then(|n| n.cooperation)
                .filter(|c| c.reserve_support)
                .map(|c| c.group)
            else {
                continue;
            };
            let heals = self.programs.effective[e.program]
                .decision
                .as_ref()
                .is_some_and(|d| d.roles.iter().any(|r| r == "heal"));
            if let (true, Some(holder)) = (heals, self.actor_slot_by_id(&e.actor)) {
                sense.reserved.push((group, target, holder));
            }
        }
        // Leases from earlier heals last the group's `support_lease_ticks`.
        for l in &self.programs.npc_leases {
            if let (Some(target), Some(holder)) = (
                self.actor_slot_by_id(&l.target),
                self.actor_slot_by_id(&l.holder),
            ) && self.tick < l.until
                && !self.vitality.dead(holder as usize)
            {
                sense.reserved.push((l.group, target, holder));
            }
        }
        Some(sense)
    }

    /// What sensors read from programs: perception multipliers, this tick's
    /// sounds, flashes still visible and the marks shared with each NPC.
    fn sense_stimuli(&self, sense: &mut ProgramSense) {
        use senses::StimulusKind;
        let tick = self.tick;
        for (slot, &index) in self.actors.actors.iter().enumerate() {
            let id = &self.scene.entities[index as usize].id;
            if self.statuses_of(id).any(|(_, d)| d.perception.is_some()) {
                sense.perception.insert(slot as u16, self.perception_of(id));
            }
        }
        for s in &self.programs.stimuli {
            let emitter = self
                .scene
                .reference(&s.emitter)
                .filter(|r| self.actors.actor_slot(*r).is_some());
            match s.kind {
                StimulusKind::Sound if s.tick == tick => sense.sounds.push(crate::noise::Noise {
                    emitter_instance: emitter,
                    id: crate::noise::event_id(
                        crate::noise::Domain::Program,
                        s.sequence.min(crate::noise::MAX_SERIAL),
                    ),
                    tick,
                    position: s.position,
                    radius: s.radius.clamp(0.1, 100.),
                    emitter_index: None,
                }),
                StimulusKind::Sight if s.tick <= tick && tick <= s.until => {
                    sense.flashes.push(crate::perception::Flash {
                        id: crate::noise::event_id(
                            crate::noise::Domain::Program,
                            s.sequence.min(crate::noise::MAX_SERIAL),
                        ),
                        tick: s.tick,
                        position: s.position,
                        radius: s.radius,
                        emitter,
                        emitter_id: s.emitter.clone(),
                        origin: if s.reveals {
                            self.entity_position(&s.emitter).map(|p| p.to_array())
                        } else {
                            None
                        },
                    })
                }
                _ => {}
            }
        }
        // Marks: the instigator, and its allies when shared, see the holder.
        let d = &self.programs.document;
        for st in &self.programs.statuses {
            let Some(mark) = d.statuses[st.status].mark else {
                continue;
            };
            let (Some(instigator), Some(target), Some(at)) = (
                st.instigator.as_deref(),
                self.actor_slot_by_id(&st.target),
                self.entity_position(&st.target),
            ) else {
                continue;
            };
            let by = self.actor_slot_by_id(instigator);
            for (slot, &index) in self.actors.actors.iter().enumerate() {
                let e = &self.scene.entities[index as usize];
                if e.npc.is_none() || e.id == st.target {
                    continue;
                }
                let shared = e.id == instigator
                    || (mark.share == pg::automatic::MarkShare::Allies
                        && by.is_some_and(|b| {
                            self.actors.attitude(slot as u16, b)
                                == crate::targeting::Attitude::Allied
                        }));
                if shared {
                    sense
                        .marks
                        .entry(e.id.clone())
                        .or_default()
                        .push((target, at.to_array()));
                }
            }
        }
    }

    /// For NPCs whose tactics keep their programs' distance: the longest
    /// range of their offensive `use_program` objectives, cooling down or not.
    pub(crate) fn offense_ranges(&self) -> BTreeMap<String, f32> {
        let mut out = BTreeMap::new();
        if !self.programs.is_active() {
            return out;
        }
        for (index, list) in self.program_objectives() {
            let e = &self.scene.entities[index];
            let wants = e
                .npc
                .as_ref()
                .and_then(|n| n.objectives.as_ref())
                .is_some_and(|os| {
                    os.iter().any(|o| {
                        matches!(o.action, crate::objectives::Action::Tactical { configuration }
                            if configuration.range_from_programs)
                    })
                });
            if !wants {
                continue;
            }
            let best = list
                .iter()
                .filter_map(|&(_, slot, _, _)| self.program_offer(&e.id, slot))
                .filter(|o| o.roles & crate::npc_mind::ROLE_OFFENSE != 0)
                .map(|o| o.range)
                .fold(None, |m: Option<f32>, r| Some(m.map_or(r, |m| m.max(r))));
            if let Some(r) = best {
                out.insert(e.id.clone(), r);
            }
        }
        out
    }

    /// One objective's view of the program in its control slot.
    fn program_offer(&self, actor: &str, slot: u8) -> Option<ProgramOffer> {
        let d = &self.programs.document;
        let id = self.control_slot(actor, slot)?;
        let base = d.programs.iter().position(|p| p.id == id)?;
        let def = &d.programs[base];
        let grant = self.grant_for(actor, base);
        let params = grant
            .as_ref()
            .and_then(|g| g.source.as_ref())
            .and_then(|s| d.source(s))
            .map(|s| s.params.clone())
            .unwrap_or_default();
        let tick = self.tick;
        let live = self
            .programs
            .executions
            .iter()
            .find(|e| e.base == base && e.mode != Mode::Done && e.actor == actor);
        let casting = live
            .filter(|e| matches!(e.mode, Mode::Charging { .. } | Mode::Channel { .. }))
            .map(|e| e.target.as_deref().and_then(|t| self.actor_slot_by_id(t)));
        // A live toggle, recast or combo is not a cast: pressing again would
        // switch it off or spend it, so the objective waits.
        let busy = live.is_some() && casting.is_none();
        let state = self.programs.actors.get(actor);
        let mut ready_at = state.map_or(0, |s| {
            s.global.max(s.ready.get(&base).copied().unwrap_or(0))
        });
        for t in &def.tags {
            ready_at = ready_at.max(state.and_then(|s| s.tags.get(t).copied()).unwrap_or(0));
        }
        let charges = def.charges.map(|c| {
            state
                .and_then(|s| s.charges.get(&base))
                .map_or(c.max, |x| x.0)
        });
        let retry = self
            .programs
            .npc_retry
            .get(actor)
            .and_then(|r| r.get(&slot))
            .is_some_and(|&at| tick < at);
        let ready = casting.is_some()
            || (grant.is_some()
                && !busy
                && !retry
                && tick >= ready_at
                && charges != Some(0)
                && self.program_blocked(actor, def).is_none());
        let affordable = casting.is_some() || (ready && self.start_affordable(actor, def, &params));
        // What the roots need: a target, a point or direction, or nothing.
        let roots: Vec<&Selector> = def
            .roots()
            .into_iter()
            .map(|i| &def.stages[i].select)
            .collect();
        let mut selection = Selection::SelfActor;
        let mut area = false;
        let mut relation = None;
        for s in &roots {
            match s {
                Selector::Target => selection = Selection::Actor,
                Selector::Point | Selector::Direction if selection != Selection::Actor => {
                    selection = Selection::Spatial
                }
                Selector::Query { center, filter, .. } => {
                    relation = relation.or(filter.relation);
                    match center {
                        Center::Target => selection = Selection::Actor,
                        Center::Point if selection != Selection::Actor => {
                            selection = Selection::Spatial
                        }
                        Center::Caster | Center::Inherit
                            if selection == Selection::SelfActor
                                && filter.relation == Some(crate::targeting::Attitude::Hostile) =>
                        {
                            area = true
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if area && selection == Selection::SelfActor {
            selection = Selection::Actor;
        } else {
            area = false;
        }
        let decision = def.decision.clone().unwrap_or_default();
        let dispels = def
            .stages
            .iter()
            .flat_map(|s| &s.effects)
            .filter_map(|e| match e {
                pg::Effect::Dispel { tags, .. } => Some(tags.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let range = params.range.unwrap_or(def.range);
        let policy_range = self
            .entity_index(actor)
            .and_then(|i| self.scene.entities[i].npc.as_ref()?.objectives.as_ref())
            .and_then(|os| {
                os.iter().find_map(|o| match o.action {
                    crate::objectives::Action::UseProgram {
                        slot: s, policy, ..
                    } if s == slot => policy.range,
                    _ => None,
                })
            });
        Some(ProgramOffer {
            selection,
            area,
            range: policy_range.unwrap_or(if range > 0. { range } else { 20. }),
            relation,
            ready,
            retrying: retry,
            affordable,
            evidence: decision.evidence,
            dispels,
            heal: decision.roles.iter().any(|r| r == "heal"),
            roles: crate::npc_mind::role_bits(&decision.roles),
            casting,
        })
    }

    /// Whether the start-phase costs and items can be paid now.
    fn start_affordable(&self, actor: &str, def: &pg::Program, params: &pg::ParameterSet) -> bool {
        let holder = HolderRef::Entity(actor.to_string());
        let attributes = (
            self.influence_attributes(&holder),
            None::<BTreeMap<String, f64>>,
        );
        let cx = self.value_context(
            &attributes,
            [0., 0., 0.],
            None,
            None,
            params,
            self.caster_geometry(actor),
            None,
        );
        let mut spent: Vec<(&str, i64)> = Vec::new();
        for c in def.costs.iter().filter(|c| c.phase == Phase::Start) {
            let mut paid = false;
            for (bar, units) in std::iter::once((&c.bar, &c.units))
                .chain(c.fallback.iter().map(|f| (&f.bar, &f.units)))
            {
                let units = value::units(units.eval(&cx));
                let already: i64 = spent.iter().filter(|x| x.0 == bar).map(|x| x.1).sum();
                if self
                    .influence_level(&holder, bar)
                    .is_some_and(|v| v >= already + units)
                {
                    spent.push((bar, units));
                    paid = true;
                    break;
                }
            }
            if !paid {
                return false;
            }
        }
        let items: Vec<pg::items::ItemCost> = def
            .consumes
            .iter()
            .filter(|c| c.phase == Phase::Start)
            .cloned()
            .collect();
        items.is_empty() || self.has_item_costs(actor, &items).is_none()
    }

    /// Send the activations NPC objectives decided on this tick, and cancel
    /// the charges and channels whose NPC lost sight of what it aimed at.
    pub(crate) fn npc_programs(&mut self, sense: &ProgramSense) {
        let mut claimed: Vec<(u16, u16)> = Vec::new();
        let mut leases: Vec<NpcLease> = Vec::new();
        let mut cancels: Vec<(String, usize)> = Vec::new();
        let mut activations: Vec<(Request, NpcRequest)> = Vec::new();
        for (a, &index) in self.actors.actors.iter().enumerate() {
            let e = &self.scene.entities[index as usize];
            let (Some(n), Some(offers)) = (&e.npc, sense.offers.get(&e.id)) else {
                continue;
            };
            let Some(state) = self.npcs.get(&e.id) else {
                continue;
            };
            if !n.enabled
                || self.vitality.dead(a)
                || state.territory.blocked()
                || !self.lod.thinks(&e.id)
            {
                continue;
            }
            for (i, o) in n.objectives.iter().flatten().enumerate() {
                let crate::objectives::Action::UseProgram {
                    slot, retry_ticks, ..
                } = o.action
                else {
                    continue;
                };
                let Some(offer) = offers.get(i).and_then(Option::as_ref) else {
                    continue;
                };
                let Some(program) = self.control_slot(&e.id, slot) else {
                    continue;
                };
                let Some(base) = self
                    .programs
                    .document
                    .programs
                    .iter()
                    .position(|p| p.id == program)
                else {
                    continue;
                };
                let decision = state.objectives.program_decisions[i];
                let go = state.objectives.active == Some(i as u8) && decision.execute();
                if offer.casting.is_some() {
                    // Frozen aim with continuous vision: stop when it is lost.
                    if !go && offer.evidence == Evidence::VisionCurrent {
                        cancels.push((e.id.clone(), base));
                    }
                    continue;
                }
                let Some(aim) = state.objectives.program_aims[i].filter(|_| go) else {
                    continue;
                };
                if offer.heal
                    && let (Some(c), Some(t)) = (n.cooperation, decision.target)
                    && c.reserve_support
                {
                    if claimed.contains(&(c.group, t)) {
                        continue;
                    }
                    claimed.push((c.group, t));
                    leases.push(NpcLease {
                        group: c.group,
                        target: self.scene.entities[self.actors.entity(t)].id.clone(),
                        holder: e.id.clone(),
                        until: self.tick + u64::from(c.support_lease_ticks),
                    });
                }
                let target = decision
                    .target
                    .filter(|_| offer.selection == Selection::Actor && !offer.area)
                    .map(|t| self.scene.entities[self.actors.entity(t)].id.clone());
                let own = self.entity_position(&e.id).unwrap_or(Vec3::ZERO);
                let point = Vec3::from(aim.point);
                let flat = Vec3::new(point.x - own.x, 0., point.z - own.z);
                let direction = if flat.length_squared() > 1e-6 {
                    Some(flat.normalize())
                } else {
                    None
                };
                let kind = match aim.source {
                    Source::Vision | Source::Omniscient | Source::Mark => pg::AimKind::Vision,
                    Source::Sound | Source::Flash => pg::AimKind::Sound,
                    Source::Report => pg::AimKind::Report,
                };
                let observed = decision
                    .target
                    .filter(|&t| t != a as u16)
                    .map(|t| self.scene.entities[self.actors.entity(t)].id.clone());
                activations.push((
                    Request::Activate {
                        actor: e.id.clone(),
                        program: base,
                        target,
                        point: (offer.selection == Selection::Spatial).then_some(point),
                        direction,
                        aim: Some(pg::AimSource {
                            kind: if aim.tick < self.tick && kind == pg::AimKind::Vision {
                                pg::AimKind::Memory
                            } else {
                                kind
                            },
                            actor: observed,
                            tick: Some(aim.tick),
                        }),
                        chain: 0,
                        inputs: Default::default(),
                    },
                    NpcRequest {
                        actor: e.id.clone(),
                        program,
                        objective: slot,
                        retry_ticks,
                    },
                ));
            }
        }
        let tick = self.tick;
        self.programs.npc_leases.retain(|l| l.until > tick);
        self.programs.npc_leases.extend(leases);
        for (actor, program) in cancels {
            if let Some(i) = self
                .programs
                .executions
                .iter()
                .position(|e| e.actor == actor && e.base == program && e.mode != Mode::Done)
            {
                self.programs.executions[i].mode = Mode::Done;
                let e = e_clone(&self.programs.executions[i]);
                self.program_event(EventKind::Cancelled, &e, |ev| {
                    ev.reason = Some("lost_sight".into())
                });
            }
        }
        for (request, npc) in activations {
            self.programs.pending.push(request);
            self.programs.npc_requests.push(npc);
        }
    }

    /// After the requests ran: NPC activations that were refused wait.
    pub(super) fn npc_retries(&mut self, from: u64) {
        let requests = std::mem::take(&mut self.programs.npc_requests);
        let tick = self.tick;
        // This tick's refusals, once, instead of a scan of the events per request.
        let rejected: BTreeSet<(String, String)> = self
            .programs
            .events
            .iter()
            .rev()
            .take_while(|e| e.sequence > from)
            .filter(|e| e.kind == EventKind::Rejected)
            .map(|e| (e.actor.clone(), e.program.clone()))
            .collect();
        for r in requests {
            let refused = rejected.contains(&(r.actor.clone(), r.program.clone()));
            let retry = self.programs.npc_retry.entry(r.actor.clone()).or_default();
            if refused {
                retry.insert(r.objective, tick + u64::from(r.retry_ticks));
            } else {
                retry.remove(&r.objective);
            }
        }
        self.programs.npc_retry.retain(|_, r| {
            r.retain(|_, at| *at > tick);
            !r.is_empty()
        });
    }
}
