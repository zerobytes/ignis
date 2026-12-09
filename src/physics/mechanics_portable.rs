//! Portable form of mechanics: canonical poses, link pins and joint frames
//! instead of Rapier state. Restore rebuilds the bodies, pins and joints and
//! maps the saved handles (only keys here) onto the new ones.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pose {
    fixed: bool,
    position: [f32; 3],
    /// x, y, z, w.
    rotation: [f32; 4],
    linear_velocity: [f32; 3],
    angular_velocity: [f32; 3],
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frames {
    anchor1: [f32; 3],
    rotation1: [f32; 4],
    anchor2: [f32; 3],
    rotation2: [f32; 4],
    /// Last solved impulses (warm start).
    impulses: [f32; 6],
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Portable {
    runtime: Runtime,
    /// One pose per rigid runtime body, in runtime order.
    bodies: Vec<Pose>,
    /// Positions of the fixed pins of joint links, in link order.
    pins: Vec<[f32; 3]>,
    /// Frames of each joint link, in link order.
    joints: Vec<Frames>,
    /// Scene entities and the key their saved handle had.
    entities: Vec<(String, (u32, u32))>,
}

fn quat(q: &rapier3d::na::UnitQuaternion<f32>) -> [f32; 4] {
    [q.i, q.j, q.k, q.w]
}
fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}
fn unit(q: [f32; 4]) -> Option<glam::Quat> {
    let g = glam::Quat::from_array(q);
    (finite(&q) && (g.length_squared() - 1.).abs() < 1e-3).then(|| g.normalize())
}

impl Simulation {
    /// Joint links not backed by mechanics are refused by the caller.
    pub(crate) fn mechanics_joints(&self) -> usize {
        self.mechanics
            .links
            .iter()
            .filter(|l| l.joint.is_some())
            .count()
    }

    pub(crate) fn portable_mechanics(&self) -> Option<Portable> {
        if !self.mechanics.is_active() {
            return None;
        }
        let bodies = self
            .mechanics
            .bodies
            .iter()
            .filter_map(|b| b.handle)
            .map(|h| {
                let b = &self.bodies[h];
                Pose {
                    fixed: b.is_fixed(),
                    position: (*b.translation()).into(),
                    rotation: quat(b.rotation()),
                    linear_velocity: (*b.linvel()).into(),
                    angular_velocity: (*b.angvel()).into(),
                }
            })
            .collect();
        let pins = self
            .mechanics
            .links
            .iter()
            .flat_map(|l| l.pins.iter())
            .map(|h| (*self.bodies[*h].translation()).into())
            .collect();
        let joints = self
            .mechanics
            .links
            .iter()
            .filter_map(|l| l.joint)
            .map(|h| {
                let j = self.impulse.get(h).expect("live link joint");
                let d = &j.data;
                Frames {
                    impulses: std::array::from_fn(|k| j.impulses[k]),
                    anchor1: d.local_frame1.translation.vector.into(),
                    rotation1: quat(&d.local_frame1.rotation),
                    anchor2: d.local_frame2.translation.vector.into(),
                    rotation2: quat(&d.local_frame2.rotation),
                }
            })
            .collect();
        Some(Portable {
            runtime: self.mechanics.clone(),
            bodies,
            pins,
            joints,
            entities: self
                .handles
                .iter()
                .map(|(id, h)| (id.clone(), h.into_raw_parts()))
                .collect(),
        })
    }

    /// Rebuilds mechanics over a simulation whose scene bodies are installed.
    pub(crate) fn restore_portable_mechanics(&mut self, p: Option<Portable>) -> Result<(), String> {
        let Some(p) = p else {
            return if self.mechanics.is_active() {
                Err("portable save has no mechanics".into())
            } else {
                Ok(())
            };
        };
        let fresh = self.mechanics.document.clone();
        let link_ropes = self.mechanics.link_ropes;
        // The fresh runtime's Rapier bodies were dropped with the old sets.
        self.mechanics = Runtime {
            document: fresh,
            link_ropes,
            ..Default::default()
        };
        self.mechanics.restore(p.runtime).map_err(|e| e.message)?;
        let rigid = self
            .mechanics
            .bodies
            .iter()
            .filter(|b| b.handle.is_some())
            .count();
        let pins: usize = self.mechanics.links.iter().map(|l| l.pins.len()).sum();
        let joints = self.mechanics_joints();
        if rigid != p.bodies.len() || pins != p.pins.len() || joints != p.joints.len() {
            return Err("portable mechanics dimensions".into());
        }
        let mut map: HashMap<(u32, u32), RigidBodyHandle> = HashMap::new();
        for (id, raw) in &p.entities {
            if let Some(h) = self.handles.get(id) {
                map.insert(*raw, *h);
            }
        }
        let mut poses = p.bodies.into_iter();
        for i in 0..self.mechanics.bodies.len() {
            let Some(old) = self.mechanics.bodies[i].handle else {
                continue;
            };
            let pose = poses.next().ok_or("portable mechanics bodies")?;
            let rotation = unit(pose.rotation).ok_or("portable mechanics rotation")?;
            if !finite(&pose.position)
                || !finite(&pose.linear_velocity)
                || !finite(&pose.angular_velocity)
            {
                return Err("portable mechanics pose".into());
            }
            let template = self.mechanics.bodies[i].template;
            let (h, c) = self.rigid_body(
                template,
                Vec3::from(pose.position),
                rotation,
                Vec3::from(pose.linear_velocity),
                pose.fixed,
            );
            self.bodies[h].set_angvel(pose.angular_velocity.into(), false);
            map.insert(old.into_raw_parts(), h);
            let b = &mut self.mechanics.bodies[i];
            b.handle = Some(h);
            b.collider = Some(c);
        }
        let mut pin_positions = p.pins.into_iter();
        for l in &mut self.mechanics.links {
            for pin in &mut l.pins {
                let at = pin_positions.next().ok_or("portable pins")?;
                if !finite(&at) {
                    return Err("portable pin".into());
                }
                let h = self
                    .bodies
                    .insert(RigidBodyBuilder::fixed().translation(at.into()));
                map.insert(pin.into_raw_parts(), h);
                *pin = h;
            }
        }
        let remap = |h: &mut RigidBodyHandle| -> Result<(), String> {
            *h = *map.get(&h.into_raw_parts()).ok_or("portable handle")?;
            Ok(())
        };
        for b in &mut self.mechanics.bodies {
            if let Some(h) = &mut b.ignore {
                // A thrower that no longer has a body is simply not ignored.
                match map.get(&h.into_raw_parts()) {
                    Some(n) => *h = *n,
                    None => b.ignore = None,
                }
            }
            if let Some(Stuck::Body { handle, .. }) = &mut b.stuck {
                remap(handle)?;
            }
        }
        for c in &mut self.mechanics.carried {
            remap(&mut c.handle)?;
        }
        let doc = self.mechanics.document.clone();
        let mut frames = p.joints.into_iter();
        for k in 0..self.mechanics.links.len() {
            if self.mechanics.links[k].joint.is_none() {
                continue;
            }
            let f = frames.next().ok_or("portable joints")?;
            let l = &self.mechanics.links[k];
            let mut pins = l.pins.iter().copied();
            let mut end = |e: &End| -> Result<RigidBodyHandle, String> {
                match e {
                    End::Fixed(_) => pins.next().ok_or_else(|| "portable joint pin".into()),
                    End::Entity { id, .. } => self
                        .handles
                        .get(id)
                        .copied()
                        .ok_or_else(|| "portable joint entity".into()),
                    End::Body(id, _) => self
                        .mechanics
                        .body_index(id)
                        .and_then(|i| self.mechanics.bodies[i].handle)
                        .ok_or_else(|| "portable joint body".into()),
                    End::Free => Err("portable joint end".into()),
                }
            };
            let (h1, h2) = (end(&l.start)?, end(&l.end)?);
            let (q1, q2) = (
                unit(f.rotation1).ok_or("portable joint frame")?,
                unit(f.rotation2).ok_or("portable joint frame")?,
            );
            if !finite(&f.anchor1) || !finite(&f.anchor2) {
                return Err("portable joint frame".into());
            }
            let data = links::joint_data(
                &doc.link_templates[l.template],
                l.length,
                Vec3::from(f.anchor1),
                Vec3::from(f.anchor2),
                q1,
                q2,
            );
            if !finite(&f.impulses) {
                return Err("portable joint impulses".into());
            }
            let handle = self.impulse.insert(h1, h2, data, true);
            if let Some(j) = self.impulse.get_mut(handle, false) {
                for (k, v) in f.impulses.iter().enumerate() {
                    j.impulses[k] = *v;
                }
            }
            self.mechanics.links[k].joint = Some(handle);
        }
        self.insert_collision_groups();
        Ok(())
    }
}
