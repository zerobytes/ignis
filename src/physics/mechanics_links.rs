//! Runtime of `crate::mechanics::links`: links between anchors, assembly
//! instances, grabs and the attributes that links pass on.
//!
//! The solver of a link follows its parameters: a flexible link (`segments >= 2`)
//! is an XPBD rope with the link's ID; any other link is one Rapier impulse
//! joint whose locked axes, limits and motors come from the template.
use super::*;
use crate::influence::HolderRef;
use crate::mechanics::{Angular, Attachment, Flow, GrabSpec, LinkTemplate, links::euler};

/// Velocity change (m/s) beyond gravity that counts as an impact of a held entity.
const CARRIED_IMPACT_SPEED: f32 = 1.5;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Link {
    pub id: String,
    pub template: usize,
    pub start: End,
    pub end: End,
    /// Joint links; flexible links live in the rope with the same ID.
    pub(super) joint: Option<ImpulseJointHandle>,
    /// Fixed bodies created for world-point anchors of joints.
    pub(super) pins: Vec<RigidBodyHandle>,
    pub length: f32,
    pub reel: f32,
    /// Motor drive: target position (degrees or metres) and velocity (per
    /// second); none leaves the joint free.
    #[serde(default)]
    pub drive: Option<(Option<f32>, Option<f32>)>,
    /// Position the motor is holding now: moves towards the drive's position
    /// at its velocity, when both are given.
    #[serde(default)]
    pub commanded: Option<f32>,
    /// Force on the link at the last tick, N.
    pub force: f32,
    above: bool,
    /// Entity that holds through this link (grab).
    pub holder: Option<String>,
    pub broken: bool,
    pub remove: bool,
}

impl Link {
    pub(crate) fn pins(&self) -> Vec<RigidBodyHandle> {
        self.pins.clone()
    }
}

/// Propagation walk: node, factor so far, attributes still flowing, path.
type Walk = (HolderRef, f64, Option<Vec<String>>, Vec<HolderRef>);

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Instance {
    pub id: String,
    pub assembly: usize,
    pub bodies: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Carried {
    pub entity: String,
    pub handle: RigidBodyHandle,
    pub last_velocity: Vec3,
    pub instigator: Option<String>,
}

/// The runtime document: link templates also appear as rope templates
/// (`link:{id}`) so flexible links reuse the rope solver unchanged.
pub(super) fn runtime_document(d: &Arc<m::Document>) -> (Arc<m::Document>, usize) {
    let base = d.rope_templates.len();
    if d.link_templates.is_empty() {
        return (d.clone(), base);
    }
    let mut doc = (**d).clone();
    for t in &d.link_templates {
        let mut r = t.rope();
        r.id = format!("link:{}", t.id);
        r.particles = r.particles.max(2);
        doc.rope_templates.push(r);
    }
    (Arc::new(doc), base)
}

impl Runtime {
    pub fn link_index(&self, id: &str) -> Option<usize> {
        self.links.iter().position(|l| l.id == id && !l.remove)
    }
}

pub(super) fn end_name(e: &End) -> Option<&str> {
    match e {
        End::Entity { id, .. } | End::Body(id, _) => Some(id),
        _ => None,
    }
}

fn limit(
    b: GenericJointBuilder,
    locked: &mut JointAxesMask,
    a: Angular,
    axes: &[(JointAxis, JointAxesMask)],
) -> GenericJointBuilder {
    let mut b = b;
    for &(axis, mask) in axes {
        match a {
            Angular::Free => {}
            Angular::Locked => *locked |= mask,
            Angular::Limit {
                min_degrees,
                max_degrees,
            } => b = b.limits(axis, [min_degrees.to_radians(), max_degrees.to_radians()]),
        }
    }
    b
}

/// One Rapier joint from the link parameters. The joint frame's X axis is the
/// hinge or slider axis, or the direction between the anchors; both frames are
/// the same world frame at creation, so a weld keeps the pose it was made in.
pub(super) fn joint_data(
    t: &LinkTemplate,
    length: f32,
    a1: Vec3,
    a2: Vec3,
    q1: glam::Quat,
    q2: glam::Quat,
) -> GenericJoint {
    let frame = |a: Vec3, q: glam::Quat| {
        Isometry::from_parts(
            Translation::new(a.x, a.y, a.z),
            rapier3d::na::UnitQuaternion::new_normalize(rapier3d::na::Quaternion::new(
                q.w, q.x, q.y, q.z,
            )),
        )
    };
    let mut locked = JointAxesMask::empty();
    let mut b = GenericJointBuilder::new(JointAxesMask::empty())
        .local_frame1(frame(a1, q1))
        .local_frame2(frame(a2, q2))
        .contacts_enabled(false);
    let d = t.distance;
    let elastic = t.stretch_compliance > 0.;
    if t.slide_axis.is_some() {
        locked |= JointAxesMask::LIN_Y | JointAxesMask::LIN_Z;
        b = b.limits(JointAxis::LinX, [d.min, length.max(d.min)]);
        if let Some(s) = t.spring {
            b = b
                .motor_model(JointAxis::LinX, MotorModel::ForceBased)
                .motor_position(JointAxis::LinX, s.target, s.stiffness, s.damping);
        }
    } else if length <= 0. && d.max <= 0. {
        locked |= JointAxesMask::LIN_AXES;
    } else {
        b = b.coupled_axes(JointAxesMask::LIN_AXES);
        if elastic || (t.spring.is_some() && t.hinge_axis.is_none()) {
            let (k, c, target) = match t.spring {
                Some(s) if t.hinge_axis.is_none() => (s.stiffness, s.damping, s.target),
                _ => (
                    1. / t.stretch_compliance,
                    0.1 / t.stretch_compliance.sqrt(),
                    length,
                ),
            };
            b = b
                .motor_model(JointAxis::LinX, MotorModel::ForceBased)
                .motor_position(JointAxis::LinX, target, k, c);
        } else {
            b = b.limits(JointAxis::LinX, [d.min.min(length), length]);
        }
    }
    if t.hinge_axis.is_some() {
        locked |= JointAxesMask::ANG_Y | JointAxesMask::ANG_Z;
        b = limit(
            b,
            &mut locked,
            t.twist,
            &[(JointAxis::AngX, JointAxesMask::ANG_X)],
        );
        if let Some(s) = t.spring {
            b = b
                .motor_model(JointAxis::AngX, MotorModel::ForceBased)
                .motor_position(
                    JointAxis::AngX,
                    s.target.to_radians(),
                    s.stiffness,
                    s.damping,
                );
        }
    } else {
        b = limit(
            b,
            &mut locked,
            t.bend,
            &[
                (JointAxis::AngY, JointAxesMask::ANG_Y),
                (JointAxis::AngZ, JointAxesMask::ANG_Z),
            ],
        );
        b = limit(
            b,
            &mut locked,
            t.twist,
            &[(JointAxis::AngX, JointAxesMask::ANG_X)],
        );
    }
    b.locked_axes(locked).build()
}

impl Simulation {
    /// A document anchor as a runtime end; sockets become entity offsets.
    pub(super) fn resolve_end(&self, a: &Anchor) -> Option<End> {
        Some(match a {
            Anchor::Point { position } => End::Fixed(Vec3::from(*position)),
            Anchor::Entity { id, offset } => End::Entity {
                id: id.clone(),
                offset: Vec3::from(*offset),
            },
            Anchor::Body { id, offset } => End::Body(id.clone(), Vec3::from(*offset)),
            Anchor::Socket { entity, name } => {
                let s = self.mechanics.document.socket(entity, name)?;
                End::Entity {
                    id: entity.clone(),
                    offset: Vec3::from(s.offset),
                }
            }
            Anchor::Free => End::Free,
        })
    }
    /// An anchor inside an assembly: bodies name parts, points are relative.
    fn assembly_end(&self, a: &Anchor, instance: &str, origin: Vec3, rotation: glam::Quat) -> End {
        match a {
            Anchor::Body { id, offset } => {
                End::Body(format!("{instance}.{id}"), Vec3::from(*offset))
            }
            Anchor::Point { position } => End::Fixed(origin + rotation * Vec3::from(*position)),
            other => self.resolve_end(other).unwrap_or(End::Free),
        }
    }

    pub(super) fn insert_links(&mut self) {
        let doc = self.mechanics.document.clone();
        for i in &doc.instances {
            let a = doc
                .assemblies
                .iter()
                .position(|x| x.id == i.assembly)
                .expect("validated assembly");
            let _ = self.spawn_instance(
                &i.id,
                a,
                Vec3::from(i.position),
                euler(i.rotation),
                Vec3::ZERO,
            );
        }
        for l in &doc.links {
            let t = doc
                .link_templates
                .iter()
                .position(|x| x.id == l.template)
                .expect("validated link template");
            let start = self.resolve_end(&l.start).unwrap_or(End::Free);
            let end = self.resolve_end(&l.end).unwrap_or(End::Free);
            let _ = self.create_link(&l.id, t, start, end, l.length, &l.attachments, None);
        }
    }

    fn spawn_instance(
        &mut self,
        id: &str,
        assembly: usize,
        origin: Vec3,
        rotation: glam::Quat,
        velocity: Vec3,
    ) -> std::result::Result<(), String> {
        let doc = self.mechanics.document.clone();
        let a = &doc.assemblies[assembly];
        let mut bodies = Vec::with_capacity(a.parts.len());
        for p in &a.parts {
            let template = doc
                .body_templates
                .iter()
                .position(|t| t.id == p.template)
                .ok_or("unknown part template")?;
            let body = format!("{id}.{}", p.id);
            self.spawn_body_rotated(
                &body,
                template,
                origin + rotation * Vec3::from(p.offset),
                rotation * euler(p.rotation),
                velocity,
                None,
                p.fixed,
            );
            bodies.push(body);
        }
        self.mechanics.instances.push(Instance {
            id: id.to_owned(),
            assembly,
            bodies,
        });
        for l in &a.links {
            let start = self.assembly_end(&l.start, id, origin, rotation);
            let end = self.assembly_end(&l.end, id, origin, rotation);
            let attachments: Vec<Attachment> = l
                .attachments
                .iter()
                .map(|x| Attachment {
                    body: format!("{id}.{}", x.body),
                    ..x.clone()
                })
                .collect();
            let t = doc
                .link_templates
                .iter()
                .position(|x| x.id == l.template)
                .ok_or("unknown link template")?;
            self.create_link(
                &format!("{id}.{}", l.id),
                t,
                start,
                end,
                l.length,
                &attachments,
                None,
            )?;
        }
        Ok(())
    }

    /// Rigid handle and local offset of a joint end; world points get a fixed pin.
    fn joint_end(
        &mut self,
        e: &End,
    ) -> std::result::Result<(RigidBodyHandle, Vec3, Option<RigidBodyHandle>), String> {
        match e {
            End::Fixed(p) => {
                let h = self
                    .bodies
                    .insert(RigidBodyBuilder::fixed().translation(na(*p)));
                Ok((h, Vec3::ZERO, Some(h)))
            }
            End::Entity { id, offset } => self
                .handles
                .get(id)
                .map(|h| (*h, *offset, None))
                .ok_or_else(|| format!("{id} has no physical body")),
            End::Body(id, offset) => {
                let i = self
                    .mechanics
                    .body_index(id)
                    .ok_or_else(|| format!("unknown body {id}"))?;
                let h = self.mechanics.bodies[i]
                    .handle
                    .ok_or("point bodies cannot hold a joint")?;
                Ok((h, *offset, None))
            }
            End::Free => Err("joints need two bound anchors".into()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_link(
        &mut self,
        id: &str,
        template: usize,
        start: End,
        end: End,
        length: Option<f32>,
        attachments: &[Attachment],
        holder: Option<String>,
    ) -> std::result::Result<(), String> {
        let doc = self.mechanics.document.clone();
        let t = &doc.link_templates[template];
        let (joint, pins, length) = if t.flexible() {
            let ri = self.mechanics.link_ropes + template;
            let rt = &doc.rope_templates[ri];
            let distance = match (self.end_position(&start), self.end_position(&end)) {
                (Some(a), Some(b)) => a.distance(b),
                _ => 0.,
            };
            let payout = length
                .unwrap_or(rt.max_length)
                .clamp(rt.min_length, rt.max_length);
            let initial = if distance > 0. {
                distance.clamp(rt.min_length, payout)
            } else {
                payout
            };
            self.spawn_rope(
                id,
                ri,
                initial,
                payout,
                start.clone(),
                end.clone(),
                attachments,
            );
            (None, vec![], initial)
        } else {
            let (h1, l1, pin1) = self.joint_end(&start)?;
            let (h2, l2, pin2) = match self.joint_end(&end) {
                Ok(v) => v,
                Err(e) => {
                    if let Some(p) = pin1 {
                        self.remove_pin(p);
                    }
                    return Err(e);
                }
            };
            let pins: Vec<_> = pin1.into_iter().chain(pin2).collect();
            if h1 == h2 {
                for p in pins {
                    self.remove_pin(p);
                }
                return Err("a link needs two different bodies".into());
            }
            let (b1, b2) = (&self.bodies[h1], &self.bodies[h2]);
            let w1 = v3(b1.translation()) + v3(&(b1.rotation() * na(l1)));
            let w2 = v3(b2.translation()) + v3(&(b2.rotation() * na(l2)));
            let axis = match t.hinge_axis.or(t.slide_axis) {
                Some(a) => v3(&(b1.rotation() * na(Vec3::from(a)))).normalize(),
                None if w1.distance(w2) > 1e-4 => (w2 - w1).normalize(),
                None => v3(&(b1.rotation() * na(Vec3::X))),
            };
            let quat =
                |r: &rapier3d::na::UnitQuaternion<f32>| glam::Quat::from_xyzw(r.i, r.j, r.k, r.w);
            let (r1, r2) = (quat(b1.rotation()), quat(b2.rotation()));
            let x1 = r1.inverse() * axis;
            let q1 = glam::Quat::from_rotation_arc(Vec3::X, x1.normalize());
            let q2 = r2.inverse() * r1 * q1;
            let (low, high) = t
                .reel
                .map_or((t.distance.min, t.distance.max), |r| (r.min, r.max));
            let length = length
                .unwrap_or(t.distance.max)
                .clamp(low.min(t.distance.min), high.max(t.distance.max));
            let data = joint_data(t, length, l1, l2, q1, q2);
            let handle = self.impulse.insert(h1, h2, data, true);
            (Some(handle), pins, length)
        };
        self.mechanics.links.push(Link {
            id: id.to_owned(),
            template,
            start,
            end,
            joint,
            pins,
            length,
            reel: 0.,
            drive: None,
            commanded: None,
            force: 0.,
            above: false,
            holder,
            broken: false,
            remove: false,
        });
        Ok(())
    }

    fn remove_pin(&mut self, pin: RigidBodyHandle) {
        self.bodies.remove(
            pin,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulse,
            &mut self.multibody,
            true,
        );
    }

    /// Detach one link now: the joint or rope goes, the bodies stay.
    fn remove_link(&mut self, i: usize, tick: u64) {
        let l = &mut self.mechanics.links[i];
        if l.remove {
            return;
        }
        l.remove = true;
        let (joint, pins, id, holder) = (
            l.joint.take(),
            std::mem::take(&mut l.pins),
            l.id.clone(),
            l.holder.clone(),
        );
        let position = self
            .end_position(&self.mechanics.links[i].end)
            .unwrap_or(Vec3::ZERO);
        if let Some(j) = joint {
            self.impulse.remove(j, true);
        } else if let Some(r) = self.mechanics.rope_index(&id) {
            self.mechanics.ropes[r].remove = true;
        }
        for p in pins {
            self.remove_pin(p);
        }
        let tags = self.link_tags(i);
        let other = holder.as_deref().map(|h| (h, &[][..]));
        self.mechanics
            .push(tick, EventKind::Detached, &id, &tags, other, position, 0.);
    }

    fn link_tags(&self, i: usize) -> Vec<String> {
        self.mechanics.document.link_templates[self.mechanics.links[i].template]
            .tags
            .clone()
    }

    /// What an entity holds through its grab links, with everything linked to
    /// it: (object, body template, assembly of its instance). Entities carry
    /// no template.
    pub(crate) fn held_objects(
        &self,
        holder: &str,
    ) -> Vec<(String, Option<String>, Option<String>)> {
        let doc = &self.mechanics.document;
        let mut out: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        for l in self
            .mechanics
            .links
            .iter()
            .filter(|l| !l.remove && !l.broken && l.holder.as_deref() == Some(holder))
        {
            let held = [end_name(&l.start), end_name(&l.end)]
                .into_iter()
                .flatten()
                .find(|n| *n != holder);
            let Some(held) = held else { continue };
            for object in self.connected(held, holder) {
                if out.iter().any(|o| o.0 == object) {
                    continue;
                }
                let body = self
                    .mechanics
                    .bodies
                    .iter()
                    .find(|b| b.id == object && !b.remove);
                let template = body.map(|b| doc.body_templates[b.template].id.clone());
                let assembly = self
                    .mechanics
                    .instances
                    .iter()
                    .find(|i| i.bodies.contains(&object))
                    .map(|i| doc.assemblies[i.assembly].id.clone());
                out.push((object, template, assembly));
            }
        }
        out
    }

    /// Bodies and entities reachable from `seed` through live links, not
    /// crossing `skip` (the holder).
    pub(super) fn connected(&self, seed: &str, skip: &str) -> Vec<String> {
        let mut seen = vec![seed.to_owned()];
        let mut k = 0;
        while k < seen.len() {
            let current = seen[k].clone();
            k += 1;
            for l in self.mechanics.links.iter().filter(|l| !l.remove) {
                let (a, b) = (end_name(&l.start), end_name(&l.end));
                let next = match (a, b) {
                    (Some(a), Some(b)) if a == current => b,
                    (Some(a), Some(b)) if b == current => a,
                    _ => continue,
                };
                if next != skip && !seen.iter().any(|s| s == next) {
                    seen.push(next.to_owned());
                }
            }
            for i in &self.mechanics.instances {
                if i.bodies.contains(&current) {
                    for b in &i.bodies {
                        if !seen.contains(b) {
                            seen.push(b.clone());
                        }
                    }
                }
            }
        }
        seen
    }

    /// Where the holder's hand is and where the target is held.
    fn grab_points(&self, g: &GrabSpec) -> Option<(Vec3, Vec3, End, Vec3)> {
        let doc = &self.mechanics.document;
        let hh = *self.handles.get(&g.holder)?;
        let local = g
            .socket
            .as_ref()
            .and_then(|s| doc.socket(&g.holder, s))
            .map_or(Vec3::from(g.offset), |s| Vec3::from(s.offset));
        let hb = &self.bodies[hh];
        let hand = v3(hb.translation()) + v3(&(hb.rotation() * na(local)));
        let target = if self.mechanics.body_index(&g.target).is_some() {
            let grip =
                self.mechanics
                    .instances
                    .iter()
                    .find(|i| i.bodies.contains(&g.target))
                    .and_then(|i| {
                        doc.assemblies[i.assembly].grip.as_ref().map(|gr| {
                            End::Body(format!("{}.{}", i.id, gr.part), Vec3::from(gr.offset))
                        })
                    });
            grip.unwrap_or(End::Body(g.target.clone(), Vec3::ZERO))
        } else if self
            .handles
            .get(&g.target)
            .is_some_and(|h| self.bodies[*h].is_dynamic())
        {
            End::Entity {
                id: g.target.clone(),
                offset: Vec3::ZERO,
            }
        } else {
            return None;
        };
        let at = self.end_position(&target)?;
        Some((hand, local, target, at))
    }

    /// Runtime admission of the link actions (the document check ran before).
    pub(super) fn admit_link_action(&self, a: &Action) -> bool {
        let r = &self.mechanics;
        let taken = |s: &str| {
            r.body_index(s).is_some() || r.rope_index(s).is_some() || r.link_index(s).is_some()
        };
        let pending_spawn = |body: &str| {
            r.pending.iter().any(|p| match p {
                Action::Spawn { id, .. } => body.starts_with(&format!("{id}.")),
                _ => false,
            })
        };
        match a {
            Action::Spawn { id, assembly, .. } => {
                let Some(asm) = r.document.assembly(assembly) else {
                    return false;
                };
                let live = r.bodies.iter().filter(|b| !b.remove).count();
                !taken(id)
                    && !r.instances.iter().any(|i| i.id == *id)
                    && !pending_spawn(&format!("{id}.x"))
                    && asm.parts.iter().all(|p| !taken(&format!("{id}.{}", p.id)))
                    && live + asm.parts.len() <= m::MAX_BODIES
                    && r.instances.len() < m::links::MAX_INSTANCES
                    && r.links.len() + asm.links.len() <= m::links::MAX_LINKS
            }
            Action::Attach { link } => {
                let body_ok = |a: &Anchor| match a {
                    Anchor::Body { id, .. } => r.body_index(id).is_some() || pending_spawn(id),
                    _ => true,
                };
                !taken(&link.id)
                    && r.links.iter().filter(|l| !l.remove).count() < m::links::MAX_LINKS
                    && body_ok(&link.start)
                    && body_ok(&link.end)
                    && link
                        .attachments
                        .iter()
                        .all(|x| r.body_index(&x.body).is_some() || pending_spawn(&x.body))
            }
            Action::Detach { link } => r.link_index(link).is_some(),
            Action::Grab(g) => {
                let id = g.id.clone().unwrap_or_else(|| format!("{}.grip", g.holder));
                !taken(&id)
                    && self
                        .grab_points(g)
                        .is_some_and(|(hand, _, _, at)| hand.distance(at) <= g.reach)
            }
            Action::Drop { holder } => r
                .links
                .iter()
                .any(|l| !l.remove && l.holder.as_deref() == Some(holder.as_str())),
            _ => false,
        }
    }

    pub(super) fn apply_link_action(&mut self, a: Action) {
        let tick = self.tick + 1;
        let doc = self.mechanics.document.clone();
        match a {
            Action::Spawn {
                id,
                assembly,
                position,
                rotation,
                velocity,
                instigator,
            } => {
                if let Some(ai) = doc.assemblies.iter().position(|x| x.id == assembly)
                    && self
                        .spawn_instance(
                            &id,
                            ai,
                            Vec3::from(position),
                            euler(rotation),
                            Vec3::from(velocity),
                        )
                        .is_ok()
                    && let Some(inst) = self.mechanics.instances.last()
                {
                    for b in inst.bodies.clone() {
                        if let Some(i) = self.mechanics.body_index(&b) {
                            self.mechanics.bodies[i].instigator = instigator.clone();
                        }
                    }
                }
            }
            Action::Attach { link } => {
                let Some(t) = doc
                    .link_templates
                    .iter()
                    .position(|x| x.id == link.template)
                else {
                    return;
                };
                let start = self.resolve_end(&link.start).unwrap_or(End::Free);
                let end = self.resolve_end(&link.end).unwrap_or(End::Free);
                let position = self.end_position(&end).unwrap_or(Vec3::ZERO);
                if self
                    .create_link(
                        &link.id,
                        t,
                        start,
                        end,
                        link.length,
                        &link.attachments,
                        None,
                    )
                    .is_ok()
                {
                    let tags = doc.link_templates[t].tags.clone();
                    self.mechanics.push(
                        tick,
                        EventKind::Attached,
                        &link.id,
                        &tags,
                        None,
                        position,
                        0.,
                    );
                }
            }
            Action::Detach { link } => {
                if let Some(i) = self.mechanics.link_index(&link) {
                    self.remove_link(i, tick);
                }
            }
            Action::Grab(g) => self.grab(g, tick),
            Action::Drop { holder } => {
                for i in 0..self.mechanics.links.len() {
                    if self.mechanics.links[i].holder.as_deref() == Some(holder.as_str()) {
                        self.remove_link(i, tick);
                    }
                }
            }
            _ => {}
        }
    }

    /// The holder takes the target by its grip: the target (and whatever it is
    /// linked to) moves to the hand, a link of the grip template joins them, and
    /// the holder becomes the instigator of everything it now holds.
    fn grab(&mut self, g: GrabSpec, tick: u64) {
        let doc = self.mechanics.document.clone();
        let Some(template) = doc.link_templates.iter().position(|x| x.id == g.template) else {
            return;
        };
        let Some((hand, local, target, at)) = self.grab_points(&g) else {
            return;
        };
        if hand.distance(at) > g.reach {
            return;
        }
        let seed = end_name(&target).unwrap_or_default().to_owned();
        let group = self.connected(&seed, &g.holder);
        // A grip with reach (a haft, a rope) holds the target that far below the hand.
        let hang = doc.link_templates[template].distance.max;
        let delta = hand - Vec3::Y * hang - at;
        for name in &group {
            let handle = match self.mechanics.body_index(name) {
                Some(i) => self.mechanics.bodies[i].handle,
                None => self.handles.get(name).copied(),
            };
            if let Some(h) = handle
                && self.bodies[h].is_dynamic()
            {
                let b = &mut self.bodies[h];
                let p = v3(b.translation()) + delta;
                b.set_translation(na(p), true);
                b.set_linvel(vector![0., 0., 0.], true);
                b.set_angvel(vector![0., 0., 0.], true);
            }
        }
        // Ropes of the group move with it (a rope held at one end only bends
        // towards the other), so the solver never sees a jump.
        let inside = |e: &End| end_name(e).is_some_and(|n| group.iter().any(|g| g == n));
        for rope in &mut self.mechanics.ropes {
            let (a, b) = (inside(&rope.start), inside(&rope.end));
            let attached = rope.attachments.iter().any(|(n, _, _)| group.contains(n));
            if !(a || b || attached) {
                continue;
            }
            let n = rope.x.len().max(2) - 1;
            for (k, (x, p)) in rope.x.iter_mut().zip(rope.prev.iter_mut()).enumerate() {
                let f = k as f32 / n as f32;
                let w = match (a || attached, b || attached) {
                    (true, true) => 1.,
                    (true, false) => 1. - f,
                    (false, true) => f,
                    (false, false) => 0.,
                };
                *x += delta * w;
                *p += delta * w;
            }
            for v in &mut rope.v {
                *v = Vec3::ZERO;
            }
        }
        let id = g.id.clone().unwrap_or_else(|| format!("{}.grip", g.holder));
        let start = End::Entity {
            id: g.holder.clone(),
            offset: local,
        };
        if self
            .create_link(
                &id,
                template,
                start,
                target,
                None,
                &[],
                Some(g.holder.clone()),
            )
            .is_err()
        {
            return;
        }
        for name in &group {
            if let Some(i) = self.mechanics.body_index(name) {
                self.mechanics.bodies[i].instigator = Some(g.holder.clone());
            } else if let Some(&h) = self.handles.get(name) {
                match self
                    .mechanics
                    .carried
                    .iter_mut()
                    .find(|c| c.entity == *name)
                {
                    Some(c) => c.instigator = Some(g.holder.clone()),
                    None => self.mechanics.carried.push(Carried {
                        entity: name.clone(),
                        handle: h,
                        last_velocity: Vec3::ZERO,
                        instigator: Some(g.holder.clone()),
                    }),
                }
            }
        }
        let tags = doc.link_templates[template].tags.clone();
        self.mechanics.push(
            tick,
            EventKind::Attached,
            &id,
            &tags,
            Some((g.holder.as_str(), &[][..])),
            hand,
            0.,
        );
    }

    /// Where a driven joint is now: degrees about a hinge, metres along a
    /// slider, measured from the pose it was made in.
    pub(super) fn joint_position(&self, h: ImpulseJointHandle, hinge: bool) -> Option<f32> {
        let j = self.impulse.get(h)?;
        let (b1, b2) = (self.bodies.get(j.body1)?, self.bodies.get(j.body2)?);
        let f1 = b1.position() * j.data.local_frame1;
        let f2 = b2.position() * j.data.local_frame2;
        let rel = f1.inv_mul(&f2);
        Some(if hinge {
            let q = rel.rotation.quaternion();
            (2. * q.i.atan2(q.w)).to_degrees()
        } else {
            rel.translation.x
        })
    }

    /// Drive motors and reel joint links (chains reel through their rope).
    pub(super) fn links_before_step(&mut self, dt: f32) {
        let doc = self.mechanics.document.clone();
        for k in 0..self.mechanics.links.len() {
            let l = &self.mechanics.links[k];
            let (Some(h), false) = (l.joint, l.remove) else {
                continue;
            };
            let t = &doc.link_templates[l.template];
            let Some(m) = t.motor else {
                continue;
            };
            let hinge = t.hinge_axis.is_some();
            // A position reached at a velocity: the held position moves
            // towards it at that rate, from where the joint is.
            let commanded = match l.drive {
                Some((Some(p), Some(v))) => {
                    let from = l
                        .commanded
                        .or_else(|| self.joint_position(h, hinge))
                        .unwrap_or(p);
                    let step = v.abs() * dt;
                    Some(from + (p - from).clamp(-step, step))
                }
                Some((Some(p), None)) => Some(p),
                _ => None,
            };
            let l = &mut self.mechanics.links[k];
            l.commanded = commanded;
            let drive = l.drive;
            if let Some(j) = self.impulse.get_mut(h, drive.is_some()) {
                // Hinges turn about the frame's X axis, sliders move along it.
                let (axis, unit) = if hinge {
                    (JointAxis::AngX, std::f32::consts::PI / 180.)
                } else {
                    (JointAxis::LinX, 1.)
                };
                j.data.set_motor_model(axis, MotorModel::AccelerationBased);
                // An idle motor applies nothing: the joint turns freely.
                j.data
                    .set_motor_max_force(axis, if drive.is_some() { m.max_force } else { 0. });
                match (drive, commanded) {
                    (_, Some(p)) => j.data.set_motor(axis, p * unit, 0., m.stiffness, m.damping),
                    (Some((None, Some(v))), None) => {
                        j.data.set_motor(axis, 0., v * unit, 0., m.damping)
                    }
                    _ => j.data.set_motor(axis, 0., 0., 0., 0.),
                };
            }
        }
        for l in &mut self.mechanics.links {
            let (Some(h), false) = (l.joint, l.remove) else {
                continue;
            };
            if l.reel == 0. {
                continue;
            }
            let t = &doc.link_templates[l.template];
            let (low, high) = t.length_bounds();
            if l.reel > 0. && t.reel.and_then(|r| r.force).is_some_and(|f| l.force > f) {
                continue;
            }
            l.length = (l.length - l.reel * dt).clamp(low, high);
            if let Some(j) = self.impulse.get_mut(h, true) {
                if t.stretch_compliance > 0. {
                    j.data.set_motor_position(
                        JointAxis::LinX,
                        l.length,
                        1. / t.stretch_compliance,
                        0.1 / t.stretch_compliance.sqrt(),
                    );
                } else {
                    j.data
                        .set_limits(JointAxis::LinX, [t.distance.min.min(l.length), l.length]);
                }
            }
        }
    }

    /// Sliding attachments (a float on a line): the body is kept on the line
    /// across it, free along it.
    pub(super) fn slide_attachments(&mut self, dt: f32) {
        for r in 0..self.mechanics.ropes.len() {
            let rope = &self.mechanics.ropes[r];
            if rope.remove {
                continue;
            }
            for (body, _, slide) in rope.attachments.clone() {
                if !slide {
                    continue;
                }
                let Some(h) = self
                    .mechanics
                    .body_index(&body)
                    .and_then(|i| self.mechanics.bodies[i].handle)
                else {
                    continue;
                };
                let rope = &self.mechanics.ropes[r];
                let p = v3(self.bodies[h].translation());
                let mut best: Option<(f32, Vec3, Vec3, bool)> = None;
                for j in 0..rope.x.len() - 1 {
                    if rope.cut == Some(j) {
                        continue;
                    }
                    let (a, b) = (rope.x[j], rope.x[j + 1]);
                    let ab = b - a;
                    let len2 = ab.length_squared().max(1e-9);
                    let s = ((p - a).dot(ab) / len2).clamp(0., 1.);
                    let q = a + ab * s;
                    let d = q.distance_squared(p);
                    let at_end = (j == 0 && s == 0.) || (j == rope.x.len() - 2 && s == 1.);
                    if best.is_none_or(|x| d < x.0) {
                        best = Some((d, q, ab / len2.sqrt(), at_end));
                    }
                }
                let Some((_, q, tangent, at_end)) = best else {
                    continue;
                };
                let mut correction = q - p;
                if !at_end {
                    correction -= tangent * correction.dot(tangent);
                }
                // The line runs through the body: no pull while it is within reach.
                let radius = self.mechanics.body_index(&body).map_or(0., |i| {
                    let t =
                        &self.mechanics.document.body_templates[self.mechanics.bodies[i].template];
                    Vec3::from(t.half_extents()).min_element()
                });
                let gap = correction.length();
                if gap <= radius {
                    continue;
                }
                correction *= (gap - radius) / gap;
                let body = &mut self.bodies[h];
                let mut v = v3(body.linvel());
                let n = correction.length();
                if n > 1e-5 {
                    let dir = correction / n;
                    let away = v.dot(dir);
                    if away < 0. {
                        v -= dir * away;
                    }
                    v += correction / dt * 0.5;
                    body.set_linvel(na(v), true);
                }
            }
        }
    }

    /// Forces, breaks, held-entity impacts and cleanup after the Rapier step.
    pub(super) fn links_after_step(&mut self, tick: u64) {
        let doc = self.mechanics.document.clone();
        let dt = FIXED_DT;
        let mut detach = Vec::new();
        let mut events: Vec<(EventKind, usize, f32)> = Vec::new();
        for i in 0..self.mechanics.links.len() {
            let l = &self.mechanics.links[i];
            if l.remove {
                continue;
            }
            let t = &doc.link_templates[l.template];
            let force = match l.joint {
                Some(h) => match self.impulse.get(h) {
                    Some(j) => {
                        let f = j.impulses;
                        (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt() / dt
                    }
                    None => {
                        detach.push(i);
                        continue;
                    }
                },
                None => match self.mechanics.rope_index(&l.id) {
                    Some(r) => {
                        let rope = &self.mechanics.ropes[r];
                        if rope.cut.is_some() && !l.broken {
                            self.mechanics.links[i].broken = true;
                            events.push((EventKind::LinkBroke, i, rope.tension));
                        }
                        rope.tension
                    }
                    None => {
                        detach.push(i);
                        continue;
                    }
                },
            };
            let l = &mut self.mechanics.links[i];
            l.force = force;
            if l.joint.is_some() {
                if let Some(th) = t.tension_event {
                    if !l.above && force > th {
                        l.above = true;
                        events.push((EventKind::LinkTension, i, force));
                    } else if l.above && force < th * 0.9 {
                        l.above = false;
                    }
                }
                if t.break_force.is_some_and(|b| force > b) {
                    l.broken = true;
                    events.push((EventKind::LinkBroke, i, force));
                    detach.push(i);
                }
            }
        }
        for (kind, i, value) in events {
            let l = &self.mechanics.links[i];
            let id = l.id.clone();
            let position = self.end_position(&l.end).unwrap_or(Vec3::ZERO);
            let tags = self.link_tags(i);
            self.mechanics
                .push(tick, kind, &id, &tags, None, position, value);
        }
        for i in detach {
            self.remove_link(i, tick);
        }
        // Impacts of held scene entities: velocity change beyond gravity with a contact.
        let mut impacts = Vec::new();
        for c in &self.mechanics.carried {
            let Some(b) = self.bodies.get(c.handle) else {
                continue;
            };
            let v = v3(b.linvel());
            let expected = c.last_velocity + GRAVITY * b.gravity_scale() * dt;
            let change = (v - expected).length();
            if change <= CARRIED_IMPACT_SPEED {
                continue;
            }
            let holder = c
                .instigator
                .as_ref()
                .and_then(|h| self.handles.get(h))
                .copied();
            let other = b.colliders().iter().find_map(|&col| {
                self.narrow
                    .contact_pairs_with(col)
                    .filter(|p| p.has_any_active_contact)
                    .map(|p| {
                        if p.collider1 == col {
                            p.collider2
                        } else {
                            p.collider1
                        }
                    })
                    .find(|o| holder.is_none() || self.colliders[*o].parent() != holder)
            });
            if let Some(o) = other {
                impacts.push((
                    c.entity.clone(),
                    self.collider_label(o, &doc),
                    v3(b.translation()),
                    change,
                    c.instigator.clone(),
                    b.mass(),
                ));
            }
        }
        for (entity, (other, other_tags), position, value, instigator, mass) in impacts {
            self.mechanics.push(
                tick,
                EventKind::Impact,
                &entity,
                &[],
                Some((&other, &other_tags)),
                position,
                value,
            );
            if let Some(e) = self.mechanics.events.back_mut() {
                e.instigator = instigator;
                e.mass = mass;
            }
        }
        self.mechanics.links.retain(|l| !l.remove);
    }

    /// Links whose bodies were removed go with them.
    pub(super) fn links_removed(&mut self, tick: u64, removed: &[String]) {
        if removed.is_empty() {
            return;
        }
        for i in 0..self.mechanics.links.len() {
            let l = &self.mechanics.links[i];
            let gone = |e: &End| matches!(e, End::Body(id, _) if removed.contains(id));
            if l.joint.is_some() && (gone(&l.start) || gone(&l.end)) {
                self.remove_link(i, tick);
            }
        }
        self.mechanics.links.retain(|l| !l.remove);
        for inst in &mut self.mechanics.instances {
            inst.bodies.retain(|b| !removed.contains(b));
        }
        self.mechanics.instances.retain(|i| !i.bodies.is_empty());
    }

    /// What links pass on: each holder's attributes reach the holders linked to
    /// it, along links whose template propagates them (factors multiply, up to
    /// four links, no node twice). Runs before the influence step.
    pub(crate) fn propagate_link_attributes(&mut self) {
        if !self.influence.is_active() {
            return;
        }
        self.influence.linked.clear();
        if self.mechanics.links.is_empty() {
            return;
        }
        let doc = self.mechanics.document.clone();
        let node = |e: &End| match e {
            End::Entity { id, .. } => Some(HolderRef::Entity(id.clone())),
            End::Body(id, _) => Some(HolderRef::Body(id.clone())),
            _ => None,
        };
        let mut edges: Vec<(HolderRef, HolderRef, &[String], f64)> = Vec::new();
        for l in self
            .mechanics
            .links
            .iter()
            .filter(|l| !l.remove && !l.broken)
        {
            let (Some(a), Some(b)) = (node(&l.start), node(&l.end)) else {
                continue;
            };
            for p in &doc.link_templates[l.template].propagate {
                if matches!(p.direction, Flow::StartToEnd | Flow::Both) {
                    edges.push((a.clone(), b.clone(), &p.attributes, p.factor));
                }
                if matches!(p.direction, Flow::EndToStart | Flow::Both) {
                    edges.push((b.clone(), a.clone(), &p.attributes, p.factor));
                }
            }
        }
        if edges.is_empty() {
            return;
        }
        let mut own: BTreeMap<HolderRef, BTreeMap<String, f64>> = BTreeMap::new();
        for (a, b, _, _) in &edges {
            for h in [a, b] {
                if !own.contains_key(h) {
                    let attrs = self.influence_attributes(h).unwrap_or_default();
                    own.insert(h.clone(), attrs);
                }
            }
        }
        let mut added: BTreeMap<HolderRef, BTreeMap<String, f64>> = BTreeMap::new();
        for (source, values) in &own {
            if values.is_empty() {
                continue;
            }
            // (node, factor, attributes still flowing, path)
            let mut stack: Vec<Walk> = vec![(source.clone(), 1., None, vec![source.clone()])];
            while let Some((at, factor, attrs, path)) = stack.pop() {
                if path.len() > m::links::MAX_PROPAGATION_DEPTH {
                    continue;
                }
                for (from, to, edge_attrs, edge_factor) in &edges {
                    if *from != at || path.contains(to) {
                        continue;
                    }
                    let flowing: Vec<String> = edge_attrs
                        .iter()
                        .filter(|a| attrs.as_ref().is_none_or(|x| x.contains(a)))
                        .cloned()
                        .collect();
                    if flowing.is_empty() {
                        continue;
                    }
                    let f = factor * edge_factor;
                    let slot = added.entry(to.clone()).or_default();
                    for a in &flowing {
                        if let Some(v) = values.get(a) {
                            *slot.entry(a.clone()).or_default() += v * f;
                        }
                    }
                    let mut next = path.clone();
                    next.push(to.clone());
                    stack.push((to.clone(), f, Some(flowing), next));
                }
            }
        }
        for (h, extra) in added {
            let mut merged = own.get(&h).cloned().unwrap_or_default();
            for (k, v) in extra {
                *merged.entry(k).or_default() += v;
            }
            self.influence.linked.insert(h, merged);
        }
    }

    pub(super) fn link_boxes(&self, out: &mut Vec<crate::render::RenderBox>) {
        let doc = &self.mechanics.document;
        let geometry = crate::geometry::Geometry::default();
        for l in &self.mechanics.links {
            if l.joint.is_none() || l.remove {
                continue;
            }
            let (Some(a), Some(b)) = (self.end_position(&l.start), self.end_position(&l.end))
            else {
                continue;
            };
            let t = &doc.link_templates[l.template];
            let size = (t.radius * 2.).max(0.02);
            let gap = a.distance(b);
            let beads = ((gap / (size * 1.5)) as usize).clamp(1, 32);
            for k in 0..=beads {
                out.push(crate::render::RenderBox {
                    geometry,
                    position: a.lerp(b, k as f32 / beads as f32).to_array(),
                    size: [size; 3],
                    color: t.color,
                });
            }
        }
    }

    pub(super) fn inspect_links(&self) -> serde_json::Value {
        use serde_json::json;
        let doc = &self.mechanics.document;
        let label = |e: &End| match e {
            End::Fixed(p) => json!({"kind":"point","position":p.to_array()}),
            End::Entity { id, offset } => {
                json!({"kind":"entity","id":id,"offset":offset.to_array()})
            }
            End::Body(id, offset) => json!({"kind":"body","id":id,"offset":offset.to_array()}),
            End::Free => json!({"kind":"free"}),
        };
        let links: Vec<_> = self
            .mechanics
            .links
            .iter()
            .filter(|l| !l.remove)
            .map(|l| {
                let t = &doc.link_templates[l.template];
                let (length, distance) = match l.joint {
                    Some(_) => (
                        l.length,
                        match (self.end_position(&l.start), self.end_position(&l.end)) {
                            (Some(a), Some(b)) => a.distance(b),
                            _ => 0.,
                        },
                    ),
                    None => self
                        .mechanics
                        .rope_index(&l.id)
                        .map_or((l.length, 0.), |r| {
                            let rope = &self.mechanics.ropes[r];
                            (
                                rope.length,
                                rope.x.windows(2).map(|w| w[0].distance(w[1])).sum(),
                            )
                        }),
                };
                json!({"id":l.id,"template":t.id,"tags":t.tags,
                    "solver": if l.joint.is_some() {"joint"} else {"chain"},
                    "start":label(&l.start),"end":label(&l.end),"length":length,"distance":distance,
                    "reel_speed":l.reel,"force_n":l.force,"broken":l.broken,"holder":l.holder,
                    "joint_position":l.joint.and_then(|h| self.joint_position(h, t.hinge_axis.is_some())),
                    "commanded":l.commanded})
            })
            .collect();
        json!(links)
    }
}
