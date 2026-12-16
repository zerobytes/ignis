//! Aim sources at runtime: the world they read and the frozen or followed
//! aim of each stage (programs version 17).
use super::Simulation;
use crate::programs::aim::{AimCx, Aimed};
use crate::programs::registry::{AssemblySpec, Selection, ThrowSpec, World};
use glam::Vec3;
use rapier3d::prelude::*;

/// A stage's aim kept for the rest of the execution (frozen sources).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct FrozenAim {
    pub stage: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Vec3>,
    pub point: Option<Vec3>,
    pub direction: Vec3,
}

/// The simulation as aim sources see it: reads only.
pub(super) struct ReadWorld<'a>(pub &'a Simulation);
impl World for ReadWorld<'_> {
    fn tick(&self) -> u64 {
        self.0.tick
    }
    fn position(&self, entity: &str) -> Option<Vec3> {
        self.0.entity_position(entity)
    }
    fn actors(&self) -> Vec<(String, Vec3)> {
        let s = self.0;
        let mut out = Vec::new();
        for (a, &index) in s.actors.actors.iter().enumerate() {
            if s.vitality.dead(a) {
                continue;
            }
            let id = &s.scene.entities[index as usize].id;
            if let Some(p) = s.entity_position(id) {
                out.push((id.clone(), p));
            }
        }
        out
    }
    fn attitude(&self, from: &str, to: &str) -> Option<crate::targeting::Attitude> {
        let a = self.0.actor_slot_by_id(from)?;
        let b = self.0.actor_slot_by_id(to)?;
        Some(self.0.actors.attitude(a, b))
    }
    fn raycast(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
    ) -> Option<(Vec3, Option<String>)> {
        self.0.program_raycast(from, direction, range, exclude)
    }
    fn throw(&mut self, _: ThrowSpec<'_>) -> crate::model::Result<()> {
        Err(crate::model::invalid("Aim sources cannot throw"))
    }
    fn spawn_assembly(&mut self, _: AssemblySpec<'_>) -> crate::model::Result<Vec<String>> {
        Err(crate::model::invalid("Aim sources cannot spawn"))
    }
    fn velocity(&self, entity: &str) -> Option<Vec3> {
        self.0
            .handles
            .get(entity)
            .map(|h| Vec3::from(<[f32; 3]>::from(*self.0.bodies[*h].linvel())))
    }
    fn facing(&self, entity: &str) -> Option<Vec3> {
        if let Some(n) = self.0.npcs.get(entity) {
            let yaw = n.facing_degrees.to_radians();
            return Some(Vec3::new(yaw.sin(), 0., -yaw.cos()));
        }
        let v = self.velocity(entity)?;
        let flat = Vec3::new(v.x, 0., v.z);
        (flat.length_squared() > 0.0025).then(|| flat.normalize())
    }
    fn socket(&self, entity: &str, name: &str) -> Option<Vec3> {
        let s = self.0.mechanics.document.socket(entity, name)?;
        Some(self.0.entity_position(entity)? + Vec3::from(s.offset))
    }
    fn last_known(&self, observer: &str, target: &str) -> Option<Vec3> {
        let memory = self.0.npcs.get(observer)?.memory?;
        let slot = self.0.actor_slot_by_id(target)?;
        (memory.current_actor(&self.0.actors) == Some(slot)).then(|| Vec3::from(memory.position))
    }
}

impl Simulation {
    /// First solid hit along a ray, skipping `exclude`'s own body; the entity
    /// ID when it is a scene entity.
    pub(super) fn program_raycast(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
    ) -> Option<(Vec3, Option<String>)> {
        let skip = self.handles.get(exclude).copied();
        let predicate =
            |_: ColliderHandle, c: &Collider| skip.is_none_or(|h| c.parent() != Some(h));
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        let dir = direction.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        let ray = Ray::new(point![from.x, from.y, from.z], vector![dir.x, dir.y, dir.z]);
        let (collider, hit) = query.cast_ray_and_get_normal(&ray, range, true)?;
        let point = from + dir * hit.time_of_impact;
        let entity = self
            .names
            .get(&collider)
            .map(|&slot| self.contact_names[slot].clone())
            .filter(|id| self.scene.entities.iter().any(|e| e.id == *id));
        Some((point, entity))
    }

    /// Version 27: where each live actor stands at the start of this tick,
    /// kept for `max_ticks` (lag compensation).
    pub(super) fn record_rewind(&mut self) {
        let Some(max) = self
            .programs
            .document
            .lag_compensation
            .as_ref()
            .map(|l| u64::from(l.max_ticks))
        else {
            self.programs.rewind.clear();
            return;
        };
        let mut frame = Vec::with_capacity(self.actors.actors.len());
        for (a, &index) in self.actors.actors.iter().enumerate() {
            if self.vitality.dead(a) {
                continue;
            }
            if let Some(p) = self.entity_position(&self.scene.entities[index as usize].id) {
                frame.push((a as u16, p.to_array()));
            }
        }
        self.programs.rewind.push_back((self.tick, frame));
        while self
            .programs
            .rewind
            .front()
            .is_some_and(|(t, _)| t + max < self.tick)
        {
            self.programs.rewind.pop_front();
        }
    }

    /// The surfaces a program ray crosses, nearest first (the first only
    /// unless `all`). With `seen` (the tick the shooter's client showed) and
    /// lag compensation, actors are hit where they stood then.
    pub(super) fn program_ray_hits(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
        all: bool,
        seen: Option<u64>,
    ) -> Vec<crate::programs::registry::RayHit> {
        use crate::programs::registry::RayHit;
        /// How deep a ray looks for the far side of what it enters, metres.
        const DEPTH: f32 = 20.;
        let dir = direction.normalize_or_zero();
        if dir == Vec3::ZERO {
            return vec![];
        }
        let frame = seen.and_then(|t| {
            let max = u64::from(self.programs.document.lag_compensation.as_ref()?.max_ticks);
            let t = t.clamp(self.tick.saturating_sub(max), self.tick);
            if t >= self.tick {
                return None;
            }
            self.programs
                .rewind
                .iter()
                .rev()
                .find(|(k, _)| *k <= t)
                .map(|(_, f)| f)
        });
        let skip = self.handles.get(exclude).copied();
        let predicate =
            |_: ColliderHandle, c: &Collider| skip.is_none_or(|h| c.parent() != Some(h));
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        let ray = Ray::new(point![from.x, from.y, from.z], vector![dir.x, dir.y, dir.z]);
        let mut hits: Vec<(f32, RayHit)> = Vec::new();
        for (handle, collider, hit) in query.intersect_ray(ray, range, true) {
            let entity = self
                .names
                .get(&handle)
                .map(|&slot| &self.contact_names[slot])
                .and_then(|id| Some((id, self.entity_index(id)?)));
            // Rewound, actors are hit where they stood, not here.
            if frame.is_some() && entity.is_some_and(|(id, _)| self.actor_slot_by_id(id).is_some())
            {
                continue;
            }
            let toi = hit.time_of_impact;
            let enter = from + dir * toi;
            let thickness = if all {
                let depth = (range - toi).clamp(0., DEPTH);
                let far = enter + dir * depth;
                let back = Ray::new(point![far.x, far.y, far.z], vector![-dir.x, -dir.y, -dir.z]);
                collider
                    .shape()
                    .cast_ray(collider.position(), &back, depth, true)
                    .map_or(0., |t| depth - t)
            } else {
                0.
            };
            hits.push((
                toi,
                RayHit {
                    point: enter,
                    thickness,
                    entity: entity.map(|(id, _)| id.clone()),
                    density: entity.and_then(|(_, i)| self.scene.entities[i].density),
                    center: entity.and_then(|(id, _)| self.entity_position(id)),
                },
            ));
        }
        if let Some(frame) = frame {
            for &(slot, c) in frame {
                if self.vitality.dead(slot as usize) {
                    continue;
                }
                let Some(&index) = self.actors.actors.get(slot as usize) else {
                    continue;
                };
                let e = &self.scene.entities[index as usize];
                if e.id == exclude {
                    continue;
                }
                let center = Vec3::from(c);
                let half = Vec3::from(e.transform.size) * 0.5;
                // Slab test against the actor's box where it stood.
                let (mut enter, mut leave) = (0f32, range);
                let mut missed = false;
                for axis in 0..3 {
                    let (lo, hi) = (center[axis] - half[axis], center[axis] + half[axis]);
                    if dir[axis].abs() < 1e-7 {
                        if from[axis] < lo || from[axis] > hi {
                            missed = true;
                            break;
                        }
                    } else {
                        let (t1, t2) = ((lo - from[axis]) / dir[axis], (hi - from[axis]) / dir[axis]);
                        enter = enter.max(t1.min(t2));
                        leave = leave.min(t1.max(t2));
                    }
                }
                if missed || enter > leave {
                    continue;
                }
                hits.push((
                    enter,
                    RayHit {
                        point: from + dir * enter,
                        thickness: if all { leave - enter } else { 0. },
                        entity: Some(e.id.clone()),
                        density: e.density,
                        center: Some(center),
                    },
                ));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        if !all {
            hits.truncate(1);
        }
        hits.into_iter().map(|(_, h)| h).collect()
    }

    /// The aim of a stage about to fire. A root stage keeps its first
    /// resolution unless it follows; other stages resolve at every firing.
    pub(super) fn stage_aim(
        &mut self,
        execution: usize,
        stage: usize,
        inherited: &Selection,
    ) -> Option<Aimed> {
        let e = &self.programs.executions[execution];
        let op = self.programs.compiled[e.program].aims[stage].clone()?;
        let follow = self.programs.effective[e.program].stages[stage].follow;
        // Root stages freeze; a stage fired by a parent resolves on what that
        // firing delivered (each impact has its own normal).
        let freeze = !follow && self.programs.compiled[e.program].roots.contains(&stage);
        if freeze && let Some(f) = e.frozen.iter().find(|f| f.stage == stage) {
            return Some(Aimed {
                origin: f.origin,
                point: f.point,
                direction: f.direction,
                follow: None,
            });
        }
        let origin = self.entity_position(&e.actor).unwrap_or(Vec3::ZERO);
        let aimed = {
            let cx = AimCx {
                caster: &e.actor,
                origin,
                target: e.target.as_deref(),
                inputs: &e.inputs,
                point: e.point,
                inherited,
            };
            op.resolve(&cx, &ReadWorld(self))
        }?;
        let aimed = Aimed {
            direction: aimed.direction.normalize_or(Vec3::Z),
            follow: aimed.follow.filter(|_| follow),
            ..aimed
        };
        if freeze {
            self.programs.executions[execution].frozen.push(FrozenAim {
                stage,
                origin: aimed.origin,
                point: aimed.point,
                direction: aimed.direction,
            });
        }
        Some(aimed)
    }
}
