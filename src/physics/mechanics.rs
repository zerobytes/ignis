//! Runtime of `crate::mechanics`: media, rigid and point bodies, XPBD ropes and events.
//!
//! Order inside a tick: queued actions, stuck followers, media forces, rope solve
//! (writes velocities of the bodies it holds), Rapier step, then point bodies,
//! body events and removals.
use super::*;
use crate::mechanics::{
    self as m, Action, Anchor, Event, EventKind, Origin, Representation, RopeEnd,
};
use glam::Vec3;
use std::sync::Arc;

#[path = "mechanics_collision.rs"]
pub(crate) mod collision;
#[path = "mechanics_flight.rs"]
mod flight;
#[path = "mechanics_links.rs"]
mod links;
#[path = "mechanics_portable.rs"]
mod portable;
#[path = "mechanics_structure.rs"]
mod structure;
pub(crate) use collision::ContactFilter;
pub(crate) use flight::{Flight, Homing};
pub(crate) use links::{Carried, Instance, Link};
pub(crate) use portable::Portable;

const GRAVITY: Vec3 = Vec3::new(0., -9.81, 0.);
const ROPE_ITERATIONS: usize = 2;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Stuck {
    Body {
        handle: RigidBodyHandle,
        offset: Vec3,
    },
    Fixed,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Body {
    pub id: String,
    template: usize,
    handle: Option<RigidBodyHandle>,
    collider: Option<ColliderHandle>,
    /// Point bodies only.
    position: Vec3,
    velocity: Vec3,
    ignore: Option<RigidBodyHandle>,
    age: u32,
    media: u32,
    /// Inside earthwork water (reported as one more medium).
    #[serde(default)]
    water: bool,
    /// Belt surface speed, m/s along the template's belt axis.
    #[serde(default)]
    pub(super) belt: f32,
    /// A construction piece that lost its support and fell (now dynamic).
    #[serde(default)]
    pub(super) fallen: bool,
    fuse_fired: bool,
    resting: bool,
    stuck: Option<Stuck>,
    last_velocity: Vec3,
    remove: bool,
    /// Who threw it (the origin entity or the ignored thrower), for influence packets.
    instigator: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum End {
    Fixed(Vec3),
    Entity {
        id: String,
        offset: Vec3,
    },
    /// A mechanics body plus an offset in its frame.
    Body(String, Vec3),
    Free,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Rope {
    pub id: String,
    template: usize,
    x: Vec<Vec3>,
    prev: Vec<Vec3>,
    v: Vec<Vec3>,
    length: f32,
    reel: f32,
    /// Free spool: the rope lengthens on demand up to this length (casting a line).
    payout: f32,
    start: End,
    end: End,
    /// Body, particle index, sliding along the line.
    attachments: Vec<(String, usize, bool)>,
    /// Segment index that no longer holds (rope broke there).
    cut: Option<usize>,
    tension: f32,
    above: bool,
    remove: bool,
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct Runtime {
    /// Rebuilt from the scene on restore.
    #[serde(skip)]
    pub document: Arc<m::Document>,
    pub bodies: Vec<Body>,
    pub ropes: Vec<Rope>,
    pub pending: Vec<Action>,
    pub events: VecDeque<Event>,
    pub sequence: u64,
    pub dropped: u64,
    /// Actions admitted since the simulation started; replay export refuses them.
    pub actions_total: u64,
    /// Joint and chain links (chains also own a rope with the same ID).
    pub links: Vec<Link>,
    /// Assembly instances and the bodies they own.
    pub instances: Vec<Instance>,
    /// Scene entities that were held: their impacts become events.
    pub carried: Vec<Carried>,
    /// Index of the first rope template derived from a link template.
    pub link_ropes: usize,
    /// Pairs that must not touch (holder and held, assembly parts); rebuilt each tick.
    #[serde(skip)]
    pub contact_filter: ContactFilter,
    /// Belt colliders this tick: axis in the body's frame and speed.
    pub belts: std::collections::HashMap<ColliderHandle, (Vec3, f32)>,
    /// Guided flight of point bodies thrown by programs, by body ID.
    #[serde(default)]
    pub flights: std::collections::BTreeMap<String, Flight>,
    /// Support and load of construction pieces.
    #[serde(default)]
    pub structure: structure::Structure,
}

/// Binding of a rope particle to something outside the rope.
#[derive(Clone, Copy)]
enum Bind {
    Fixed(Vec3),
    Body {
        handle: RigidBodyHandle,
        offset: Vec3,
        inverse_mass: f32,
    },
}

fn v3(v: &Vector<f32>) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
fn na(v: Vec3) -> Vector<f32> {
    vector![v.x, v.y, v.z]
}
/// Kind, body index, other object (label and tags), position, value.
type BodyEvent = (EventKind, usize, Option<(String, Vec<String>)>, Vec3, f32);

pub(crate) fn inside(m: &m::Medium, p: Vec3) -> bool {
    inside_by(m, p, 0.)
}

/// Margin a body must clear before it counts as having left a medium, so a
/// float bobbing at the surface does not toggle enter/leave every tick.
const MEDIUM_HYSTERESIS_M: f32 = 0.1;

fn inside_by(m: &m::Medium, p: Vec3, margin: f32) -> bool {
    (0..3).all(|a| p[a] > m.min[a] - margin && p[a] < m.max[a] + margin)
}

impl Runtime {
    pub fn is_active(&self) -> bool {
        !self.document.is_empty()
    }
    /// Rapier bodies this runtime owns: rigid bodies and fixed link pins.
    pub(crate) fn rapier_bodies(&self) -> Vec<RigidBodyHandle> {
        self.bodies
            .iter()
            .filter_map(|b| b.handle)
            .chain(self.links.iter().flat_map(|l| l.pins()))
            .collect()
    }
    /// Takes a saved state over this fresh runtime; the runtime document stays.
    pub(crate) fn restore(&mut self, mut saved: Runtime) -> crate::model::Result<()> {
        let doc = &self.document;
        let bodies = doc.body_templates.len();
        let ropes = doc.rope_templates.len();
        if saved.link_ropes != self.link_ropes
            || saved.bodies.iter().any(|b| b.template >= bodies)
            || saved
                .ropes
                .iter()
                .any(|r| r.template >= ropes || r.prev.len() != r.x.len() || r.v.len() != r.x.len())
            || saved
                .links
                .iter()
                .any(|l| l.template >= doc.link_templates.len())
            || saved
                .instances
                .iter()
                .any(|i| i.assembly >= doc.assemblies.len())
        {
            return Err(crate::model::invalid(
                "Saved mechanics do not match the scene",
            ));
        }
        saved.document = self.document.clone();
        *self = saved;
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push(
        &mut self,
        tick: u64,
        kind: EventKind,
        subject: &str,
        subject_tags: &[String],
        other: Option<(&str, &[String])>,
        position: Vec3,
        value: f32,
    ) {
        if self.events.len() == m::EVENT_CAPACITY {
            self.events.pop_front();
            self.dropped += 1;
        }
        self.sequence += 1;
        self.events.push_back(Event {
            sequence: self.sequence,
            tick,
            kind,
            subject: subject.to_owned(),
            subject_tags: subject_tags.to_vec(),
            other: other.map(|o| o.0.to_owned()),
            other_tags: other.map(|o| o.1.to_vec()).unwrap_or_default(),
            position: position.to_array(),
            value,
            instigator: None,
            mass: 0.,
            normal: None,
            incoming: None,
        });
    }
    fn body_index(&self, id: &str) -> Option<usize> {
        self.bodies.iter().position(|b| b.id == id && !b.remove)
    }
    fn rope_index(&self, id: &str) -> Option<usize> {
        self.ropes.iter().position(|r| r.id == id && !r.remove)
    }
    pub fn events_after(&self, after: u64, filter: Option<&m::EventFilter>) -> Vec<&Event> {
        self.events
            .iter()
            .filter(|e| e.sequence > after && filter.is_none_or(|f| f.matches(e)))
            .collect()
    }
}

impl Simulation {
    /// The Rapier body of a live rigid mechanics body.
    pub(crate) fn mechanics_handle(&self, id: &str) -> Option<RigidBodyHandle> {
        self.mechanics
            .bodies
            .iter()
            .find(|b| b.id == id && !b.remove)?
            .handle
    }
    /// Position, template tags and mass of a live mechanics body.
    pub(crate) fn mechanics_body(&self, id: &str) -> Option<(Vec3, Vec<String>, f32)> {
        let b = self.mechanics.bodies.iter().find(|b| b.id == id)?;
        let t = &self.mechanics.document.body_templates[b.template];
        let position = match b.handle {
            Some(h) => v3(self.bodies[h].translation()),
            None => b.position,
        };
        Some((position, t.tags.clone(), t.mass_kg))
    }
    pub(super) fn sample_mechanics(&self, out: &mut Vec<crate::fluids::BodySample>) {
        for b in self.mechanics.bodies.iter().filter(|b| !b.remove) {
            let t = &self.mechanics.document.body_templates[b.template];
            let (center, velocity) = b.handle.map_or((b.position, b.velocity), |h| {
                (
                    v3(self.bodies[h].translation()),
                    v3(self.bodies[h].linvel()),
                )
            });
            out.push(crate::fluids::BodySample {
                id: b.id.clone(),
                instance: None,
                center,
                velocity,
                half: t.half_extents().into(),
                walker: false,
                player: false,
            });
        }
    }
    /// Live bodies as replica visuals: position and largest half extent.
    pub(crate) fn mechanics_visuals(&self) -> Vec<(Vec3, f32)> {
        self.mechanics
            .bodies
            .iter()
            .filter(|b| !b.remove)
            .map(|b| {
                let t = &self.mechanics.document.body_templates[b.template];
                let position = match b.handle {
                    Some(h) => v3(self.bodies[h].translation()),
                    None => b.position,
                };
                let h = t.half_extents();
                (position, h[0].max(h[1]).max(h[2]))
            })
            .collect()
    }
    /// Every live body's position, template tags and mass, in one pass.
    pub(crate) fn mechanics_bodies_into(
        &self,
        out: &mut BTreeMap<String, (Vec3, Vec<String>, f32)>,
    ) {
        for b in self.mechanics.bodies.iter().filter(|b| !b.remove) {
            let t = &self.mechanics.document.body_templates[b.template];
            let position = match b.handle {
                Some(h) => v3(self.bodies[h].translation()),
                None => b.position,
            };
            out.insert(b.id.clone(), (position, t.tags.clone(), t.mass_kg));
        }
    }
    pub(crate) fn mechanics_body_ids(&self) -> Vec<String> {
        self.mechanics
            .bodies
            .iter()
            .filter(|b| !b.remove)
            .map(|b| b.id.clone())
            .collect()
    }
    pub(crate) fn insert_mechanics(&mut self) {
        let (document, link_ropes) = links::runtime_document(&self.scene.mechanics);
        self.mechanics = Runtime {
            document: document.clone(),
            link_ropes,
            ..Default::default()
        };
        if document.is_empty() {
            return;
        }
        for b in &document.bodies {
            let template = document
                .body_templates
                .iter()
                .position(|t| t.id == b.template)
                .expect("validated template");
            self.spawn_body(
                &b.id,
                template,
                Vec3::from(b.position),
                Vec3::from(b.velocity),
                None,
                b.fixed,
            );
        }
        for r in &document.ropes {
            let template = document
                .rope_templates
                .iter()
                .position(|t| t.id == r.template)
                .expect("validated rope template");
            self.spawn_rope(
                &r.id,
                template,
                r.length,
                r.length,
                self.resolve_end(&r.start).unwrap_or(End::Free),
                self.resolve_end(&r.end).unwrap_or(End::Free),
                &r.attachments,
            );
        }
        self.insert_links();
        self.insert_collision_groups();
    }
    fn spawn_body(
        &mut self,
        id: &str,
        template: usize,
        position: Vec3,
        velocity: Vec3,
        ignore: Option<RigidBodyHandle>,
        fixed: bool,
    ) {
        self.spawn_body_rotated(
            id,
            template,
            position,
            glam::Quat::IDENTITY,
            velocity,
            ignore,
            fixed,
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn spawn_body_rotated(
        &mut self,
        id: &str,
        template: usize,
        position: Vec3,
        rotation: glam::Quat,
        velocity: Vec3,
        ignore: Option<RigidBodyHandle>,
        fixed: bool,
    ) {
        // Construction pieces stand fixed until they lose their support.
        let fixed = fixed || self.mechanics.document.body_templates[template].piece.is_some();
        let (handle, collider) = if self.mechanics.document.body_templates[template].representation
            == Representation::Rigid
        {
            let (h, c) = self.rigid_body(template, position, rotation, velocity, fixed);
            (Some(h), Some(c))
        } else {
            (None, None)
        };
        self.mechanics.bodies.push(Body {
            id: id.to_owned(),
            template,
            handle,
            collider,
            position,
            velocity,
            ignore,
            age: 0,
            media: 0,
            water: false,
            belt: 0.,
            fallen: false,
            fuse_fired: false,
            resting: false,
            stuck: None,
            last_velocity: velocity,
            remove: false,
            instigator: None,
        });
    }
    /// Rapier body and collider of a rigid template.
    pub(super) fn rigid_body(
        &mut self,
        template: usize,
        position: Vec3,
        rotation: glam::Quat,
        velocity: Vec3,
        fixed: bool,
    ) -> (RigidBodyHandle, ColliderHandle) {
        let groups = self.body_groups(template);
        let t = &self.mechanics.document.body_templates[template];
        let builder = if fixed {
            RigidBodyBuilder::fixed()
        } else {
            RigidBodyBuilder::dynamic()
        };
        let handle = self.bodies.insert(
            builder
                .translation(na(position))
                .rotation(na(rotation.to_scaled_axis()))
                .linvel(na(velocity))
                .gravity_scale(t.gravity_scale)
                .ccd_enabled(true)
                .can_sleep(false),
        );
        let shape = if t.parts.is_empty() {
            ColliderBuilder::new(shared_shape(t.shape))
        } else {
            let mut shapes = vec![(Isometry::identity(), shared_shape(t.shape))];
            shapes.extend(t.parts.iter().map(|p| {
                (
                    Isometry::new(na(Vec3::from(p.offset)), na(p.rotation().to_scaled_axis())),
                    shared_shape(p.shape),
                )
            }));
            ColliderBuilder::compound(shapes)
        };
        let shape = if t.belt.is_some() {
            shape.active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
        } else {
            shape
        };
        let collider = self.colliders.insert_with_parent(
            shape
                .density(t.mass_kg / t.volume())
                .restitution(t.restitution)
                .friction(t.friction)
                .collision_groups(groups)
                .build(),
            handle,
            &mut self.bodies,
        );
        (handle, collider)
    }
    #[allow(clippy::too_many_arguments)]
    fn spawn_rope(
        &mut self,
        id: &str,
        template: usize,
        length: f32,
        payout: f32,
        start: End,
        end: End,
        attachments: &[m::Attachment],
    ) {
        let t = &self.mechanics.document.rope_templates[template];
        let n = t.particles as usize;
        let a = self.end_position(&start).unwrap_or(Vec3::ZERO);
        let b = self
            .end_position(&end)
            .unwrap_or(a + Vec3::new(0., -length, 0.));
        let x: Vec<_> = (0..n)
            .map(|i| a.lerp(b, i as f32 / (n - 1) as f32))
            .collect();
        let attachments = attachments
            .iter()
            .map(|at| {
                let i = ((at.at / payout).clamp(0., 1.) * (n - 1) as f32).round() as usize;
                (at.body.clone(), i, at.slide)
            })
            .collect();
        self.mechanics.ropes.push(Rope {
            id: id.to_owned(),
            template,
            prev: x.clone(),
            v: vec![Vec3::ZERO; n],
            x,
            length,
            reel: 0.,
            payout: payout.max(length),
            start,
            end,
            attachments,
            cut: None,
            tension: 0.,
            above: false,
            remove: false,
        });
    }
    fn end_position(&self, end: &End) -> Option<Vec3> {
        match end {
            End::Fixed(p) => Some(*p),
            End::Entity { id, offset } => self.handles.get(id).map(|h| {
                let b = &self.bodies[*h];
                v3(b.translation()) + v3(&(b.rotation() * na(*offset)))
            }),
            End::Body(id, offset) => {
                let b = &self.mechanics.bodies[self.mechanics.body_index(id)?];
                Some(match b.handle {
                    Some(h) => {
                        let body = &self.bodies[h];
                        v3(body.translation()) + v3(&(body.rotation() * na(*offset)))
                    }
                    None => b.position,
                })
            }
            End::Free => None,
        }
    }
    fn bind(&self, end: &End) -> Option<Bind> {
        let body = |handle: RigidBodyHandle, offset: Vec3| {
            let b = &self.bodies[handle];
            Bind::Body {
                handle,
                // Offsets live in the body's frame and turn with it.
                offset: v3(&(b.rotation() * na(offset))),
                inverse_mass: if b.is_dynamic() && b.mass() > 0. {
                    1. / b.mass()
                } else {
                    0.
                },
            }
        };
        match end {
            End::Fixed(p) => Some(Bind::Fixed(*p)),
            End::Entity { id, offset } => self.handles.get(id).map(|h| body(*h, *offset)),
            End::Body(id, local) => {
                let b = &self.mechanics.bodies[self.mechanics.body_index(id)?];
                match (b.stuck, b.handle) {
                    (Some(Stuck::Fixed), Some(h)) => {
                        Some(Bind::Fixed(v3(self.bodies[h].translation())))
                    }
                    (Some(Stuck::Body { handle, offset }), _) => Some(body(handle, offset)),
                    (None, Some(h)) => Some(body(h, *local)),
                    (_, None) => Some(Bind::Fixed(b.position)),
                }
            }
            End::Free => None,
        }
    }

    /// Validates against live objects and queues for the next tick.
    pub(crate) fn queue_mechanics(&mut self, action: Action) -> crate::model::Result<()> {
        use crate::model::invalid;
        let r = &self.mechanics;
        if r.pending.len() >= m::MAX_ACTIONS_PER_TICK {
            return Err(invalid("At most64 mechanics actions per tick"));
        }
        let ok = match &action {
            Action::Throw {
                id,
                template,
                rope,
                companions,
                ..
            } => {
                let pending_ids: Vec<&str> = r
                    .pending
                    .iter()
                    .filter_map(|a| match a {
                        Action::Throw { id, companions, .. } => Some(
                            std::iter::once(id.as_str())
                                .chain(companions.iter().map(|c| c.id.as_str()))
                                .collect::<Vec<_>>(),
                        ),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                let taken = |s: &str| {
                    r.body_index(s).is_some()
                        || r.rope_index(s).is_some()
                        || pending_ids.contains(&s)
                };
                let template = r.document.template(template).expect("validated");
                let live = r.bodies.iter().filter(|b| !b.remove).count();
                let points = r
                    .bodies
                    .iter()
                    .filter(|b| b.handle.is_none() && !b.remove)
                    .count();
                !taken(id)
                    && companions.iter().all(|c| !taken(&c.id))
                    && if template.representation == Representation::Point {
                        points < m::MAX_POINTS
                    } else {
                        live + 1 + companions.len() <= m::MAX_BODIES
                    }
                    && rope.as_ref().is_none_or(|rope| {
                        r.ropes.iter().filter(|r| !r.remove).count() < m::MAX_ROPES
                            && match &rope.anchor {
                                Anchor::Body { id, .. } => r.body_index(id).is_some(),
                                _ => true,
                            }
                            && rope.attachments.iter().all(|a| {
                                r.body_index(&a.body).is_some()
                                    || companions.iter().any(|c| c.id == a.body)
                            })
                    })
            }
            Action::Reel { rope, .. } => {
                r.rope_index(rope).is_some() || r.link_index(rope).is_some()
            }
            Action::Release { rope, .. } => r.rope_index(rope).is_some(),
            Action::Drive { link, .. } => r.link_index(link).is_some_and(|i| {
                r.links[i].joint.is_some()
                    && r.document.link_templates[r.links[i].template].motor.is_some()
            }),
            Action::Belt { body, .. } => r.body_index(body).is_some_and(|i| {
                r.bodies[i].handle.is_some()
                    && r.document.body_templates[r.bodies[i].template].belt.is_some()
            }),
            Action::Remove { id } => r.body_index(id).is_some() || r.rope_index(id).is_some(),
            Action::Impulse { body, .. } => {
                r.body_index(body)
                    .is_some_and(|i| r.bodies[i].handle.is_some())
                    || self
                        .handles
                        .get(body)
                        .is_some_and(|h| self.bodies[*h].is_dynamic())
            }
            other => self.admit_link_action(other),
        };
        if !ok {
            return Err(invalid(
                "Mechanics action refers to a missing object, reuses a live ID or exceeds capacity",
            ));
        }
        self.mechanics.pending.push(action);
        self.mechanics.actions_total += 1;
        Ok(())
    }

    fn apply_mechanics_actions(&mut self) {
        let actions = std::mem::take(&mut self.mechanics.pending);
        for action in actions {
            match action {
                Action::Throw {
                    id,
                    template,
                    origin,
                    direction,
                    speed,
                    ignore_entity,
                    rope,
                    companions,
                    fixed,
                } => {
                    let start = match &origin {
                        Origin::Point { position } => Vec3::from(*position),
                        Origin::Entity { id, offset } => {
                            self.handles
                                .get(id)
                                .map_or(Vec3::ZERO, |h| v3(self.bodies[*h].translation()))
                                + Vec3::from(*offset)
                        }
                    };
                    let instigator = match &origin {
                        Origin::Entity { id, .. } => Some(id.clone()),
                        Origin::Point { .. } => ignore_entity.clone(),
                    };
                    let ignore = ignore_entity.and_then(|e| self.handles.get(&e).copied());
                    let index = self
                        .mechanics
                        .document
                        .body_templates
                        .iter()
                        .position(|t| t.id == template)
                        .expect("validated");
                    let velocity = Vec3::from(direction).normalize() * speed;
                    if fixed {
                        let d = Vec3::from(direction);
                        let yaw = glam::Quat::from_rotation_y(d.x.atan2(d.z));
                        self.spawn_body_rotated(&id, index, start, yaw, Vec3::ZERO, ignore, true);
                    } else {
                        self.spawn_body(&id, index, start, velocity, ignore, false);
                    }
                    self.mechanics.bodies.last_mut().unwrap().instigator = instigator;
                    for c in &companions {
                        let ci = self
                            .mechanics
                            .document
                            .body_templates
                            .iter()
                            .position(|t| t.id == c.template)
                            .expect("validated");
                        self.spawn_body(
                            &c.id,
                            ci,
                            start + Vec3::from(c.offset),
                            velocity,
                            None,
                            false,
                        );
                    }
                    if let Some(rope) = rope {
                        let ri = self
                            .mechanics
                            .document
                            .rope_templates
                            .iter()
                            .position(|t| t.id == rope.template)
                            .expect("validated");
                        let t = &self.mechanics.document.rope_templates[ri];
                        let anchor = self.resolve_end(&rope.anchor).unwrap_or(End::Free);
                        let distance = self.end_position(&anchor).map_or(0., |p| p.distance(start));
                        let payout = rope
                            .length
                            .unwrap_or(t.max_length)
                            .clamp(t.min_length, t.max_length);
                        let initial = distance.clamp(t.min_length, payout);
                        let rope_id = format!("{id}.rope");
                        self.spawn_rope(
                            &rope_id,
                            ri,
                            initial,
                            payout,
                            anchor,
                            End::Body(id.clone(), Vec3::ZERO),
                            &rope.attachments,
                        );
                    }
                }
                Action::Reel { rope, speed } => {
                    if let Some(i) = self.mechanics.rope_index(&rope) {
                        self.mechanics.ropes[i].reel = speed;
                    }
                    if let Some(i) = self.mechanics.link_index(&rope) {
                        self.mechanics.links[i].reel = speed;
                    }
                }
                Action::Drive {
                    link,
                    position,
                    velocity,
                } => {
                    if let Some(i) = self.mechanics.link_index(&link) {
                        let l = &mut self.mechanics.links[i];
                        l.drive = (position.is_some() || velocity.is_some())
                            .then_some((position, velocity));
                        if position.is_none() || velocity.is_none() {
                            l.commanded = None;
                        }
                    }
                }
                Action::Belt { body, speed } => {
                    if let Some(i) = self.mechanics.body_index(&body) {
                        self.mechanics.bodies[i].belt = speed;
                    }
                }
                Action::Release { rope, end: which } => {
                    if let Some(i) = self.mechanics.rope_index(&rope) {
                        let r = &mut self.mechanics.ropes[i];
                        match which {
                            RopeEnd::Start => r.start = End::Free,
                            RopeEnd::End => r.end = End::Free,
                        }
                    }
                }
                Action::Remove { id } => {
                    if let Some(i) = self.mechanics.body_index(&id) {
                        self.mechanics.bodies[i].remove = true;
                    } else if let Some(i) = self.mechanics.rope_index(&id) {
                        self.mechanics.ropes[i].remove = true;
                    }
                }
                Action::Impulse {
                    body,
                    impulse,
                    at,
                    angular,
                } => {
                    let handle = self
                        .mechanics
                        .body_index(&body)
                        .and_then(|i| self.mechanics.bodies[i].handle)
                        .or_else(|| self.handles.get(&body).copied());
                    if let Some(h) = handle {
                        let b = &mut self.bodies[h];
                        match at {
                            Some(at) => {
                                let p =
                                    v3(b.translation()) + v3(&(b.rotation() * na(Vec3::from(at))));
                                b.apply_impulse_at_point(
                                    na(Vec3::from(impulse)),
                                    point![p.x, p.y, p.z],
                                    true,
                                );
                            }
                            None => b.apply_impulse(na(Vec3::from(impulse)), true),
                        }
                        b.apply_torque_impulse(na(Vec3::from(angular)), true);
                    }
                }
                other => self.apply_link_action(other),
            }
        }
    }

    /// Before the Rapier step.
    pub(crate) fn mechanics_before_step(&mut self) {
        if !self.mechanics.is_active() {
            // Vehicle occupants never touch their vehicle.
            if !self.programs.seats.is_empty() || self.mechanics.contact_filter.len() > 0 {
                self.update_contact_filter();
            }
            return;
        }
        self.apply_mechanics_actions();
        let dt = FIXED_DT;
        let document = self.mechanics.document.clone();
        // Stuck followers and media/air forces on rigid bodies.
        for i in 0..self.mechanics.bodies.len() {
            let b = &self.mechanics.bodies[i];
            let (Some(handle), false) = (b.handle, b.remove) else {
                continue;
            };
            if let Some(Stuck::Body {
                handle: target,
                offset,
            }) = b.stuck
            {
                if let Some(t) = self.bodies.get(target) {
                    let p = v3(t.translation()) + v3(&(t.rotation() * na(offset)));
                    self.bodies[handle].set_next_kinematic_translation(na(p));
                }
                continue;
            }
            if b.stuck.is_some() || !self.bodies[handle].is_dynamic() {
                continue;
            }
            let t = &document.body_templates[b.template];
            let body = &mut self.bodies[handle];
            let p = v3(body.translation());
            let v = v3(body.linvel());
            let half = t.half_extents();
            // A box medium first, else earthwork water reaching the body.
            let water = if document.media.iter().any(|m| inside(m, p)) {
                None
            } else {
                self.earthwork.water_medium(p, half[1])
            };
            let medium = document.media.iter().find(|m| inside(m, p)).or(water.as_ref());
            let mut force = Vec3::ZERO;
            match medium {
                Some(medium) => {
                    let top = medium.max[1];
                    let fraction = ((top - (p.y - half[1])) / (2. * half[1])).clamp(0., 1.);
                    force += -GRAVITY * medium.density * t.volume() * fraction;
                    let relative = v - Vec3::from(medium.flow);
                    force -= 0.5
                        * medium.drag_coefficient
                        * medium.density
                        * t.shape.area()
                        * fraction
                        * relative.length()
                        * relative;
                    let damping = (1. - medium.angular_damping * dt * fraction).max(0.);
                    let w = *body.angvel() * damping;
                    body.set_angvel(w, true);
                }
                None if t.drag_coefficient > 0. => {
                    force -= 0.5
                        * t.drag_coefficient
                        * document.air_density
                        * t.shape.area()
                        * v.length()
                        * v;
                }
                None => {}
            }
            // Explicit forces are bounded so one tick never changes the velocity by more
            // than the relative speed plus a few g: drag cannot reverse motion and
            // buoyancy on very light bodies stays stable.
            let impulse = force * dt;
            let relative = v - medium.map_or(Vec3::ZERO, |m| Vec3::from(m.flow));
            let limit = body.mass() * (relative.length() + 9.81 * dt * 3.);
            let impulse = if impulse.length() > limit {
                impulse.normalize() * limit
            } else {
                impulse
            };
            body.apply_impulse(na(impulse), true);
        }
        self.links_before_step(dt);
        self.update_contact_filter();
        let doc = &self.mechanics.document;
        self.mechanics.belts = self
            .mechanics
            .bodies
            .iter()
            .filter(|b| !b.remove)
            .filter_map(|b| {
                let belt = doc.body_templates[b.template].belt?;
                Some((b.collider?, (Vec3::from(belt.axis).normalize(), b.belt)))
            })
            .collect();
        self.solve_ropes(dt, document.rope_substeps as usize);
        self.slide_attachments(dt);
        // Velocity entering the Rapier step: impacts are changes the step adds beyond gravity.
        for b in &mut self.mechanics.bodies {
            if let Some(h) = b.handle {
                b.last_velocity = v3(self.bodies[h].linvel());
            }
        }
        for c in &mut self.mechanics.carried {
            if let Some(b) = self.bodies.get(c.handle) {
                c.last_velocity = v3(b.linvel());
            }
        }
    }

    // Particle loops index several parallel arrays (positions, velocities, masses).
    #[allow(clippy::needless_range_loop)]
    fn solve_ropes(&mut self, dt: f32, substeps: usize) {
        let document = self.mechanics.document.clone();
        let h = dt / substeps as f32;
        let tick = self.tick + 1;
        let mut ropes = std::mem::take(&mut self.mechanics.ropes);
        let mut events = Vec::new();
        for rope in &mut ropes {
            if rope.remove {
                continue;
            }
            let t = &document.rope_templates[rope.template];
            let n = rope.x.len();
            if rope.reel != 0. {
                rope.payout = rope.length;
            } else if rope.length < rope.payout {
                // Free spool: give line while the rope is pulled taut.
                // The spool runs ahead of the ends by what they travel this tick, so a
                // cast is not braked by its own line.
                let span: f32 = rope.x.windows(2).map(|w| w[0].distance(w[1])).sum();
                let ahead = rope.v[0].length().max(rope.v[n - 1].length()) * dt;
                rope.length = (span + ahead).clamp(rope.length, rope.payout);
            }
            // A winch stalls under a load above its force; paying out never stalls.
            let stalled = rope.reel > 0. && t.reel_force.is_some_and(|f| rope.tension > f);
            if !stalled {
                rope.length = (rope.length - rope.reel * dt).clamp(t.min_length, t.max_length);
            }
            let rest = rope.length / (n - 1) as f32;
            let particle_mass = t.linear_density * rest;
            let mut inverse = vec![1. / particle_mass; n];
            // Bindings: ends and attached bodies.
            let mut binds: Vec<(usize, Bind)> = Vec::with_capacity(2 + rope.attachments.len());
            if let Some(b) = self.bind(&rope.start) {
                binds.push((0, b));
            }
            if let Some(b) = self.bind(&rope.end) {
                binds.push((n - 1, b));
            }
            for (body, i, slide) in &rope.attachments {
                if *slide {
                    continue;
                }
                if let Some(b) = self.bind(&End::Body(body.clone(), Vec3::ZERO)) {
                    binds.push((*i, b));
                }
            }
            // Bound bodies are simulated as rope particles for this tick. An
            // off-centre attachment is lighter than the body: a pull there also
            // turns it, so the particle uses the inverse mass at that point.
            let mut body_state: Vec<(usize, RigidBodyHandle, Vec3, Vec3, f32)> = Vec::new();
            let mut point_mass: Vec<glam::Mat3> = Vec::new();
            for &(i, b) in &binds {
                match b {
                    Bind::Fixed(p) => {
                        rope.x[i] = p;
                        rope.v[i] = Vec3::ZERO;
                        inverse[i] = 0.;
                    }
                    Bind::Body {
                        handle,
                        offset,
                        inverse_mass,
                    } => {
                        let body = &self.bodies[handle];
                        rope.x[i] = v3(body.translation()) + offset;
                        // Velocity of the attachment point, including spin.
                        rope.v[i] = v3(body.linvel()) + v3(body.angvel()).cross(offset);
                        inverse[i] = inverse_mass;
                        if inverse_mass > 0. {
                            let k = point_inverse_mass(body, offset);
                            let towards = if i + 1 < n {
                                rope.x[i + 1]
                            } else {
                                rope.x[i - 1]
                            };
                            let d = (towards - rope.x[i]).normalize_or_zero();
                            if d != Vec3::ZERO {
                                inverse[i] = d.dot(k * d).max(inverse_mass);
                            }
                            point_mass.push(k);
                            body_state.push((i, handle, offset, rope.v[i], body.gravity_scale()));
                        } else {
                            // Kinematic holder: it moves towards its next pose during the tick.
                            let next = v3(&body.next_position().translation.vector) + offset;
                            rope.v[i] = (next - rope.x[i]) / dt;
                        }
                    }
                }
            }
            let damping = (1. - t.damping * h).max(0.);
            let earthwork = &self.earthwork;
            let medium_density = |p: Vec3| {
                document
                    .media
                    .iter()
                    .find(|m| inside(m, p))
                    .map(|m| (m.density, m.drag_coefficient, Vec3::from(m.flow)))
                    .or_else(|| {
                        earthwork
                            .water_medium(p, 0.)
                            .map(|m| (m.density, m.drag_coefficient, Vec3::from(m.flow)))
                    })
            };
            // Buoyancy uses the material volume, independent of the drawn radius.
            let particle_volume = particle_mass / t.material_density;
            let mut max_tension = 0f32;
            for _ in 0..substeps {
                for i in 0..n {
                    rope.prev[i] = rope.x[i];
                    if inverse[i] == 0. {
                        rope.x[i] += rope.v[i] * h;
                        continue;
                    }
                    if let Some(s) = body_state.iter().find(|s| s.0 == i) {
                        rope.v[i] = (rope.v[i] + GRAVITY * s.4 * h) * damping;
                    } else if let Some((density, drag, flow)) = medium_density(rope.x[i]) {
                        let buoyant = GRAVITY * (1. - density * particle_volume / particle_mass);
                        let relative = rope.v[i] + buoyant * h - flow;
                        // Implicit quadratic drag: stable for very light segments.
                        let k = 0.5 * drag * density * 2. * t.radius * rest / particle_mass;
                        rope.v[i] = (flow + relative / (1. + k * relative.length() * h)) * damping;
                    } else {
                        rope.v[i] = (rope.v[i] + GRAVITY * h) * damping;
                    }
                    rope.x[i] += rope.v[i] * h;
                }
                let alpha = t.stretch_compliance / (h * h);
                for _ in 0..ROPE_ITERATIONS {
                    for j in 0..n - 1 {
                        if rope.cut == Some(j) {
                            continue;
                        }
                        let (wa, wb) = (inverse[j], inverse[j + 1]);
                        let w = wa + wb;
                        if w == 0. {
                            continue;
                        }
                        let d = rope.x[j + 1] - rope.x[j];
                        let len = d.length();
                        if len < 1e-7 {
                            continue;
                        }
                        let c = len - rest;
                        // A rope resists stretching only.
                        if c <= 0. {
                            continue;
                        }
                        let lambda = -c / (w + alpha);
                        let dir = d / len;
                        rope.x[j] -= dir * lambda * wa;
                        rope.x[j + 1] += dir * lambda * wb;
                        max_tension = max_tension.max(-lambda / (h * h));
                    }
                    // Bending: particles two apart keep at least the distance
                    // of the largest allowed angle between their segments.
                    if let Some(limit) = t.bend_limit_degrees {
                        let span = 2. * rest * (limit.to_radians() * 0.5).cos();
                        let beta = t.bend_compliance / (h * h);
                        for j in 0..n.saturating_sub(2) {
                            if rope.cut.is_some_and(|c| c == j || c == j + 1) {
                                continue;
                            }
                            let (wa, wb) = (inverse[j], inverse[j + 2]);
                            let w = wa + wb;
                            let d = rope.x[j + 2] - rope.x[j];
                            let len = d.length();
                            if w == 0. || len < 1e-7 || len >= span {
                                continue;
                            }
                            let lambda = -(len - span) / (w + beta);
                            let dir = d / len;
                            rope.x[j] -= dir * lambda * wa;
                            rope.x[j + 2] += dir * lambda * wb;
                        }
                    }
                }
                for i in 0..n {
                    if inverse[i] > 0. {
                        rope.v[i] = (rope.x[i] - rope.prev[i]) / h;
                    }
                }
            }
            // World collision once per tick.
            if t.collides {
                let bound: Vec<RigidBodyHandle> = binds
                    .iter()
                    .filter_map(|(_, b)| match b {
                        Bind::Body { handle, .. } => Some(*handle),
                        _ => None,
                    })
                    .collect();
                // Rope particles skip what their bound bodies may not touch
                // (the hand that holds a chained weapon).
                let filter = &self.mechanics.contact_filter;
                let own: Vec<ColliderHandle> = bound
                    .iter()
                    .filter_map(|h| self.bodies.get(*h))
                    .flat_map(|b| b.colliders().iter().copied())
                    .collect();
                let predicate = |h: ColliderHandle, c: &Collider| {
                    c.parent().is_none_or(|p| !bound.contains(&p))
                        && !own.iter().any(|o| filter.excludes(*o, h))
                };
                let query = self.broad.as_query_pipeline(
                    self.narrow.query_dispatcher(),
                    &self.bodies,
                    &self.colliders,
                    QueryFilter::default()
                        .exclude_sensors()
                        .predicate(&predicate),
                );
                for i in 0..n {
                    if inverse[i] == 0. || body_state.iter().any(|s| s.0 == i) {
                        continue;
                    }
                    let p = point![rope.x[i].x, rope.x[i].y, rope.x[i].z];
                    if let Some((_, projection)) = query.project_point(&p, t.radius, false) {
                        let q =
                            Vec3::new(projection.point.x, projection.point.y, projection.point.z);
                        let delta = rope.x[i] - q;
                        let distance = delta.length();
                        if projection.is_inside || distance < t.radius {
                            let normal = if distance < 1e-6 {
                                Vec3::Y
                            } else if projection.is_inside {
                                -delta / distance
                            } else {
                                delta / distance
                            };
                            rope.x[i] = q + normal * t.radius;
                            let vn = rope.v[i].dot(normal);
                            if vn < 0. {
                                rope.v[i] -= normal * vn;
                            }
                            rope.v[i] *= 0.9;
                        }
                    }
                }
            }
            // Write bound body motion back; Rapier adds gravity again during its step.
            // The change is applied as an impulse at the attachment point, so an
            // off-centre pull also turns the body.
            // The impulse is the one that gives the attachment point exactly the
            // particle's velocity change, linear and angular together.
            for ((i, handle, offset, before, gravity_scale), k) in
                body_state.into_iter().zip(point_mass)
            {
                let body = &mut self.bodies[handle];
                let change = rope.v[i] - before - GRAVITY * gravity_scale * dt;
                let point = v3(body.translation()) + offset;
                let impulse = if k.determinant().abs() > 1e-12 {
                    k.inverse() * change
                } else {
                    change * body.mass()
                };
                body.apply_impulse_at_point(na(impulse), point![point.x, point.y, point.z], true);
            }
            rope.tension = max_tension;
            if let Some(threshold) = t.tension_event {
                if !rope.above && max_tension > threshold {
                    rope.above = true;
                    events.push((
                        EventKind::RopeTension,
                        rope.id.clone(),
                        rope.template,
                        rope.x[n - 1],
                        max_tension,
                    ));
                } else if rope.above && max_tension < threshold * 0.9 {
                    rope.above = false;
                }
            }
            if rope.cut.is_none()
                && let Some(limit) = t.break_tension
                && max_tension > limit
            {
                // Break at the most stretched segment.
                let j = (0..n - 1)
                    .max_by(|&a, &b| {
                        rope.x[a + 1]
                            .distance(rope.x[a])
                            .total_cmp(&rope.x[b + 1].distance(rope.x[b]))
                    })
                    .unwrap_or(0);
                rope.cut = Some(j);
                events.push((
                    EventKind::RopeBroke,
                    rope.id.clone(),
                    rope.template,
                    rope.x[j],
                    max_tension,
                ));
            }
        }
        self.mechanics.ropes = ropes;
        for (kind, id, template, position, value) in events {
            let tags = document.rope_templates[template].tags.clone();
            self.mechanics
                .push(tick, kind, &id, &tags, None, position, value);
        }
    }

    /// After the Rapier step; `self.tick` already names the finished tick.
    pub(crate) fn mechanics_after_step(&mut self) {
        if !self.mechanics.is_active() {
            return;
        }
        let document = self.mechanics.document.clone();
        let tick = self.tick;
        let dt = FIXED_DT;
        let mut events: Vec<BodyEvent> = Vec::new();
        // Surface normal and travel direction of impact events, by event index.
        let mut geometry: Vec<(usize, Vec3, Vec3)> = Vec::new();
        let mut explosions: Vec<(Vec3, m::Explosion)> = Vec::new();
        for i in 0..self.mechanics.bodies.len() {
            if self.mechanics.bodies[i].remove {
                continue;
            }
            let template = self.mechanics.bodies[i].template;
            let t = &document.body_templates[template];
            self.mechanics.bodies[i].age += 1;
            let (position, velocity) = match self.mechanics.bodies[i].handle {
                Some(h) => (
                    v3(self.bodies[h].translation()),
                    v3(self.bodies[h].linvel()),
                ),
                None => {
                    // Point body: analytic ballistic step with a swept ray.
                    let b = &self.mechanics.bodies[i];
                    if b.resting {
                        (b.position, Vec3::ZERO)
                    } else {
                        let id = b.id.clone();
                        let mut velocity = b.velocity;
                        let mut returning = false;
                        if let Some(mut f) = self.mechanics.flights.get(&id).cloned() {
                            let goal = f.goal(self);
                            velocity = f.steer(b.age, b.position, b.velocity, goal);
                            returning = f.returning;
                            self.mechanics.flights.insert(id.clone(), f);
                        }
                        let skip = self.flight_ignored(&id);
                        let b = &self.mechanics.bodies[i];
                        let water = self.earthwork.water_medium(b.position, 0.);
                        let medium = document
                            .media
                            .iter()
                            .find(|m| inside(m, b.position))
                            .or(water.as_ref());
                        let (density, drag, flow) = medium.map_or(
                            (document.air_density, t.drag_coefficient, Vec3::ZERO),
                            |m| {
                                (
                                    m.density,
                                    m.drag_coefficient.max(t.drag_coefficient),
                                    Vec3::from(m.flow),
                                )
                            },
                        );
                        let relative = velocity - flow;
                        let mut a = if returning {
                            Vec3::ZERO
                        } else {
                            GRAVITY * t.gravity_scale
                        };
                        if drag > 0. && !returning {
                            a -= 0.5 * drag * density * t.shape.area() / t.mass_kg
                                * relative.length()
                                * relative;
                        }
                        let mut v = velocity + a * dt;
                        if (v - flow).dot(relative) < 0. {
                            v = flow;
                        }
                        let delta = (velocity + v) * 0.5 * dt;
                        let start = b.position;
                        let distance = delta.length();
                        let mut end_position = start + delta;
                        if distance > 1e-6 {
                            let ignore = b.ignore;
                            let predicate = |_: ColliderHandle, c: &Collider| {
                                ignore.is_none_or(|h| c.parent() != Some(h))
                                    && !c.parent().is_some_and(|p| skip.contains(&p))
                            };
                            let query = self.broad.as_query_pipeline(
                                self.narrow.query_dispatcher(),
                                &self.bodies,
                                &self.colliders,
                                QueryFilter::default()
                                    .exclude_sensors()
                                    .predicate(&predicate),
                            );
                            let ray =
                                Ray::new(point![start.x, start.y, start.z], na(delta / distance));
                            if let Some((collider, hit)) =
                                query.cast_ray_and_get_normal(&ray, distance, true)
                            {
                                end_position = start + delta / distance * hit.time_of_impact;
                                let other = self.collider_label(collider, &document);
                                if let Some(parent) = self.colliders[collider].parent()
                                    && self.bodies[parent].is_dynamic()
                                {
                                    self.bodies[parent].apply_impulse_at_point(
                                        na(v * t.mass_kg),
                                        point![end_position.x, end_position.y, end_position.z],
                                        true,
                                    );
                                }
                                let entity = other.0.clone();
                                let entity = self
                                    .scene
                                    .entities
                                    .iter()
                                    .any(|e| e.id == entity)
                                    .then_some(entity);
                                let normal = v3(&hit.normal);
                                let outcome =
                                    self.mechanics.flights.get_mut(&id).map(|f| {
                                        f.impact(entity.as_deref(), end_position, normal, v)
                                    });
                                events.push((
                                    EventKind::Impact,
                                    i,
                                    Some(other),
                                    end_position,
                                    v.length(),
                                ));
                                geometry.push((
                                    events.len() - 1,
                                    normal.normalize_or_zero(),
                                    v.normalize_or_zero(),
                                ));
                                match outcome {
                                    Some(flight::Outcome::Continue(at, nv)) => {
                                        end_position = at;
                                        v = nv;
                                    }
                                    _ => {
                                        v = Vec3::ZERO;
                                        if t.remove_on_impact {
                                            self.mechanics.bodies[i].remove = true;
                                        }
                                    }
                                }
                            }
                        }
                        if self.flight_arrived(&id, end_position) {
                            self.mechanics.bodies[i].remove = true;
                        }
                        let b = &mut self.mechanics.bodies[i];
                        b.position = end_position;
                        b.velocity = v;
                        (end_position, v)
                    }
                }
            };
            // Impacts of rigid bodies: velocity change beyond gravity with an active contact.
            if let (Some(h), Some(c)) = (
                self.mechanics.bodies[i].handle,
                self.mechanics.bodies[i].collider,
            ) && self.mechanics.bodies[i].stuck.is_none()
            {
                let expected =
                    self.mechanics.bodies[i].last_velocity + GRAVITY * t.gravity_scale * dt;
                let change = (velocity - expected).length();
                if change > t.impact_event_speed {
                    let contact = self
                        .narrow
                        .contact_pairs_with(c)
                        .find(|p| p.has_any_active_contact);
                    if let Some(pair) = contact {
                        let other_collider = if pair.collider1 == c {
                            pair.collider2
                        } else {
                            pair.collider1
                        };
                        let other = self.collider_label(other_collider, &document);
                        events.push((EventKind::Impact, i, Some(other), position, change));
                        // Rapier's manifold normal points from collider1 to collider2.
                        if let Some(m) = pair.manifolds.first() {
                            let n = v3(&m.data.normal);
                            let n = if pair.collider1 == c { -n } else { n };
                            geometry.push((
                                events.len() - 1,
                                n.normalize_or_zero(),
                                expected.normalize_or_zero(),
                            ));
                        }
                        if t.stick_on_impact {
                            let stuck = match self.colliders[other_collider].parent() {
                                Some(p) if !self.bodies[p].is_fixed() => {
                                    let target = &self.bodies[p];
                                    let world = na(position - v3(target.translation()));
                                    Stuck::Body {
                                        handle: p,
                                        offset: v3(&target
                                            .rotation()
                                            .inverse_transform_vector(&world)),
                                    }
                                }
                                _ => Stuck::Fixed,
                            };
                            self.mechanics.bodies[i].stuck = Some(stuck);
                            let body = &mut self.bodies[h];
                            body.set_body_type(
                                if matches!(stuck, Stuck::Fixed) {
                                    RigidBodyType::Fixed
                                } else {
                                    RigidBodyType::KinematicPositionBased
                                },
                                true,
                            );
                            body.set_linvel(vector![0., 0., 0.], true);
                            body.set_angvel(vector![0., 0., 0.], true);
                            // Removed, not disabled: a lingering contact with the
                            // target would let the follower drive it.
                            self.colliders
                                .remove(c, &mut self.islands, &mut self.bodies, true);
                            self.mechanics.bodies[i].collider = None;
                            events.push((
                                EventKind::Stuck,
                                i,
                                Some(self.collider_label(other_collider, &document)),
                                position,
                                0.,
                            ));
                        }
                        if t.remove_on_impact {
                            self.mechanics.bodies[i].remove = true;
                        }
                    }
                }
                self.mechanics.bodies[i].last_velocity = velocity;
            }
            // Media enter/leave.
            let before = self.mechanics.bodies[i].media;
            let mut mask = 0u32;
            for (k, medium) in document.media.iter().enumerate() {
                let margin = if before & (1 << k) != 0 {
                    MEDIUM_HYSTERESIS_M
                } else {
                    0.
                };
                if inside_by(medium, position, margin) {
                    mask |= 1 << k;
                }
            }
            for (k, medium) in document.media.iter().enumerate() {
                let bit = 1 << k;
                if mask & bit != before & bit {
                    events.push((
                        if mask & bit != 0 {
                            EventKind::EnteredMedium
                        } else {
                            EventKind::LeftMedium
                        },
                        i,
                        Some((medium.id.clone(), medium.tags.clone())),
                        position,
                        velocity.length(),
                    ));
                }
            }
            // Earthwork water, reported as one more medium.
            let was = self.mechanics.bodies[i].water;
            // In once its lower half is wet; a floating body bobs inside.
            let reach = t.half_extents()[1];
            let margin = reach + if was { MEDIUM_HYSTERESIS_M } else { 0. };
            let now = self.earthwork.water_medium(position, margin).is_some();
            if now != was
                && let Some(w) = self.earthwork.document.water.as_ref()
            {
                events.push((
                    if now {
                        EventKind::EnteredMedium
                    } else {
                        EventKind::LeftMedium
                    },
                    i,
                    Some((w.medium.id.clone(), w.medium.tags.clone())),
                    position,
                    velocity.length(),
                ));
            }
            let b = &mut self.mechanics.bodies[i];
            b.media = mask;
            b.water = now;
            // Rest, fuse, lifetime.
            if velocity.length() < t.rest_speed && !b.resting && b.age > 1 && !b.remove {
                b.resting = true;
                events.push((EventKind::CameToRest, i, None, position, 0.));
            } else if velocity.length() > 2. * t.rest_speed && b.handle.is_some() {
                // Hysteresis: bobbing around the threshold is not a new rest.
                b.resting = false;
            }
            if let Some(fuse) = t.fuse_ticks
                && !b.fuse_fired
                && b.age >= fuse
            {
                b.fuse_fired = true;
                events.push((EventKind::Fuse, i, None, position, 0.));
                if let Some(e) = t.explosion {
                    explosions.push((position, e));
                }
                if t.remove_on_fuse {
                    b.remove = true;
                }
            }
            if t.lifetime_ticks.is_some_and(|l| b.age >= l) && !b.remove {
                b.remove = true;
                events.push((EventKind::Expired, i, None, position, 0.));
            }
        }
        for (center, e) in explosions {
            if let Some(world) = self.granular.world.as_mut() {
                world.explode(center, e.radius, e.impulse);
            }
            for (_, body) in self.bodies.iter_mut() {
                if !body.is_dynamic() {
                    continue;
                }
                let d = v3(body.translation()) - center;
                let distance = d.length();
                if distance < e.radius {
                    let dir = if distance > 1e-4 {
                        d / distance
                    } else {
                        Vec3::Y
                    };
                    body.apply_impulse(na(dir * e.impulse * (1. - distance / e.radius)), true);
                }
            }
        }
        for (index, (kind, i, other, position, value)) in events.into_iter().enumerate() {
            let b = &self.mechanics.bodies[i];
            let tags = document.body_templates[b.template].tags.clone();
            let id = b.id.clone();
            let instigator = b.instigator.clone();
            let mass = document.body_templates[b.template].mass_kg;
            self.mechanics.push(
                tick,
                kind,
                &id,
                &tags,
                other.as_ref().map(|(o, t)| (o.as_str(), t.as_slice())),
                position,
                value,
            );
            let shape = geometry.iter().find(|g| g.0 == index);
            if let Some(e) = self.mechanics.events.back_mut() {
                e.instigator = instigator;
                e.mass = mass;
                if let Some(&(_, n, d)) = shape {
                    e.normal = (n != Vec3::ZERO).then(|| n.to_array());
                    e.incoming = (d != Vec3::ZERO).then(|| d.to_array());
                }
            }
        }
        self.links_after_step(tick);
        self.remove_mechanics(tick);
        self.structure_after_step(tick);
    }

    fn collider_label(
        &self,
        collider: ColliderHandle,
        document: &m::Document,
    ) -> (String, Vec<String>) {
        if let Some(b) = self
            .mechanics
            .bodies
            .iter()
            .find(|b| b.collider == Some(collider))
        {
            return (
                b.id.clone(),
                document.body_templates[b.template].tags.clone(),
            );
        }
        match self.names.get(&collider) {
            Some(&slot) => (self.contact_names[slot].clone(), vec![]),
            None => ("world".into(), vec![]),
        }
    }

    fn remove_mechanics(&mut self, tick: u64) {
        let document = self.mechanics.document.clone();
        let removed: Vec<String> = self
            .mechanics
            .bodies
            .iter()
            .filter(|b| b.remove)
            .map(|b| b.id.clone())
            .collect();
        let gone: Vec<(String, Vec<String>, Vec3)> = self
            .mechanics
            .bodies
            .iter()
            .filter(|b| b.remove)
            .map(|b| {
                (
                    b.id.clone(),
                    document.body_templates[b.template].tags.clone(),
                    b.handle
                        .and_then(|h| self.bodies.get(h))
                        .map_or(b.position, |body| v3(body.translation())),
                )
            })
            .collect();
        for b in self.mechanics.bodies.iter().filter(|b| b.remove) {
            if let Some(h) = b.handle {
                self.bodies.remove(
                    h,
                    &mut self.islands,
                    &mut self.colliders,
                    &mut self.impulse,
                    &mut self.multibody,
                    true,
                );
            }
        }
        self.mechanics.bodies.retain(|b| !b.remove);
        self.mechanics.flights.retain(|id, _| !removed.contains(id));
        for r in &mut self.mechanics.ropes {
            for e in [&mut r.start, &mut r.end] {
                if matches!(e, End::Body(id, _) if removed.contains(id)) {
                    *e = End::Free;
                }
            }
            r.attachments.retain(|(b, _, _)| !removed.contains(b));
        }
        let ropes: Vec<(String, Vec<String>, Vec3)> = self
            .mechanics
            .ropes
            .iter()
            .filter(|r| r.remove)
            .map(|r| {
                (
                    r.id.clone(),
                    document.rope_templates[r.template].tags.clone(),
                    r.x[0],
                )
            })
            .collect();
        self.mechanics.ropes.retain(|r| !r.remove);
        for (id, tags, position) in gone.into_iter().chain(ropes) {
            self.mechanics
                .push(tick, EventKind::Removed, &id, &tags, None, position, 0.);
        }
        self.links_removed(tick, &removed);
    }

    /// Rigid mechanics bodies drawn as meshes that turn with them: one asset
    /// per body template, built to its shape.
    pub(crate) fn mechanics_meshes(
        &self,
        base: &crate::meshes::Document,
    ) -> Option<crate::meshes::Document> {
        if !self.mechanics.is_active()
            || !self
                .mechanics
                .bodies
                .iter()
                .any(|b| !b.remove && b.handle.is_some())
        {
            return None;
        }
        let document = &self.mechanics.document;
        let mut out = base.clone();
        let asset = |t: usize| format!("mechanics/{t}");
        for (t, template) in document.body_templates.iter().enumerate() {
            if !template.visuals.is_empty() {
                continue;
            }
            let (geometry, shading) = template_geometry(template);
            out.assets.push(crate::meshes::Asset {
                id: asset(t),
                geometry: Arc::new(geometry),
                shading,
                material: Default::default(),
                rig: None,
                clips: vec![],
            });
        }
        for b in self.mechanics.bodies.iter().filter(|b| !b.remove) {
            let Some(body) = b.handle.and_then(|h| self.bodies.get(h)) else {
                continue;
            };
            let r = body.rotation();
            let template = &document.body_templates[b.template];
            let mut push = |id, asset, color| out.instances.push(crate::meshes::Instance {
                id,
                asset,
                position: v3(body.translation()).to_array(),
                rotation: [r.i, r.j, r.k, r.w],
                scale: 1.,
                color,
                playback: None,
                attachment: None,
            });
            if template.visuals.is_empty() {
                push(format!("mechanics:{}", b.id), asset(b.template), template.color);
            } else {
                for (i, part) in template.visuals.iter().enumerate() {
                    push(format!("mechanics/{i}:{}", b.id), part.asset.clone(), part.color);
                }
            }
        }
        Some(out)
    }

    pub(crate) fn mechanics_boxes(&self, out: &mut Vec<crate::render::RenderBox>) {
        if !self.mechanics.is_active() {
            return;
        }
        let document = &self.mechanics.document;
        let geometry = crate::geometry::Geometry::default();
        for medium in &document.media {
            if !medium.visible {
                continue;
            }
            out.push(crate::render::RenderBox {
                geometry,
                position: [
                    (medium.min[0] + medium.max[0]) * 0.5,
                    medium.max[1] - 0.01,
                    (medium.min[2] + medium.max[2]) * 0.5,
                ],
                size: [
                    medium.max[0] - medium.min[0],
                    0.02,
                    medium.max[2] - medium.min[2],
                ],
                color: medium.color,
            });
        }
        for b in &self.mechanics.bodies {
            let t = &document.body_templates[b.template];
            if b.handle.is_some() {
                // Rigid bodies are drawn as meshes that turn with them.
                continue;
            }
            // Boxes have no rotation in the renderer: an elongated rigid box is drawn
            // as cubes along its turned long axis (sticks, rods, blades).
            if let (Some(h), m::Shape::Box { half_extents }) = (b.handle, t.shape) {
                let half = Vec3::from(half_extents);
                let long = half.max_element();
                let thin = half.min_element().max(0.005);
                if long > 2.5 * thin {
                    let body = &self.bodies[h];
                    let axis = if half.x == long {
                        Vec3::X
                    } else if half.y == long {
                        Vec3::Y
                    } else {
                        Vec3::Z
                    };
                    let world = v3(&(body.rotation() * na(axis)));
                    let center = v3(body.translation());
                    let side = (half.x + half.y + half.z - long).max(0.01);
                    let count = ((2. * long / side.max(0.01)).ceil() as usize).clamp(2, 48);
                    for k in 0..count {
                        let f = (k as f32 + 0.5) / count as f32 * 2. - 1.;
                        out.push(crate::render::RenderBox {
                            geometry,
                            position: (center + world * long * f).to_array(),
                            size: [side; 3],
                            color: t.color,
                        });
                    }
                    continue;
                }
            }
            let (position, size) = match b.handle {
                Some(h) => (
                    v3(self.bodies[h].translation()),
                    Vec3::from(t.half_extents()) * 2.,
                ),
                None => (
                    b.position,
                    (Vec3::from(t.half_extents()) * 2.).max(Vec3::splat(0.05)),
                ),
            };
            out.push(crate::render::RenderBox {
                geometry,
                position: position.to_array(),
                size: size.to_array(),
                color: t.color,
            });
        }
        self.link_boxes(out);
        for r in &self.mechanics.ropes {
            let t = &document.rope_templates[r.template];
            let size = (t.radius * 2.).max(0.025);
            for j in 0..r.x.len() {
                out.push(crate::render::RenderBox {
                    geometry,
                    position: r.x[j].to_array(),
                    size: [size; 3],
                    color: t.color,
                });
                if j + 1 < r.x.len() && r.cut != Some(j) {
                    let gap = r.x[j].distance(r.x[j + 1]);
                    let beads = ((gap / (size * 1.5)) as usize).min(16);
                    for k in 1..beads {
                        out.push(crate::render::RenderBox {
                            geometry,
                            position: r.x[j].lerp(r.x[j + 1], k as f32 / beads as f32).to_array(),
                            size: [size; 3],
                            color: t.color,
                        });
                    }
                }
            }
        }
    }

    /// Rigid body handle of a mechanics body by ID.
    pub(crate) fn mechanics_body_handle(&self, id: &str) -> Option<RigidBodyHandle> {
        self.mechanics
            .bodies
            .iter()
            .find(|b| b.id == id && !b.remove)
            .and_then(|b| b.handle)
    }

    pub fn inspect_mechanics(&self) -> serde_json::Value {
        use serde_json::json;
        let document = &self.mechanics.document;
        let media = |mask: u32| -> Vec<&str> {
            document
                .media
                .iter()
                .enumerate()
                .filter(|(k, _)| mask & (1 << k) != 0)
                .map(|(_, m)| m.id.as_str())
                .collect()
        };
        let bodies: Vec<_> = self
            .mechanics
            .bodies
            .iter()
            .map(|b| {
                let t = &document.body_templates[b.template];
                let (p, v) = match b.handle {
                    Some(h) => (v3(self.bodies[h].translation()), v3(self.bodies[h].linvel())),
                    None => (b.position, b.velocity),
                };
                json!({"id":b.id,"template":t.id,"tags":t.tags,"representation":t.representation,
                    "position":p.to_array(),"velocity":v.to_array(),"speed":v.length(),"age_ticks":b.age,
                    "media":media(b.media),"resting":b.resting,"stuck":b.stuck.is_some(),"fuse_fired":b.fuse_fired})
            })
            .collect();
        let end_label = |e: &End| match e {
            End::Fixed(p) => json!({"kind":"point","position":p.to_array()}),
            End::Entity { id, .. } => json!({"kind":"entity","id":id}),
            End::Body(id, _) => json!({"kind":"body","id":id}),
            End::Free => json!({"kind":"free"}),
        };
        let ropes: Vec<_> = self
            .mechanics
            .ropes
            .iter()
            .map(|r| {
                let t = &document.rope_templates[r.template];
                let span: f32 = r.x.windows(2).map(|w| w[0].distance(w[1])).sum();
                json!({"id":r.id,"template":t.id,"tags":t.tags,"length":r.length,"actual_length":span,
                    "reel_speed":r.reel,"tension_n":r.tension,"broken":r.cut.is_some(),
                    "start":end_label(&r.start),"end":end_label(&r.end),
                    "attachments":r.attachments.iter().map(|(b,i,slide)|json!({"body":b,"particle":i,"slide":slide})).collect::<Vec<_>>(),
                    "points":r.x.iter().map(|p|p.to_array()).collect::<Vec<_>>()})
            })
            .collect();
        json!({"active":self.mechanics.is_active(),"tick":self.tick,"bodies":bodies,"ropes":ropes,
            "media":document.media.iter().map(|m|json!({"id":m.id,"tags":m.tags})).collect::<Vec<_>>(),
            "pending_actions":self.mechanics.pending.len(),"last_event":self.mechanics.sequence,
            "retained_events":self.mechanics.events.len(),"dropped_events":self.mechanics.dropped,
            "links":self.inspect_links(),"instances":self.mechanics.instances.iter().map(|i|json!({"id":i.id,"assembly":document.assemblies[i.assembly].id,"bodies":i.bodies})).collect::<Vec<_>>(),
            "excluded_contact_pairs":self.mechanics.contact_filter.len(),"carried":self.mechanics.carried.iter().map(|c|json!({"entity":c.entity,"instigator":c.instigator})).collect::<Vec<_>>(),
            "structure":self.inspect_structure()})
    }
}

/// Velocity change of a body point per unit impulse there:
/// K = M⁻¹ + [r]ₓᵀ I⁻¹ [r]ₓ, with `r` from the centre of mass.
fn point_inverse_mass(body: &RigidBody, offset: Vec3) -> glam::Mat3 {
    let props = body.mass_properties();
    let m = props.effective_inv_mass;
    let i = props.effective_world_inv_inertia;
    let inertia = glam::Mat3::from_cols(
        Vec3::new(i.m11, i.m12, i.m13),
        Vec3::new(i.m12, i.m22, i.m23),
        Vec3::new(i.m13, i.m23, i.m33),
    );
    // Attachment relative to the centre of mass, which may sit off the origin.
    let r = v3(body.translation()) + offset - v3(&props.world_com.coords);
    let skew = glam::Mat3::from_cols(
        Vec3::new(0., r.z, -r.y),
        Vec3::new(-r.z, 0., r.x),
        Vec3::new(r.y, -r.x, 0.),
    );
    glam::Mat3::from_diagonal(Vec3::new(m.x, m.y, m.z)) + skew.transpose() * inertia * skew
}

/// Triangles of a body shape in its own frame (cylinders about Y).
/// Rapier shape of one mechanics shape.
fn shared_shape(shape: m::Shape) -> SharedShape {
    match shape {
        m::Shape::Sphere { radius } => SharedShape::ball(radius),
        m::Shape::Box { half_extents: h } => SharedShape::cuboid(h[0], h[1], h[2]),
        m::Shape::Cylinder {
            radius,
            half_height,
        } => SharedShape::cylinder(half_height, radius),
    }
}

/// Mesh of a body template: its shape and parts in the body's frame.
fn template_geometry(t: &m::BodyTemplate) -> (crate::meshes::Geometry, crate::meshes::Shading) {
    let (mut geometry, shading) = shape_geometry(t.shape);
    for p in &t.parts {
        // Drawn with the main shape's shading.
        let (g, _) = shape_geometry(p.shape);
        let (r, o) = (p.rotation(), Vec3::from(p.offset));
        let base = geometry.positions.len() as u32;
        geometry
            .positions
            .extend(g.positions.iter().map(|&v| (r * Vec3::from(v) + o).to_array()));
        geometry
            .triangles
            .extend(g.triangles.iter().map(|t| t.map(|i| i + base)));
    }
    (geometry, shading)
}

fn shape_geometry(shape: m::Shape) -> (crate::meshes::Geometry, crate::meshes::Shading) {
    use std::f32::consts::TAU;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let shading = match shape {
        m::Shape::Box { half_extents: h } => {
            // Four corners per face so each face keeps its own normal.
            let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
                ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]),
                ([-1., 0., 0.], [0., 0., 1.], [0., 1., 0.]),
                ([0., 1., 0.], [0., 0., 1.], [1., 0., 0.]),
                ([0., -1., 0.], [1., 0., 0.], [0., 0., 1.]),
                ([0., 0., 1.], [1., 0., 0.], [0., 1., 0.]),
                ([0., 0., -1.], [0., 1., 0.], [1., 0., 0.]),
            ];
            for (n, u, v) in faces {
                let base = positions.len() as u32;
                for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                    positions.push(std::array::from_fn(|i| (n[i] + u[i] * a + v[i] * b) * h[i]));
                }
                triangles.push([base, base + 1, base + 2]);
                triangles.push([base, base + 2, base + 3]);
            }
            crate::meshes::Shading::Flat
        }
        m::Shape::Cylinder {
            radius,
            half_height,
        } => {
            const SIDES: u32 = 24;
            let ring = |y: f32| {
                (0..SIDES).map(move |k| {
                    let a = k as f32 / SIDES as f32 * TAU;
                    [radius * a.cos(), y, radius * a.sin()]
                })
            };
            // Caps (own vertices), then the side.
            for (y, up) in [(half_height, true), (-half_height, false)] {
                let centre = positions.len() as u32;
                positions.push([0., y, 0.]);
                positions.extend(ring(y));
                for k in 0..SIDES {
                    let (a, b) = (centre + 1 + k, centre + 1 + (k + 1) % SIDES);
                    triangles.push(if up { [centre, b, a] } else { [centre, a, b] });
                }
            }
            for k in 0..SIDES {
                let base = positions.len() as u32;
                let a = k as f32 / SIDES as f32 * TAU;
                let b = (k + 1) as f32 / SIDES as f32 * TAU;
                for (angle, y) in [(a, -half_height), (b, -half_height), (b, half_height), (a, half_height)] {
                    positions.push([radius * angle.cos(), y, radius * angle.sin()]);
                }
                triangles.push([base, base + 2, base + 1]);
                triangles.push([base, base + 3, base + 2]);
            }
            crate::meshes::Shading::Flat
        }
        m::Shape::Sphere { radius } => {
            const RINGS: u32 = 8;
            const SEGMENTS: u32 = 16;
            // The poles are single vertices. A full ring at either pole
            // produces zero-area faces when the projection cache validates it.
            positions.push([0., radius, 0.]);
            for r in 1..RINGS {
                let phi = r as f32 / RINGS as f32 * std::f32::consts::PI;
                for s in 0..SEGMENTS {
                    let theta = s as f32 / SEGMENTS as f32 * TAU;
                    positions.push([
                        radius * phi.sin() * theta.cos(),
                        radius * phi.cos(),
                        radius * phi.sin() * theta.sin(),
                    ]);
                }
            }
            let bottom = positions.len() as u32;
            positions.push([0., -radius, 0.]);
            let last = bottom - SEGMENTS;
            for s in 0..SEGMENTS {
                let next = (s + 1) % SEGMENTS;
                triangles.push([0, 1 + next, 1 + s]);
                triangles.push([last + s, last + next, bottom]);
            }
            for r in 0..RINGS - 2 {
                for s in 0..SEGMENTS {
                    let a = 1 + r * SEGMENTS + s;
                    let b = 1 + r * SEGMENTS + (s + 1) % SEGMENTS;
                    let (c, d) = (a + SEGMENTS, b + SEGMENTS);
                    triangles.push([a, b, d]);
                    triangles.push([a, d, c]);
                }
            }
            crate::meshes::Shading::Smooth
        }
    };
    (
        crate::meshes::Geometry {
            positions,
            triangles,
            material_coordinates: None,
            material_edge: None,
        },
        shading,
    )
}
