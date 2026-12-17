//! Granular stones inside the ordinary simulation: built from the scene's
//! granular document, stepped once per tick after rigid bodies and mechanics,
//! with events written to the shared mechanics event stream.
use super::*;
use crate::granular::{
    document::{self as g, Action, Region},
    solver::World,
};
use glam::Vec3;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Runtime {
    pub document: Arc<g::Document>,
    pub world: Option<World>,
    pub pending: Vec<Action>,
    /// Actions admitted since the simulation started; replay export refuses them.
    pub actions_total: u64,
    /// Set when the solver failed; the world stops stepping until reset.
    pub halted: Option<String>,
}
impl Runtime {
    pub fn is_active(&self) -> bool {
        !self.document.is_empty()
    }
}

const GRANULAR_TAG: &str = "granular";

impl Simulation {
    pub(crate) fn insert_granular(&mut self) {
        let document = self.scene.granular.clone();
        self.granular = Runtime {
            document: document.clone(),
            ..Default::default()
        };
        if document.is_empty() {
            return;
        }
        match World::new(&document) {
            Ok(world) => self.granular.world = Some(world),
            Err(error) => self.granular.halted = Some(error.to_string()),
        }
    }

    pub(crate) fn queue_granular(&mut self, actions: &[Action]) -> crate::model::Result<()> {
        if self.granular.pending.len() + actions.len() > g::MAX_ACTIONS_PER_TICK {
            return Err(crate::model::invalid("At most64 granular actions per tick"));
        }
        self.granular.pending.extend_from_slice(actions);
        self.granular.actions_total += actions.len() as u64;
        Ok(())
    }

    fn apply_granular_actions(&mut self) {
        let document = self.granular.document.clone();
        let actions = std::mem::take(&mut self.granular.pending);
        let Some(world) = self.granular.world.as_mut() else {
            return;
        };
        for action in actions {
            match action {
                Action::Remove {
                    region,
                    materials,
                    limit,
                    cause,
                } => {
                    world.remove_region(&document, &region, &materials, limit, cause.as_deref());
                }
                Action::RemoveRay {
                    origin,
                    direction,
                    radius,
                    cause,
                } => {
                    let origin = Vec3::from(origin) / world.unit_m;
                    if let Some((index, _)) = world.pick(origin, Vec3::from(direction)) {
                        world.remove(index, radius, cause.as_deref());
                    }
                }
                Action::Impulse {
                    center,
                    radius,
                    speed,
                    up,
                } => {
                    world.impulse(Vec3::from(center), radius, speed, up);
                }
                Action::Release { region, cause } => {
                    world.release_region(&region, cause.as_deref());
                }
                Action::Anchor { region } => {
                    world.anchor_region(&region);
                }
                Action::Spawn {
                    generator,
                    count,
                    above_pile,
                } => {
                    let g = document.generator(&generator).expect("validated generator");
                    world.spawn(&document, g, count.unwrap_or(g.count), above_pile);
                }
            }
        }
    }

    pub(crate) fn granular_after_step(&mut self) {
        if !self.granular.is_active() || self.granular.halted.is_some() {
            return;
        }
        self.apply_granular_actions();
        self.gather_granular_scene();
        let Some(world) = self.granular.world.as_mut() else {
            return;
        };
        let mut failure = None;
        let solving = std::time::Instant::now();
        for _ in 0..world.steps_per_tick {
            if let Err(error) = world.step() {
                failure = Some(error.to_string());
                break;
            }
        }
        self.tick_profile.solver(solving);
        // Reaction impulses from stones on dynamic bodies, at the mean contact point.
        let reactions = std::mem::take(&mut world.reactions);
        for (k, (push, support, weighted, total)) in reactions.into_iter().enumerate() {
            if total <= 0. {
                continue;
            }
            if let Some(handle) = self.granular_bodies.get(k).copied().flatten()
                && let Some(body) = self.bodies.get_mut(handle)
            {
                // Support only stops the body's approach and carries its weight
                // for this tick: no bounce from penetration recovery.
                let magnitude = support.length();
                let support = if magnitude > 1e-9 {
                    let direction = support / magnitude;
                    let v = body.linvel();
                    let along = Vec3::new(v.x, v.y, v.z).dot(direction);
                    let needed = body.mass()
                        * ((-along).max(0.) + 9.81 * crate::model::FIXED_DT * direction.y.max(0.));
                    direction * magnitude.min(needed)
                } else {
                    Vec3::ZERO
                };
                let impulse = push + support;
                let point = weighted / total;
                body.apply_impulse_at_point(
                    vector![impulse.x, impulse.y, impulse.z],
                    point![point.x, point.y, point.z],
                    true,
                );
            }
        }
        world.observe();
        let events = std::mem::take(&mut world.events);
        let tick = self.tick;
        for e in events {
            let material = &world.materials[e.material as usize];
            let mut tags = material.tags.clone();
            tags.push(GRANULAR_TAG.to_owned());
            tags.push(material.id.clone());
            let cause = e.cause.as_deref().map(|c| (c, &[][..]));
            self.mechanics.push(
                tick,
                e.kind,
                &format!("stone:{}", e.stone),
                &tags,
                cause,
                e.position,
                e.value,
            );
        }
        if let Some(error) = failure {
            self.granular.halted = Some(error);
        }
    }

    /// First fixed surface (terrain, landform, fixed mesh or entity) under each
    /// (x, z), casting down from `top` to `bottom`: point and upward normal.
    /// Works while paused; does not depend on the broad phase being stepped.
    pub(crate) fn surface_hits(
        &self,
        points: &[[f32; 2]],
        top: f32,
        bottom: f32,
    ) -> Vec<Option<(Vec3, Vec3)>> {
        let fixed: Vec<(&Collider, rapier3d::parry::bounding_volume::Aabb)> = self
            .colliders
            .iter()
            .filter(|(_, c)| {
                c.is_enabled()
                    && !c.is_sensor()
                    && c.parent().is_none_or(|h| self.bodies.get(h).is_some_and(|b| b.is_fixed()))
            })
            .map(|(_, c)| (c, c.compute_aabb()))
            .collect();
        points
            .iter()
            .map(|&[x, z]| {
                let ray = rapier3d::parry::query::Ray::new(point![x, top, z], vector![0., -1., 0.]);
                let mut best: Option<(f32, Vec3)> = None;
                for (c, aabb) in &fixed {
                    if x < aabb.mins.x || x > aabb.maxs.x || z < aabb.mins.z || z > aabb.maxs.z {
                        continue;
                    }
                    let limit = best.map_or(top - bottom, |b| b.0);
                    if let Some(hit) =
                        c.shape()
                            .cast_ray_and_get_normal(c.position(), &ray, limit, true)
                    {
                        let n = Vec3::new(hit.normal.x, hit.normal.y, hit.normal.z);
                        best = Some((hit.time_of_impact, if n.y < 0. { -n } else { n }));
                    }
                }
                best.map(|(t, n)| (Vec3::new(x, top - t, z), n.normalize_or(Vec3::Y)))
            })
            .collect()
    }

    /// First hit of a ray on the scene's fixed surfaces: point and outward
    /// normal.
    pub(crate) fn surface_ray(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
    ) -> Option<(Vec3, Vec3)> {
        let d = direction.normalize_or_zero();
        if d == Vec3::ZERO {
            return None;
        }
        let ray = rapier3d::parry::query::Ray::new(
            point![origin.x, origin.y, origin.z],
            vector![d.x, d.y, d.z],
        );
        let mut best: Option<(f32, Vec3)> = None;
        for (_, c) in self.colliders.iter() {
            if !c.is_enabled()
                || c.is_sensor()
                || !c
                    .parent()
                    .is_none_or(|h| self.bodies.get(h).is_some_and(|b| b.is_fixed()))
            {
                continue;
            }
            let limit = best.map_or(max_distance, |b| b.0);
            if let Some(hit) = c
                .shape()
                .cast_ray_and_get_normal(c.position(), &ray, limit, true)
            {
                let n = Vec3::new(hit.normal.x, hit.normal.y, hit.normal.z);
                best = Some((hit.time_of_impact, if n.dot(d) > 0. { -n } else { n }));
            }
        }
        best.map(|(t, n)| (origin + d * t, n.normalize_or(-d)))
    }

    /// Scene colliders around the stones and the mechanics media, for this tick.
    fn gather_granular_scene(&mut self) {
        let Some(world) = self.granular.world.as_mut() else {
            return;
        };
        world.media = self
            .mechanics
            .document
            .media
            .iter()
            .map(|m| crate::granular::solver::Medium {
                min: Vec3::from(m.min),
                max: Vec3::from(m.max),
                density: m.density,
                drag_coefficient: m.drag_coefficient,
                flow: Vec3::from(m.flow),
            })
            .collect();
        // Earthwork water: the column each awake stone is in.
        world.stone_media.clear();
        if self.earthwork.document.simulated_water().is_some() {
            let unit = world.unit_m;
            world.stone_media.extend(world.stones.iter().map(|s| {
                if !s.alive || s.sleeping() {
                    return None;
                }
                self.earthwork.water_medium(s.position * unit, 0.).map(|m| {
                    crate::granular::solver::Medium {
                        min: Vec3::from(m.min),
                        max: Vec3::from(m.max),
                        density: m.density,
                        drag_coefficient: m.drag_coefficient,
                        flow: Vec3::from(m.flow),
                    }
                })
            }));
        }
        world.externals.clear();
        world.reactions.clear();
        self.granular_bodies.clear();
        if !world.collide_scene {
            return;
        }
        let Some((min, max)) = world.bounds_m(0.5) else {
            return;
        };
        let unit = world.unit_m;
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default().exclude_sensors(),
        );
        let aabb = rapier3d::parry::bounding_volume::Aabb::new(
            point![min.x, min.y, min.z],
            point![max.x, max.y, max.z],
        );
        for (_, collider) in query.intersect_aabb_conservative(aabb) {
            if !collider.is_enabled() {
                continue;
            }
            let parent = collider
                .parent()
                .and_then(|h| self.bodies.get(h).map(|b| (h, b)));
            let dynamic = parent.is_some_and(|(_, b)| b.is_dynamic());
            let movable = parent.is_some_and(|(_, b)| !b.is_fixed());
            let bounds = collider.compute_aabb();
            world.externals.push(crate::granular::solver::External {
                shape: collider.shared_shape().clone(),
                pose: *collider.position(),
                min: Vec3::new(bounds.mins.x, bounds.mins.y, bounds.mins.z) / unit,
                max: Vec3::new(bounds.maxs.x, bounds.maxs.y, bounds.maxs.z) / unit,
                movable,
                dynamic,
                friction: collider.friction(),
                mass: parent
                    .filter(|_| dynamic)
                    .map_or(f32::INFINITY, |(_, b)| b.mass().max(1e-3)),
                velocity: parent.map_or(Vec3::ZERO, |(_, b)| {
                    let v = b.linvel();
                    Vec3::new(v.x, v.y, v.z)
                }),
            });
            self.granular_bodies
                .push(parent.filter(|_| dynamic).map(|(h, _)| h));
        }
    }

    fn stone_json(world: &World, s: &crate::granular::solver::Stone) -> Value {
        let m = &world.materials[s.material as usize];
        json!({"id":s.id,"template":world.templates[s.template as usize].id,"material":m.id,
            "tags":m.tags,"position":(s.position*world.unit_m).to_array(),"rotation":s.rotation.to_array(),
            "speed":s.velocity().length()*world.unit_m,"resting":s.resting(),"sleeping":s.sleeping(),"anchored":s.anchored()})
    }

    pub fn inspect_granular(&self, stones: bool, region: Option<&Region>, limit: u32) -> Value {
        let r = &self.granular;
        if !r.is_active() {
            return json!({"active":false});
        }
        let Some(world) = &r.world else {
            return json!({"active":true,"halted":r.halted});
        };
        let mut counts = vec![0usize; world.materials.len()];
        for s in world.stones.iter().filter(|s| s.alive) {
            counts[s.material as usize] += 1;
        }
        let materials: Vec<_> = world
            .materials
            .iter()
            .zip(&counts)
            .map(|(m, n)| json!({"id":m.id,"tags":m.tags,"live":n}))
            .collect();
        let templates: Vec<_> = world
            .templates
            .iter()
            .map(|t| json!({"id":t.id,"volume_m3":t.volume_m3,"vertices":t.geometry.positions.len()}))
            .collect();
        let st = &world.stats;
        let mut out = json!({
            "active":true,"halted":r.halted,"tick":self.tick,
            "live":world.alive(),"sleeping":world.sleeping_count(),"anchored":world.anchored_count(),"externals":world.externals.len(),"capacity":world.capacity,"removed_total":world.removed_total,
            "materials":materials,"templates":templates,
            "unit_m":world.unit_m,"steps_per_tick":world.steps_per_tick,"step_seconds":world.step_seconds,
            "top_m":world.top_m(),"pending_actions":r.pending.len(),"actions_total":r.actions_total,
            "stats":{"physics_ms_last_step":st.milliseconds,"moving":st.moving,
                "contact_corrections_last_step":st.contacts,"candidate_pairs_last_step":st.candidates,
                "maximum_penetration_m":st.maximum_penetration*world.unit_m,
                "simulated_seconds":st.simulated_seconds,"query_workers":st.workers,
                "broadphase_ms":st.broadphase_ms,"narrowphase_ms":st.narrowphase_ms,"scene_ms":st.scene_ms,"solve_ms":st.solve_ms},
        });
        if stones {
            let listed: Vec<_> = world
                .stones
                .iter()
                .filter(|s| {
                    s.alive
                        && region.is_none_or(|g| g.contains((s.position * world.unit_m).to_array()))
                })
                .take(limit as usize)
                .map(|s| Self::stone_json(world, s))
                .collect();
            out["stones"] = json!(listed);
        }
        out
    }

    /// First stone hit by a ray given in meters.
    pub fn pick_granular(&self, origin: [f32; 3], direction: [f32; 3]) -> Value {
        let Some(world) = &self.granular.world else {
            return json!({"hit":null});
        };
        let origin = Vec3::from(origin) / world.unit_m;
        match world.pick(origin, Vec3::from(direction)) {
            Some((index, distance)) => json!({"hit":Self::stone_json(world, &world.stones[index]),
                "distance_m":distance*world.unit_m}),
            None => json!({"hit":null}),
        }
    }

    /// Scene meshes plus one instance per live stone, or `None` without stones.
    pub(crate) fn granular_meshes(
        &self,
        base: &crate::meshes::Document,
    ) -> Option<crate::meshes::Document> {
        let world = self.granular.world.as_ref()?;
        let document = &self.granular.document;
        let mut out = base.clone();
        let asset = |t: usize, m: usize| format!("granular/{t}/{m}");
        for (t, template) in world.templates.iter().enumerate() {
            for (m, material) in document.materials.iter().enumerate() {
                out.assets.push(crate::meshes::Asset {
                    id: asset(t, m),
                    geometry: template.geometry.clone(),
                    shading: if template.smooth {
                        crate::meshes::Shading::Smooth
                    } else {
                        crate::meshes::Shading::Flat
                    },
                    material: crate::materials::Material {
                        reflectance: Some(crate::materials::Reflectance {
                            roughness: material.roughness,
                            f0: 0.04,
                            metallic: material.metallic,
                        }),
                        ..Default::default()
                    },
                    rig: None,
                    clips: vec![],
                });
            }
        }
        out.instances.reserve(world.alive());
        for s in world.stones.iter().filter(|s| s.alive) {
            // Small per-stone tint so neighbors of one material stay distinguishable.
            let tint = 0.88 + (s.id.wrapping_mul(17) % 31) as f32 * 0.007;
            let color = document.materials[s.material as usize].color;
            out.instances.push(crate::meshes::Instance {
                id: format!("stone:{}", s.id),
                asset: asset(s.template as usize, s.material as usize),
                position: (s.position * world.unit_m).to_array(),
                rotation: s.rotation.to_array(),
                scale: world.unit_m,
                color: color.map(|c| c * tint),
                playback: None,
                attachment: None,
            });
        }
        Some(out)
    }

    pub(crate) fn granular_boxes(&self, out: &mut Vec<crate::render::RenderBox>) {
        let Some(c) = self.granular.document.container.as_ref() else {
            return;
        };
        if !self.granular.is_active() || !c.visible {
            return;
        }
        out.push(crate::render::RenderBox {
            geometry: Default::default(),
            position: [
                (c.min[0] + c.max[0]) * 0.5,
                // Top 3 mm above the floor plane so it does not fight a scene ground at the same height.
                c.min[1] - 0.047,
                (c.min[2] + c.max[2]) * 0.5,
            ],
            size: [c.max[0] - c.min[0], 0.1, c.max[2] - c.min[2]],
            color: c.color,
        });
    }
}
