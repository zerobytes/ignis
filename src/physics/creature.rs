//! Physical inputs of the creature presentation: body base and ground probes.
use super::*;
use glam::Vec3;
impl Simulation {
    /// Bottom centre, height and grounded state of an actor's body.
    pub(crate) fn creature_body(&self, id: &str) -> Option<(Vec3, f32, bool, Vec3)> {
        let handle = self.handles.get(id)?;
        let body = &self.bodies[*handle];
        let aabb = self.colliders[*body.colliders().first()?].compute_aabb();
        let t = body.translation();
        let velocity = Vec3::from_array((*body.linvel()).into());
        let grounded = match self.character_controllers.get(id) {
            Some(c) => c.grounded && !c.airborne,
            None => velocity.y.abs() < 0.5,
        };
        Some((
            Vec3::new(t.x, aabb.mins.y, t.z),
            aabb.maxs.y - aabb.mins.y,
            grounded,
            velocity,
        ))
    }
    /// Downward ray against enabled, non-sensor colliders other than the actor.
    pub(crate) fn creature_ground(
        &self,
        id: &str,
        from: Vec3,
        distance: f32,
    ) -> Option<(Vec3, Vec3)> {
        if !from.is_finite() || !distance.is_finite() || distance <= 0. {
            return None;
        }
        let enabled = |_: ColliderHandle, c: &Collider| c.is_enabled();
        let mut filter = QueryFilter::default().exclude_sensors().predicate(&enabled);
        if let Some(h) = self.handles.get(id) {
            filter = filter.exclude_rigid_body(*h);
        }
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        let ray = Ray::new(point![from.x, from.y, from.z], vector![0., -1., 0.]);
        let (_, hit) = query.cast_ray_and_get_normal(&ray, distance, false)?;
        Some((
            from - Vec3::Y * hit.time_of_impact,
            Vec3::from_array(hit.normal.into()),
        ))
    }
}
