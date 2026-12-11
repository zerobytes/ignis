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
