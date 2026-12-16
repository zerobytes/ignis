//! Threat (programs version 26): NPCs with automatic targeting keep a table
//! of who hurt them and who healed the actors they fight, and attack the top
//! of it; a taunt forces them onto the taunter for a while.
use super::*;
use crate::influence::Polarity;

/// One NPC's threat: by actor ID, and who taunts it until when.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct ThreatTable {
    pub entries: BTreeMap<String, f64>,
    #[serde(default)]
    pub taunt: Option<(String, u64)>,
    /// The same threat by actor slot, for perception: kept with `entries`
    /// and rebuilt after a restore (never persisted).
    #[serde(skip)]
    slots: BTreeMap<u16, f64>,
    /// Whether `slots` matches `entries` (false after a restore).
    #[serde(skip)]
    synced: bool,
}

impl Default for ThreatTable {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            taunt: None,
            slots: BTreeMap::new(),
            synced: true,
        }
    }
}

impl ThreatTable {
    fn add(&mut self, id: &str, slot: Option<u16>, amount: f64) {
        *self.entries.entry(id.to_string()).or_insert(0.) += amount;
        if let Some(slot) = slot.filter(|_| self.synced) {
            *self.slots.entry(slot).or_insert(0.) += amount;
        }
    }
}

impl Simulation {
    /// Whether `id` is an NPC that picks its target by threat.
    fn picks_by_threat(&self, rules: &pg::ThreatRules, id: &str) -> bool {
        let Some(e) = self.entity_index(id).map(|i| &self.scene.entities[i]) else {
            return false;
        };
        e.npc.as_ref().is_some_and(|n| n.targeting.is_some())
            && (rules.npcs.is_empty()
                || rules.npcs.iter().any(|n| {
                    *n == e.id || self.programs.spawned.get(&e.id).is_some_and(|t| t == n)
                }))
    }

    fn threat_multiplier(&self, rules: &pg::ThreatRules, actor: &str) -> f64 {
        rules.attribute.as_ref().map_or(1., |name| {
            let (bodies, positions) = (BTreeMap::new(), BTreeMap::new());
            let lookup = crate::physics::influence::LookupStore {
                bodies: &bodies,
                positions: &positions,
            };
            self.influence
                .attributes_of(&HolderRef::Entity(actor.to_string()), &lookup)
                .and_then(|a| a.get(name).copied())
                .unwrap_or(1.)
        })
    }

    /// Threat from one resolved influence packet: damage on an NPC that picks
    /// by threat, and healing on an actor such NPCs fight.
    pub(crate) fn record_threat(&mut self, r: &crate::influence::Receipt) {
        let Some(rules) = self.programs.document.threat.as_ref() else {
            return;
        };
        let (Some(target), Some(instigator)) = (
            r.target.strip_prefix("entity:"),
            r.instigator
                .as_deref()
                .and_then(|i| i.strip_prefix("entity:")),
        ) else {
            return;
        };
        let sum = |p: Polarity| -> f64 {
            r.components
                .iter()
                .filter(|c| c.polarity == p && c.applied > 0)
                .map(|c| c.applied as f64)
                .sum()
        };
        let (damage, healing) = (sum(Polarity::Subtract), sum(Polarity::Add));
        let hurt = damage > 0. && target != instigator && self.picks_by_threat(rules, target);
        let engaged: Vec<String> = if healing > 0. && rules.healing > 0. {
            self.programs
                .threat
                .iter()
                .filter(|(npc, t)| npc.as_str() != instigator && t.entries.contains_key(target))
                .map(|(npc, _)| npc.clone())
                .collect()
        } else {
            Vec::new()
        };
        if !hurt && engaged.is_empty() {
            return;
        }
        let m = self.threat_multiplier(rules, instigator);
        let rate = rules.healing;
        let slot = self.actor_slot_by_id(instigator);
        if hurt {
            self.programs
                .threat
                .entry(target.to_string())
                .or_default()
                .add(instigator, slot, damage * m);
        }
        if !engaged.is_empty() {
            let each = healing * rate * m / engaged.len() as f64;
            for npc in engaged {
                self.programs
                    .threat
                    .entry(npc)
                    .or_default()
                    .add(instigator, slot, each);
            }
        }
    }

    /// Dead NPCs forget their table, dead actors leave every table, taunts end.
    pub(super) fn step_threat(&mut self) {
        let deaths = self.vitality.state.dropped_deaths + self.vitality.state.deaths.len() as u64;
        let died = deaths != self.programs.threat_deaths;
        self.programs.threat_deaths = deaths;
        let stale = self.programs.threat.values().any(|t| !t.synced);
        if self.programs.threat.is_empty()
            || (!died && !stale && self.programs.threat.values().all(|t| t.taunt.is_none()))
        {
            return;
        }
        let tick = self.tick;
        let alive = |sim: &Self, id: &str| {
            sim.actor_slot_by_id(id)
                .is_some_and(|a| !sim.vitality.dead(a as usize))
        };
        let gone: Vec<String> = self
            .programs
            .threat
            .keys()
            .filter(|npc| !alive(self, npc))
            .cloned()
            .collect();
        for npc in gone {
            self.programs.threat.remove(&npc);
        }
        let mut threat = std::mem::take(&mut self.programs.threat);
        for t in threat.values_mut() {
            if died || !t.synced {
                if died {
                    t.entries.retain(|actor, _| alive(self, actor));
                }
                t.synced = true;
                t.slots = t
                    .entries
                    .iter()
                    .filter_map(|(a, v)| Some((self.actor_slot_by_id(a)?, *v)))
                    .collect();
            }
            if t.taunt
                .as_ref()
                .is_some_and(|(by, until)| tick >= *until || !alive(self, by))
            {
                t.taunt = None;
            }
        }
        threat.retain(|_, t| !t.entries.is_empty() || t.taunt.is_some());
        self.programs.threat = threat;
    }

    /// NPC targets attack `caster` for `ticks`, with its threat raised to the
    /// top of their tables; returns how many.
    pub(super) fn taunt(&mut self, caster: &str, targets: &[String], ticks: u32) -> usize {
        let Some(rules) = self.programs.document.threat.clone() else {
            return 0;
        };
        let until = self.tick + u64::from(ticks);
        let slot = self.actor_slot_by_id(caster);
        let mut n = 0;
        for target in targets {
            if target == caster || !self.picks_by_threat(&rules, target) {
                continue;
            }
            let table = self.programs.threat.entry(target.clone()).or_default();
            let top = table.entries.values().copied().fold(0., f64::max);
            let mine = table.entries.get(caster).copied().unwrap_or(0.);
            if top > mine || !table.entries.contains_key(caster) {
                table.add(caster, slot, top.max(mine) - mine);
            }
            table.taunt = Some((caster.to_string(), until));
            n += 1;
        }
        n
    }

    /// What perception reads of the threat tables.
    pub(super) fn sense_threat(&self, sense: &mut crate::perception::ProgramSense) {
        let Some(rules) = &self.programs.document.threat else {
            return;
        };
        for (npc, t) in &self.programs.threat {
            // After a restore the slot view is empty: resolve it from the IDs.
            let table = if t.synced {
                t.slots.clone()
            } else {
                t.entries
                    .iter()
                    .filter_map(|(a, v)| Some((self.actor_slot_by_id(a)?, *v)))
                    .collect()
            };
            let taunt = t
                .taunt
                .as_ref()
                .and_then(|(by, _)| self.actor_slot_by_id(by));
            sense.threat.insert(
                npc.clone(),
                crate::perception::ThreatView {
                    taunt,
                    table,
                    margin: rules.switch_margin,
                },
            );
        }
    }

    /// The threat table of one NPC, highest first (inspection).
    pub(crate) fn inspect_threat(&self, npc: &str) -> serde_json::Value {
        let Some(t) = self.programs.threat.get(npc) else {
            return serde_json::json!({"npc": npc, "entries": [], "taunt": null});
        };
        let mut entries: Vec<(&String, &f64)> = t.entries.iter().collect();
        entries.sort_by(|a, b| b.1.total_cmp(a.1).then(a.0.cmp(b.0)));
        serde_json::json!({
            "npc": npc,
            "entries": entries.iter().map(|(a, v)| serde_json::json!({"actor": a, "threat": v})).collect::<Vec<_>>(),
            "taunt": t.taunt.as_ref().map(|(by, until)| serde_json::json!({"by": by, "until": until})),
        })
    }
}
