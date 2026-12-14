//! Live inventories (version 12): stacks of items per actor, the slots
//! their items are equipped in, item costs, the give and build effects.
use super::*;
use crate::programs::items::{MAX_STACKS, StructureDef, sixteen};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Inventory {
    pub capacity: u8,
    /// (item, count), in the order they arrived.
    pub stacks: Vec<(String, u32)>,
    /// Slot → equipped item.
    pub equipped: BTreeMap<String, String>,
}

impl Simulation {
    fn item_stack(&self, item: &str) -> u32 {
        self.programs
            .document
            .items
            .iter()
            .find(|i| i.id == item)
            .map_or(1, |i| i.stack)
    }
    pub(crate) fn item_count(&self, actor: &str, item: &str) -> u32 {
        self.programs.inventories.get(actor).map_or(0, |v| {
            v.stacks.iter().filter(|s| s.0 == item).map(|s| s.1).sum()
        })
    }
    fn item_event(&mut self, kind: EventKind, actor: &str, item: &str, count: u32, why: &str) {
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind,
            execution: 0,
            program: String::new(),
            actor: actor.to_string(),
            stage: Some(item.to_string()),
            reason: Some(why.to_string()),
            targets: vec![],
            point: None,
            value: f64::from(count),
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }
    /// How many of `item` the actor's inventory still takes.
    fn room_for(&self, actor: &str, item: &str) -> u32 {
        let per = self.item_stack(item);
        match self.programs.inventories.get(actor) {
            None => u32::from(sixteen()) * per,
            Some(inv) => {
                let top: u32 = inv
                    .stacks
                    .iter()
                    .filter(|s| s.0 == item)
                    .map(|s| per.saturating_sub(s.1))
                    .sum();
                let free = usize::from(inv.capacity.min(MAX_STACKS)).saturating_sub(inv.stacks.len());
                top + free as u32 * per
            }
        }
    }
    /// Version 20: puts carried items on the ground in front of the actor as
    /// the item's world body.
    pub(super) fn drop_item(&mut self, actor: &str, item: &str, count: u32) {
        let Some(template) = self
            .programs
            .document
            .items
            .iter()
            .find(|i| i.id == item)
            .and_then(|i| i.world.clone())
        else {
            return;
        };
        let Some(at) = self.entity_position(actor) else {
            return;
        };
        if self.item_count(actor, item) < count {
            self.item_rejected(actor, item, "drop:missing");
            return;
        }
        let ahead = self
            .npcs
            .get(actor)
            .map(|n| {
                let yaw = n.facing_degrees.to_radians();
                Vec3::new(yaw.sin(), 0., -yaw.cos())
            })
            .or_else(|| {
                let v = self.bodies[*self.handles.get(actor)?].linvel();
                let flat = Vec3::new(v.x, 0., v.z);
                (flat.length_squared() > 0.0025).then(|| flat.normalize())
            })
            .unwrap_or(Vec3::Z);
        let id = format!("solto.{}", self.programs.next_loose);
        let throw = crate::mechanics::Action::Throw {
            id: id.clone(),
            template,
            origin: crate::mechanics::Origin::Point {
                position: (at + ahead * 0.7 + Vec3::Y * 0.2).to_array(),
            },
            direction: (ahead + Vec3::Y).normalize().to_array(),
            speed: 1.5,
            ignore_entity: Some(actor.to_string()),
            rope: None,
            companions: vec![],
            fixed: false,
        };
        if self.queue_mechanics(throw).is_err() {
            self.item_rejected(actor, item, "drop:world_full");
            return;
        }
        self.programs.next_loose += 1;
        self.take_items(actor, item, count, "drop");
        self.programs.loose.insert(id, (item.to_string(), count));
    }
    /// Version 20: picks up a loose item within 2 m: the given body, or the
    /// nearest (ties by body id). What does not fit stays on the ground.
    pub(super) fn pick_item(&mut self, actor: &str, body: Option<&str>) {
        let Some(at) = self.entity_position(actor) else {
            return;
        };
        let mut positions = BTreeMap::new();
        self.mechanics_bodies_into(&mut positions);
        // Bodies gone by other means (lifetime, explosions) take their items with them.
        self.programs.loose.retain(|b, _| positions.contains_key(b));
        let near = |b: &str| {
            positions
                .get(b)
                .map(|(p, _, _)| p.distance(at))
                .filter(|d| *d <= 2.0)
        };
        let chosen = match body {
            Some(b) => near(b).filter(|_| self.programs.loose.contains_key(b)).map(|_| b.to_string()),
            None => self
                .programs
                .loose
                .keys()
                .filter_map(|b| Some((near(b)?, b)))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)))
                .map(|(_, b)| b.clone()),
        };
        let Some(chosen) = chosen else {
            self.item_rejected(actor, body.unwrap_or(""), "pick:none_in_reach");
            return;
        };
        let (item, count) = self.programs.loose[&chosen].clone();
        let take = count.min(self.room_for(actor, &item));
        if take == 0 {
            self.item_rejected(actor, &item, "pick:full");
            return;
        }
        self.add_items(actor, &item, take, "pick");
        if take == count {
            self.programs.loose.remove(&chosen);
            let _ = self.queue_mechanics(crate::mechanics::Action::Remove { id: chosen });
        } else if let Some(l) = self.programs.loose.get_mut(&chosen) {
            l.1 = count - take;
        }
    }
    /// Adds what fits (topping up stacks first) and returns it; the rest is
    /// reported as `full`.
    pub(crate) fn add_items(&mut self, actor: &str, item: &str, count: u32, why: &str) -> u32 {
        if self.actor_slot_by_id(actor).is_none() || count == 0 {
            return 0;
        }
        let per = self.item_stack(item);
        let inv = self
            .programs
            .inventories
            .entry(actor.to_string())
            .or_insert_with(|| Inventory {
                capacity: sixteen(),
                ..Default::default()
            });
        let mut left = count;
        for s in inv.stacks.iter_mut().filter(|s| s.0 == item) {
            let put = left.min(per.saturating_sub(s.1));
            s.1 += put;
            left -= put;
        }
        while left > 0 && inv.stacks.len() < usize::from(inv.capacity.min(MAX_STACKS)) {
            let put = left.min(per);
            inv.stacks.push((item.to_string(), put));
            left -= put;
        }
        let added = count - left;
        if added > 0 {
            self.item_event(EventKind::ItemGained, actor, item, added, why);
        }
        if left > 0 {
            self.item_event(EventKind::ItemLost, actor, item, left, "full");
        }
        added
    }
    /// Takes `count`, newest stacks first, all or nothing. An item that runs
    /// out leaves the slots it was equipped in.
    pub(crate) fn take_items(&mut self, actor: &str, item: &str, count: u32, why: &str) -> bool {
        if count == 0 {
            return true;
        }
        if self.item_count(actor, item) < count {
            return false;
        }
        let inv = self.programs.inventories.get_mut(actor).expect("counted");
        let mut left = count;
        for s in inv.stacks.iter_mut().rev().filter(|s| s.0 == item) {
            let take = left.min(s.1);
            s.1 -= take;
            left -= take;
        }
        inv.stacks.retain(|s| s.1 > 0);
        let gone = !inv.stacks.iter().any(|s| s.0 == item);
        let mut freed = Vec::new();
        if gone {
            inv.equipped.retain(|slot, i| {
                let keep = i != item;
                if !keep {
                    freed.push(slot.clone());
                }
                keep
            });
        }
        for slot in freed {
            self.set_slot(actor, slot, None);
        }
        self.item_event(EventKind::ItemLost, actor, item, count, why);
        true
    }
    pub(super) fn item_rejected(&mut self, actor: &str, item: &str, why: &str) {
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind: EventKind::Rejected,
            execution: 0,
            program: String::new(),
            actor: actor.to_string(),
            stage: Some(item.to_string()),
            reason: Some(why.to_string()),
            targets: vec![],
            point: None,
            value: 0.,
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
    }
    /// Puts a source in a loadout slot, with its event.
    pub(super) fn set_slot(&mut self, actor: &str, slot: String, source: Option<String>) {
        let slots = self.programs.equipped.entry(actor.to_string()).or_default();
        match &source {
            Some(s) => {
                slots.insert(slot.clone(), s.clone());
            }
            None => {
                slots.remove(&slot);
            }
        }
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind: EventKind::Equipped,
            execution: 0,
            program: String::new(),
            actor: actor.to_string(),
            stage: None,
            reason: Some(slot),
            targets: vec![],
            point: None,
            value: 0.,
            packets: vec![],
            source,
            status: None,
            aim: None,
            seed: None,
        });
    }
    /// Equips a carried item with a source (None empties the slot).
    pub(super) fn equip_item(&mut self, actor: &str, slot: String, item: Option<String>) {
        let source = match &item {
            Some(i) => {
                let source = self
                    .programs
                    .document
                    .items
                    .iter()
                    .find(|x| x.id == *i)
                    .and_then(|x| x.source.clone());
                if source.is_none() {
                    self.item_rejected(actor, i, "equip:no_source");
                    return;
                }
                if self.item_count(actor, i) == 0 {
                    self.item_rejected(actor, i, "equip:not_carried");
                    return;
                }
                source
            }
            None => None,
        };
        let inv = self
            .programs
            .inventories
            .entry(actor.to_string())
            .or_insert_with(|| Inventory {
                capacity: sixteen(),
                ..Default::default()
            });
        match &item {
            Some(i) => {
                inv.equipped.insert(slot.clone(), i.clone());
            }
            None => {
                inv.equipped.remove(&slot);
            }
        }
        self.set_slot(actor, slot, source);
    }
    /// Whether the caster carries every item cost of the phase.
    pub(super) fn has_item_costs(
        &self,
        actor: &str,
        costs: &[pg::items::ItemCost],
    ) -> Option<String> {
        let mut need: BTreeMap<&str, u32> = BTreeMap::new();
        for c in costs {
            *need.entry(&c.item).or_default() += c.count;
        }
        need.into_iter()
            .find(|(i, n)| self.item_count(actor, i) < *n)
            .map(|(i, _)| format!("missing_item {i}"))
    }
    /// Places a structure, paid by the caster: None when it went up, else why not.
    pub(super) fn build(
        &mut self,
        caster: &str,
        structure: &str,
        point: Vec3,
        direction: Vec3,
    ) -> Option<String> {
        let d = &self.programs.document;
        let Some(s) = d.structures.iter().find(|s| s.id == structure).cloned() else {
            return Some("unknown".into());
        };
        let Some(t) = self.scene.mechanics.template(&s.template).cloned() else {
            return Some("unknown".into());
        };
        let half = Vec3::from(t.shape.half_extents());
        let (centre, yaw) = snap(&s, point, direction, half.y);
        if !self.structure_fits(t.shape, centre, yaw) {
            return Some("occupied".into());
        }
        if let Some(missing) = self.has_item_costs(
            caster,
            &s.cost
                .iter()
                .map(|c| pg::items::ItemCost {
                    phase: Default::default(),
                    item: c.item.clone(),
                    count: c.count,
                })
                .collect::<Vec<_>>(),
        ) {
            return Some(missing);
        }
        self.programs.built += 1;
        let id = format!("estrutura:{}:{}", s.id, self.programs.built);
        let action = crate::mechanics::Action::Throw {
            id: id.clone(),
            template: s.template.clone(),
            origin: crate::mechanics::Origin::Point {
                position: centre.to_array(),
            },
            direction: [yaw.sin(), 0., yaw.cos()],
            speed: 0.,
            ignore_entity: None,
            fixed: true,
            rope: None,
            companions: vec![],
        };
        if let Err(e) = self.queue_mechanics(action) {
            return Some(format!("mechanics: {e}"));
        }
        for c in &s.cost {
            self.take_items(caster, &c.item, c.count, "build");
        }
        self.push_program_event(pg::Event {
            sequence: 0,
            tick: self.tick,
            kind: EventKind::Built,
            execution: 0,
            program: String::new(),
            actor: caster.to_string(),
            stage: Some(s.id.clone()),
            reason: Some(id),
            targets: vec![],
            point: Some(centre.to_array()),
            value: f64::from(yaw.to_degrees()),
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        });
        None
    }
    /// Nothing solid (but sensors) overlaps the shape, slightly shrunk so it
    /// may rest on the ground and touch its neighbours.
    fn structure_fits(&self, shape: crate::mechanics::Shape, centre: Vec3, yaw: f32) -> bool {
        let h = shape.half_extents();
        let shrink = |v: f32| (v - 0.03).max(0.01);
        let probe = match shape {
            crate::mechanics::Shape::Sphere { radius } => {
                rapier3d::prelude::SharedShape::ball(shrink(radius))
            }
            crate::mechanics::Shape::Box { .. } => {
                rapier3d::prelude::SharedShape::cuboid(shrink(h[0]), shrink(h[1]), shrink(h[2]))
            }
            crate::mechanics::Shape::Cylinder { .. } => {
                rapier3d::prelude::SharedShape::cylinder(shrink(h[1]), shrink(h[0]))
            }
        };
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default().exclude_sensors(),
        );
        let pose = Isometry::new(vector![centre.x, centre.y, centre.z], vector![0., yaw, 0.]);
        query.intersect_shape(pose, probe.as_ref()).next().is_none()
    }
    pub(crate) fn inspect_inventory(&self, actor: &str) -> Json {
        let inv = self.programs.inventories.get(actor);
        json!({
            "actor": actor,
            "capacity": inv.map_or(0, |v| v.capacity),
            "stacks": inv.map(|v| v.stacks.iter().map(|(i, n)| json!({"item": i, "count": n})).collect::<Vec<_>>()).unwrap_or_default(),
            "equipped": inv.map(|v| v.equipped.clone()).unwrap_or_default(),
            "tick": self.tick,
        })
    }
}

/// Grid- and yaw-snapped centre of a structure standing on `point`.
fn snap(s: &StructureDef, point: Vec3, direction: Vec3, half_y: f32) -> (Vec3, f32) {
    let g = |v: f32| {
        if s.grid > 0. {
            (v / s.grid).round() * s.grid
        } else {
            v
        }
    };
    let mut yaw = direction.x.atan2(direction.z);
    if s.yaw_step_degrees > 0. {
        let step = s.yaw_step_degrees.to_radians();
        yaw = (yaw / step).round() * step;
    }
    (Vec3::new(g(point.x), point.y + half_y, g(point.z)), yaw)
}
