//! Aim sources (programs version 17): where a stage points.
//!
//! A stage may name an aim source. The source turns the activation's inputs
//! (the view ray, the pointer ray, a direction the game gives, the target) and
//! the world (positions, velocities, sockets, an NPC's memory, the impact that
//! fired the stage) into a point and a direction for that stage. Built-ins are
//! registered under their names in [`super::registry`]; `custom` reaches any
//! source a game registers.
//!
//! A source is frozen by default: it is resolved the first time the stage
//! fires and kept for the rest of the execution. With `follow` on the stage it
//! is resolved again at every firing with the latest inputs (the `aim`
//! operation updates them), and a point body launched by the stage homes on a
//! followed actor.
use super::registry::{Selection, World};
use crate::model::{Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Farthest a ray-based source looks for a surface, metres.
pub const MAX_RANGE: f32 = 1000.;

/// A ray in the world: where it starts and where it points.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Ray {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}
impl Ray {
    pub fn validate(&self) -> Result<()> {
        let d = Vec3::from(self.direction);
        if !self
            .origin
            .iter()
            .chain(&self.direction)
            .all(|v| v.is_finite())
            || d.length_squared() < 1e-8
        {
            return Err(invalid("Aim ray: finite origin and a nonzero direction"));
        }
        Ok(())
    }
    pub fn from_camera(camera: &crate::model::Camera) -> Self {
        let p = Vec3::from(camera.position);
        let d = (Vec3::from(camera.target) - p).normalize_or(Vec3::Z);
        Self {
            origin: p.to_array(),
            direction: d.to_array(),
        }
    }
    pub fn origin(&self) -> Vec3 {
        Vec3::from(self.origin)
    }
    pub fn dir(&self) -> Vec3 {
        Vec3::from(self.direction).normalize_or(Vec3::Z)
    }
}

/// What an activation brings for its aim sources. Recorded with the request
/// and updated on a live execution by the `aim` operation.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// The view: camera position and forward (the screen centre).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Ray>,
    /// The pointer: the ray through the cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<Ray>,
    /// A direction the game gives, apart from the camera: the arrow it draws,
    /// a twin-stick, a gamepad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f32; 3]>,
    /// Version 27: the host tick the client was showing when it shot (lag
    /// compensation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_tick: Option<u64>,
}
impl Inputs {
    pub fn validate(&self) -> Result<()> {
        for r in self.view.iter().chain(&self.pointer) {
            r.validate()?;
        }
        if let Some(d) = self.direction
            && (!d.iter().all(|v| v.is_finite()) || Vec3::from(d).length_squared() < 1e-8)
        {
            return Err(invalid("Aim direction: finite and nonzero"));
        }
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.view.is_none() && self.pointer.is_none() && self.direction.is_none()
    }
}

/// Where a stage aims. Built-ins are registered under these names.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum Aim {
    /// Along the view. With `reticle`, at the first surface or actor the view
    /// ray meets within `range` (what is under the crosshair), from the caster.
    /// Without a view, along the caster's facing.
    Camera {
        #[serde(default)]
        reticle: bool,
        #[serde(default = "max_range")]
        range: f32,
    },
    /// The direction the game gave, apart from the camera. Without one, the
    /// caster's facing.
    Direction,
    /// The caster's facing: an NPC's head, a moving body's heading.
    Facing,
    /// At the activation's target: a lock-on. With `follow`, a point body
    /// homes on it at `turn_degrees_per_second`.
    Actor {
        #[serde(default = "turn")]
        turn_degrees_per_second: f32,
    },
    /// Where the pointer ray meets the world within `range`; without a hit,
    /// on the horizontal plane at the caster's height.
    Cursor {
        #[serde(default = "max_range")]
        range: f32,
    },
    /// From a socket of the caster (a muzzle, a hand) along its `forward`
    /// (caster frame, turned by its facing).
    Socket {
        socket: String,
        #[serde(default = "forward")]
        forward: [f32; 3],
    },
    /// Where the caster last knew the target to be: an NPC's memory, else the
    /// target's position.
    LastKnown,
    /// Ahead of a moving target, so a body at `speed` m/s meets it.
    Intercept { speed: f32 },
    /// Along the normal of the surface that fired the stage (an impact).
    Normal,
    /// The incoming direction mirrored on the surface that fired the stage.
    Reflect,
    Custom {
        name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}
fn max_range() -> f32 {
    MAX_RANGE
}
fn turn() -> f32 {
    720.
}
fn forward() -> [f32; 3] {
    [0., 0., 1.]
}
impl Aim {
    pub fn registered_name(&self) -> &str {
        match self {
            Self::Camera { .. } => "camera",
            Self::Direction => "direction",
            Self::Facing => "facing",
            Self::Actor { .. } => "actor",
            Self::Cursor { .. } => "cursor",
            Self::Socket { .. } => "socket",
            Self::LastKnown => "last_known",
            Self::Intercept { .. } => "intercept",
            Self::Normal => "normal",
            Self::Reflect => "reflect",
            Self::Custom { name, .. } => name,
        }
    }
}

/// What an aim source may read.
pub struct AimCx<'a> {
    pub caster: &'a str,
    /// The caster's position (centre).
    pub origin: Vec3,
    pub target: Option<&'a str>,
    pub inputs: &'a Inputs,
    /// The point the activation gave, if any.
    pub point: Option<Vec3>,
    /// What the parent stage delivered (the activation for root stages),
    /// with the surface normal and incoming direction of an impact.
    pub inherited: &'a Selection,
}

/// A resolved aim. `point` replaces the stage's point when given.
#[derive(Debug, Clone, PartialEq)]
pub struct Aimed {
    /// Where the carrier starts (a socket), instead of the caster plus its offset.
    pub origin: Option<Vec3>,
    pub point: Option<Vec3>,
    pub direction: Vec3,
    /// An actor a point body should home on, and how fast it turns
    /// (radians per tick); only kept when the stage follows.
    pub follow: Option<(String, f32)>,
}

pub trait AimOp: Send + Sync {
    /// The aim now, or `None` when the source has nothing to aim with (the
    /// stage keeps its own point and direction).
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed>;
}
pub trait AimKind: Send + Sync {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>>;
}

/// Version-17 pieces.
pub fn uses(d: &super::Document) -> bool {
    d.programs
        .iter()
        .any(|p| p.stages.iter().any(|s| s.aim.is_some() || s.follow))
}

// ---------------------------------------------------------------- built-ins

fn parse<T: serde::de::DeserializeOwned>(params: &serde_json::Value, what: &str) -> Result<T> {
    serde_json::from_value(params.clone()).map_err(|e| invalid(format!("{what}: {e}")))
}
fn range_ok(range: f32) -> bool {
    range.is_finite() && (0.1..=MAX_RANGE).contains(&range)
}
fn toward(from: Vec3, to: Vec3) -> Option<Vec3> {
    let d = to - from;
    (d.length_squared() > 1e-8).then(|| d.normalize())
}
fn facing(cx: &AimCx<'_>, world: &dyn World) -> Vec3 {
    world.facing(cx.caster).unwrap_or(Vec3::Z)
}
/// The first thing the ray meets (excluding the caster), else its far end.
fn along(ray: &Ray, range: f32, cx: &AimCx<'_>, world: &dyn World) -> Vec3 {
    let d = ray.dir();
    world
        .raycast(ray.origin(), d, range, cx.caster)
        .map_or(ray.origin() + d * range, |(p, _)| p)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeParams {
    #[serde(default)]
    reticle: bool,
    #[serde(default = "max_range")]
    range: f32,
}

struct CameraKind;
struct Camera(RangeParams);
impl AimKind for CameraKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        let p: RangeParams = parse(params, "Camera aim")?;
        if !range_ok(p.range) {
            return Err(invalid("Camera aim: range 0.1..1000 m"));
        }
        Ok(Arc::new(Camera(p)))
    }
}
impl AimOp for Camera {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        let Some(view) = cx.inputs.view else {
            return Some(Aimed {
                origin: None,
                point: None,
                direction: facing(cx, world),
                follow: None,
            });
        };
        if !self.0.reticle {
            return Some(Aimed {
                origin: None,
                point: None,
                direction: view.dir(),
                follow: None,
            });
        }
        let hit = along(&view, self.0.range, cx, world);
        Some(Aimed {
            origin: None,
            point: Some(hit),
            direction: toward(cx.origin, hit).unwrap_or(view.dir()),
            follow: None,
        })
    }
}

struct Unit(fn(&AimCx<'_>, &dyn World) -> Option<Aimed>);
impl AimOp for Unit {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        (self.0)(cx, world)
    }
}
struct UnitKind(&'static str, fn(&AimCx<'_>, &dyn World) -> Option<Aimed>);
impl AimKind for UnitKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        if !params.is_null() && params.as_object().is_none_or(|o| !o.is_empty()) {
            return Err(invalid(format!("{} aim takes no parameters", self.0)));
        }
        Ok(Arc::new(Unit(self.1)))
    }
}

fn direction(cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
    let d = cx
        .inputs
        .direction
        .map(|d| Vec3::from(d).normalize_or(Vec3::Z))
        .unwrap_or_else(|| facing(cx, world));
    Some(Aimed {
        origin: None,
        point: None,
        direction: d,
        follow: None,
    })
}
fn facing_aim(cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
    Some(Aimed {
        origin: None,
        point: None,
        direction: facing(cx, world),
        follow: None,
    })
}
fn last_known(cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
    let target = cx.target?;
    let p = world
        .last_known(cx.caster, target)
        .or_else(|| world.position(target))?;
    Some(Aimed {
        origin: None,
        point: Some(p),
        direction: toward(cx.origin, p).unwrap_or(facing(cx, world)),
        follow: None,
    })
}
fn normal(cx: &AimCx<'_>, _: &dyn World) -> Option<Aimed> {
    let n = cx.inherited.normal?;
    Some(Aimed {
        // From just off the surface, so the next carrier does not hit it again.
        origin: Some(cx.inherited.point + n * 0.05),
        point: Some(cx.inherited.point),
        direction: n,
        follow: None,
    })
}
fn reflect(cx: &AimCx<'_>, _: &dyn World) -> Option<Aimed> {
    let n = cx.inherited.normal?;
    let d = cx.inherited.incoming.unwrap_or(cx.inherited.direction);
    let r = (d - 2. * d.dot(n) * n).normalize_or(n);
    Some(Aimed {
        // From just off the surface, so the next carrier does not hit it again.
        origin: Some(cx.inherited.point + n * 0.05),
        point: Some(cx.inherited.point),
        direction: r,
        follow: None,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActorParams {
    #[serde(default = "turn")]
    turn_degrees_per_second: f32,
}
struct ActorKind;
struct Actor(f32);
impl AimKind for ActorKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        let p: ActorParams = parse(params, "Actor aim")?;
        if !(p.turn_degrees_per_second.is_finite()
            && (0. ..=3600.).contains(&p.turn_degrees_per_second))
        {
            return Err(invalid("Actor aim: turn 0..3600 °/s"));
        }
        Ok(Arc::new(Actor(
            (p.turn_degrees_per_second / 60.).to_radians(),
        )))
    }
}
impl AimOp for Actor {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        let target = cx.target?;
        let p = world.position(target)?;
        Some(Aimed {
            origin: None,
            point: Some(p),
            direction: toward(cx.origin, p).unwrap_or(facing(cx, world)),
            follow: Some((target.to_string(), self.0)),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CursorParams {
    #[serde(default = "max_range")]
    range: f32,
}
struct CursorKind;
struct Cursor(f32);
impl AimKind for CursorKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        let p: CursorParams = parse(params, "Cursor aim")?;
        if !range_ok(p.range) {
            return Err(invalid("Cursor aim: range 0.1..1000 m"));
        }
        Ok(Arc::new(Cursor(p.range)))
    }
}
impl AimOp for Cursor {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        let point = match cx.inputs.pointer {
            Some(ray) => {
                let d = ray.dir();
                match world.raycast(ray.origin(), d, self.0, cx.caster) {
                    Some((p, _)) => p,
                    // No surface: the horizontal plane at the caster's height.
                    None if d.y.abs() > 1e-4 => {
                        let t = (cx.origin.y - ray.origin().y) / d.y;
                        if t > 0. {
                            ray.origin() + d * t.min(self.0)
                        } else {
                            ray.origin() + d * self.0
                        }
                    }
                    None => ray.origin() + d * self.0,
                }
            }
            None => cx.point?,
        };
        Some(Aimed {
            origin: None,
            point: Some(point),
            direction: toward(cx.origin, point).unwrap_or(facing(cx, world)),
            follow: None,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SocketParams {
    socket: String,
    #[serde(default = "forward")]
    forward: [f32; 3],
}
struct SocketKind;
struct Socket(SocketParams);
impl AimKind for SocketKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        let p: SocketParams = parse(params, "Socket aim")?;
        if p.socket.is_empty()
            || !p.forward.iter().all(|v| v.is_finite())
            || Vec3::from(p.forward).length_squared() < 1e-8
        {
            return Err(invalid("Socket aim: a socket name and a nonzero forward"));
        }
        Ok(Arc::new(Socket(p)))
    }
}
impl AimOp for Socket {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        let at = world.socket(cx.caster, &self.0.socket)?;
        let f = facing(cx, world);
        let yaw = glam::Quat::from_rotation_y(f.x.atan2(f.z));
        let d = (yaw * Vec3::from(self.0.forward)).normalize_or(f);
        Some(Aimed {
            origin: Some(at),
            point: Some(at),
            direction: d,
            follow: None,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InterceptParams {
    speed: f32,
}
struct InterceptKind;
struct Intercept(f32);
impl AimKind for InterceptKind {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn AimOp>> {
        let p: InterceptParams = parse(params, "Intercept aim")?;
        if !(p.speed.is_finite() && (0.1..=2000.).contains(&p.speed)) {
            return Err(invalid("Intercept aim: speed 0.1..2000 m/s"));
        }
        Ok(Arc::new(Intercept(p.speed)))
    }
}
impl AimOp for Intercept {
    fn resolve(&self, cx: &AimCx<'_>, world: &dyn World) -> Option<Aimed> {
        let target = cx.target?;
        let p = world.position(target)?;
        let v = world.velocity(target).unwrap_or(Vec3::ZERO);
        let point = intercept(cx.origin, p, v, self.0).unwrap_or(p);
        Some(Aimed {
            origin: None,
            point: Some(point),
            direction: toward(cx.origin, point).unwrap_or(facing(cx, world)),
            follow: None,
        })
    }
}
/// Where a shot from `from` at `speed` meets a target at `p` moving at `v`:
/// the smallest positive time of |p + v t − from| = speed · t.
pub fn intercept(from: Vec3, p: Vec3, v: Vec3, speed: f32) -> Option<Vec3> {
    let r = p - from;
    let a = v.dot(v) - speed * speed;
    let b = 2. * r.dot(v);
    let c = r.dot(r);
    let t = if a.abs() < 1e-6 {
        (b.abs() > 1e-6).then(|| -c / b)?
    } else {
        let disc = b * b - 4. * a * c;
        if disc < 0. {
            return None;
        }
        let s = disc.sqrt();
        let (t1, t2) = ((-b - s) / (2. * a), (-b + s) / (2. * a));
        match (t1 > 0., t2 > 0.) {
            (true, true) => t1.min(t2),
            (true, false) => t1,
            (false, true) => t2,
            _ => return None,
        }
    };
    (t > 0. && t < 60.).then(|| p + v * t)
}

/// The engine's own aim sources.
pub(super) fn native(r: &mut super::registry::Registry) {
    r.aim_kind("camera", Arc::new(CameraKind))
        .aim_kind("direction", Arc::new(UnitKind("Direction", direction)))
        .aim_kind("facing", Arc::new(UnitKind("Facing", facing_aim)))
        .aim_kind("actor", Arc::new(ActorKind))
        .aim_kind("cursor", Arc::new(CursorKind))
        .aim_kind("socket", Arc::new(SocketKind))
        .aim_kind("last_known", Arc::new(UnitKind("Last known", last_known)))
        .aim_kind("intercept", Arc::new(InterceptKind))
        .aim_kind("normal", Arc::new(UnitKind("Normal", normal)))
        .aim_kind("reflect", Arc::new(UnitKind("Reflect", reflect)));
}
