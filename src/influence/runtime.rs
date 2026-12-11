//! Influence runtime state: owned bars per holder, receipts and events.
//!
//! Adapter bars (vitality, ability resources) are read and written through a
//! [`Store`], so their own contracts (death, revival, the ability transaction)
//! remain the single source of truth.
use super::{
    BarChange, CauseKind, Compiled, ComponentReceipt, Direction, Document, EVENTS, Event,
    EventKind, HolderRef, MAX_COMPONENTS, MAX_DEPTH, Polarity, RECEIPTS, Receipt, Storage,
    pipeline::{self, Ctx, Discard, Hooks, NoHooks, Work, Works},
    registry::RawComponent,
};
use crate::model::{Result, invalid};
use glam::Vec3;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

/// A packet before the pipeline.
#[derive(Clone, Debug)]
pub struct Packet {
    pub target: HolderRef,
    pub causer: Option<HolderRef>,
    pub instigator: Option<HolderRef>,
    pub cause: CauseKind,
    pub emitter: Option<String>,
    pub components: Vec<RawComponent>,
    pub contact: Option<Vec3>,
    pub relative_speed: Option<f32>,
    pub depth: u8,
}

/// Adapter storage and world queries the runtime does not own.
pub trait Store {
    /// (value, capacity, dead) of an adapter bar of an entity.
    fn adapter(&self, entity: &str, storage: &Storage) -> Option<(i64, i64, bool)>;
    fn write_adapter(&mut self, entity: &str, storage: &Storage, value: i64, cause: &AdapterCause);
    fn position(&self, holder: &HolderRef) -> Option<Vec3>;
    /// Tags of a live (or just removed) mechanics body.
    fn body_tags(&self, id: &str) -> Option<Vec<String>>;
}

/// A store without adapters, positions or bodies (entity holders only).
pub struct NullStore;
impl Store for NullStore {
    fn adapter(&self, _: &str, _: &Storage) -> Option<(i64, i64, bool)> {
        None
    }
    fn write_adapter(&mut self, _: &str, _: &Storage, _: i64, _: &AdapterCause) {}
    fn position(&self, _: &HolderRef) -> Option<Vec3> {
        None
    }
    fn body_tags(&self, _: &str) -> Option<Vec<String>> {
        None
    }
}

/// Who changed an adapter bar, for the adapter's own history (death records).
pub struct AdapterCause {
    pub tick: u64,
    pub packet: u64,
    pub component: u8,
    pub instigator: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct HolderState {
    /// Compiled holder index.
    pub holder: u16,
    /// Owned bar values by profile slot (adapter slots stay unused).
    pub bars: Vec<i64>,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Runtime {
    /// Document and compiled tables are rebuilt from the scene on restore.
    #[serde(skip)]
    pub document: Arc<Document>,
    #[serde(skip)]
    pub compiled: Option<Arc<Compiled>>,
    pub holders: BTreeMap<HolderRef, HolderState>,
    pub receipts: VecDeque<Receipt>,
    pub dropped_receipts: u64,
    pub events: VecDeque<Event>,
    pub sequence: u64,
    pub dropped_events: u64,
    pub packets: u64,
    pub dropped_packets: u64,
    /// Last mechanics event consumed.
    pub mechanics_cursor: u64,
    /// Explicit packets and fired emitters since the simulation started; replays refuse them.
    pub explicit_total: u64,
    /// Any bar changed since the simulation started (checkpoints refuse it).
    pub touched: bool,
    /// Attributes merged with what links pass on (rings, held weapons), per tick.
    pub linked: BTreeMap<HolderRef, BTreeMap<String, f64>>,
}

impl Runtime {
    pub fn new(document: Arc<Document>, entity_exists: impl Fn(&str) -> bool) -> Self {
        let compiled = (!document.is_empty())
            .then(|| Compiled::new(&document).ok().map(Arc::new))
            .flatten();
        let mut r = Self {
            document,
            compiled,
            ..Default::default()
        };
        if let Some(c) = r.compiled.clone() {
            for (i, h) in c.holders.iter().enumerate() {
                if let super::Subject::Entity { id } = &h.subject
                    && entity_exists(id)
                {
                    r.holders
                        .insert(HolderRef::Entity(id.clone()), Self::fresh(&c, i as u16));
                }
            }
        }
        r
    }
    pub fn is_active(&self) -> bool {
        self.compiled.is_some()
    }
    /// Takes a saved state over this fresh runtime; document and tables stay.
    pub fn restore(&mut self, mut saved: Runtime) -> crate::model::Result<()> {
        if let Some(c) = &self.compiled {
            for s in saved.holders.values() {
                let Some(h) = c.holders.get(s.holder as usize) else {
                    return Err(crate::model::invalid(
                        "Saved influence does not match the scene",
                    ));
                };
                if c.profiles[h.profile as usize].bars.len() != s.bars.len() {
                    return Err(crate::model::invalid(
                        "Saved influence does not match the scene",
                    ));
                }
            }
        } else if !saved.holders.is_empty() {
            return Err(crate::model::invalid(
                "Saved influence does not match the scene",
            ));
        }
        saved.document = self.document.clone();
        saved.compiled = self.compiled.clone();
        *self = saved;
        Ok(())
    }
    fn fresh(c: &Compiled, holder: u16) -> HolderState {
        let profile = &c.profiles[c.holders[holder as usize].profile as usize];
        HolderState {
            holder,
            bars: profile
                .bars
                .iter()
                .map(|&b| c.bars[b as usize].initial.unwrap_or(0))
                .collect(),
        }
    }
    /// Compiled holder index of a reference, instantiated or not.
    pub fn holder_index(&self, r: &HolderRef, store: &dyn Store) -> Option<usize> {
        let c = self.compiled.as_ref()?;
        if let Some(s) = self.holders.get(r) {
            return Some(s.holder as usize);
        }
        match r {
            HolderRef::Entity(id) => c.entity_holder(id),
            HolderRef::Medium(id) => c.medium_holder(id),
            HolderRef::Body(id) => c.body_holder(id, &store.body_tags(id).unwrap_or_default()),
        }
    }
    pub fn profile_of(&self, r: &HolderRef, store: &dyn Store) -> Option<&super::CompiledProfile> {
        let c = self.compiled.as_ref()?;
        self.holder_index(r, store)
            .map(|h| &c.profiles[c.holders[h].profile as usize])
    }
    pub fn attributes_of(
        &self,
        r: &HolderRef,
        store: &dyn Store,
    ) -> Option<&BTreeMap<String, f64>> {
        if let Some(a) = self.linked.get(r) {
            return Some(a);
        }
        let c = self.compiled.as_ref()?;
        self.holder_index(r, store)
            .map(|h| &c.holders[h].attributes)
    }
    /// Give a spawned entity the holder of its template (fresh bars).
    pub fn adopt(&mut self, r: HolderRef, holder: usize) {
        if let Some(c) = self.compiled.clone() {
            self.touched = true;
            self.holders.insert(r, Self::fresh(&c, holder as u16));
        }
    }
    /// Instantiate a body or medium holder on first use.
    pub fn ensure(&mut self, r: &HolderRef, store: &dyn Store) -> bool {
        if self.holders.contains_key(r) {
            return true;
        }
        let Some(h) = self.holder_index(r, store) else {
            return false;
        };
        let c = self.compiled.clone().unwrap();
        self.holders.insert(r.clone(), Self::fresh(&c, h as u16));
        true
    }
    /// Value and capacity of a holder's bar (definition index).
    pub fn level(&self, r: &HolderRef, bar: u16, store: &dyn Store) -> Option<(i64, i64, bool)> {
        let c = self.compiled.as_ref()?;
        let def = &c.bars[bar as usize];
        match &def.storage {
            Storage::Owned => {
                let profile = self.profile_of(r, store)?;
                let slot = profile.slot(bar)?;
                let value = match self.holders.get(r) {
                    Some(s) => s.bars[slot],
                    None => def.initial.unwrap_or(0),
                };
                Some((value, def.capacity.unwrap_or(0), false))
            }
            storage => match r {
                HolderRef::Entity(id) => store.adapter(id, storage),
                _ => None,
            },
        }
    }
    fn push_event(&mut self, e: Event) {
        if self.events.len() == EVENTS {
            self.events.pop_front();
            self.dropped_events += 1;
        }
        self.sequence += 1;
        self.events.push_back(Event {
            sequence: self.sequence,
            ..e
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn bar_events(
        &mut self,
        tick: u64,
        holder: &HolderRef,
        bar: u16,
        before: i64,
        after: i64,
        packet: Option<u64>,
    ) {
        let c = self.compiled.clone().unwrap();
        let def = &c.bars[bar as usize];
        for t in &def.thresholds {
            let rising = before < t.value && after >= t.value;
            let falling = before > t.value && after <= t.value;
            let direction = if rising {
                Direction::Rising
            } else if falling {
                Direction::Falling
            } else {
                continue;
            };
            if t.direction != Direction::Both && t.direction != direction {
                continue;
            }
            self.push_event(Event {
                sequence: 0,
                tick,
                kind: EventKind::ThresholdCrossed,
                holder: holder.label(),
                bar: Some(def.id.clone()),
                threshold: Some(t.id.clone()),
                direction: Some(direction),
                natures: vec![],
                polarity: None,
                value: after,
                packet,
            });
        }
        if before > 0 && after == 0 {
            self.push_event(Event {
                sequence: 0,
                tick,
                kind: EventKind::BarZeroed,
                holder: holder.label(),
                bar: Some(def.id.clone()),
                threshold: None,
                direction: None,
                natures: vec![],
                polarity: None,
                value: 0,
                packet,
            });
        }
    }
    /// Commit an owned bar value planned elsewhere (a layer charged by the ability
    /// transaction), with its threshold events.
    pub fn set_owned(&mut self, holder: &HolderRef, bar: u16, value: i64, tick: u64) {
        let Some(c) = self.compiled.clone() else {
            return;
        };
        if !self.ensure(holder, &NullStore) {
            return;
        }
        let state = self.holders.get_mut(holder).unwrap();
        let profile = &c.profiles[c.holders[state.holder as usize].profile as usize];
        let Some(slot) = profile.slot(bar) else {
            return;
        };
        let before = state.bars[slot];
        if before == value {
            return;
        }
        state.bars[slot] = value;
        self.touched = true;
        self.bar_events(tick, holder, bar, before, value, None);
    }
    /// Pay costs from a holder's bars, all or nothing: `(bar, units)` pairs,
    /// summed per bar. Not a packet: no reception, layers or receipts. Returns
    /// false (and changes nothing) when any bar is missing or short.
    pub fn pay(
        &mut self,
        holder: &HolderRef,
        costs: &[(u16, i64)],
        store: &mut dyn Store,
        tick: u64,
    ) -> bool {
        let Some(c) = self.compiled.clone() else {
            return false;
        };
        let mut totals: Vec<(u16, i64)> = Vec::new();
        for &(bar, units) in costs {
            match totals.iter_mut().find(|t| t.0 == bar) {
                Some(t) => t.1 = t.1.saturating_add(units),
                None => totals.push((bar, units)),
            }
        }
        let mut plan = Vec::new();
        for &(bar, units) in &totals {
            match self.level(holder, bar, store) {
                Some((value, _, dead)) if value >= units && !dead => {
                    plan.push((bar, value, value - units))
                }
                _ => return false,
            }
        }
        if plan.iter().any(|p| p.1 != p.2) {
            self.ensure(holder, store);
        }
        for (bar, before, after) in plan {
            if before == after {
                continue;
            }
            self.touched = true;
            match &c.bars[bar as usize].storage {
                Storage::Owned => {
                    let state = self.holders.get_mut(holder).unwrap();
                    let profile = &c.profiles[c.holders[state.holder as usize].profile as usize];
                    let slot = profile.slot(bar).unwrap();
                    state.bars[slot] = after;
                }
                storage => store.write_adapter(
                    holder.id(),
                    storage,
                    after,
                    &AdapterCause {
                        tick,
                        packet: 0,
                        component: 0,
                        instigator: None,
                    },
                ),
            }
            self.bar_events(tick, holder, bar, before, after, None);
        }
        true
    }
    /// Time variation of owned bars (`rate`), with thresholds.
    pub fn advance_rates(&mut self, tick: u64) {
        let Some(c) = self.compiled.clone() else {
            return;
        };
        let keys: Vec<HolderRef> = self.holders.keys().cloned().collect();
        for key in keys {
            let state = &self.holders[&key];
            let profile = &c.profiles[c.holders[state.holder as usize].profile as usize];
            for (slot, &bar) in profile.bars.iter().enumerate() {
                let def = &c.bars[bar as usize];
                let Some(rate) = def.rate else {
                    continue;
                };
                if tick == 0 || !tick.is_multiple_of(u64::from(rate.every_ticks)) {
                    continue;
                }
                let state = self.holders.get_mut(&key).unwrap();
                let before = state.bars[slot];
                let after = before
                    .saturating_add(rate.delta)
                    .clamp(0, def.capacity.unwrap_or(0));
                if after == before {
                    continue;
                }
                state.bars[slot] = after;
                self.touched = true;
                self.bar_events(tick, &key, bar, before, after, None);
            }
        }
    }
    /// Drop body holders whose body no longer exists.
    pub fn retain_bodies(&mut self, live: impl Fn(&str) -> bool) {
        self.holders.retain(|k, _| match k {
            HolderRef::Body(id) => live(id),
            _ => true,
        });
    }

    /// Resolve a packet through the pipeline and, unless `dry_run`, commit it as
    /// one transaction. Returns the receipt and the reflected packets to queue.
    pub fn resolve(
        &mut self,
        packet: &Packet,
        store: &mut dyn Store,
        tick: u64,
        dry_run: bool,
    ) -> Result<(Receipt, Vec<Packet>)> {
        let c = self
            .compiled
            .clone()
            .ok_or_else(|| invalid("Influence requires an influence document"))?;
        if packet.components.is_empty() || packet.components.len() > MAX_COMPONENTS {
            return Err(invalid("Influence packet requires 1..16 components"));
        }
        let target_holder = self.holder_index(&packet.target, store);
        let causer_holder = packet
            .causer
            .as_ref()
            .and_then(|r| self.holder_index(r, store));
        let instigator_holder = packet
            .instigator
            .as_ref()
            .and_then(|r| self.holder_index(r, store));
        let profile_at = |h: Option<usize>| h.map(|h| &c.profiles[c.holders[h].profile as usize]);
        let mut works = Works::new();
        for (i, raw) in packet.components.iter().enumerate() {
            works.push(Work::new(
                i as u8,
                raw.amount,
                raw.natures,
                raw.polarity,
                raw.bar,
            ));
        }
        let contact_height = match (packet.contact, store.position(&packet.target)) {
            (Some(p), Some(o)) => Some(p.y - o.y),
            _ => None,
        };
        let target_ref = packet.target.clone();
        {
            let this = &*self;
            let store_ref: &dyn Store = store;
            let read = |bar: u16| this.level(&target_ref, bar, store_ref).map(|l| l.0);
            let mut cx = Ctx {
                compiled: &c,
                cause: packet.cause,
                causer: profile_at(causer_holder),
                instigator: profile_at(instigator_holder),
                same_source: packet.causer.is_some() && packet.causer == packet.instigator,
                target: profile_at(target_holder),
                contact_height,
                relative_speed: packet.relative_speed,
                hooks: &NoHooks as &dyn Hooks,
                read_bar: &read,
                target_attributes: this.attributes_of(&target_ref, store_ref),
                instigator_attributes: packet
                    .instigator
                    .as_ref()
                    .or(packet.causer.as_ref())
                    .and_then(|r| this.attributes_of(r, store_ref)),
            };
            pipeline::transform(&mut cx, &mut works);
        }
        // Application: one change per bar, layers first.
        let mut changes: Vec<(u16, i64, i64)> = works.layers[..works.layer_len].to_vec();
        let mut bars: Vec<u16> = Vec::new();
        for w in works.as_slice() {
            if w.discarded.is_none()
                && let Some(b) = w.bar
                && !bars.contains(&b)
            {
                bars.push(b);
            }
        }
        for bar in bars {
            let pending = changes.iter().position(|x| x.0 == bar);
            let level = self.level(&packet.target, bar, store);
            let Some((value, capacity, dead)) = level else {
                for w in works.as_mut_slice() {
                    if w.discarded.is_none() && w.bar == Some(bar) {
                        w.discarded = Some(Discard::MissingBar);
                    }
                }
                continue;
            };
            let before = pending.map_or(value, |p| changes[p].2);
            if dead && c.bars[bar as usize].storage == Storage::Vitality {
                for w in works.as_mut_slice() {
                    if w.discarded.is_none() && w.bar == Some(bar) && w.polarity == Polarity::Add {
                        w.discarded = Some(Discard::Dead);
                    }
                }
            }
            let after = pipeline::apply_bar(works.as_mut_slice(), Some(bar), before, capacity);
            match pending {
                Some(p) => changes[p].2 = after,
                None => changes.push((bar, before, after)),
            }
        }
        let id = self.packets + 1;
        let names = &c.natures;
        let label = |b: u16| c.bars[b as usize].id.clone();
        let receipt = Receipt {
            packet: id,
            tick,
            cause: packet.cause,
            emitter: packet.emitter.clone(),
            target: packet.target.label(),
            causer: packet.causer.as_ref().map(HolderRef::label),
            instigator: packet.instigator.as_ref().map(HolderRef::label),
            depth: packet.depth,
            components: works
                .as_slice()
                .iter()
                .map(|w| ComponentReceipt {
                    component: w.component,
                    natures: names.list(w.natures),
                    polarity: w.polarity,
                    bar: w.bar.map(label),
                    requested: w.requested,
                    after_emitter: w.after_emitter,
                    after_interface: w.after_interface,
                    after_reception: w.after_reception,
                    resisted: if w.converted {
                        0
                    } else {
                        w.after_interface - w.after_reception - w.converted_out - w.reflected
                    },
                    converted_out: w.converted_out,
                    converted: w.converted,
                    reflected: w.reflected,
                    absorbed: w.absorbed,
                    absorbed_by: w
                        .absorbed_by
                        .iter()
                        .filter(|e| e.1 > 0)
                        .map(|e| (label(e.0), e.1))
                        .collect(),
                    applied: if w.discarded.is_some() { 0 } else { w.applied },
                    excess: if w.discarded.is_some() { 0 } else { w.excess },
                    discarded: w.discarded,
                })
                .collect(),
            bars: changes
                .iter()
                .map(|&(b, before, after)| BarChange {
                    holder: packet.target.label(),
                    bar: label(b),
                    before,
                    after,
                })
                .collect(),
            dry_run,
        };
        if dry_run {
            return Ok((receipt, vec![]));
        }
        // Commit.
        self.packets = id;
        if !changes.is_empty() {
            self.ensure(&packet.target, store);
        }
        for &(bar, before, after) in &changes {
            if before == after {
                continue;
            }
            self.touched = true;
            match &c.bars[bar as usize].storage {
                Storage::Owned => {
                    let slot = c.profiles
                        [c.holders[self.holders[&packet.target].holder as usize].profile as usize]
                        .slot(bar)
                        .unwrap();
                    self.holders.get_mut(&packet.target).unwrap().bars[slot] = after;
                }
                storage => {
                    let lethal = works
                        .as_slice()
                        .iter()
                        .rev()
                        .find(|w| w.bar == Some(bar) && w.applied > 0)
                        .map_or(0, |w| w.component);
                    store.write_adapter(
                        packet.target.id(),
                        storage,
                        after,
                        &AdapterCause {
                            tick,
                            packet: id,
                            component: lethal,
                            instigator: packet
                                .instigator
                                .as_ref()
                                .or(packet.causer.as_ref())
                                .and_then(|r| match r {
                                    HolderRef::Entity(e) => Some(e.clone()),
                                    _ => None,
                                }),
                        },
                    );
                }
            }
        }
        for w in works.as_slice() {
            let (kind, value) = match w.discarded {
                Some(_) => (EventKind::Discarded, w.units()),
                None if w.applied > 0 => (EventKind::ComponentApplied, w.applied),
                None => continue,
            };
            self.push_event(Event {
                sequence: 0,
                tick,
                kind,
                holder: packet.target.label(),
                bar: w.bar.map(label),
                threshold: None,
                direction: None,
                natures: names.list(w.natures),
                polarity: Some(w.polarity),
                value,
                packet: Some(id),
            });
        }
        for &(bar, before, after) in &changes {
            self.bar_events(tick, &packet.target, bar, before, after, Some(id));
        }
        let mut reflected = Vec::new();
        let back = packet.instigator.clone().or_else(|| packet.causer.clone());
        for &(natures, polarity, units) in &works.reflections[..works.reflection_len] {
            self.push_event(Event {
                sequence: 0,
                tick,
                kind: EventKind::Reflected,
                holder: packet.target.label(),
                bar: None,
                threshold: None,
                direction: None,
                natures: names.list(natures),
                polarity: Some(polarity),
                value: units,
                packet: Some(id),
            });
            if let Some(to) = &back
                && packet.depth + 1 < MAX_DEPTH
                && *to != packet.target
            {
                reflected.push(Packet {
                    target: to.clone(),
                    causer: Some(packet.target.clone()),
                    instigator: Some(packet.target.clone()),
                    cause: CauseKind::Reflection,
                    emitter: None,
                    components: vec![RawComponent {
                        amount: units,
                        natures,
                        polarity,
                        bar: None,
                    }],
                    contact: None,
                    relative_speed: None,
                    depth: packet.depth + 1,
                });
            }
        }
        if self.receipts.len() == RECEIPTS {
            self.receipts.pop_front();
            self.dropped_receipts += 1;
        }
        self.receipts.push_back(receipt.clone());
        Ok((receipt, reflected))
    }

    /// Bars of instantiated holders as JSON.
    pub fn bars_json(&self, only: Option<&HolderRef>, store: &dyn Store) -> serde_json::Value {
        use serde_json::json;
        let Some(c) = self.compiled.as_ref() else {
            return json!({});
        };
        let mut out = serde_json::Map::new();
        for (key, state) in &self.holders {
            if only.is_some_and(|o| o != key) {
                continue;
            }
            let h = &c.holders[state.holder as usize];
            let profile = &c.profiles[h.profile as usize];
            let mut bars = serde_json::Map::new();
            for &b in &profile.bars {
                let def = &c.bars[b as usize];
                if let Some((value, capacity, dead)) = self.level(key, b, store) {
                    bars.insert(
                        def.id.clone(),
                        json!({"value":value,"capacity":capacity,"scale":def.scale,
                            "storage":def.storage,"dead":dead}),
                    );
                }
            }
            out.insert(key.label(), json!({"profile":profile.id,"bars":bars}));
        }
        serde_json::Value::Object(out)
    }
}
