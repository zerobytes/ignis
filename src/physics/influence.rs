//! Simulation side of `crate::influence`: the vitality adapter, positions,
//! emitters driven by mechanics events and pulses.
//!
//! Order: runs at the start of a tick, after the per-tick death/revival sets are
//! cleared and before NPC perception and programs, so a death caused by an
//! impact of the previous tick goes through the same lifecycle handling as a
//! program death. Inside: bar rates, mechanics events (impact, entered_medium)
//! in sequence order, pulses in holder order, reflections last.
use super::*;
use crate::influence::{
    self as inf, CauseKind, HolderRef, PacketSpec, Storage, Subject, Target, Trigger,
    registry::RawComponent,
    runtime::{AdapterCause, Packet, Store},
    value::EmitContext,
};
use crate::mechanics::EventKind as MechanicsEvent;
use glam::Vec3;
use serde_json::{Value, json};

struct SimStore<'a> {
    scene: &'a crate::runtime_world::RuntimeWorld,
    actors: &'a crate::targeting::Catalog,
    vitality: &'a mut crate::vitality::Runtime,
    entity_positions: &'a BTreeMap<String, Vec3>,
    bodies: &'a BTreeMap<String, (Vec3, Vec<String>, f32)>,
}
impl SimStore<'_> {
    fn actor(&self, entity: &str) -> Option<usize> {
        self.scene
            .reference(entity)
            .and_then(|r| self.actors.actor_slot(r))
    }
}
impl Store for SimStore<'_> {
    fn adapter(&self, entity: &str, storage: &Storage) -> Option<(i64, i64, bool)> {
        let a = self.actor(entity)?;
        match storage {
            Storage::Vitality => {
                let h = self.vitality.state.actors.get(a).copied().flatten()?;
                Some((h.units, h.maximum, h.units == 0))
            }
            Storage::Owned => None,
        }
    }
    fn write_adapter(&mut self, entity: &str, storage: &Storage, value: i64, cause: &AdapterCause) {
        let Some(a) = self.actor(entity) else {
            return;
        };
        match storage {
            Storage::Vitality => {
                let source = cause.instigator.as_deref().and_then(|e| self.actor(e));
                self.vitality.apply_influence(
                    a,
                    value,
                    cause.tick,
                    self.actors,
                    source,
                    cause.packet,
                    cause.component,
                );
            }
            Storage::Owned => {}
        }
    }
    fn position(&self, holder: &HolderRef) -> Option<Vec3> {
        match holder {
            HolderRef::Entity(id) => self.entity_positions.get(id).copied(),
            HolderRef::Body(id) => self.bodies.get(id).map(|b| b.0),
            HolderRef::Medium(id) => self
                .scene
                .mechanics
                .media
                .iter()
                .find(|m| m.id == *id)
                .map(|m| (Vec3::from(m.min) + Vec3::from(m.max)) * 0.5),
        }
    }
    fn body_tags(&self, id: &str) -> Option<Vec<String>> {
        self.bodies.get(id).map(|b| b.1.clone())
    }
}

/// What one event or pulse produced: (holder index, emitter index, target, packet data).
struct Firing {
    holder: HolderRef,
    emitter: usize,
    target: HolderRef,
    cause: CauseKind,
    instigator: Option<HolderRef>,
    contact: Option<Vec3>,
    relative_speed: Option<f32>,
    mass: Option<f32>,
}

impl Simulation {
    pub(crate) fn insert_influence(&mut self) {
        let scene = &self.scene;
        self.influence = inf::runtime::Runtime::new(scene.influence.clone(), |id| {
            scene.entities.iter().any(|e| e.id == id)
        });
        self.influence.mechanics_cursor = self.mechanics.sequence;
    }
    /// A spawned actor takes the holder of its template, when the document has one.
    pub(crate) fn influence_adopt_spawn(&mut self, id: &str, template: usize) {
        let Some(t) = self.scene.npc_templates.get(template) else {
            return;
        };
        if let Some(h) = self
            .influence
            .compiled
            .as_ref()
            .and_then(|c| c.template_holder(&t.id))
        {
            self.influence.adopt(HolderRef::Entity(id.to_string()), h);
        }
    }
    /// One entry of `influence_positions`: the position of an entity holder.
    pub(crate) fn influence_position(&self, id: &str) -> Option<Vec3> {
        let c = self.influence.compiled.as_ref()?;
        let holder = c.entity_holder(id).is_some()
            || self
                .influence
                .holders
                .contains_key(&HolderRef::Entity(id.to_string()));
        if !holder {
            return None;
        }
        if let Some(handle) = self.handles.get(id) {
            let t = self.bodies[*handle].translation();
            return Some(Vec3::new(t.x, t.y, t.z));
        }
        self.scene
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| Vec3::from(e.transform.position))
    }
    pub(crate) fn influence_positions(&self) -> BTreeMap<String, Vec3> {
        let mut out = BTreeMap::new();
        let Some(c) = self.influence.compiled.as_ref() else {
            return out;
        };
        // Declared entity holders, then spawned ones that took a template's.
        let spawned = self.influence.holders.keys().filter_map(|h| match h {
            HolderRef::Entity(id) if c.entity_holder(id).is_none() => Some(id),
            _ => None,
        });
        let declared = c.holders.iter().filter_map(|h| match &h.subject {
            Subject::Entity { id } => Some(id),
            _ => None,
        });
        let wanted: std::collections::BTreeSet<&String> = declared.chain(spawned).collect();
        let at = |handle: &rapier3d::prelude::RigidBodyHandle| {
            let t = self.bodies[*handle].translation();
            Vec3::new(t.x, t.y, t.z)
        };
        // One pass over the entities (a per-holder search was quadratic, and
        // every delivered packet rebuilds this map).
        for e in &self.scene.entities {
            if wanted.contains(&e.id) {
                let p = self
                    .handles
                    .get(&e.id)
                    .map_or_else(|| Vec3::from(e.transform.position), at);
                out.insert(e.id.clone(), p);
            }
        }
        for id in wanted {
            if !out.contains_key(id)
                && let Some(handle) = self.handles.get(id)
            {
                out.insert(id.clone(), at(handle));
            }
        }
        out
    }
    /// Breaks mechanics bodies whose break bar reached zero since the last
    /// call: each is removed and may throw fragments outwards. Deterministic:
    /// events in order, fragment directions fanned from the body's id.
    pub(crate) fn influence_breaks(&mut self) {
        if !self.influence.is_active()
            || !self.influence.document.profiles.iter().any(|p| !p.breaks.is_empty())
        {
            return;
        }
        let after = self.influence.break_cursor;
        self.influence.break_cursor = self.influence.sequence;
        let zeroed: Vec<(String, String)> = self
            .influence
            .events
            .iter()
            .filter(|e| e.sequence > after && e.kind == crate::influence::EventKind::BarZeroed)
            .filter_map(|e| Some((e.holder.strip_prefix("body:")?.to_string(), e.bar.clone()?)))
            .collect();
        if zeroed.is_empty() {
            return;
        }
        let bodies = self.influence_bodies(&[]);
        let doc = self.influence.document.clone();
        let c = self.influence.compiled.clone().unwrap();
        for (id, bar) in zeroed {
            let Some((at, tags, _)) = bodies.get(&id) else {
                continue;
            };
            let Some(h) = self
                .influence
                .holders
                .get(&HolderRef::Body(id.clone()))
                .map(|s| s.holder as usize)
                .or_else(|| c.body_holder(&id, tags))
            else {
                continue;
            };
            let profile = &doc.profiles[c.holders[h].profile as usize];
            let Some(b) = profile.breaks.iter().find(|b| b.bar == bar) else {
                continue;
            };
            let _ = self.queue_mechanics(crate::mechanics::Action::Remove { id: id.clone() });
            if let Some(f) = &b.fragments {
                let turn = id.bytes().fold(0u32, |a, x| a.wrapping_mul(31).wrapping_add(u32::from(x)));
                let offset = (turn % 360) as f32;
                for k in 0..f.count {
                    let yaw = (offset + 360. * f32::from(k) / f32::from(f.count)).to_radians();
                    let d = Vec3::new(yaw.sin(), 0.6, yaw.cos()).normalize();
                    let _ = self.queue_mechanics(crate::mechanics::Action::Throw {
                        id: format!("{id}.caco{k}"),
                        template: f.template.clone(),
                        origin: crate::mechanics::Origin::Point {
                            position: (*at + d * 0.2).to_array(),
                        },
                        direction: d.to_array(),
                        speed: f.speed,
                        ignore_entity: None,
                        rope: None,
                        companions: vec![],
                        fixed: false,
                    });
                }
            }
            let tick = self.tick;
            self.influence.push_event(crate::influence::Event {
                sequence: 0,
                tick,
                kind: crate::influence::EventKind::Broke,
                holder: format!("body:{id}"),
                bar: Some(bar),
                threshold: None,
                direction: None,
                natures: vec![],
                polarity: None,
                value: 0,
                packet: None,
            });
        }
        self.influence.break_cursor = self.influence.sequence;
    }
    pub(crate) fn influence_bodies(
        &self,
        extra: &[(String, Vec<String>, f32)],
    ) -> BTreeMap<String, (Vec3, Vec<String>, f32)> {
        let mut out = BTreeMap::new();
        self.mechanics_bodies_into(&mut out);
        // Bodies removed after the event (remove_on_impact) keep their tags and mass.
        for (id, tags, mass) in extra {
            out.entry(id.clone())
                .or_insert((Vec3::ZERO, tags.clone(), *mass));
        }
        out
    }
    /// Resolve one packet (and its reflections) against the live simulation.
    pub(crate) fn resolve_influence(
        &mut self,
        packet: Packet,
        bodies: &BTreeMap<String, (Vec3, Vec<String>, f32)>,
        dry_run: bool,
    ) -> crate::model::Result<Vec<inf::Receipt>> {
        let mut queue = vec![packet];
        let mut receipts = Vec::new();
        while let Some(p) = queue.pop() {
            // A packet reads the position of its own target only: look that one
            // up instead of building every holder's position per packet.
            let mut positions = BTreeMap::new();
            if let HolderRef::Entity(id) = &p.target
                && let Some(at) = self.influence_position(id)
            {
                positions.insert(id.clone(), at);
            }
            let mut store = SimStore {
                scene: &self.scene,
                actors: &self.actors,
                vitality: &mut self.vitality,
                entity_positions: &positions,
                bodies,
            };
            let (receipt, reflected) =
                self.influence.resolve(&p, &mut store, self.tick, dry_run)?;
            if !dry_run && self.programs.document.threat.is_some() {
                self.record_threat(&receipt);
            }
            receipts.push(receipt);
            queue.extend(reflected.into_iter().rev());
        }
        Ok(receipts)
    }
    fn emit(
        &self,
        f: &Firing,
        bodies: &BTreeMap<String, (Vec3, Vec<String>, f32)>,
    ) -> Option<Packet> {
        let c = self.influence.compiled.clone()?;
        let positions = BTreeMap::new();
        let lookup = LookupStore {
            bodies,
            positions: &positions,
        };
        let holder = self.influence.holder_index(&f.holder, &lookup)?;
        let profile = &c.profiles[c.holders[holder].profile as usize];
        let emitter = &profile.emitters[f.emitter];
        let cx = EmitContext {
            mass: f.mass,
            relative_speed: f.relative_speed,
            causer: Some(
                self.influence
                    .attributes_of(&f.holder, &lookup)
                    .unwrap_or(&c.holders[holder].attributes),
            ),
            instigator: f
                .instigator
                .as_ref()
                .and_then(|r| self.influence.attributes_of(r, &lookup)),
            target: self.influence.attributes_of(&f.target, &lookup),
            program: [0.; 3],
            params: None,
            geometry: [0., 0., 0., 0., 1., 1., 0., 1.],
            rng: None,
        };
        let mut components: Vec<RawComponent> = Vec::new();
        emitter.generator.emit(&cx, &mut components);
        components.retain(|c| c.amount > 0);
        components.truncate(inf::MAX_COMPONENTS);
        if components.is_empty() {
            return None;
        }
        Some(Packet {
            target: f.target.clone(),
            causer: Some(f.holder.clone()),
            instigator: f.instigator.clone(),
            cause: f.cause,
            emitter: Some(emitter.id.clone()),
            components,
            contact: f.contact,
            relative_speed: f.relative_speed,
            depth: 0,
        })
    }

    /// Per-tick influence: rates, event-driven emitters, pulses.
    pub(crate) fn step_influence(&mut self) {
        if !self.influence.is_active() {
            return;
        }
        let tick = self.tick;
        self.influence.advance_rates(tick);
        let c = self.influence.compiled.clone().unwrap();
        // Mechanics events since the last step.
        let events: Vec<crate::mechanics::Event> = self
            .mechanics
            .events_after(self.influence.mechanics_cursor, None)
            .into_iter()
            .filter(|e| {
                matches!(
                    e.kind,
                    MechanicsEvent::Impact | MechanicsEvent::EnteredMedium
                )
            })
            .cloned()
            .collect();
        self.influence.mechanics_cursor = self.mechanics.sequence;
        let removed: Vec<(String, Vec<String>, f32)> = events
            .iter()
            .map(|e| (e.subject.clone(), e.subject_tags.clone(), e.mass))
            .collect();
        let bodies = self.influence_bodies(&removed);
        let positions = self.influence_positions();
        let lookup = LookupStore {
            bodies: &bodies,
            positions: &BTreeMap::new(),
        };
        let mut firings: Vec<Firing> = Vec::new();
        for e in &events {
            // Held scene entities (a chair) report impacts under their entity ID.
            let subject = if self.scene.entities.iter().any(|x| x.id == e.subject) {
                HolderRef::Entity(e.subject.clone())
            } else {
                HolderRef::Body(e.subject.clone())
            };
            let other = match (e.kind, &e.other) {
                (MechanicsEvent::EnteredMedium, Some(m)) => HolderRef::Medium(m.clone()),
                (_, Some(o)) if bodies.contains_key(o) => HolderRef::Body(o.clone()),
                (_, Some(o)) if o != "world" => HolderRef::Entity(o.clone()),
                _ => continue,
            };
            let instigator = e.instigator.clone().map(HolderRef::Entity);
            let contact = (e.kind == MechanicsEvent::Impact).then(|| Vec3::from(e.position));
            let speed = (e.kind == MechanicsEvent::Impact).then_some(e.value);
            for (holder, partner, partner_tags, mass, inst) in [
                (
                    &subject,
                    &other,
                    e.other_tags.clone(),
                    Some(e.mass),
                    instigator.clone(),
                ),
                (&other, &subject, e.subject_tags.clone(), None, None),
            ] {
                let Some(h) = self.influence.holder_index(holder, &lookup) else {
                    continue;
                };
                let profile = &c.profiles[c.holders[h].profile as usize];
                for (k, em) in profile.emitters.iter().enumerate() {
                    let fires = match (em.when, e.kind) {
                        (Trigger::Contact { min_speed }, MechanicsEvent::Impact) => {
                            e.value >= min_speed
                        }
                        (Trigger::EnteredMedium {}, MechanicsEvent::EnteredMedium) => true,
                        _ => false,
                    };
                    if !fires
                        || !em.other_tags.is_empty()
                            && !em.other_tags.iter().any(|t| partner_tags.contains(t))
                    {
                        continue;
                    }
                    let target = match em.target {
                        Target::Other => partner.clone(),
                        Target::Holder => holder.clone(),
                    };
                    firings.push(Firing {
                        holder: holder.clone(),
                        emitter: k,
                        target,
                        cause: if e.kind == MechanicsEvent::Impact {
                            CauseKind::Contact
                        } else {
                            CauseKind::EnteredMedium
                        },
                        instigator: inst.clone(),
                        contact,
                        relative_speed: speed,
                        mass,
                    });
                }
            }
        }
        // Pulses, in instantiated-holder order.
        let holders: Vec<(HolderRef, u16)> = self
            .influence
            .holders
            .iter()
            .map(|(k, s)| (k.clone(), s.holder))
            .collect();
        for (key, h) in &holders {
            let profile = &c.profiles[c.holders[*h as usize].profile as usize];
            for (k, em) in profile.emitters.iter().enumerate() {
                let Trigger::Pulse {
                    every_ticks,
                    radius,
                } = em.when
                else {
                    continue;
                };
                if tick == 0 || !tick.is_multiple_of(u64::from(every_ticks)) {
                    continue;
                }
                let targets: Vec<HolderRef> = match (em.target, radius) {
                    (Target::Holder, _) | (Target::Other, None) => vec![key.clone()],
                    (Target::Other, Some(r)) => {
                        let store = SimStoreRead {
                            positions: &positions,
                            bodies: &bodies,
                            scene: &self.scene,
                        };
                        let Some(center) = store.position(key) else {
                            continue;
                        };
                        holders
                            .iter()
                            .filter(|(other, _)| other != key)
                            .filter(|(other, _)| {
                                store
                                    .position(other)
                                    .is_some_and(|p| p.distance(center) <= r)
                            })
                            .map(|(o, _)| o.clone())
                            .collect()
                    }
                };
                for target in targets {
                    firings.push(Firing {
                        holder: key.clone(),
                        emitter: k,
                        target,
                        cause: CauseKind::Pulse,
                        instigator: None,
                        contact: None,
                        relative_speed: None,
                        mass: None,
                    });
                }
            }
        }
        let mut resolved = 0;
        for f in &firings {
            let Some(packet) = self.emit(f, &bodies) else {
                continue;
            };
            if resolved == inf::MAX_PACKETS_PER_TICK {
                self.influence.dropped_packets += 1;
                continue;
            }
            resolved += 1;
            // Emitted packets were validated with the document; a failure here is a
            // budget or a vanished target and is only counted.
            if self
                .resolve_influence(packet, &bodies, false)
                .is_err()
            {
                self.influence.dropped_packets += 1;
            }
        }
        let live: std::collections::BTreeSet<String> =
            self.mechanics_body_ids().into_iter().collect();
        self.influence.retain_bodies(|id| live.contains(id));
    }

    fn holder_ref_ok(
        &self,
        r: &HolderRef,
        bodies: &BTreeMap<String, (Vec3, Vec<String>, f32)>,
    ) -> bool {
        match r {
            HolderRef::Entity(id) => self.scene.entities.iter().any(|e| e.id == *id),
            HolderRef::Body(id) => bodies.contains_key(id),
            HolderRef::Medium(id) => self.scene.mechanics.media.iter().any(|m| m.id == *id),
        }
    }

    /// Explicit packet from a command. Validated before any bar changes.
    pub fn apply_influence(
        &mut self,
        spec: &PacketSpec,
        dry_run: bool,
    ) -> crate::model::Result<Value> {
        let c = self.influence.compiled.clone().ok_or_else(|| {
            crate::model::invalid("Influence apply requires an influence document")
        })?;
        let bodies = self.influence_bodies(&[]);
        for r in std::iter::once(&spec.target)
            .chain(spec.causer.iter())
            .chain(spec.instigator.iter())
        {
            if !self.holder_ref_ok(r, &bodies) {
                return Err(crate::model::invalid(format!(
                    "Influence: unknown holder {}",
                    r.label()
                )));
            }
        }
        if spec.components.is_empty() || spec.components.len() > inf::MAX_COMPONENTS {
            return Err(crate::model::invalid(
                "Influence packet requires 1..16 components",
            ));
        }
        let mut components = Vec::new();
        for comp in &spec.components {
            if !(0..=inf::LIMIT).contains(&comp.amount) {
                return Err(crate::model::invalid("Component amount 0..1e12"));
            }
            let bar = comp
                .bar
                .as_ref()
                .map(|b| {
                    c.bar_index
                        .get(b)
                        .copied()
                        .ok_or_else(|| crate::model::invalid(format!("Unknown bar {b}")))
                })
                .transpose()?;
            components.push(RawComponent {
                amount: comp.amount,
                natures: c.natures.mask(&comp.natures)?,
                polarity: comp.polarity,
                bar,
            });
        }
        if spec
            .contact
            .is_some_and(|p| p.iter().any(|v| !v.is_finite()))
            || spec
                .relative_speed
                .is_some_and(|v| !v.is_finite() || v < 0.)
        {
            return Err(crate::model::invalid(
                "Contact point and speed must be finite",
            ));
        }
        let packet = Packet {
            target: spec.target.clone(),
            causer: spec.causer.clone(),
            instigator: spec.instigator.clone(),
            cause: CauseKind::Explicit,
            emitter: None,
            components,
            contact: spec.contact.map(Vec3::from),
            relative_speed: spec.relative_speed,
            depth: 0,
        };
        if !dry_run {
            self.influence.explicit_total += 1;
        }
        let receipts = self.resolve_influence(packet, &bodies, dry_run)?;
        Ok(json!({"receipts":receipts,"bars":self.inspect_influence_bars(Some(&spec.target))}))
    }

    /// Fire one emitter of a holder at a target now.
    pub fn fire_influence(
        &mut self,
        holder: &HolderRef,
        emitter: &str,
        target: &HolderRef,
        dry_run: bool,
    ) -> crate::model::Result<Value> {
        let c = self.influence.compiled.clone().ok_or_else(|| {
            crate::model::invalid("Influence fire requires an influence document")
        })?;
        let bodies = self.influence_bodies(&[]);
        if !self.holder_ref_ok(holder, &bodies) || !self.holder_ref_ok(target, &bodies) {
            return Err(crate::model::invalid(
                "Influence fire: unknown holder or target",
            ));
        }
        let lookup = LookupStore {
            bodies: &bodies,
            positions: &BTreeMap::new(),
        };
        let h = self
            .influence
            .holder_index(holder, &lookup)
            .ok_or_else(|| crate::model::invalid("Influence fire: holder has no profile"))?;
        let k = c.profiles[c.holders[h].profile as usize]
            .emitters
            .iter()
            .position(|e| e.id == emitter)
            .ok_or_else(|| {
                crate::model::invalid(format!("Influence fire: unknown emitter {emitter}"))
            })?;
        let firing = Firing {
            holder: holder.clone(),
            emitter: k,
            target: target.clone(),
            cause: CauseKind::Explicit,
            instigator: None,
            contact: None,
            relative_speed: None,
            mass: bodies.get(holder.id()).map(|b| b.2),
        };
        let Some(packet) = self.emit(&firing, &bodies) else {
            return Ok(json!({"receipts":[],"note":"emitter produced no positive component"}));
        };
        if !dry_run {
            self.influence.explicit_total += 1;
        }
        let receipts = self.resolve_influence(packet, &bodies, dry_run)?;
        Ok(json!({"receipts":receipts,"bars":self.inspect_influence_bars(Some(target))}))
    }

    /// Current value of one of a holder's bars by name.
    pub(crate) fn influence_level(&self, holder: &HolderRef, bar: &str) -> Option<i64> {
        let c = self.influence.compiled.clone()?;
        let b = *c.bar_index.get(bar)?;
        let positions = BTreeMap::new();
        let bodies = self.influence_bodies(&[]);
        let store = AdapterRead {
            inner: SimStoreRead {
                positions: &positions,
                bodies: &bodies,
                scene: &self.scene,
            },
            actors: &self.actors,
            vitality: &self.vitality,
        };
        self.influence.level(holder, b, &store).map(|l| l.0)
    }
    /// Level and capacity of an entity's bar by name.
    pub fn bar_level(&self, entity: &str, bar: &str) -> Option<(i64, i64)> {
        self.influence_level_capacity(&HolderRef::Entity(entity.to_string()), bar)
    }
    /// Level and capacity of one of a holder's bars.
    pub(crate) fn influence_level_capacity(
        &self,
        holder: &HolderRef,
        bar: &str,
    ) -> Option<(i64, i64)> {
        let c = self.influence.compiled.clone()?;
        let b = *c.bar_index.get(bar)?;
        let positions = BTreeMap::new();
        let bodies = self.influence_bodies(&[]);
        let store = AdapterRead {
            inner: SimStoreRead {
                positions: &positions,
                bodies: &bodies,
                scene: &self.scene,
            },
            actors: &self.actors,
            vitality: &self.vitality,
        };
        self.influence.level(holder, b, &store).map(|l| (l.0, l.1))
    }
    /// Pay `(bar name, units)` costs from a holder's bars, all or nothing.
    pub(crate) fn pay_influence(&mut self, holder: &HolderRef, costs: &[(String, i64)]) -> bool {
        let Some(c) = self.influence.compiled.clone() else {
            return false;
        };
        let Some(costs) = costs
            .iter()
            .map(|(b, u)| c.bar_index.get(b).map(|&i| (i, *u)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let positions = BTreeMap::new();
        let bodies = self.influence_bodies(&[]);
        let mut store = SimStore {
            scene: &self.scene,
            actors: &self.actors,
            vitality: &mut self.vitality,
            entity_positions: &positions,
            bodies: &bodies,
        };
        let tick = self.tick;
        self.influence.pay(holder, &costs, &mut store, tick)
    }
    /// Attributes of a holder (profile plus holder overrides), cloned.
    pub(crate) fn influence_attributes(&self, holder: &HolderRef) -> Option<BTreeMap<String, f64>> {
        // Only a body holder needs its own tags to resolve.
        let mut bodies = BTreeMap::new();
        if let HolderRef::Body(id) = holder
            && let Some(b) = self.mechanics_body(id)
        {
            bodies.insert(id.clone(), b);
        }
        let positions = BTreeMap::new();
        let lookup = LookupStore {
            bodies: &bodies,
            positions: &positions,
        };
        self.influence.attributes_of(holder, &lookup).cloned()
    }

    pub fn inspect_influence_bars(&self, only: Option<&HolderRef>) -> Value {
        let positions = self.influence_positions();
        let bodies = self.influence_bodies(&[]);
        // Adapters need read access only; clone-free view through a read store.
        let store = SimStoreRead {
            positions: &positions,
            bodies: &bodies,
            scene: &self.scene,
        };
        let adapters = AdapterRead {
            inner: store,
            actors: &self.actors,
            vitality: &self.vitality,
        };
        self.influence.bars_json(only, &adapters)
    }

    pub fn inspect_influence(&self) -> Value {
        let r = &self.influence;
        json!({
            "active": r.is_active(),
            "document": r.document,
            "natures": r.compiled.as_ref().map(|c| c.natures.names.clone()).unwrap_or_default(),
            "stages": r.compiled.as_ref().map(|c| c.stages.iter().map(|s| s.0.clone()).collect::<Vec<_>>()).unwrap_or_default(),
            "registry": inf::registry::registry().names(),
            "bars": self.inspect_influence_bars(None),
            "receipts": r.receipts.iter().rev().take(16).collect::<Vec<_>>(),
            "events": r.events.iter().rev().take(32).collect::<Vec<_>>(),
            "packets": r.packets,
            "last_event": r.sequence,
            "dropped": {"receipts": r.dropped_receipts, "events": r.dropped_events, "packets": r.dropped_packets},
            "explicit_total": r.explicit_total,
            "tick": self.tick,
        })
    }
}

/// Lookup-only store for holder resolution (no adapters).
pub(crate) struct LookupStore<'a> {
    pub bodies: &'a BTreeMap<String, (Vec3, Vec<String>, f32)>,
    pub positions: &'a BTreeMap<String, Vec3>,
}
impl Store for LookupStore<'_> {
    fn adapter(&self, _: &str, _: &Storage) -> Option<(i64, i64, bool)> {
        None
    }
    fn write_adapter(&mut self, _: &str, _: &Storage, _: i64, _: &AdapterCause) {}
    fn position(&self, holder: &HolderRef) -> Option<Vec3> {
        match holder {
            HolderRef::Entity(id) => self.positions.get(id).copied(),
            HolderRef::Body(id) => self.bodies.get(id).map(|b| b.0),
            HolderRef::Medium(_) => None,
        }
    }
    fn body_tags(&self, id: &str) -> Option<Vec<String>> {
        self.bodies.get(id).map(|b| b.1.clone())
    }
}

/// Read-only positions for pulses and inspection.
struct SimStoreRead<'a> {
    positions: &'a BTreeMap<String, Vec3>,
    bodies: &'a BTreeMap<String, (Vec3, Vec<String>, f32)>,
    scene: &'a Scene,
}
impl SimStoreRead<'_> {
    fn position(&self, holder: &HolderRef) -> Option<Vec3> {
        match holder {
            HolderRef::Entity(id) => self.positions.get(id).copied(),
            HolderRef::Body(id) => self.bodies.get(id).map(|b| b.0),
            HolderRef::Medium(id) => self
                .scene
                .mechanics
                .media
                .iter()
                .find(|m| m.id == *id)
                .map(|m| (Vec3::from(m.min) + Vec3::from(m.max)) * 0.5),
        }
    }
}

/// Actors' influence bars for interactions and routine needs, borrowing only
/// what reading a level needs.
pub(crate) struct SimBars<'a> {
    pub scene: &'a Scene,
    pub actors: &'a crate::targeting::Catalog,
    pub vitality: &'a crate::vitality::Runtime,
    pub influence: &'a crate::influence::runtime::Runtime,
}
impl crate::interactions::Bars for SimBars<'_> {
    fn bar(&self, actor: usize, bar: u8) -> Option<(i64, i64)> {
        let c = self.influence.compiled.as_ref()?;
        let b = *c.bar_index.get(&self.scene.influence.bars.get(bar as usize)?.id)?;
        let entity = &self.scene.entities[*self.actors.actors.get(actor)? as usize].id;
        let positions = BTreeMap::new();
        let bodies = BTreeMap::new();
        let store = AdapterRead {
            inner: SimStoreRead {
                positions: &positions,
                bodies: &bodies,
                scene: self.scene,
            },
            actors: self.actors,
            vitality: self.vitality,
        };
        self.influence
            .level(&HolderRef::Entity(entity.clone()), b, &store)
            .map(|l| (l.0, l.1))
    }
}

impl crate::interactions::Bars for Simulation {
    fn bar(&self, actor: usize, bar: u8) -> Option<(i64, i64)> {
        self.sim_bars().bar(actor, bar)
    }
}

impl Simulation {
    pub(crate) fn sim_bars(&self) -> SimBars<'_> {
        SimBars {
            scene: &self.scene,
            actors: &self.actors,
            vitality: &self.vitality,
            influence: &self.influence,
        }
    }
    /// Moves an actor's bar (index in `influence.bars`) by `delta`, clamped to
    /// 0..capacity.
    pub(crate) fn add_actor_bar(&mut self, actor: usize, bar: u8, delta: i64) {
        let Some((level, capacity)) = crate::interactions::Bars::bar(&self.sim_bars(), actor, bar)
        else {
            return;
        };
        let to = level.saturating_add(delta).clamp(0, capacity);
        if to != level {
            let id = self.scene.influence.bars[bar as usize].id.clone();
            let holder =
                HolderRef::Entity(self.scene.entities[self.actors.actors[actor] as usize].id.clone());
            self.pay_influence(&holder, &[(id, level - to)]);
        }
    }
}

/// Read-only adapters for inspection.
struct AdapterRead<'a> {
    inner: SimStoreRead<'a>,
    actors: &'a crate::targeting::Catalog,
    vitality: &'a crate::vitality::Runtime,
}
impl Store for AdapterRead<'_> {
    fn adapter(&self, entity: &str, storage: &Storage) -> Option<(i64, i64, bool)> {
        let scene = self.inner.scene;
        let a = self
            .actors
            .actors
            .iter()
            .position(|&i| scene.entities[i as usize].id == entity)?;
        match storage {
            Storage::Vitality => {
                let h = self.vitality.state.actors.get(a).copied().flatten()?;
                Some((h.units, h.maximum, h.units == 0))
            }
            Storage::Owned => None,
        }
    }
    fn write_adapter(&mut self, _: &str, _: &Storage, _: i64, _: &AdapterCause) {}
    fn position(&self, holder: &HolderRef) -> Option<Vec3> {
        self.inner.position(holder)
    }
    fn body_tags(&self, id: &str) -> Option<Vec<String>> {
        self.inner.bodies.get(id).map(|b| b.1.clone())
    }
}
