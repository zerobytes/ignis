//! Guided flight of point bodies: homing, piercing, bouncing and returning to
//! the thrower. Programs attach a `Flight` to the bodies they throw; the point
//! step reads it before the swept ray and at each impact.
use super::*;

/// What a homing body turns toward.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) enum Homing {
    /// A scene entity, followed while it exists (the target frozen at cast).
    Entity(String),
    /// A fixed point.
    Point(Vec3),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Flight {
    pub homing: Option<Homing>,
    /// Maximum turn, radians per tick.
    pub turn: f32,
    /// Entities it may still pass through.
    pub pierce: u8,
    /// Surfaces it may still bounce off.
    pub bounce: u8,
    /// Speed kept after a bounce, 0..1.
    pub restitution: f32,
    /// Age, in ticks, after which it flies back to `owner`.
    pub return_after: Option<u32>,
    pub owner: String,
    pub returning: bool,
    /// Entities already hit: never hit twice.
    pub hit: Vec<String>,
}

/// How an impact ends for a guided body.
pub(crate) enum Outcome {
    /// Keep flying with this velocity from this point.
    Continue(Vec3, Vec3),
    /// The template decides (stop, stick or remove).
    Stop,
}

impl Flight {
    /// Velocity after steering for one tick (speed kept).
    pub fn steer(
        &mut self,
        age: u32,
        position: Vec3,
        velocity: Vec3,
        target: Option<Vec3>,
    ) -> Vec3 {
        if self.return_after.is_some_and(|a| age >= a) {
            self.returning = true;
        }
        let Some(goal) = target else {
            return velocity;
        };
        let speed = velocity.length();
        let want = (goal - position).normalize_or_zero();
        if speed < 1e-4 || want == Vec3::ZERO {
            return if self.returning {
                want * speed.max(1.)
            } else {
                velocity
            };
        }
        let have = velocity / speed;
        // Returning bodies turn freely; homing ones by at most `turn`.
        let limit = if self.returning {
            std::f32::consts::PI
        } else {
            self.turn
        };
        let angle = have.dot(want).clamp(-1., 1.).acos();
        let dir = if angle <= limit || angle < 1e-5 {
            want
        } else {
            let axis = have.cross(want).normalize_or(Vec3::Y);
            glam::Quat::from_axis_angle(axis, limit) * have
        };
        dir * speed
    }
    /// The point this body turns toward this tick, if any.
    pub fn goal(&self, sim: &Simulation) -> Option<Vec3> {
        if self.returning {
            return sim.entity_position(&self.owner);
        }
        match self.homing.as_ref()? {
            Homing::Entity(id) => sim.entity_position(id),
            Homing::Point(p) => Some(*p),
        }
    }
    /// An impact at `at` with surface `normal`; `entity` when it hit one.
    pub fn impact(
        &mut self,
        entity: Option<&str>,
        at: Vec3,
        normal: Vec3,
        velocity: Vec3,
    ) -> Outcome {
        if let Some(e) = entity {
            if !self.hit.iter().any(|h| h == e) {
                self.hit.push(e.to_string());
            }
            if self.pierce > 0 {
                self.pierce -= 1;
                return Outcome::Continue(at + velocity.normalize_or_zero() * 0.02, velocity);
            }
        }
        if self.bounce > 0 && normal != Vec3::ZERO {
            self.bounce -= 1;
            let reflected = (velocity - 2. * velocity.dot(normal) * normal) * self.restitution;
            return Outcome::Continue(at + normal * 0.02, reflected);
        }
        if self.returning || self.return_after.is_some() {
            // A returning body is stopped only by reaching its owner.
            self.returning = true;
            return Outcome::Continue(at + normal * 0.02, velocity);
        }
        Outcome::Stop
    }
}

impl Simulation {
    /// Attach guided flight to a point body thrown this tick or later.
    pub(crate) fn set_flight(&mut self, body: &str, flight: Flight) {
        self.mechanics.flights.insert(body.to_string(), flight);
    }
    /// Rapier bodies of entities a guided body has already hit.
    pub(super) fn flight_ignored(&self, body: &str) -> Vec<RigidBodyHandle> {
        self.mechanics.flights.get(body).map_or(vec![], |f| {
            f.hit
                .iter()
                .filter_map(|e| self.handles.get(e).copied())
                .collect()
        })
    }
    /// A returning body that reached its owner is removed.
    pub(super) fn flight_arrived(&self, body: &str, position: Vec3) -> bool {
        self.mechanics.flights.get(body).is_some_and(|f| {
            f.returning
                && self
                    .entity_position(&f.owner)
                    .is_some_and(|p| p.distance(position) < 0.9)
        })
    }
}
