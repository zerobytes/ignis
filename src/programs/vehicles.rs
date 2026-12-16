//! Version 29: vehicles, any way to travel that is not the actor itself (a
//! mount, a carriage, a car, a boat, a tracked machine). A vehicle is a body
//! with seats: an actor (it walks or swims like one) or a mechanics body (its
//! wheels, belts and steering hinges move it). The actor in a driver seat
//! steers it with its own input; an NPC driver, or nobody when the route
//! says so, follows the vehicle's route.
use super::{Document, label};
use crate::model::{Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_VEHICLES: usize = 256;
pub const MAX_SEATS: usize = 16;
pub const MAX_ROUTE: usize = 64;
pub const MAX_PARTS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Vehicle {
    pub id: String,
    pub body: VehicleBody,
    /// 1..16 seats; occupants ride at the offset, in the vehicle's frame.
    pub seats: Vec<Seat>,
    /// How far from the vehicle an actor can get in, 0.5..20 m.
    #[serde(default = "enter_range")]
    pub enter_range: f32,
    pub drive: VehicleDrive,
    /// Driven by an NPC (or by nobody, when `driverless`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
}
fn enter_range() -> f32 {
    3.
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VehicleBody {
    /// An actor: a horse, a creature, a carriage modelled as an actor. Its
    /// frame is its facing: x right, y up, z forward.
    Actor { entity: String },
    /// A mechanics body (an assembly part such as `carro.chassi`). Its frame
    /// is the body's own; `forward` is the axis it drives along.
    Mechanics {
        body: String,
        #[serde(default = "forward")]
        forward: [f32; 3],
    },
}
fn forward() -> [f32; 3] {
    [0., 0., 1.]
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    pub id: String,
    /// Where the occupant's centre rides, in the vehicle frame, ±10 m.
    pub offset: [f32; 3],
    /// Its occupant steers the vehicle.
    #[serde(default)]
    pub driver: bool,
    /// Where the occupant gets out, in the vehicle frame (beside the seat
    /// when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VehicleDrive {
    /// The actor body moves where the driver asks, at up to `speed` m/s,
    /// facing where it goes (a mount, a swimming creature, a cart).
    Steer { speed: f32 },
    /// Mechanics parts: motors spin with the throttle, steering hinges turn
    /// toward the asked direction, belts run (and turn by speed difference).
    Wheels {
        #[serde(default)]
        motors: Vec<WheelMotor>,
        #[serde(default)]
        steering: Vec<SteeringLink>,
        #[serde(default)]
        belts: Vec<BeltSide>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WheelMotor {
    /// A link with a motor (`drive` action), e.g. `carro.roda_te`.
    pub link: String,
    /// Speed at full throttle forward, degrees per second (its sign turns
    /// the wheel the right way), |v| <= 7200.
    pub degrees_per_second: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SteeringLink {
    pub link: String,
    /// Hinge angle at full lock to the right, ±80°.
    pub max_degrees: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BeltSide {
    /// A body with a belt.
    pub body: String,
    /// Surface speed at full throttle, ±50 m/s.
    pub speed: f32,
    /// -1 left, 1 right: turning right speeds up the left side.
    pub side: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Route {
    /// 2..64 waypoints, followed in order.
    pub points: Vec<[f32; 3]>,
    /// Share of full throttle, 0.05..1.
    #[serde(default = "one")]
    pub throttle: f32,
    /// A waypoint is reached within this, 0.5..20 m.
    #[serde(default = "arrive")]
    pub arrive: f32,
    /// Back to the first point after the last.
    #[serde(default, rename = "loop")]
    pub looping: bool,
    /// Brakes while an actor or another vehicle is ahead within this
    /// (0: never), 0..50 m.
    #[serde(default)]
    pub stop_distance: f32,
    /// Follows it with nobody in the driver seat.
    #[serde(default)]
    pub driverless: bool,
}
fn one() -> f32 {
    1.
}
fn arrive() -> f32 {
    2.
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

pub fn uses(d: &Document) -> bool {
    !d.vehicles.is_empty()
}

pub fn validate(d: &Document, scene: &Scene) -> Result<()> {
    let err = |id: &str, m: &str| Err(invalid(format!("Vehicle {id}: {m}")));
    if d.vehicles.len() > MAX_VEHICLES {
        return Err(invalid("At most 256 vehicles"));
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut bodies = std::collections::BTreeSet::new();
    for v in &d.vehicles {
        if !label(&v.id) || !ids.insert(v.id.as_str()) {
            return Err(invalid(format!("Vehicle ids are unique labels ({})", v.id)));
        }
        match &v.body {
            VehicleBody::Actor { entity } => {
                if !scene
                    .entities
                    .iter()
                    .any(|e| e.id == *entity && (e.npc.is_some() || e.body.is_some()))
                {
                    return err(&v.id, "its actor body must be an entity with a body");
                }
                if !bodies.insert(entity.as_str()) {
                    return err(&v.id, "one vehicle per body");
                }
            }
            VehicleBody::Mechanics { body, forward } => {
                if !label(body) || !finite(forward) || glam::Vec3::from(*forward).length() < 0.1 {
                    return err(&v.id, "a mechanics body label and a forward axis");
                }
                if !bodies.insert(body.as_str()) {
                    return err(&v.id, "one vehicle per body");
                }
            }
        }
        if v.seats.is_empty() || v.seats.len() > MAX_SEATS {
            return err(&v.id, "1..16 seats");
        }
        let mut seats = std::collections::BTreeSet::new();
        for s in &v.seats {
            if !label(&s.id)
                || !seats.insert(s.id.as_str())
                || !finite(&s.offset)
                || s.offset.iter().any(|x| x.abs() > 10.)
                || s.exit
                    .is_some_and(|e| !finite(&e) || e.iter().any(|x| x.abs() > 10.))
            {
                return err(&v.id, "seats have unique ids and offsets within ±10 m");
            }
        }
        if !(0.5..=20.).contains(&v.enter_range) {
            return err(&v.id, "enter_range 0.5..20 m");
        }
        let ok = match (&v.drive, &v.body) {
            (VehicleDrive::Steer { speed }, VehicleBody::Actor { .. }) => {
                (0.1..=100.).contains(speed)
            }
            (
                VehicleDrive::Wheels {
                    motors,
                    steering,
                    belts,
                },
                VehicleBody::Mechanics { .. },
            ) => {
                motors.len() + steering.len() + belts.len() <= MAX_PARTS
                    && !(motors.is_empty() && belts.is_empty())
                    && motors
                        .iter()
                        .all(|m| label(&m.link) && m.degrees_per_second.abs() <= 7200.)
                    && steering
                        .iter()
                        .all(|s| label(&s.link) && s.max_degrees.abs() <= 80.)
                    && belts.iter().all(|b| {
                        label(&b.body) && b.speed.abs() <= 50. && (b.side == 1. || b.side == -1.)
                    })
            }
            _ => false,
        };
        if !ok {
            return err(
                &v.id,
                "an actor drives by steer (speed 0.1..100 m/s); a mechanics body by wheels (up to 16 motors ±7200°/s, steering hinges ±80° and belts ±50 m/s with side ±1, at least one motor or belt)",
            );
        }
        if let Some(r) = &v.route
            && (!(2..=MAX_ROUTE).contains(&r.points.len())
                || r.points.iter().any(|p| !finite(p))
                || !(0.05..=1.).contains(&r.throttle)
                || !(0.5..=20.).contains(&r.arrive)
                || !(0. ..=50.).contains(&r.stop_distance))
        {
            return err(
                &v.id,
                "a route has 2..64 points, throttle 0.05..1, arrive 0.5..20 m and stop_distance 0..50 m",
            );
        }
    }
    Ok(())
}
