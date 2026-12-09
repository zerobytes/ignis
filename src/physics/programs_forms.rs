//! Form colliders (programs version 14): a status whose form sets
//! `collider` resizes the actor's collider as well as its drawing. The
//! newest such form wins. A form that does not fit where the actor stands
//! is refused, and an actor whose form ended keeps the form's collider
//! until its own size fits again. Feet stay at the same height.
use super::*;
use rapier3d::prelude::SharedShape;

/// An actor whose collider is not its authored size.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Resized {
    pub original: [f32; 3],
    pub current: [f32; 3],
}

impl Simulation {
    fn authored_size(&self, actor: &str) -> Option<[f32; 3]> {
        self.scene
            .entities
            .iter()
            .find(|e| e.id == actor)
            .map(|e| e.transform.size)
    }
    /// Collider size of an actor now: a form's, or its own.
    pub(crate) fn actor_size(&self, actor: &str) -> Option<[f32; 3]> {
        match self.programs.resized.get(actor) {
            Some(r) => Some(r.current),
            None => self.authored_size(actor),
        }
    }
    /// The collider size the actor's newest collider form asks for.
    fn wanted_size(&self, actor: &str) -> Option<[f32; 3]> {
        self.statuses_of(actor)
            .filter_map(|(_, d)| d.form.as_ref().filter(|f| f.collider).and_then(|f| f.size))
            .last()
    }
    /// Centre of the actor at `size`, feet where they are now.
    fn resized_centre(&self, actor: &str, size: [f32; 3]) -> Option<Vec3> {
        let &h = self.handles.get(actor)?;
        let t = self.bodies[h].translation();
        let now = self.actor_size(actor)?;
        Some(Vec3::new(t.x, t.y - now[1] * 0.5 + size[1] * 0.5, t.z))
    }
    /// Whether the actor fits at `size` without touching solids other than itself.
    pub(crate) fn form_fits(&self, actor: &str, size: [f32; 3]) -> bool {
        let (Some(&h), Some(c)) = (self.handles.get(actor), self.resized_centre(actor, size))
        else {
            return false;
        };
        let shrink = |v: f32| (v * 0.5 - 0.03).max(0.01);
        let probe = SharedShape::cuboid(shrink(size[0]), shrink(size[1]), shrink(size[2]));
        let mechanics = self.mechanics.rapier_bodies();
        let predicate = |_: ColliderHandle, col: &Collider| {
            col.parent()
                .is_none_or(|b| b != h && !mechanics.contains(&b))
        };
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        query
            .intersect_shape(Isometry::translation(c.x, c.y, c.z), probe.as_ref())
            .next()
            .is_none()
    }
    /// Give the actor's collider `size` (no fit check).
    fn reshape(&mut self, actor: &str, size: [f32; 3]) {
        let Some(index) = self.scene.entities.iter().position(|e| e.id == actor) else {
            return;
        };
        let Some(&h) = self.handles.get(actor) else {
            return;
        };
        let Some(&c) = self.bodies[h].colliders().first() else {
            return;
        };
        let e = &self.scene.entities[index];
        let shape = if e.geometry.is_box() {
            Some(SharedShape::cuboid(
                size[0] / 2.,
                size[1] / 2.,
                size[2] / 2.,
            ))
        } else {
            let vertices = e.geometry.vertices(size).map(|p| point![p.x, p.y, p.z]);
            SharedShape::convex_hull(&vertices)
        };
        let Some(shape) = shape else {
            return;
        };
        // A fresh collider: the contact pairs of the old shape go with it.
        let mut fresh = self.colliders[c].clone();
        fresh.set_shape(shape);
        self.colliders
            .remove(c, &mut self.islands, &mut self.bodies, false);
        let n = self
            .colliders
            .insert_with_parent(fresh, h, &mut self.bodies);
        if let Some(slot) = self.names.remove(&c) {
            self.names.insert(n, slot);
        }
    }
    /// Move the actor to `size`, feet in place, when it fits.
    fn resize_actor(&mut self, actor: &str, size: [f32; 3]) -> bool {
        let (Some(original), Some(centre)) =
            (self.authored_size(actor), self.resized_centre(actor, size))
        else {
            return false;
        };
        if !self.form_fits(actor, size) {
            return false;
        }
        self.reshape(actor, size);
        let h = self.handles[actor];
        let b = &mut self.bodies[h];
        b.set_translation(vector![centre.x, centre.y, centre.z], true);
        if b.is_kinematic() {
            b.set_next_kinematic_translation(vector![centre.x, centre.y, centre.z]);
        }
        if size == original {
            self.programs.resized.remove(actor);
        } else {
            self.programs.resized.insert(
                actor.to_string(),
                Resized {
                    original,
                    current: size,
                },
            );
        }
        true
    }
    /// Bring each actor's collider to what its forms ask for, where it fits.
    pub(crate) fn step_forms(&mut self) {
        if !self.programs.document.uses_form_colliders() && self.programs.resized.is_empty() {
            return;
        }
        let mut actors: BTreeSet<String> = self.programs.resized.keys().cloned().collect();
        let d = self.programs.document.clone();
        for s in &self.programs.statuses {
            if d.statuses[s.status]
                .form
                .as_ref()
                .is_some_and(|f| f.collider)
            {
                actors.insert(s.target.clone());
            }
        }
        for actor in actors {
            let Some(want) = self
                .wanted_size(&actor)
                .or_else(|| self.authored_size(&actor))
            else {
                self.programs.resized.remove(&actor);
                continue;
            };
            if self.actor_size(&actor) != Some(want) {
                self.resize_actor(&actor, want);
            }
        }
    }
    /// After a load: colliders of actors saved in a form.
    pub(crate) fn restore_forms(&mut self) {
        let resized: Vec<_> = self
            .programs
            .resized
            .iter()
            .map(|(a, r)| (a.clone(), r.current))
            .collect();
        for (actor, size) in resized {
            // A native checkpoint keeps the collider; a portable save rebuilds
            // it at the authored size.
            let built = self.handles.get(&actor).and_then(|h| {
                let c = *self.bodies[*h].colliders().first()?;
                let b = self.colliders[c].shape().compute_local_aabb();
                Some(b.maxs - b.mins)
            });
            if built.is_none_or(|e| (0..3).any(|i| (e[i] - size[i]).abs() > 1e-4)) {
                self.reshape(&actor, size);
            }
        }
    }
    pub(crate) fn inspect_forms(&self) -> Json {
        json!(
            self.programs
                .resized
                .iter()
                .map(|(a, r)| (
                    a.clone(),
                    json!({
                        "original": r.original, "current": r.current,
                        "wanted": self.wanted_size(a).unwrap_or(r.original),
                    })
                ))
                .collect::<BTreeMap<_, _>>()
        )
    }
}
