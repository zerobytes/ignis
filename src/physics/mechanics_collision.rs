//! Collision filters of `crate::mechanics`: named groups compiled into Rapier
//! interaction groups, and pair exclusions recomputed each tick (a holder and
//! what it holds, the parts of an assembly that declares no self-collision).
use super::*;
use crate::mechanics::links::{BODY_GROUP, Collision, DEFAULT_GROUP};
use std::collections::{HashMap, HashSet};

/// Colliders that must not touch, as ordered pairs.
#[derive(Default, Clone)]
pub(crate) struct ContactFilter {
    pairs: HashSet<(ColliderHandle, ColliderHandle)>,
}

fn ordered(a: ColliderHandle, b: ColliderHandle) -> (ColliderHandle, ColliderHandle) {
    if a.into_raw_parts() <= b.into_raw_parts() {
        (a, b)
    } else {
        (b, a)
    }
}

impl ContactFilter {
    pub fn excludes(&self, a: ColliderHandle, b: ColliderHandle) -> bool {
        !self.pairs.is_empty() && self.pairs.contains(&ordered(a, b))
    }
    pub fn len(&self) -> usize {
        self.pairs.len()
    }
}

impl PhysicsHooks for ContactFilter {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        (!self.excludes(c.collider1, c.collider2)).then(SolverFlags::default)
    }
}

/// Contact rules for one physics step: excluded pairs, belts driving what
/// they touch, and the friction of the earthwork material under a contact.
pub(crate) struct Hooks<'a> {
    pub filter: &'a ContactFilter,
    /// Belt colliders: axis in the body's frame and surface speed, m/s.
    pub belts: &'a HashMap<ColliderHandle, (Vec3, f32)>,
    pub blades: &'a [(RigidBodyHandle, f32)],
    pub ground: Option<(
        RigidBodyHandle,
        &'a [crate::earthwork::Grid],
        &'a [crate::earthwork::Material],
    )>,
}

impl PhysicsHooks for Hooks<'_> {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        self.filter.filter_contact_pair(c)
    }

    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        if let Some((ground, grids, materials)) = self.ground {
            let other = if c.rigid_body1 == Some(ground) {
                Some(c.collider2)
            } else if c.rigid_body2 == Some(ground) {
                Some(c.collider1)
            } else {
                None
            };
            if let Some(other) = other.and_then(|h| c.colliders.get(h)) {
                // A cutting edge bears against yielding soil through its
                // drawbar force. Keep rigid contacts on bedrock and stones.
                if let Some((_, strength)) =
                    self.blades.iter().find(|(h, _)| Some(*h) == other.parent())
                {
                    c.solver_contacts.retain(|contact| {
                        let p = contact.point;
                        !grids
                            .iter()
                            .find_map(|g| g.top_material(p.x, p.z))
                            .is_some_and(|k| materials[k as usize].hardness <= *strength)
                    });
                }
                let own = other.friction();
                for contact in c.solver_contacts.iter_mut() {
                    let p = contact.point;
                    if let Some(f) = grids
                        .iter()
                        .find_map(|g| g.top_material(p.x, p.z))
                        .and_then(|m| materials.get(m as usize)?.friction)
                    {
                        contact.friction = f.min(own);
                    }
                }
            }
        }
        if self.belts.is_empty() {
            return;
        }
        let normal = Vec3::new(c.normal.x, c.normal.y, c.normal.z);
        // The desired relative tangent velocity is the first collider's
        // surface relative to the second's.
        for (h, sign) in [(c.collider1, 1.), (c.collider2, -1.)] {
            let Some(&(axis, speed)) = self.belts.get(&h) else {
                continue;
            };
            let Some(body) = c.colliders.get(h).and_then(|k| c.bodies.get(k.parent()?)) else {
                continue;
            };
            let r = body.rotation();
            let world = v3(&(r * na(axis)));
            let along = (world - normal * world.dot(normal)).normalize_or_zero() * speed * sign;
            for contact in c.solver_contacts.iter_mut() {
                contact.tangent_velocity += na(along);
            }
        }
    }
}

/// Bit of a named group: declared names take bits 1..30 in sorted order.
fn bits(names: &[String], groups: &[String]) -> Group {
    let mut out = Group::empty();
    for n in names {
        out |= match n.as_str() {
            BODY_GROUP => Group::GROUP_32,
            DEFAULT_GROUP => Group::GROUP_31,
            n => groups
                .iter()
                .position(|g| g == n)
                .map_or(Group::empty(), |i| Group::from_bits_truncate(1 << i)),
        };
    }
    out
}

/// Interaction groups of a collider that declares `collision`.
pub(super) fn interaction(groups: &[String], c: &Collision, body: bool) -> InteractionGroups {
    let base = if body {
        Group::GROUP_32
    } else {
        Group::GROUP_31
    };
    InteractionGroups::new(
        base | bits(&c.groups, groups),
        Group::ALL & !bits(&c.ignores, groups),
    )
}

impl Simulation {
    /// Groups of a mechanics body template (the default touches the world only).
    pub(super) fn body_groups(&self, template: usize) -> InteractionGroups {
        let doc = &self.mechanics.document;
        match &doc.body_templates[template].collision {
            Some(c) => interaction(&doc.collision_groups(), c, true),
            // Construction pieces are part of the world: every body touches them.
            None if doc.body_templates[template].piece.is_some() => {
                InteractionGroups::new(Group::GROUP_1, Group::ALL)
            }
            None => InteractionGroups::new(Group::GROUP_32, !Group::GROUP_32),
        }
    }

    /// Scene colliders join `default` once any group is named, and entities
    /// with a rule take its groups.
    pub(super) fn insert_collision_groups(&mut self) {
        let doc = self.mechanics.document.clone();
        if doc.entity_collision.is_empty()
            && !doc.body_templates.iter().any(|t| t.collision.is_some())
        {
            return;
        }
        let groups = doc.collision_groups();
        let mechanics: HashSet<RigidBodyHandle> = self
            .mechanics
            .bodies
            .iter()
            .filter_map(|b| b.handle)
            .collect();
        let rules: HashMap<RigidBodyHandle, InteractionGroups> = doc
            .entity_collision
            .iter()
            .filter_map(|e| {
                let h = *self.handles.get(&e.entity)?;
                Some((h, interaction(&groups, &e.collision, false)))
            })
            .collect();
        for (_, c) in self.colliders.iter_mut() {
            if c.is_sensor() || c.parent().is_some_and(|p| mechanics.contains(&p)) {
                continue;
            }
            let g =
                c.parent()
                    .and_then(|p| rules.get(&p).copied())
                    .unwrap_or(InteractionGroups::new(
                        Group::GROUP_31,
                        c.collision_groups().filter,
                    ));
            c.set_collision_groups(g);
        }
    }

    /// Colliders of a mechanics body or a scene entity by name.
    /// A mechanics body and everything linked to it.
    pub(crate) fn mechanics_connected(&self, body: &str) -> Vec<String> {
        self.connected(body, "")
    }
    fn named_colliders(&self, name: &str) -> Vec<ColliderHandle> {
        let handle = self
            .mechanics
            .bodies
            .iter()
            .find(|b| b.id == name && !b.remove)
            .and_then(|b| b.handle)
            .or_else(|| self.handles.get(name).copied());
        handle
            .and_then(|h| self.bodies.get(h))
            .map_or_else(Vec::new, |b| b.colliders().to_vec())
    }

    /// Recomputes pair exclusions: the holder never touches what it holds or
    /// anything linked to it; parts of assemblies without self-collision never
    /// touch each other.
    pub(super) fn update_contact_filter(&mut self) {
        let mut sets: Vec<(Vec<ColliderHandle>, Vec<ColliderHandle>)> = Vec::new();
        for l in self
            .mechanics
            .links
            .iter()
            .filter(|l| !l.remove && !l.broken)
        {
            let Some(holder) = &l.holder else { continue };
            let Some(held) = links::end_name(&l.end) else {
                continue;
            };
            let group: Vec<ColliderHandle> = self
                .connected(held, holder)
                .iter()
                .flat_map(|n| self.named_colliders(n))
                .collect();
            sets.push((self.named_colliders(holder), group));
        }
        let doc = self.mechanics.document.clone();
        for i in &self.mechanics.instances {
            if doc.assemblies[i.assembly].self_collision {
                continue;
            }
            let parts: Vec<ColliderHandle> = i
                .bodies
                .iter()
                .flat_map(|n| self.named_colliders(n))
                .collect();
            sets.push((parts.clone(), parts));
        }
        for (occupants, parts) in self.seat_contact_sets() {
            sets.push((
                occupants.iter().flat_map(|n| self.named_colliders(n)).collect(),
                parts.iter().flat_map(|n| self.named_colliders(n)).collect(),
            ));
        }
        let mut pairs = HashSet::new();
        for (a, b) in &sets {
            for &x in a {
                for &y in b {
                    if x != y {
                        pairs.insert(ordered(x, y));
                    }
                }
            }
        }
        for &(a, b) in &pairs {
            for h in [a, b] {
                if let Some(c) = self.colliders.get_mut(h)
                    && !c.active_hooks().contains(ActiveHooks::FILTER_CONTACT_PAIRS)
                {
                    c.set_active_hooks(c.active_hooks() | ActiveHooks::FILTER_CONTACT_PAIRS);
                }
            }
        }
        self.mechanics.contact_filter.pairs = pairs;
    }
}
