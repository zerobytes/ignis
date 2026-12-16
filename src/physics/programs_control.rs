//! Control effects (programs version 25): fear, faction statuses (disguise,
//! charm), stealing statuses, changing cooldowns and taming.
use super::summons::Summoned;
use super::*;

impl Simulation {
    /// Factions the actors count as now: the newest faction status wins, then
    /// a taming (the owner's faction); everyone else goes back to its own.
    pub(super) fn refresh_factions(&mut self) {
        let doc = self.programs.document.clone();
        let statuses = doc.statuses.iter().any(|s| s.faction.is_some());
        let tamed = self.programs.summons.iter().any(|s| s.tamed);
        if !statuses && !tamed && self.programs.faction_base.is_empty() {
            return;
        }
        // The faction an actor would have without any change.
        let base = |sim: &Self, actor: &str| -> Option<String> {
            match sim.programs.faction_base.get(actor) {
                Some(b) => b.clone(),
                None => sim
                    .actor_slot_by_id(actor)
                    .and_then(|a| sim.actors.faction_label(a).map(str::to_string)),
            }
        };
        let mut want: BTreeMap<String, Option<String>> = BTreeMap::new();
        if statuses {
            let mut newest: BTreeMap<&str, (u64, Option<String>)> = BTreeMap::new();
            for s in &self.programs.statuses {
                let Some(change) = &doc.statuses[s.status].faction else {
                    continue;
                };
                let label = match change {
                    pg::FactionChange::Named { faction } => Some(faction.clone()),
                    pg::FactionChange::Instigator => {
                        s.instigator.as_deref().and_then(|i| base(self, i))
                    }
                };
                let slot = newest.entry(s.target.as_str()).or_insert((0, None));
                if s.id >= slot.0 {
                    *slot = (s.id, label);
                }
            }
            want.extend(newest.into_iter().map(|(a, (_, l))| (a.to_string(), l)));
        }
        for s in self.programs.summons.iter().filter(|s| s.tamed) {
            if !want.contains_key(&s.entity) {
                want.insert(s.entity.clone(), base(self, &s.owner));
            }
        }
        let restore: Vec<String> = self
            .programs
            .faction_base
            .keys()
            .filter(|a| !want.contains_key(*a))
            .cloned()
            .collect();
        for actor in restore {
            let b = self.programs.faction_base.remove(&actor).flatten();
            if let Some(a) = self.actor_slot_by_id(&actor) {
                self.actors.set_faction(a, b.as_deref());
            }
        }
        for (actor, label) in want {
            let Some(a) = self.actor_slot_by_id(&actor) else {
                continue;
            };
            if !self.programs.faction_base.contains_key(&actor) {
                let own = self.actors.faction_label(a).map(str::to_string);
                self.programs.faction_base.insert(actor.clone(), own);
            }
            self.actors.set_faction(a, label.as_deref());
        }
    }

    /// Feared actors run from whoever scared them, right before characters move.
    pub(crate) fn apply_fear(&mut self) {
        let doc = self.programs.document.clone();
        if !doc.statuses.iter().any(|s| s.flee.is_some()) {
            return;
        }
        let mut runs: BTreeMap<String, (u64, Vec3)> = BTreeMap::new();
        for s in &self.programs.statuses {
            let Some(flee) = doc.statuses[s.status].flee else {
                continue;
            };
            let (Some(at), Some(from)) = (
                self.entity_position(&s.target),
                s.instigator
                    .as_deref()
                    .and_then(|i| self.entity_position(i)),
            ) else {
                continue;
            };
            let away = Vec3::new(at.x - from.x, 0., at.z - from.z);
            let dir = if away.length_squared() > 1e-6 {
                away.normalize()
            } else {
                Vec3::Z
            };
            let slot = runs.entry(s.target.clone()).or_insert((0, Vec3::ZERO));
            if s.id >= slot.0 {
                *slot = (s.id, dir * flee.speed);
            }
        }
        for (actor, (_, v)) in runs {
            if self
                .actor_slot_by_id(&actor)
                .is_some_and(|a| self.vitality.dead(a as usize))
            {
                continue;
            }
            self.drive_actor(&actor, v);
            if let Some(n) = self.npcs.get_mut(&actor) {
                n.face_velocity([v.x, v.z]);
            }
            if self.programs.headings.contains_key(&actor) && v.length_squared() > 1e-6 {
                let f = v.normalize();
                self.programs.headings.insert(actor, [f.x, f.z]);
            }
        }
    }

    /// Moves `target`'s statuses with these tags to `thief`, newest first,
    /// with the time they had left; returns how many moved.
    pub(super) fn steal_statuses(
        &mut self,
        thief: &str,
        target: &str,
        tags: &[String],
        max: Option<u8>,
    ) -> usize {
        if thief == target {
            return 0;
        }
        let doc = self.programs.document.clone();
        let mut taken: Vec<(u64, usize, u64, u8)> = self
            .programs
            .statuses
            .iter()
            .filter(|s| {
                s.target == target && doc.statuses[s.status].tags.iter().any(|t| tags.contains(t))
            })
            .map(|s| (s.id, s.status, s.until, s.stacks))
            .collect();
        taken.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
        if let Some(m) = max {
            taken.truncate(m as usize);
        }
        let ids: Vec<u64> = taken.iter().map(|t| t.0).collect();
        self.remove_status_instances(target, "stolen", &ids);
        let tick = self.tick;
        let mut moved = 0;
        for (_, status, until, stacks) in taken {
            let left = until.saturating_sub(tick).clamp(1, u64::from(u32::MAX)) as u32;
            if self.apply_status(thief, status, Some(thief), Some(left)) {
                moved += 1;
                if let Some(s) = self
                    .programs
                    .statuses
                    .iter_mut()
                    .find(|s| s.target == thief && s.status == status)
                {
                    s.stacks = s.stacks.max(stacks);
                }
            }
        }
        moved
    }

    /// Adds `change` ticks to the time left on `target`'s cooldowns of these
    /// programs (all when empty), never before now; returns how many changed.
    pub(super) fn change_cooldowns(
        &mut self,
        target: &str,
        programs: &[String],
        change: i64,
    ) -> usize {
        let wanted: Vec<usize> = programs
            .iter()
            .filter_map(|id| {
                self.programs
                    .document
                    .programs
                    .iter()
                    .position(|p| p.id == *id)
            })
            .collect();
        let tick = self.tick;
        let Some(state) = self.programs.actors.get_mut(target) else {
            return 0;
        };
        let mut changed = 0;
        for (p, ready) in state.ready.iter_mut() {
            if (!wanted.is_empty() && !wanted.contains(p)) || *ready <= tick {
                continue;
            }
            let left = (*ready - tick) as i64 + change;
            *ready = tick + left.max(0) as u64;
            changed += 1;
        }
        if wanted.is_empty() && change < 0 && state.global > tick {
            let left = (state.global - tick) as i64 + change;
            state.global = tick + left.max(0) as u64;
        }
        changed
    }

    /// NPC targets join the caster as tamed summons; returns how many.
    pub(super) fn tame(
        &mut self,
        e: &Execution,
        targets: &[String],
        ticks: Option<u32>,
        limit: u8,
    ) -> usize {
        let until = ticks.map_or(u64::MAX, |t| self.tick + u64::from(t));
        let mut made = Vec::new();
        for target in targets {
            let alive = self
                .actor_slot_by_id(target)
                .is_some_and(|a| !self.vitality.dead(a as usize));
            if *target == e.actor || !alive || !self.npcs.contains_key(target) {
                continue;
            }
            if let Some(i) = self
                .programs
                .summons
                .iter()
                .position(|s| s.entity == *target)
            {
                // A spawned summon stays its owner's; a tamed one changes hands.
                if !self.programs.summons[i].tamed {
                    continue;
                }
                self.programs.summons.remove(i);
            }
            self.programs.summons.push(Summoned {
                entity: target.clone(),
                owner: e.actor.clone(),
                program: e.base,
                until,
                order: Default::default(),
                hold: [0.; 3],
                tamed: true,
            });
            made.push(target.clone());
        }
        if made.is_empty() {
            return 0;
        }
        self.refresh_factions();
        let n = made.len();
        self.program_event(EventKind::Summoned, e, |ev| {
            ev.targets = made;
            ev.value = n as f64;
            ev.reason = Some("tamed".into());
        });
        if limit > 0 {
            let mine: Vec<String> = self
                .programs
                .summons
                .iter()
                .filter(|s| s.owner == e.actor && s.program == e.base && s.tamed)
                .map(|s| s.entity.clone())
                .collect();
            let extra = mine.len().saturating_sub(usize::from(limit));
            for id in mine.into_iter().take(extra) {
                self.dismiss(&id, "limit");
            }
        }
        n
    }
}
