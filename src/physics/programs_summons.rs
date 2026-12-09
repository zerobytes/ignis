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

    fn dismiss(&mut self, id: &str, reason: &str) {
        let Some(i) = self.programs.summons.iter().position(|s| s.entity == id) else {
            return;
        };
        let s = self.programs.summons.remove(i);
        if let Some(index) = self.scene.entities.iter().position(|x| x.id == id) {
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
