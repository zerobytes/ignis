//! Version 29: vehicles at runtime. Seats hold actors; each tick, before
//! characters move, the driver's input (a player's), the route (an NPC
//! driver's, or nobody's when driverless) or nothing steers the vehicle, and
//! every occupant is carried to its seat.
use super::*;
use crate::mechanics::Action as MechanicsAction;
use pg::vehicles::{Vehicle, VehicleBody, VehicleDrive};

/// Where a vehicle is: position, rotation of its frame, velocity.
struct Pose {
    at: Vec3,
    rotation: glam::Quat,
    velocity: Vec3,
    /// Its driving direction on the ground plane.
    forward: Vec3,
    /// Actor frames put x to the right (as carried actors do).
    mirror: bool,
}
impl Pose {
    /// A point given in the vehicle's frame, in the world.
    fn point(&self, offset: Vec3) -> Vec3 {
        let o = if self.mirror {
            Vec3::new(-offset.x, offset.y, offset.z)
        } else {
            offset
        };
        self.at + self.rotation * o
    }
}

impl Simulation {
    fn vehicle(&self, i: usize) -> &Vehicle {
        &self.programs.document.vehicles[i]
    }

    fn vehicle_pose(&self, i: usize) -> Option<Pose> {
        match &self.vehicle(i).body {
            VehicleBody::Actor { entity } => {
                let at = self.entity_position(entity)?;
                if self
                    .actor_slot_by_id(entity)
                    .is_some_and(|a| self.vitality.dead(a as usize))
                {
                    return None;
                }
                let forward = self
                    .actor_facing(entity)
                    .map(|f| Vec3::new(f.x, 0., f.z).normalize_or(Vec3::Z))
                    .unwrap_or(Vec3::Z);
                let velocity = self.handles.get(entity).map_or(Vec3::ZERO, |h| {
                    let v = self.bodies[*h].linvel();
                    Vec3::new(v.x, v.y, v.z)
                });
                Some(Pose {
                    at,
                    rotation: glam::Quat::from_rotation_arc(Vec3::Z, forward),
                    velocity,
                    forward,
                    mirror: true,
                })
            }
            VehicleBody::Mechanics { body, forward } => {
                let h = self.mechanics_handle(body)?;
                let rb = &self.bodies[h];
                let t = rb.translation();
                let r = rb.rotation();
                let rotation = glam::Quat::from_xyzw(r.i, r.j, r.k, r.w);
                let v = rb.linvel();
                let f = rotation * Vec3::from(*forward);
                Some(Pose {
                    at: Vec3::new(t.x, t.y, t.z),
                    rotation,
                    velocity: Vec3::new(v.x, v.y, v.z),
                    forward: Vec3::new(f.x, 0., f.z).normalize_or(Vec3::Z),
                    mirror: false,
                })
            }
        }
    }

    fn vehicle_index(&self, id: &str) -> Option<usize> {
        self.programs
            .document
            .vehicles
            .iter()
            .position(|v| v.id == id)
    }

    /// Seat of an occupant: vehicle index and seat index.
    fn seat_of(&self, actor: &str) -> Option<(usize, usize)> {
        let (vehicle, seat) = self.programs.seats.get(actor)?;
        let v = self.vehicle_index(vehicle)?;
        let s = self.vehicle(v).seats.iter().position(|x| x.id == *seat)?;
        Some((v, s))
    }

    /// The vehicle the actor steers now (it sits in a driver seat).
    pub(crate) fn driven_vehicle(&self, actor: &str) -> Option<usize> {
        if self.programs.seats.is_empty() {
            return None;
        }
        let (v, s) = self.seat_of(actor)?;
        self.vehicle(v).seats[s].driver.then_some(v)
    }

    /// Actors seated now (they do not move by themselves).
    pub(crate) fn seated(&self) -> impl Iterator<Item = &String> {
        self.programs.seats.keys()
    }

    fn occupant(&self, v: usize, seat: usize) -> Option<&String> {
        let vehicle = &self.vehicle(v).id;
        let seat = &self.vehicle(v).seats[seat].id;
        self.programs
            .seats
            .iter()
            .find(|(_, (a, b))| a == vehicle && b == seat)
            .map(|(actor, _)| actor)
    }

    fn vehicle_body_name(&self, v: usize) -> &str {
        match &self.vehicle(v).body {
            VehicleBody::Actor { entity } => entity,
            VehicleBody::Mechanics { body, .. } => body,
        }
    }

    /// Gets `actor` into the nearest vehicle in range with a free seat
    /// (`vehicle` and `seat` narrow it down). False when none fits.
    pub(crate) fn board(&mut self, actor: &str, vehicle: Option<&str>, seat: Option<&str>) -> bool {
        if self.programs.seats.contains_key(actor)
            || self
                .actor_slot_by_id(actor)
                .is_none_or(|a| self.vitality.dead(a as usize))
        {
            return false;
        }
        let Some(at) = self.entity_position(actor) else {
            return false;
        };
        let mut best: Option<(f32, usize, usize)> = None;
        for v in 0..self.programs.document.vehicles.len() {
            let def = self.vehicle(v);
            if vehicle.is_some_and(|id| def.id != id) || self.vehicle_body_name(v) == actor {
                continue;
            }
            let Some(pose) = self.vehicle_pose(v) else {
                continue;
            };
            let d = pose.at.distance(at);
            if d > def.enter_range || best.is_some_and(|(b, _, _)| d >= b) {
                continue;
            }
            let free = (0..def.seats.len()).find(|&s| {
                seat.is_none_or(|id| def.seats[s].id == id) && self.occupant(v, s).is_none()
            });
            if let Some(s) = free {
                best = Some((d, v, s));
            }
        }
        let Some((_, v, s)) = best else {
            return false;
        };
        let (vehicle, seat) = (
            self.vehicle(v).id.clone(),
            self.vehicle(v).seats[s].id.clone(),
        );
        self.programs.motions.retain(|m| m.actor != actor);
        if let Some(n) = self.navigation.get_mut(actor) {
            n.idle();
        }
        self.programs
            .seats
            .insert(actor.to_string(), (vehicle.clone(), seat));
        let to = self.seat_position(v, s).unwrap_or(at);
        self.displaced(actor, "board", at, to, &vehicle);
        true
    }

    fn seat_position(&self, v: usize, s: usize) -> Option<Vec3> {
        let pose = self.vehicle_pose(v)?;
        let offset = Vec3::from(self.vehicle(v).seats[s].offset);
        Some(pose.point(offset))
    }

    /// Gets `actor` out at its seat's exit, on the ground. False when it sits
    /// nowhere.
    pub(crate) fn alight(&mut self, actor: &str) -> bool {
        let Some(place) = self.seat_of(actor) else {
            return self.programs.seats.remove(actor).is_some();
        };
        self.programs.seats.remove(actor);
        let (v, s) = place;
        let vehicle = self.vehicle(v).id.clone();
        let from = self.entity_position(actor).unwrap_or(Vec3::ZERO);
        if let Some(pose) = self.vehicle_pose(v) {
            let seat = &self.vehicle(v).seats[s];
            let exit = seat.exit.map(Vec3::from).unwrap_or_else(|| {
                let o = Vec3::from(seat.offset);
                let side = if o.x < 0. { -1. } else { 1. };
                Vec3::new(o.x + side * 1.5, o.y, o.z)
            });
            let spot = pose.point(exit);
            let found =
                (0..12).find_map(|k| self.landing(actor, spot + Vec3::Y * (0.25 * k as f32), 8.));
            self.place(actor, found.unwrap_or(spot));
        }
        let to = self.entity_position(actor).unwrap_or(from);
        self.displaced(actor, "alight", from, to, &vehicle);
        true
    }

    /// Before characters move: frees the seats of the dead and of lost
    /// vehicles, steers every vehicle and carries occupants to their seats.
    pub(crate) fn step_vehicles(&mut self) {
        let inputs = std::mem::take(&mut self.programs.vehicle_inputs);
        if self.programs.document.vehicles.is_empty() {
            return;
        }
        let gone: Vec<String> = self
            .programs
            .seats
            .keys()
            .filter(|a| {
                self.actor_slot_by_id(a)
                    .is_none_or(|s| self.vitality.dead(s as usize))
                    || self
                        .seat_of(a)
                        .is_none_or(|(v, _)| self.vehicle_pose(v).is_none())
            })
            .cloned()
            .collect();
        for actor in gone {
            self.alight(&actor);
        }
        let mut driven = BTreeMap::new();
        for v in 0..self.programs.document.vehicles.len() {
            let Some(pose) = self.vehicle_pose(v) else {
                continue;
            };
            let driver = (0..self.vehicle(v).seats.len())
                .find(|&s| self.vehicle(v).seats[s].driver && self.occupant(v, s).is_some())
                .and_then(|s| self.occupant(v, s).cloned());
            let player = driver.as_ref().and_then(|d| {
                let slot = self.actor_slot_by_id(d)? as usize;
                self.players.iter().any(|p| p.actor == slot).then_some(slot)
            });
            let input = match (&driver, player) {
                (Some(_), Some(_)) => Some(
                    inputs
                        .iter()
                        .find(|(i, _)| *i == v)
                        .map_or(Vec3::ZERO, |(_, d)| *d),
                ),
                (Some(_), None) => self.route_input(v, &pose),
                (None, _) if self.vehicle(v).route.as_ref().is_some_and(|r| r.driverless) => {
                    self.route_input(v, &pose)
                }
                _ => None,
            };
            let id = self.vehicle(v).id.clone();
            match input {
                Some(input) => {
                    driven.insert(id, true);
                    self.steer_vehicle(v, &pose, input);
                }
                None => {
                    // Parked (or just let go): wheels brake once and hold.
                    if self.programs.vehicles_driven.get(&id) != Some(&false) {
                        self.steer_vehicle(v, &pose, Vec3::ZERO);
                    }
                    driven.insert(id, false);
                }
            }
        }
        self.programs.vehicles_driven = driven;
        let seated: Vec<(String, usize, usize)> = self
            .programs
            .seats
            .keys()
            .filter_map(|a| self.seat_of(a).map(|(v, s)| (a.clone(), v, s)))
            .collect();
        for (actor, v, s) in seated {
            let Some(pose) = self.vehicle_pose(v) else {
                continue;
            };
            let offset = Vec3::from(self.vehicle(v).seats[s].offset);
            let velocity = match self.programs.vehicle_velocity.get(&self.vehicle(v).id) {
                Some(&v) => v,
                None => pose.velocity,
            };
            self.carry(&actor, pose.point(offset) + velocity * FIXED_DT);
            let f = [pose.forward.x, pose.forward.z];
            if let Some(n) = self.npcs.get_mut(&actor) {
                n.face_velocity(f);
            } else if let Some(h) = self.programs.headings.get_mut(&actor) {
                *h = f;
            }
        }
        self.programs.vehicle_velocity.clear();
    }

    /// The input that follows the route, braking for what is ahead; None when
    /// the vehicle has none.
    fn route_input(&mut self, v: usize, pose: &Pose) -> Option<Vec3> {
        let route = self.vehicle(v).route.clone()?;
        let id = self.vehicle(v).id.clone();
        let mut next = self.programs.routes.get(&id).copied().unwrap_or(0);
        let flat = |p: Vec3| Vec3::new(p.x, 0., p.z);
        while next < route.points.len()
            && flat(Vec3::from(route.points[next]) - pose.at).length() <= route.arrive
        {
            next += 1;
            if next == route.points.len() && route.looping {
                next = 0;
                break;
            }
        }
        self.programs.routes.insert(id, next);
        let Some(target) = route.points.get(next) else {
            return Some(Vec3::ZERO);
        };
        let dir = flat(Vec3::from(*target) - pose.at).normalize_or_zero();
        if route.stop_distance > 0. && self.blocked_ahead(v, pose.at, dir, route.stop_distance) {
            return Some(Vec3::ZERO);
        }
        Some(dir * route.throttle)
    }

    /// An actor (not aboard) or another vehicle within `range` ahead.
    fn blocked_ahead(&self, v: usize, at: Vec3, dir: Vec3, range: f32) -> bool {
        let own = &self.vehicle(v).id;
        let body = self.vehicle_body_name(v);
        let ahead = |p: Vec3| {
            let rel = Vec3::new(p.x - at.x, 0., p.z - at.z);
            let d = rel.length();
            d > 0.01 && d < range && rel.dot(dir) / d > 0.7
        };
        for (a, &index) in self.actors.actors.iter().enumerate() {
            if self.vitality.dead(a) {
                continue;
            }
            let actor = &self.scene.entities[index as usize].id;
            if actor == body
                || self
                    .programs
                    .seats
                    .get(actor)
                    .is_some_and(|(vehicle, _)| vehicle == own)
            {
                continue;
            }
            if self.entity_position(actor).is_some_and(ahead) {
                return true;
            }
        }
        (0..self.programs.document.vehicles.len())
            .filter(|&o| o != v)
            .any(|o| self.vehicle_pose(o).is_some_and(|p| ahead(p.at)))
    }

    /// Turns a ground-plane input (length up to 1) into the vehicle's drive.
    fn steer_vehicle(&mut self, v: usize, pose: &Pose, input: Vec3) {
        let input = Vec3::new(input.x, 0., input.z).clamp_length_max(1.);
        match self.vehicle(v).drive.clone() {
            VehicleDrive::Steer { speed } => {
                let VehicleBody::Actor { entity } = self.vehicle(v).body.clone() else {
                    return;
                };
                let velocity = input * speed;
                self.drive(&entity, velocity);
                if velocity.length() > 0.01
                    && let Some(n) = self.npcs.get_mut(&entity)
                {
                    n.face_velocity([velocity.x, velocity.z]);
                }
                let id = self.vehicle(v).id.clone();
                self.programs.vehicle_velocity.insert(id, velocity);
            }
            VehicleDrive::Wheels {
                motors,
                steering,
                belts,
            } => {
                let magnitude = input.length();
                let (throttle, steer) = if magnitude < 0.01 {
                    (0., 0.)
                } else {
                    let d = input / magnitude;
                    let f = pose.forward;
                    let right = Vec3::new(-f.z, 0., f.x);
                    let (cos, side) = (d.dot(f), d.dot(right));
                    let lock = std::f32::consts::FRAC_PI_4;
                    if cos < -0.3 {
                        // Behind: back up, the rear turning toward it.
                        (-magnitude, -(side.atan2(-cos) / lock).clamp(-1., 1.))
                    } else {
                        (magnitude, (side.atan2(cos) / lock).clamp(-1., 1.))
                    }
                };
                for m in motors {
                    let _ = self.queue_mechanics(MechanicsAction::Drive {
                        link: m.link,
                        position: None,
                        velocity: Some(throttle * m.degrees_per_second),
                    });
                }
                for s in steering {
                    let _ = self.queue_mechanics(MechanicsAction::Drive {
                        link: s.link,
                        position: Some(steer * s.max_degrees),
                        velocity: None,
                    });
                }
                for b in belts {
                    let speed = (b.speed * (throttle - b.side * steer))
                        .clamp(-b.speed.abs(), b.speed.abs());
                    let _ = self.queue_mechanics(MechanicsAction::Belt {
                        body: b.body,
                        speed,
                    });
                }
            }
        }
    }

    /// Occupant and vehicle colliders that must not touch: each occupant
    /// against its vehicle and everything linked to it.
    pub(crate) fn seat_contact_sets(&self) -> Vec<(Vec<String>, Vec<String>)> {
        self.programs
            .seats
            .keys()
            .filter_map(|actor| {
                let (v, _) = self.seat_of(actor)?;
                let body = self.vehicle_body_name(v);
                let parts = match &self.vehicle(v).body {
                    VehicleBody::Mechanics { .. } => self.mechanics_connected(body),
                    VehicleBody::Actor { .. } => vec![body.to_string()],
                };
                Some((vec![actor.clone()], parts))
            })
            .collect()
    }

    /// Vehicles, their seats and who sits in them.
    pub(crate) fn inspect_vehicles(&self) -> Json {
        let vehicles: Vec<Json> = (0..self.programs.document.vehicles.len())
            .map(|v| {
                let def = self.vehicle(v);
                let pose = self.vehicle_pose(v);
                json!({
                    "id": def.id,
                    "position": pose.as_ref().map(|p| p.at.to_array()),
                    "forward": pose.as_ref().map(|p| p.forward.to_array()),
                    "speed": pose.as_ref().map(|p| Vec3::new(p.velocity.x, 0., p.velocity.z).length()),
                    "driven": self.programs.vehicles_driven.get(&def.id) == Some(&true),
                    "route_next": self.programs.routes.get(&def.id),
                    "seats": (0..def.seats.len()).map(|s| json!({
                        "id": def.seats[s].id,
                        "driver": def.seats[s].driver,
                        "occupant": self.occupant(v, s),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({ "tick": self.tick, "vehicles": vehicles })
    }
}
