//! The existing KCC remains the sole movement authority; only its resident frame changes.
use super::*;
use crate::model::{Result, invalid};

impl Simulation {
    /// Distribute support over a rigid body's footprint. The four vertical
    /// columns share its true volume. Distinct impulses produce pitch and roll.
    pub(super) fn float_in_planet_water(&mut self) {
        let Some(world) = &self.planet else { return };
        let gravity = world.config.document.surface_gravity_mps2 as f32;
        for (_, body) in self.bodies.iter_mut() {
            if !body.is_dynamic() || !body.is_enabled() { continue; }
            let volume: f32 = body.colliders().iter().map(|&h| &self.colliders[h])
                .filter(|c| c.is_enabled() && !c.is_sensor())
                .map(|c| c.shape().mass_properties(1.).mass()).sum();
            if volume <= 0. { continue; }
            let mut total = vector![0., 0., 0.];
            let mut torque = vector![0., 0., 0.];
            for &h in body.colliders() {
                let c = &self.colliders[h];
                if !c.is_enabled() || c.is_sensor() { continue; }
                let bounds = c.compute_aabb();
                let half = bounds.half_extents();
                let center = bounds.center();
                let part = c.shape().mass_properties(1.).mass() * 0.25;
                let mass = body.mass() * part / volume;
                let height = (2. * half.y).max(0.01);
                let area = part / height;
                for (x,z) in [(-0.58,-0.58),(0.58,-0.58),(-0.58,0.58),(0.58,0.58)] {
                    let p = point![center.x + x * half.x, center.y, center.z + z * half.z];
                    let Some(water) = world.water_surface(glam::Vec3::new(p.x,p.y,p.z)) else {continue};
                    let v = body.velocity_at_point(&p);
                    let v = glam::Vec3::new(v.x,v.y,v.z);
                    let lift = water.support_n(bounds.mins.y, height, area, mass, v, gravity);
                    if lift <= 0. { continue; }
                    let [sx, sz] = water.gradient;
                    let flow = glam::Vec3::from(water.velocity_m_s);
                    let drag = (flow-v) * (mass*1.4);
                    let impulse = vector![drag.x-0.22*lift*sx,lift,drag.z-0.22*lift*sz] * super::FIXED_DT;
                    total += impulse;
                    torque += (p - body.center_of_mass()).cross(&impulse);
                }
            }
            if total.y > 0. {
                body.apply_impulse(total, true);
                body.apply_torque_impulse(torque, true);
            }
        }
    }

    /// Use live body transforms, including the just-rebased character. Ignore
    /// sensors, disabled bodies and objects clear of the water column.
    pub(crate) fn current_obstacles(&self, out: &mut Vec<crate::planet::hydrography::Obstacle>) {
        let Some(world) = &self.planet else { return };
        if world.channel_wake_strength == 0. {
            return;
        }
        for h in self.handles.values() {
            let body = &self.bodies[*h];
            if !body.is_enabled() {
                continue;
            }
            for &handle in body.colliders() {
                let collider = &self.colliders[handle];
                if !collider.is_enabled() || collider.is_sensor() {
                    continue;
                }
                let pose =
                    *body.position() * collider.position_wrt_parent().copied().unwrap_or_default();
                let bounds = collider.shape().compute_aabb(&pose);
                let lo = glam::Vec3::from(<[f32; 3]>::from(bounds.mins.coords));
                let hi = glam::Vec3::from(<[f32; 3]>::from(bounds.maxs.coords));
                let center = (lo + hi) * 0.5;
                if center.x.hypot(center.z) >= 96. {
                    continue;
                }
                let Some((surface, depth, current)) = world.current_column(center) else {
                    continue;
                };
                let velocity = glam::Vec3::from(<[f32; 3]>::from(*body.linvel()));
                // Preserve the immersed height, but keep the wetted width
                // independent of yaw (a rotated world AABB grows at 45°).
                let size = collider.shape().compute_local_aabb().half_extents();
                let extents = glam::Vec3::new(size.x, (hi.y - lo.y) * 0.5, size.z);
                if let Some(obstacle) = crate::planet::hydrography::Obstacle::wet(
                    center - extents, center + extents, surface, depth, velocity, current,
                    world.config.document.surface_gravity_mps2 as f32,
                ) {
                    out.push(obstacle);
                }
            }
        }
        if let Some(boat) = &world.boat {
            boat.obstacles(world, out);
        }
        world.fixed_obstacles(out);
        for b in out {
            b.blockage *= world.channel_wake_strength;
        }
    }

    /// The same swept KCC query sees both the terrain and the woody axes.
    /// Only nearby segments become shapes. Include the entire possible slide
    /// distance, even if a fast step is redirected by another obstacle.
    pub(super) fn prepare_wood_collision(&mut self) {
        let Some(world) = self.planet.as_mut() else {
            return;
        };
        let mut spans = Vec::new();
        let first_prop = world.terrain_material_count();
        let state = &self.character_controllers[&world.config.actor];
        let entity = &self.scene.entities[state.entity_index as usize];
        let emitter = crate::contact_force::Emitter::read(&self.components, entity);
        if let Some(contact) = world.contact.as_mut()
            && ((contact.settings.solid_wood && emitter.collides())
                || (contact.settings.branches && (emitter.active() || emitter.collides())))
            && let Some(env) = &world.environment
        {
            let config = entity.character_controller.unwrap();
            let half = glam::Vec3::from(entity.transform.size) * 0.5;
            let [x, z] = state.requested_velocity;
            let distance = glam::Vec3::new(x, state.vertical_velocity, z).length() * FIXED_DT;
            let margin = distance + config.offset + config.snap_distance + 0.1;
            let frame = env.wind_frame(world.anchor);
            let wind = self.wind.field.at_time(self.tick as f64 / 60.);
            spans = env.wood.nearby(
                &world.meshes.instances[first_prop..],
                crate::botany::contact::wood::Body {
                    center: glam::Vec3::Y * half.y,
                    shapes: contact.contact_shapes(),
                    half,
                    margin,
                    // Intent is still available here even when the sweep rejects motion.
                    velocity: glam::Vec3::new(x, 0., z),
                    strength: if contact.settings.branches && emitter.active() {
                        emitter.strength
                    } else {
                        0.
                    },
                    flexible: contact.settings.branches,
                    solid: contact.settings.solid_wood && emitter.collides(),
                },
                &mut contact.wood,
                |pos| {
                    frame.map_or(glam::Vec3::ZERO, |f| {
                        let v = wind.sample(f.origin + f.rotation * pos.as_dvec3());
                        let v = f.rotation.inverse() * v;
                        glam::Vec3::new(v.x as f32, 0., v.z as f32)
                    })
                },
            );
            contact.wood_hits = 0;
            contact.wood_spans = spans.len();
        } else if let Some(contact) = world.contact.as_mut() {
            contact.wood = Default::default();
            contact.wood_spans = 0;
            contact.wood_hits = 0;
        }
        if spans.is_empty() {
            if let Some(h) = self.wood_collider.take() {
                self.colliders
                    .remove(h, &mut self.islands, &mut self.bodies, false);
            }
            return;
        }
        let wood = SharedShape::compound(spans);
        if let Some(h) = self.wood_collider {
            self.colliders[h].set_position(Isometry::identity());
            self.colliders[h].set_shape(wood);
        } else {
            self.wood_collider = Some(self.colliders.insert(ColliderBuilder::new(wood)));
        }
    }

    pub(crate) fn set_planet_horizon(
        &mut self,
        horizon: Option<crate::planet::horizon::Horizon>,
    ) -> Result<()> {
        self.planet
            .as_mut()
            .ok_or_else(|| invalid("Planet runtime required for a finite horizon"))?
            .set_horizon(horizon)?;
        // A paused actor can have moved since the last residence plan. Publish
        // the same physical tile set that the successful candidate now uses.
        self.sync_planet_surfaces();
        self.publish_surface_aabbs();
        Ok(())
    }
    pub(crate) fn enable_planet(
        &mut self,
        config: crate::planet::runtime::Config,
        light: &crate::model::Light,
    ) -> Result<()> {
        let entity = self
            .scene
            .entities
            .iter()
            .find(|e| e.id == config.actor)
            .ok_or_else(|| invalid("Planet player missing"))?;
        let half = entity.transform.size[1] * 0.5;
        let candidate = crate::planet::runtime::World::new(config, light, half)?;
        let actor = candidate.config.actor.clone();
        let body = &mut self.bodies[self.handles[&actor]];
        body.set_position(Isometry::translation(0., half, 0.), true);
        body.set_next_kinematic_position(*body.position());
        body.set_linvel(Vector::zeros(), true);
        self.planet = Some(Box::new(candidate));
        self.sync_planet_surfaces();
        self.publish_surface_aabbs();
        Ok(())
    }
    pub(crate) fn prepare_planet_step(&mut self) -> Result<()> {
        if let Some(world) = self.planet.as_mut()
            && world.prepare(false)?
        {
            self.sync_planet_surfaces();
            self.publish_surface_aabbs();
        }
        if let Some(world) = self.planet.as_mut() {
            world.prepare_grass()?;
        }
        Ok(())
    }
    fn sync_planet_surfaces(&mut self) {
        self.sync_surfaces(None);
    }

    pub(super) fn sync_surfaces(&mut self, replacement: Option<&[crate::surfaces::Surface]>) {
        let surfaces = replacement.unwrap_or_else(|| &self.planet.as_ref().expect("planet enabled").surfaces);
        self.surface_bodies.retain(|id, &mut handle| {
            if surfaces.iter().any(|s| s.id == *id) {
                return true;
            }
            self.bodies.remove(
                handle,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulse,
                &mut self.multibody,
                true,
            );
            false
        });
        for surface in surfaces {
            let handle = if let Some(&h) = self.surface_bodies.get(&surface.id) {
                h
            } else {
                let h = self
                    .bodies
                    .insert(RigidBodyBuilder::fixed().pose(surface.pose));
                self.colliders.insert_with_parent(
                    ColliderBuilder::new(surface.shape.clone())
                        .friction(0.7)
                        .restitution(0.),
                    h,
                    &mut self.bodies,
                );
                self.surface_bodies.insert(surface.id.clone(), h);
                h
            };
            let body = &mut self.bodies[handle];
            body.set_position(surface.pose, false);
            self.colliders[body.colliders()[0]].set_position(surface.pose);
        }
        if self.physical_surfaces.len() == surfaces.len()
            && self
                .physical_surfaces
                .iter()
                .zip(surfaces)
                .all(|(a, b)| a.id == b.id)
        {
            for (a, b) in self.physical_surfaces.iter_mut().zip(surfaces) {
                a.pose = b.pose;
            }
        } else {
            self.physical_surfaces.clear();
            self.physical_surfaces.extend_from_slice(surfaces);
        }
    }
    pub(super) fn publish_surface_aabbs(&mut self) {
        let params = IntegrationParameters {
            dt: FIXED_DT,
            ..Default::default()
        };
        for (h, c) in self.colliders.iter() {
            if c.is_enabled() {
                self.broad.set_aabb(&params, h, c.compute_aabb());
            }
        }
    }
    pub(crate) fn transport_planet_after_step(&mut self) {
        let Some(world) = self.planet.as_mut() else {
            return;
        };
        let entity = self
            .scene
            .entities
            .iter()
            .find(|e| e.id == world.config.actor)
            .expect("planet player");
        let id = &entity.id;
        let half = entity.transform.size[1] * 0.5;
        let body = &mut self.bodies[self.handles[id]];
        let previous = world.anchor;
        let q = world.transport((*body.translation()).into(), half);
        if let Some(swell) = &mut world.swell {
            swell.tick = self.tick;
        }
        world.advance_shore();
        if let Some(h) = self.wood_collider {
            let [x, y, z, w] = q.as_quat().to_array();
            self.colliders[h].set_position(Isometry::from_parts(
                Translation::from(previous.origin_in(world.anchor).as_vec3().to_array()),
                rapier3d::na::UnitQuaternion::new_normalize(rapier3d::na::Quaternion::new(
                    w, x, y, z,
                )),
            ));
        }
        let emitter = crate::contact_force::Emitter::read(&self.components, entity);
        let size = entity.transform.size;
        let footprint = emitter.collides().then_some(0.5 * size[0].min(size[2]));
        let grounded = self.character_controllers.get(id)
            .is_some_and(|state| state.grounded && !state.airborne);
        world.advance_precipitation(previous, self.tick, &self.wind.field, footprint, grounded);

        let velocity = (q * glam::DVec3::new(
            f64::from(body.linvel().x),
            f64::from(body.linvel().y),
            f64::from(body.linvel().z),
        ))
        .as_vec3();
        body.set_position(Isometry::translation(0., half, 0.), true);
        body.set_next_kinematic_position(*body.position());
        body.set_linvel(vector![velocity.x, velocity.y, velocity.z], true);
        if let Some(contact) = &mut world.contact {
            let sample = emitter.sample(glam::Vec3::Y * half, velocity);
            contact.step(previous, world.anchor, sample);
            if let Some(boat) = &world.boat {
                contact.helm(boat.attitude());
            }
        }
        // Re-express the previous intentions too; they are observations, not an extra move.
        if let Some(state) = self.character_controllers.get_mut(id) {
            for value in [
                &mut state.desired_translation,
                &mut state.corrected_translation,
            ] {
                *value = (q * glam::DVec3::from(value.map(f64::from)))
                    .as_vec3()
                    .to_array();
            }
        }
        self.sync_planet_surfaces();
        self.publish_surface_aabbs();
    }
}
