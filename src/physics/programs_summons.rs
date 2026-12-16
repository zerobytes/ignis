//! Summons: actors spawned from an NPC template by a program, on the caster's
//! side, removed when their time runs out, when they die or when the caster
//! dies; past the program's limit the oldest go first.
use super::*;

/// One live summon.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Summoned {
    pub entity: String,
    pub owner: String,
    /// Document program that summoned it.
    pub program: usize,
    pub until: u64,
    /// What the owner told it; `stay` keeps the spot it held.
    #[serde(default)]
    pub order: pg::SummonOrder,
    #[serde(default)]
    pub hold: [f32; 3],
    /// Version 25: a tamed actor of the scene, not spawned: it goes back to
    /// its own faction when dismissed instead of being removed.
    #[serde(default)]
    pub tamed: bool,
}

impl Simulation {
    /// Spawn `count` actors of `template` around `point`; returns how many came.
    pub(super) fn summon(
        &mut self,
        e: &Execution,
        template: &str,
        count: u8,
        ticks: u32,
        limit: u8,
        point: Vec3,
    ) -> usize {
        let Some(ti) = self
            .scene
            .npc_templates
            .iter()
            .position(|t| t.id == template)
        else {
            return 0;
        };
        let caster = self.scene.entities.iter().find(|x| x.id == e.actor);
        let faction = caster.and_then(|c| c.faction.clone());
        let caster_feet = caster.map_or(point.y, |c| {
            self.entity_position(&c.id).map_or(point.y, |p| p.y) - c.transform.size[1] * 0.5
        });
        let half = self.scene.npc_templates[ti].transform.size[1] * 0.5;
        let mut made = Vec::new();
        let mut refused = None;
        for k in 0..count {
            // Around the point, on rings that widen when a spot is taken.
            let mut spawned = None;
            for attempt in 0..12u8 {
                let ring = 1.2 + f32::from(attempt / 4);
                let turn = f32::from(k) / f32::from(count)
                    + f32::from(attempt % 4) * 0.25 / f32::from(count);
                let a = std::f32::consts::TAU * turn;
                let p = Vec3::new(
                    point.x + a.sin() * ring,
                    caster_feet + half + 0.02,
                    point.z + a.cos() * ring,
                );
                match self.spawn_as(ti as u8, p.to_array(), None, faction.as_deref()) {
                    Ok((actor, _)) => {
                        spawned = Some(actor);
                        break;
                    }
                    Err(crate::population::Outcome::Occupied) => {}
                    Err(other) => {
                        refused = Some(format!("{other:?}"));
                        break;
                    }
                }
            }
            let Some(actor) = spawned else {
                refused.get_or_insert_with(|| "Occupied".into());
                continue;
            };
            let id = self.scene.entities[self.actors.entity(actor)].id.clone();
            self.programs.summons.push(Summoned {
                entity: id.clone(),
                owner: e.actor.clone(),
                program: e.base,
                until: self.tick + u64::from(ticks),
                order: Default::default(),
                hold: [0.; 3],
                tamed: false,
            });
            made.push(id);
        }
        if let Some(reason) = refused {
            self.program_event(EventKind::Rejected, e, |ev| {
                ev.reason = Some(format!("summon:{}", reason.to_lowercase()));
            });
        }
        let n = made.len();
        if n > 0 {
            self.program_event(EventKind::Summoned, e, |ev| {
                ev.targets = made;
                ev.value = n as f64;
            });
        }
        if limit > 0 {
            let mine: Vec<String> = self
                .programs
                .summons
                .iter()
                .filter(|s| s.owner == e.actor && s.program == e.base)
                .map(|s| s.entity.clone())
                .collect();
            let extra = mine.len().saturating_sub(usize::from(limit));
            for id in mine.into_iter().take(extra) {
                self.dismiss(&id, "limit");
            }
        }
        n
    }

    /// The owner's order to its summons (one of them, or all).
    pub(super) fn order_summons(&mut self, owner: &str, order: pg::SummonOrder, summon: Option<&str>) {
        let mut ordered = Vec::new();
        for i in 0..self.programs.summons.len() {
            let s = &self.programs.summons[i];
            if s.owner != owner || summon.is_some_and(|x| x != s.entity) {
                continue;
            }
            let id = s.entity.clone();
            let hold = self.entity_position(&id).map_or([0.; 3], |p| p.to_array());
            let s = &mut self.programs.summons[i];
            s.order = order.clone();
            s.hold = hold;
            ordered.push(id);
        }
        let (tick, label) = (self.tick, serde_json::to_value(&order).ok().and_then(|v| v["kind"].as_str().map(String::from)));
        self.push_program_event(pg::Event {
            sequence: 0,
            tick,
            kind: EventKind::Ordered,
            execution: 0,
            program: String::new(),
            actor: owner.to_string(),
            stage: label,
            reason: match &order {
                pg::SummonOrder::Attack { target } => Some(target.clone()),
                _ => None,
            },
            value: ordered.len() as f64,
            targets: ordered,
            point: None,
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }

    /// Marks for summons told to attack: they always know where the target is.
    pub(crate) fn summon_marks(&self, sense: &mut crate::perception::ProgramSense) {
        for s in &self.programs.summons {
            if let pg::SummonOrder::Attack { target } = &s.order
                && let (Some(slot), Some(at)) = (self.actor_slot_by_id(target), self.entity_position(target))
            {
                sense.marks.entry(s.entity.clone()).or_default().push((slot, at.to_array()));
            }
        }
    }

    /// Navigation goals of ordered summons, over what their own objectives chose.
    pub(crate) fn summon_orders(&mut self) {
        if self.programs.summons.iter().all(|s| s.order == pg::SummonOrder::Free) {
            return;
        }
        for i in 0..self.programs.summons.len() {
            let s = self.programs.summons[i].clone();
            let Some(me) = self.entity_position(&s.entity) else {
                continue;
            };
            let toward = |sim: &Self, id: &str, stop: f32| -> Option<Option<crate::navigation::NavGoal>> {
                let at = sim.entity_position(id)?;
                let index = sim.scene.entities.iter().position(|e| e.id == id)?;
                let half = sim.scene.entities[index].transform.size[1] * 0.5;
                Some((at.distance(me) > stop).then_some(crate::navigation::NavGoal {
                    position: at.to_array(),
                    excluded_entity: Some(index as u16),
                    target_half_height: half,
                    stop_distance: stop,
                    remaining_travel: None,
                    replan_on_target_change: true,
                }))
            };
            let goal = match &s.order {
                pg::SummonOrder::Free => continue,
                pg::SummonOrder::Follow => toward(self, &s.owner, 2.5),
                pg::SummonOrder::Stay => {
                    let at = Vec3::from(s.hold);
                    Some((at.distance(me) > 0.6).then_some(crate::navigation::NavGoal {
                        position: s.hold,
                        excluded_entity: None,
                        target_half_height: 0.,
                        stop_distance: 0.5,
                        remaining_travel: None,
                        replan_on_target_change: false,
                    }))
                }
                pg::SummonOrder::Attack { target } => {
                    let alive = self
                        .actor_slot_by_id(target)
                        .is_some_and(|a| !self.vitality.dead(a as usize));
                    if !alive {
                        self.programs.summons[i].order = pg::SummonOrder::Follow;
                        toward(self, &s.owner, 2.5)
                    } else if self.goals.get(&s.entity).is_some_and(|g| g.is_some()) {
                        // Its own objectives already move it (closing in, keeping range).
                        continue;
                    } else {
                        toward(self, target, 1.5)
                    }
                }
            };
            if let Some(goal) = goal {
                self.goals.insert(s.entity.clone(), goal);
            }
        }
    }

    /// Remove summons whose time ran out, that died or whose caster is gone.
    pub(super) fn step_summons(&mut self) {
        if self.programs.summons.is_empty() {
            return;
        }
        let tick = self.tick;
        let gone: Vec<(String, &'static str)> = self
            .programs
            .summons
            .iter()
            .filter_map(|s| {
                let dead = |id: &str| {
                    self.actor_slot_by_id(id)
                        .is_none_or(|a| self.vitality.dead(a as usize))
                };
                let reason = if tick >= s.until {
                    "expired"
                } else if dead(&s.entity) {
                    "died"
                } else if dead(&s.owner) {
                    "owner_gone"
                } else {
                    return None;
                };
                Some((s.entity.clone(), reason))
            })
            .collect();
        for (id, reason) in gone {
            self.dismiss(&id, reason);
        }
    }

    pub(super) fn dismiss(&mut self, id: &str, reason: &str) {
        let Some(i) = self.programs.summons.iter().position(|s| s.entity == id) else {
            return;
        };
        let s = self.programs.summons.remove(i);
        if s.tamed {
            self.refresh_factions();
        } else if let Some(index) = self.scene.entities.iter().position(|x| x.id == id) {
            self.remove_entity(index);
        }
        let program = self
            .programs
            .document
            .programs
            .get(s.program)
            .map(|p| p.id.clone())
            .unwrap_or_default();
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind: EventKind::Dismissed,
            execution: 0,
            program,
            actor: s.owner,
            stage: None,
            reason: Some(reason.into()),
            targets: vec![s.entity],
            point: None,
            value: 0.,
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }
}
