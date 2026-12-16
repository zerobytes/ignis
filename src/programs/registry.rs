//! Named registry of program pieces (extension model, option a).
//!
//! Carriers, effects and query shapes are traits registered by name. The
//! engine's own pieces are registered here through the same calls a game makes
//! before loading a scene:
//!
//! ```ignore
//! ignis::programs::registry::register(|r| {
//!     r.effect_kind("my_game.teleport", std::sync::Arc::new(Teleport));
//! });
//! ```
use super::{Carrier, Effect, Filter, PushDirection, Shape};
use crate::influence::{EmittedComponent, Value, value::EmitContext};
use crate::model::{Result, Scene, invalid};
use glam::Vec3;
use serde::de::DeserializeOwned;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock, RwLockReadGuard},
};

// ---------------------------------------------------------------- shapes

pub trait ShapeOp: Send + Sync {
    /// Is `p` inside the shape placed at `center`, oriented along `direction` (unit)?
    fn contains(&self, center: Vec3, direction: Vec3, p: Vec3) -> bool;
}
pub trait ShapeKind: Send + Sync {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn ShapeOp>>;
}

// ---------------------------------------------------------------- carriers

/// Where a stage acts: a point, a direction and the targets there.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub point: Vec3,
    pub direction: Vec3,
    pub targets: Vec<String>,
    /// Surface normal of the impact that fired the stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<Vec3>,
    /// Travel direction of the body at that impact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming: Option<Vec3>,
    /// An actor point bodies home on (a followed `actor` aim), radians per tick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<(String, f32)>,
    /// Where carriers start (a `socket` aim) instead of the caster plus offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Vec3>,
}

/// One arrival of a carrier.
#[derive(Clone, Debug, Default)]
pub struct Delivery {
    pub point: Vec3,
    pub direction: Vec3,
    pub targets: Vec<String>,
    /// Impact speed, event value or chain factor.
    pub magnitude: f64,
    /// The carried body, causer of the packets.
    pub body: Option<String>,
    pub speed: Option<f32>,
    pub mass: Option<f32>,
    /// Impacts: surface normal and the body's travel direction.
    pub normal: Option<Vec3>,
    pub incoming: Option<Vec3>,
    /// Version 27: where the first target's centre was when it was hit (a
    /// rewound actor), for the hit-height and distance readings.
    pub center: Option<Vec3>,
    /// Version 27: share of a penetrating ray's power left at this hit.
    pub power: Option<f64>,
}

/// One surface a ray crosses.
#[derive(Clone, Debug)]
pub struct RayHit {
    pub point: Vec3,
    /// Metres of it the ray crosses (to the far side, bounded).
    pub thickness: f32,
    pub entity: Option<String>,
    /// kg/m³ when the entity has a density.
    pub density: Option<f32>,
    /// The entity's centre when hit (rewound for lag compensation).
    pub center: Option<Vec3>,
}

/// What carriers may ask of the world.
pub trait World {
    fn tick(&self) -> u64;
    fn position(&self, entity: &str) -> Option<Vec3>;
    /// Live actors and their positions, in scene order.
    fn actors(&self) -> Vec<(String, Vec3)>;
    /// The caster's attitude towards another actor.
    fn attitude(&self, from: &str, to: &str) -> Option<crate::targeting::Attitude>;
    /// First solid hit; the entity ID when it is a scene entity.
    fn raycast(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
    ) -> Option<(Vec3, Option<String>)>;
    /// The surfaces a ray crosses, nearest first: the first only unless
    /// `all`. Hosts with lag compensation hit actors where the shooter saw
    /// them.
    fn ray_hits(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
        all: bool,
    ) -> Vec<RayHit> {
        let _ = all;
        self.raycast(from, direction, range, exclude)
            .map(|(point, entity)| RayHit {
                point,
                thickness: 0.,
                entity,
                density: None,
                center: None,
            })
            .into_iter()
            .collect()
    }
    fn throw(&mut self, spec: ThrowSpec<'_>) -> Result<()>;
    /// Spawn an assembly instance `id` and optionally tether one part to the
    /// caster; returns the part body IDs, the tethered one first.
    fn spawn_assembly(&mut self, spec: AssemblySpec<'_>) -> Result<Vec<String>>;
    /// Linear velocity, m/s.
    fn velocity(&self, _entity: &str) -> Option<Vec3> {
        None
    }
    /// Horizontal unit forward: an NPC's facing, else its heading while moving.
    fn facing(&self, _entity: &str) -> Option<Vec3> {
        None
    }
    /// World position of a named socket of the entity.
    fn socket(&self, _entity: &str, _name: &str) -> Option<Vec3> {
        None
    }
    /// Where `observer` last knew `target` to be (an NPC's memory).
    fn last_known(&self, _observer: &str, _target: &str) -> Option<Vec3> {
        None
    }
}

pub struct AssemblySpec<'a> {
    pub id: String,
    pub assembly: &'a str,
    pub caster: &'a str,
    pub offset: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    /// Link template, part, caster socket, line length.
    pub tether: Option<(&'a str, &'a str, Option<&'a str>, Option<f32>)>,
}

pub struct ThrowSpec<'a> {
    pub id: String,
    pub template: &'a str,
    pub caster: &'a str,
    pub offset: Vec3,
    /// A world point to launch from (an aim's origin) instead of the caster plus offset.
    pub at: Option<Vec3>,
    pub direction: Vec3,
    pub speed: f32,
    pub rope: Option<(&'a str, Option<f32>)>,
    pub guidance: Option<ThrowGuidance>,
    /// A fixed body facing `direction` (a wall).
    pub fixed: bool,
}

/// Guided flight resolved at launch.
pub struct ThrowGuidance {
    /// The followed entity, else a fixed point.
    pub homing: Option<std::result::Result<String, Vec3>>,
    /// Radians per tick.
    pub turn: f32,
    pub pierce: u8,
    pub bounce: u8,
    pub restitution: f32,
    pub return_after: Option<u32>,
}

/// Saved runs keep no compiled shape; restore takes it back from the carrier.
pub struct Unrestored;
impl ShapeOp for Unrestored {
    fn contains(&self, _: Vec3, _: Vec3, _: Vec3) -> bool {
        false
    }
}
fn unrestored() -> Arc<dyn ShapeOp> {
    Arc::new(Unrestored)
}

/// What follows a launch, driven by the runtime.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Persist {
    None,
    /// Pulses of `shape` every `every` ticks, `count` times.
    Pulses {
        every: u32,
        count: u32,
        #[serde(skip, default = "unrestored")]
        shape: Arc<dyn ShapeOp>,
        filter: Filter,
        /// Fixed centre, or the entity it follows.
        anchor: std::result::Result<Vec3, String>,
        /// A trap: checks left before it is armed, and uses left.
        #[serde(default)]
        trap: Option<(u32, u8)>,
    },
    Chain {
        jumps: u8,
        radius: f32,
        falloff: f64,
        delay: u32,
        filter: Filter,
    },
    /// Stimuli along the flight of the run's bodies and at their impacts.
    Flight {
        stimulus: Option<super::FlightStimulus>,
        impact: Option<super::Stimulus>,
    },
    /// A hit volume moved along `path` for `ticks` ticks; each target once.
    Sweep {
        path: super::SweepPath,
        radius: f32,
        ticks: u32,
        start: u32,
        filter: Filter,
        last: Option<Vec3>,
    },
}

pub struct Launched {
    pub deliveries: Vec<Delivery>,
    pub bodies: Vec<String>,
    pub persist: Persist,
}

pub struct LaunchCx<'a> {
    pub caster: &'a str,
    pub selection: &'a Selection,
    /// Prefix for body IDs launched by this stage run.
    pub prefix: &'a str,
    pub value: &'a EmitContext<'a>,
}

pub trait CarrierOp: Send + Sync {
    fn launch(&self, world: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched>;
    /// The shape its pulses use, for runs restored from a save.
    fn pulse_shape(&self) -> Option<Arc<dyn ShapeOp>> {
        None
    }
}
pub trait CarrierKind: Send + Sync {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn CarrierOp>>;
}

// ---------------------------------------------------------------- effects

/// Primitive actions an effect asks the runtime to perform on a delivery.
#[derive(Clone, Debug)]
pub enum Action {
    /// One packet per target, amounts evaluated per target.
    Influence {
        components: Vec<EmittedComponent>,
    },
    Impulse {
        strength: f64,
        direction: PushDirection,
    },
    Reel {
        stage: String,
        speed: f32,
    },
    Signal {
        name: String,
    },
    Status {
        status: String,
        ticks: Option<u32>,
    },
    Dispel {
        tags: Vec<String>,
        max: Option<u8>,
    },
    /// Dead targets come back with these units (all when None).
    Revive {
        units: Option<i64>,
    },
    Displace {
        who: super::Mover,
        motion: Move,
    },
    Stimulus(super::Stimulus),
    Interrupt,
    /// Items into each target's inventory.
    Give {
        item: String,
        count: u32,
    },
    /// A structure at the delivery point, paid by the caster.
    Build {
        structure: String,
    },
    /// A field at the delivery point.
    Field {
        field: String,
        ticks: Option<u32>,
    },
    /// Actors spawned from an NPC template around the delivery point.
    Summon {
        template: String,
        count: u8,
        ticks: u32,
        limit: u8,
    },
    /// A wind emitter on the caster, the targets or the delivery point.
    Wind(super::WindEffect),
    /// Sets (`Some`) or removes (`None`) an entity component on each target.
    Component {
        component: String,
        value: Option<serde_json::Value>,
    },
    /// Units between two bars of each target; None moves all that fits.
    Transfer {
        from: String,
        to: String,
        amount: Option<i64>,
    },
    /// The targets' statuses with these tags move to the caster.
    Steal {
        tags: Vec<String>,
        max: Option<u8>,
    },
    /// Ticks added to the targets' cooldowns of these programs (all when empty).
    Cooldown {
        programs: Vec<String>,
        change_ticks: i64,
    },
    /// NPC targets become the caster's summons for `ticks` (forever when None).
    Tame {
        ticks: Option<u32>,
        limit: u8,
    },
    /// NPC targets attack the caster for `ticks`.
    Taunt {
        ticks: u32,
    },
    /// The targets get into a vehicle.
    Board {
        vehicle: Option<String>,
        seat: Option<String>,
    },
    /// The targets get out of their vehicle.
    Alight,
}
/// A displacement with its numbers evaluated.
#[derive(Clone, Debug)]
pub enum Move {
    Teleport {
        distance: Option<f32>,
        max_drop: f32,
    },
    Dash {
        heading: super::Heading,
        distance: f32,
        ticks: u32,
    },
    Swap,
    Pull {
        ticks: u32,
        stop: f32,
    },
    Swing {
        ticks: u32,
    },
    Ride {
        ticks: u32,
        offset: [f32; 3],
        steer: bool,
    },
    Release,
    Carry {
        ticks: u32,
        offset: [f32; 3],
    },
    Throw {
        speed: f32,
        pitch_degrees: f32,
        ticks: u32,
    },
}
pub trait EffectOp: Send + Sync {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>);
}
pub trait EffectKind: Send + Sync {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>>;
}

// ---------------------------------------------------------------- registry

#[derive(Default)]
pub struct Registry {
    shapes: BTreeMap<String, Arc<dyn ShapeKind>>,
    carriers: BTreeMap<String, Arc<dyn CarrierKind>>,
    effects: BTreeMap<String, Arc<dyn EffectKind>>,
    aims: BTreeMap<String, Arc<dyn super::aim::AimKind>>,
}
fn params<T: serde::Serialize>(v: &T, tag: &str) -> serde_json::Value {
    let mut v = serde_json::to_value(v).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove(tag);
    }
    v
}
impl Registry {
    pub fn shape_kind(&mut self, name: &str, kind: Arc<dyn ShapeKind>) -> &mut Self {
        self.shapes.insert(name.into(), kind);
        self
    }
    pub fn carrier_kind(&mut self, name: &str, kind: Arc<dyn CarrierKind>) -> &mut Self {
        self.carriers.insert(name.into(), kind);
        self
    }
    pub fn effect_kind(&mut self, name: &str, kind: Arc<dyn EffectKind>) -> &mut Self {
        self.effects.insert(name.into(), kind);
        self
    }
    pub fn aim_kind(&mut self, name: &str, kind: Arc<dyn super::aim::AimKind>) -> &mut Self {
        self.aims.insert(name.into(), kind);
        self
    }
    pub fn aim(&self, a: &super::aim::Aim) -> Result<Arc<dyn super::aim::AimOp>> {
        let p = match a {
            super::aim::Aim::Custom { params, .. } => params.clone(),
            other => params(other, "source"),
        };
        self.aims
            .get(a.registered_name())
            .ok_or_else(|| invalid(format!("Unregistered aim source {}", a.registered_name())))?
            .compile(&p)
    }
    pub fn shape(&self, s: &Shape) -> Result<Arc<dyn ShapeOp>> {
        let p = match s {
            Shape::Custom { params, .. } => params.clone(),
            other => params(other, "kind"),
        };
        self.shapes
            .get(s.registered_name())
            .ok_or_else(|| invalid(format!("Unregistered shape {}", s.registered_name())))?
            .compile(&p)
    }
    pub fn carrier(&self, c: &Carrier, scene: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p = match c {
            Carrier::Custom { params, .. } => params.clone(),
            other => params(other, "kind"),
        };
        self.carriers
            .get(c.registered_name())
            .ok_or_else(|| invalid(format!("Unregistered carrier {}", c.registered_name())))?
            .compile(&p, scene)
    }
    pub fn effect(&self, e: &Effect, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p = match e {
            Effect::Custom { params, .. } => params.clone(),
            other => params(other, "kind"),
        };
        self.effects
            .get(e.registered_name())
            .ok_or_else(|| invalid(format!("Unregistered effect {}", e.registered_name())))?
            .compile(&p, scene)
    }
    pub fn names(&self) -> serde_json::Value {
        serde_json::json!({
            "shapes": self.shapes.keys().collect::<Vec<_>>(),
            "carriers": self.carriers.keys().collect::<Vec<_>>(),
            "effects": self.effects.keys().collect::<Vec<_>>(),
            "aims": self.aims.keys().collect::<Vec<_>>(),
        })
    }
    fn native() -> Self {
        let mut r = Self::default();
        for name in ["sphere", "cone", "box", "ring", "line", "capsule"] {
            r.shape_kind(name, Arc::new(NativeShape(name)));
        }
        r.carrier_kind("instant", Arc::new(InstantKind))
            .carrier_kind("ray", Arc::new(RayKind))
            .carrier_kind("body", Arc::new(BodyKind))
            .carrier_kind("sweep", Arc::new(SweepKind))
            .carrier_kind("assembly", Arc::new(AssemblyKind))
            .carrier_kind("volume", Arc::new(VolumeKind { aura: false }))
            .carrier_kind("aura", Arc::new(VolumeKind { aura: true }))
            .carrier_kind("chain", Arc::new(ChainKind));
        r.effect_kind("influence", Arc::new(InfluenceKind))
            .effect_kind("impulse", Arc::new(ImpulseKind))
            .effect_kind("reel", Arc::new(ReelKind))
            .effect_kind("signal", Arc::new(SignalKind))
            .effect_kind("status", Arc::new(StatusKind))
            .effect_kind("dispel", Arc::new(DispelKind))
            .effect_kind("displace", Arc::new(DisplaceKind))
            .effect_kind("stimulus", Arc::new(StimulusKind))
            .effect_kind("interrupt", Arc::new(InterruptKind))
            .effect_kind("transfer", Arc::new(TransferKind))
            .effect_kind("revive", Arc::new(ReviveKind))
            .effect_kind("summon", Arc::new(SummonKind))
            .effect_kind("give", Arc::new(GiveKind))
            .effect_kind("component", Arc::new(ComponentKind))
            .effect_kind("build", Arc::new(BuildKind))
            .effect_kind("field", Arc::new(FieldKind))
            .effect_kind("wind", Arc::new(WindKind))
            .effect_kind("steal", Arc::new(StealKind))
            .effect_kind("cooldown", Arc::new(CooldownKind))
            .effect_kind("tame", Arc::new(TameKind))
            .effect_kind("taunt", Arc::new(TauntKind))
            .effect_kind("board", Arc::new(BoardKind))
            .effect_kind("alight", Arc::new(AlightKind));
        super::aim::native(&mut r);
        r
    }
}

fn cell() -> &'static RwLock<Registry> {
    static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Registry::native()))
}
pub fn registry() -> RwLockReadGuard<'static, Registry> {
    cell().read().unwrap_or_else(|e| e.into_inner())
}
/// Register game pieces. Call before loading scenes that use them.
pub fn register(f: impl FnOnce(&mut Registry)) {
    let mut r = cell().write().unwrap_or_else(|e| e.into_inner());
    f(&mut r);
}

fn parse<T: DeserializeOwned>(params: &serde_json::Value, what: &str) -> Result<T> {
    serde_json::from_value(params.clone()).map_err(|e| invalid(format!("{what}: {e}")))
}
fn bounded(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}

// ---------------------------------------------------------------- native shapes

struct NativeShape(&'static str);
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShapeParams {
    #[serde(default)]
    radius: f32,
    #[serde(default)]
    length: f32,
    #[serde(default)]
    angle_degrees: f32,
    #[serde(default)]
    half_extents: [f32; 3],
    #[serde(default)]
    inner: f32,
    #[serde(default)]
    outer: f32,
    #[serde(default)]
    half_height: f32,
}
struct Compiled(&'static str, ShapeParams);
impl ShapeKind for NativeShape {
    fn compile(&self, params: &serde_json::Value) -> Result<Arc<dyn ShapeOp>> {
        let p: ShapeParams = parse(params, "Shape")?;
        let ok = match self.0 {
            "sphere" => bounded(p.radius, 0.01, 500.),
            "cone" => bounded(p.length, 0.01, 500.) && bounded(p.angle_degrees, 0.1, 180.),
            "box" => p.half_extents.iter().all(|v| bounded(*v, 0.01, 500.)),
            "ring" => {
                bounded(p.inner, 0., 500.)
                    && bounded(p.outer, p.inner + 0.01, 500.)
                    && bounded(p.half_height, 0.01, 500.)
            }
            _ => bounded(p.length, 0., 500.) && bounded(p.radius, 0.01, 500.),
        };
        if !ok {
            return Err(invalid(format!(
                "Shape {}: sizes within 0.01..500m, cone angle0.1..180°, ring inner<outer",
                self.0
            )));
        }
        Ok(Arc::new(Compiled(self.0, p)))
    }
}
fn segment_distance(a: Vec3, b: Vec3, p: Vec3) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-12 {
        0.
    } else {
        ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.)
    };
    p.distance(a + ab * t)
}
impl ShapeOp for Compiled {
    fn contains(&self, c: Vec3, dir: Vec3, p: Vec3) -> bool {
        let s = &self.1;
        let d = p - c;
        match self.0 {
            "sphere" => d.length() <= s.radius,
            "cone" => {
                let along = d.dot(dir);
                along >= 0.
                    && along <= s.length
                    && (d.length() < 1e-6
                        || d.normalize().dot(dir) >= (s.angle_degrees.to_radians() * 0.5).cos())
            }
            "box" => {
                let flat = Vec3::new(dir.x, 0., dir.z);
                let forward = if flat.length_squared() < 1e-8 {
                    Vec3::Z
                } else {
                    flat.normalize()
                };
                let right = Vec3::Y.cross(forward);
                d.dot(right).abs() <= s.half_extents[0]
                    && d.y.abs() <= s.half_extents[1]
                    && d.dot(forward).abs() <= s.half_extents[2]
            }
            "ring" => {
                let r = Vec3::new(d.x, 0., d.z).length();
                r >= s.inner && r <= s.outer && d.y.abs() <= s.half_height
            }
            "line" => segment_distance(c, c + dir * s.length, p) <= s.radius,
            _ => {
                let h = dir * s.length * 0.5;
                segment_distance(c - h, c + h, p) <= s.radius
            }
        }
    }
}

// ---------------------------------------------------------------- native carriers

struct InstantKind;
struct Instant;
impl CarrierKind for InstantKind {
    fn compile(&self, _: &serde_json::Value, _: &Scene) -> Result<Arc<dyn CarrierOp>> {
        Ok(Arc::new(Instant))
    }
}
impl CarrierOp for Instant {
    fn launch(&self, _: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        Ok(Launched {
            deliveries: vec![Delivery {
                point: cx.selection.point,
                direction: cx.selection.direction,
                targets: cx.selection.targets.clone(),
                magnitude: cx.value.program[1],
                ..Default::default()
            }],
            bodies: vec![],
            persist: Persist::None,
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RayParams {
    range: f32,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    penetration: Option<super::Penetration>,
}
struct RayKind;
struct Ray(RayParams);
impl CarrierKind for RayKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: RayParams = parse(params, "Ray carrier")?;
        if !bounded(p.range, 0.01, super::MAX_RANGE)
            || !p.offset.iter().all(|v| bounded(*v, -10., 10.))
            || p.penetration.as_ref().is_some_and(|n| {
                !bounded(n.power, 0., 100_000.)
                    || !bounded(n.default_density, 1., 30_000.)
                    || !(1..=16).contains(&n.max_hits)
            })
        {
            return Err(invalid(
                "Ray carrier: range0.01..2000m, offset ±10m; penetration power0..100000 kg/m², default_density1..30000 kg/m³, max_hits1..16",
            ));
        }
        Ok(Arc::new(Ray(p)))
    }
}
impl CarrierOp for Ray {
    fn launch(&self, world: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        let from = cx.selection.origin.unwrap_or_else(|| {
            world.position(cx.caster).unwrap_or(cx.selection.point) + Vec3::from(self.0.offset)
        });
        let dir = cx.selection.direction;
        let pen = self.0.penetration.as_ref();
        let hits = world.ray_hits(from, dir, self.0.range, cx.caster, pen.is_some());
        let mut deliveries = Vec::new();
        // Power left, kg/m²: each hit costs its density times the thickness
        // crossed; the ray stops in what drains it.
        let mut left = pen.map_or(0., |n| n.power);
        for hit in hits {
            let share = pen.map(|n| {
                if n.power > 0. {
                    f64::from(left / n.power)
                } else {
                    1.
                }
            });
            deliveries.push(Delivery {
                point: hit.point,
                direction: dir,
                targets: hit.entity.into_iter().collect(),
                magnitude: f64::from(hit.point.distance(from)),
                center: hit.center,
                power: share,
                ..Default::default()
            });
            let Some(n) = pen else { break };
            left -= hit.density.unwrap_or(n.default_density) * hit.thickness;
            if left <= 0. || deliveries.len() >= usize::from(n.max_hits) {
                break;
            }
        }
        Ok(Launched {
            deliveries,
            bodies: vec![],
            persist: Persist::None,
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BodyParams {
    template: String,
    speed: Value,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    pitch_degrees: f32,
    #[serde(default)]
    rope: Option<super::RopeSpec>,
    #[serde(default = "one_u8")]
    count: u8,
    #[serde(default)]
    spread_degrees: f32,
    #[serde(default)]
    scatter_degrees: f32,
    #[serde(default)]
    scatter: Option<Value>,
    #[serde(default)]
    fixed: bool,
    #[serde(default)]
    guidance: Option<super::Guidance>,
    #[serde(default)]
    flight_stimulus: Option<super::FlightStimulus>,
    #[serde(default)]
    impact_stimulus: Option<super::Stimulus>,
}
fn one_u8() -> u8 {
    1
}
struct BodyKind;
/// The parameters, and whether the template is a point body (guidance).
struct Body(BodyParams, bool);
impl CarrierKind for BodyKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: BodyParams = parse(params, "Body carrier")?;
        p.speed.validate(0)?;
        if let Some(s) = &p.scatter {
            s.validate(0)?;
        }
        let m = &scene.mechanics;
        let template = m.template(&p.template);
        let rope_ok = p.rope.as_ref().is_none_or(|r| {
            m.rope_template(&r.template).is_some_and(|t| {
                r.length
                    .is_none_or(|l| bounded(l, t.min_length, t.max_length))
            }) && template
                .is_some_and(|t| t.representation == crate::mechanics::Representation::Rigid)
        });
        let point =
            template.is_some_and(|t| t.representation == crate::mechanics::Representation::Point);
        let guidance_ok = p.guidance.as_ref().is_none_or(|g| {
            point
                && g.pierce <= 16
                && g.bounce <= 16
                && bounded(g.restitution, 0., 1.)
                && g.return_after_ticks.is_none_or(|t| (1..=3600).contains(&t))
                && g.homing
                    .as_ref()
                    .is_none_or(|h| bounded(h.turn_degrees_per_second, 0., 3600.))
        });
        let stimuli_ok = p
            .flight_stimulus
            .as_ref()
            .is_none_or(|f| (1..=600).contains(&f.every_ticks) && f.stimulus.validate().is_ok())
            && p.impact_stimulus
                .as_ref()
                .is_none_or(|s| s.validate().is_ok());
        if template.is_none()
            || !rope_ok
            || !p.offset.iter().all(|v| bounded(*v, -10., 10.))
            || !bounded(p.pitch_degrees, -89., 89.)
            || !(1..=16).contains(&p.count)
            || !bounded(p.spread_degrees, 0., 360.)
            || !bounded(p.scatter_degrees, 0., 45.)
            || (p.count > 1 && p.rope.is_some())
            || (p.fixed
                && (p.count > 1
                    || p.rope.is_some()
                    || p.guidance.is_some()
                    || !template.is_some_and(|t| {
                        t.representation == crate::mechanics::Representation::Rigid
                    })))
            || !guidance_ok
            || !stimuli_ok
        {
            return Err(invalid(
                "Body carrier: a body template of the scene's mechanics, ropes only on rigid templates with a known rope template and a single body, offset ±10m, pitch ±89°, count1..16, spread0..360°; guidance only on point templates (pierce and bounce<=16, restitution0..1, return after1..3600 ticks, turn0..3600°/s); flight stimuli every1..600 ticks",
            ));
        }
        Ok(Arc::new(Body(p, point)))
    }
}
impl CarrierOp for Body {
    fn launch(&self, world: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        let p = &self.0;
        let mut dir = cx.selection.direction;
        if p.pitch_degrees != 0. {
            let flat = Vec3::new(dir.x, 0., dir.z);
            let flat = if flat.length_squared() < 1e-8 {
                Vec3::Z
            } else {
                flat.normalize()
            };
            let a = p.pitch_degrees.to_radians();
            dir = flat * a.cos() + Vec3::Y * a.sin();
        }
        let speed = p.speed.eval(cx.value).clamp(0., 2000.) as f32;
        let scatter = (p.scatter_degrees
            + p.scatter.as_ref().map_or(0., |s| s.eval(cx.value) as f32))
        .clamp(0., 45.);
        let mut bodies = vec![];
        for k in 0..p.count {
            // Fanned evenly around the aim; a full circle leaves no double at the ends.
            let yaw = if p.count < 2 {
                0.
            } else if p.spread_degrees >= 360. {
                360. * f32::from(k) / f32::from(p.count)
            } else {
                -p.spread_degrees * 0.5 + p.spread_degrees * f32::from(k) / f32::from(p.count - 1)
            };
            let mut direction = glam::Quat::from_rotation_y(yaw.to_radians()) * dir;
            // Scatter: a random deviation inside a cone, from the execution's stream.
            if scatter > 0.
                && let Some(rng) = cx.value.rng
            {
                let spin = (crate::influence::value::next_unit(rng) * std::f64::consts::TAU) as f32;
                let off =
                    (crate::influence::value::next_unit(rng).sqrt() as f32) * scatter.to_radians();
                let side = direction.cross(Vec3::Y).normalize_or(Vec3::X);
                let axis = glam::Quat::from_axis_angle(direction, spin) * side;
                direction = glam::Quat::from_axis_angle(axis, off) * direction;
            }
            // A followed actor aim homes a point body that has no guidance.
            let followed = cx
                .selection
                .follow
                .as_ref()
                .filter(|_| self.1 && p.guidance.is_none())
                .map(|(entity, turn)| ThrowGuidance {
                    homing: Some(Ok(entity.clone())),
                    turn: *turn,
                    pierce: 0,
                    bounce: 0,
                    restitution: 1.,
                    return_after: None,
                });
            let guidance = followed.or_else(|| p.guidance.as_ref().map(|g| ThrowGuidance {
                homing: g.homing.as_ref().map(|h| match h.to {
                    super::HomingTo::Target => cx
                        .selection
                        .targets
                        .first()
                        .cloned()
                        .ok_or(cx.selection.point),
                    super::HomingTo::Point => Err(cx.selection.point),
                }),
                turn: g
                    .homing
                    .as_ref()
                    .map_or(0., |h| (h.turn_degrees_per_second / 60.).to_radians()),
                pierce: g.pierce,
                bounce: g.bounce,
                restitution: g.restitution,
                return_after: g.return_after_ticks,
            }));
            let id = format!("{}.{k}", cx.prefix);
            world.throw(ThrowSpec {
                id: id.clone(),
                template: &p.template,
                caster: cx.caster,
                offset: Vec3::from(p.offset),
                // An aim's origin (a socket, an impact point) launches from there.
                at: cx.selection.origin,
                direction,
                speed,
                rope: p.rope.as_ref().map(|r| (r.template.as_str(), r.length)),
                guidance,
                fixed: p.fixed,
            })?;
            bodies.push(id);
        }
        let persist = if p.flight_stimulus.is_some() || p.impact_stimulus.is_some() {
            Persist::Flight {
                stimulus: p.flight_stimulus.clone(),
                impact: p.impact_stimulus.clone(),
            }
        } else {
            Persist::None
        };
        Ok(Launched {
            deliveries: vec![],
            bodies,
            persist,
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SweepParams {
    path: super::SweepPath,
    radius: f32,
    #[serde(default)]
    start_ticks: u32,
    end_ticks: u32,
    #[serde(default)]
    filter: Filter,
}
struct SweepKind;
struct Sweep(SweepParams);
impl CarrierKind for SweepKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: SweepParams = parse(params, "Sweep carrier")?;
        let path_ok = match &p.path {
            super::SweepPath::Arc {
                from_degrees,
                to_degrees,
                reach,
                height,
            } => {
                bounded(*from_degrees, -360., 360.)
                    && bounded(*to_degrees, -360., 360.)
                    && bounded(*reach, 0., 20.)
                    && bounded(*height, -5., 5.)
            }
            super::SweepPath::Socket { name } => {
                scene.mechanics.sockets.iter().any(|s| s.name == *name)
            }
            super::SweepPath::Body { id } => !id.is_empty(),
        };
        if !path_ok
            || !bounded(p.radius, 0.05, 10.)
            || p.start_ticks > p.end_ticks
            || p.end_ticks > 600
            || !(1..=super::MAX_TARGETS as u8).contains(&p.filter.max_targets)
        {
            return Err(invalid(
                "Sweep carrier: arc yaw ±360°, reach0..20m, height ±5m; a declared socket name; or a body ID; radius0.05..10m; start<=end<=600 ticks; max_targets1..255",
            ));
        }
        Ok(Arc::new(Sweep(p)))
    }
}
impl CarrierOp for Sweep {
    fn launch(&self, _: &mut dyn World, _: &LaunchCx<'_>) -> Result<Launched> {
        let p = &self.0;
        Ok(Launched {
            deliveries: vec![],
            bodies: vec![],
            persist: Persist::Sweep {
                path: p.path.clone(),
                radius: p.radius,
                ticks: p.end_ticks - p.start_ticks + 1,
                start: p.start_ticks,
                filter: p.filter.clone(),
                last: None,
            },
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AssemblyParams {
    assembly: String,
    speed: Value,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    pitch_degrees: f32,
    #[serde(default)]
    tether: Option<super::Tether>,
}
struct AssemblyKind;
struct AssemblyCarrier(AssemblyParams);
impl CarrierKind for AssemblyKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: AssemblyParams = parse(params, "Assembly carrier")?;
        p.speed.validate(0)?;
        let m = &scene.mechanics;
        let assembly = m.assembly(&p.assembly);
        let tether_ok = p.tether.as_ref().is_none_or(|t| {
            assembly.is_some_and(|a| a.parts.iter().any(|x| x.id == t.part))
                && m.link_template(&t.template).is_some_and(|l| {
                    let (min, max) = l.length_bounds();
                    t.length
                        .is_none_or(|v| bounded(v, min.max(0.01), max.max(0.01)))
                })
        });
        if assembly.is_none()
            || !tether_ok
            || !p.offset.iter().all(|v| bounded(*v, -10., 10.))
            || !bounded(p.pitch_degrees, -89., 89.)
        {
            return Err(invalid(
                "Assembly carrier: an assembly of the scene's mechanics, a tether naming one of its parts and a link template (length within it), offset ±10m, pitch ±89°",
            ));
        }
        Ok(Arc::new(AssemblyCarrier(p)))
    }
}
fn lob(direction: Vec3, pitch_degrees: f32) -> Vec3 {
    if pitch_degrees == 0. {
        return direction;
    }
    let flat = Vec3::new(direction.x, 0., direction.z);
    let flat = if flat.length_squared() < 1e-8 {
        Vec3::Z
    } else {
        flat.normalize()
    };
    let a = pitch_degrees.to_radians();
    flat * a.cos() + Vec3::Y * a.sin()
}
impl CarrierOp for AssemblyCarrier {
    fn launch(&self, world: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        let p = &self.0;
        let dir = lob(cx.selection.direction, p.pitch_degrees);
        let speed = p.speed.eval(cx.value).clamp(0., 2000.) as f32;
        let bodies = world.spawn_assembly(AssemblySpec {
            id: cx.prefix.to_string(),
            assembly: &p.assembly,
            caster: cx.caster,
            offset: Vec3::from(p.offset),
            direction: dir,
            speed,
            tether: p.tether.as_ref().map(|t| {
                (
                    t.template.as_str(),
                    t.part.as_str(),
                    t.socket.as_deref(),
                    t.length,
                )
            }),
        })?;
        Ok(Launched {
            deliveries: vec![],
            bodies,
            persist: Persist::None,
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeParams {
    shape: Shape,
    every_ticks: u32,
    pulses: u32,
    #[serde(default)]
    on_target: bool,
    #[serde(default)]
    filter: Filter,
    #[serde(default)]
    trap: Option<super::Trap>,
}
struct VolumeKind {
    aura: bool,
}
struct Volume {
    aura: bool,
    p: VolumeParams,
    shape: Arc<dyn ShapeOp>,
}
impl CarrierKind for VolumeKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: VolumeParams = parse(params, "Volume carrier")?;
        if !(1..=36_000).contains(&p.every_ticks)
            || !(1..=3600).contains(&p.pulses)
            || (!self.aura && p.on_target)
            || !(1..=super::MAX_TARGETS as u8).contains(&p.filter.max_targets)
            || p.trap
                .is_some_and(|t| self.aura || !(1..=32).contains(&t.uses) || t.arm_checks > 36_000)
        {
            return Err(invalid(
                "Volume/aura carrier: every1..36000 ticks, pulses1..3600, max_targets1..255; on_target only for auras; traps only for volumes, uses1..32, arm_checks<=36000",
            ));
        }
        let shape = registry().shape(&p.shape)?;
        Ok(Arc::new(Volume {
            aura: self.aura,
            p,
            shape,
        }))
    }
}
impl CarrierOp for Volume {
    fn pulse_shape(&self) -> Option<Arc<dyn ShapeOp>> {
        Some(self.shape.clone())
    }
    fn launch(&self, _: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        let anchor = if self.aura {
            let who = if self.p.on_target {
                cx.selection.targets.first().cloned()
            } else {
                Some(cx.caster.to_string())
            };
            match who {
                Some(w) => Err(w),
                None => Ok(cx.selection.point),
            }
        } else {
            Ok(cx.selection.point)
        };
        Ok(Launched {
            deliveries: vec![],
            bodies: vec![],
            persist: Persist::Pulses {
                every: self.p.every_ticks,
                count: self.p.pulses,
                shape: self.shape.clone(),
                filter: self.p.filter.clone(),
                anchor,
                trap: self.p.trap.map(|t| (t.arm_checks, t.uses)),
            },
        })
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainParams {
    jumps: u8,
    radius: f32,
    #[serde(default = "super::one_f64")]
    falloff: f64,
    #[serde(default)]
    delay_ticks: u32,
    #[serde(default)]
    filter: Filter,
}
struct ChainKind;
struct Chain(ChainParams);
impl CarrierKind for ChainKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn CarrierOp>> {
        let p: ChainParams = parse(params, "Chain carrier")?;
        if p.jumps > 16
            || !bounded(p.radius, 0.1, 500.)
            || !p.falloff.is_finite()
            || !(0. ..=4.).contains(&p.falloff)
            || p.delay_ticks > 3600
        {
            return Err(invalid(
                "Chain carrier: jumps<=16, radius0.1..500m, falloff0..4, delay<=3600 ticks",
            ));
        }
        Ok(Arc::new(Chain(p)))
    }
}
impl CarrierOp for Chain {
    fn launch(&self, world: &mut dyn World, cx: &LaunchCx<'_>) -> Result<Launched> {
        let first = cx.selection.targets.first().cloned();
        let deliveries = first
            .iter()
            .map(|t| Delivery {
                point: world.position(t).unwrap_or(cx.selection.point),
                direction: cx.selection.direction,
                targets: vec![t.clone()],
                magnitude: 1.,
                ..Default::default()
            })
            .collect();
        Ok(Launched {
            deliveries,
            bodies: vec![],
            persist: if first.is_some() {
                Persist::Chain {
                    jumps: self.0.jumps,
                    radius: self.0.radius,
                    falloff: self.0.falloff,
                    delay: self.0.delay_ticks,
                    filter: self.0.filter.clone(),
                }
            } else {
                Persist::None
            },
        })
    }
}

// ---------------------------------------------------------------- native effects

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InfluenceParams {
    components: Vec<EmittedComponent>,
}
struct InfluenceKind;
struct Influence(Vec<EmittedComponent>);
impl EffectKind for InfluenceKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: InfluenceParams = parse(params, "Influence effect")?;
        let c = crate::influence::Compiled::new(&scene.influence)
            .map_err(|_| invalid("Influence effects need a valid influence document"))?;
        if p.components.is_empty() || p.components.len() > crate::influence::MAX_COMPONENTS {
            return Err(invalid("Influence effect: 1..16 components"));
        }
        for comp in &p.components {
            c.natures.mask(&comp.natures)?;
            comp.amount.validate(0)?;
            if let Some(b) = &comp.bar
                && !c.bar_index.contains_key(b)
            {
                return Err(invalid(format!("Influence effect: unknown bar {b}")));
            }
        }
        Ok(Arc::new(Influence(p.components)))
    }
}
impl EffectOp for Influence {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Influence {
            components: self.0.clone(),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ImpulseParams {
    strength: Value,
    #[serde(default)]
    direction: PushDirection,
}
struct ImpulseKind;
struct Impulse(ImpulseParams);
impl EffectKind for ImpulseKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: ImpulseParams = parse(params, "Impulse effect")?;
        p.strength.validate(0)?;
        Ok(Arc::new(Impulse(p)))
    }
}
impl EffectOp for Impulse {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Impulse {
            strength: self.0.strength.eval(cx).clamp(-1e7, 1e7),
            direction: self.0.direction,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReelParams {
    stage: String,
    speed: f32,
}
struct ReelKind;
struct Reel(ReelParams);
impl EffectKind for ReelKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: ReelParams = parse(params, "Reel effect")?;
        if !bounded(p.speed, -100., 100.) {
            return Err(invalid("Reel effect: speed ±100m/s"));
        }
        Ok(Arc::new(Reel(p)))
    }
}
impl EffectOp for Reel {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Reel {
            stage: self.0.stage.clone(),
            speed: self.0.speed,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldParams {
    field: String,
    #[serde(default)]
    ticks: Option<u32>,
}
struct FieldKind;
struct FieldEffect(FieldParams);
impl EffectKind for FieldKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: FieldParams = parse(params, "Field effect")?;
        if !scene.programs.fields.iter().any(|f| f.id == p.field)
            || p.ticks.is_some_and(|t| !(1..=3_600_000).contains(&t))
        {
            return Err(invalid(
                "Field effect: a field of the programs document, ticks1..3600000",
            ));
        }
        Ok(Arc::new(FieldEffect(p)))
    }
}
impl EffectOp for FieldEffect {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Field {
            field: self.0.field.clone(),
            ticks: self.0.ticks,
        });
    }
}

struct WindKind;
struct WindOp(super::WindEffect);
impl EffectKind for WindKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: super::WindEffect = parse(params, "Wind effect")?;
        p.validate()?;
        Ok(Arc::new(WindOp(p)))
    }
}
impl EffectOp for WindOp {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Wind(self.0.clone()));
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GiveParams {
    item: String,
    #[serde(default = "one_u32")]
    count: u32,
}
fn one_u32() -> u32 {
    1
}
struct GiveKind;
struct Give(GiveParams);
impl EffectKind for GiveKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: GiveParams = parse(params, "Give effect")?;
        if !scene.programs.items.iter().any(|i| i.id == p.item) || !(1..=9999).contains(&p.count) {
            return Err(invalid(
                "Give effect: an item of the document, count1..9999",
            ));
        }
        Ok(Arc::new(Give(p)))
    }
}
impl EffectOp for Give {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Give {
            item: self.0.item.clone(),
            count: self.0.count,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentParams {
    component: String,
    #[serde(default)]
    value: Option<serde_json::Value>,
}
struct ComponentKind;
struct ComponentEffect(ComponentParams);
impl EffectKind for ComponentKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: ComponentParams = parse(params, "Component effect")?;
        // The value is checked again on each target, by its kind.
        crate::components::registry().get(crate::components::kind_of(&p.component))?;
        Ok(Arc::new(ComponentEffect(p)))
    }
}
impl EffectOp for ComponentEffect {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Component {
            component: self.0.component.clone(),
            value: self.0.value.clone(),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildParams {
    structure: String,
}
struct BuildKind;
struct Build(String);
impl EffectKind for BuildKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: BuildParams = parse(params, "Build effect")?;
        if !scene
            .programs
            .structures
            .iter()
            .any(|s| s.id == p.structure)
        {
            return Err(invalid("Build effect: a structure of the document"));
        }
        Ok(Arc::new(Build(p.structure)))
    }
}
impl EffectOp for Build {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Build {
            structure: self.0.clone(),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SummonParams {
    template: String,
    #[serde(default = "one_u8")]
    count: u8,
    ticks: u32,
    #[serde(default)]
    limit: u8,
}
struct SummonKind;
struct Summon(SummonParams);
impl EffectKind for SummonKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: SummonParams = parse(params, "Summon effect")?;
        if !scene.npc_templates.iter().any(|t| t.id == p.template)
            || !(1..=8).contains(&p.count)
            || !(1..=360_000).contains(&p.ticks)
            || p.limit > 32
        {
            return Err(invalid(
                "Summon effect: an NPC template of the scene, count1..8, ticks1..360000, limit<=32",
            ));
        }
        Ok(Arc::new(Summon(p)))
    }
}
impl EffectOp for Summon {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Summon {
            template: self.0.template.clone(),
            count: self.0.count,
            ticks: self.0.ticks,
            limit: self.0.limit,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferParams {
    from: String,
    to: String,
    #[serde(default)]
    amount: Option<Value>,
}
struct TransferKind;
struct Transfer(TransferParams);
impl EffectKind for TransferKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: TransferParams = parse(params, "Transfer effect")?;
        if let Some(a) = &p.amount {
            a.validate(0)?;
        }
        let known = |b: &str| scene.influence.bars.iter().any(|x| x.id == b);
        if p.from == p.to || !known(&p.from) || !known(&p.to) {
            return Err(invalid(
                "Transfer effect: two different bars of the scene's influence",
            ));
        }
        Ok(Arc::new(Transfer(p)))
    }
}
impl EffectOp for Transfer {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Transfer {
            from: self.0.from.clone(),
            to: self.0.to.clone(),
            amount: self
                .0
                .amount
                .as_ref()
                .map(|a| crate::influence::value::units(a.eval(cx))),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SignalParams {
    name: String,
}
struct SignalKind;
struct Signal(String);
impl EffectKind for SignalKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: SignalParams = parse(params, "Signal effect")?;
        if p.name.is_empty() || p.name.len() > 80 {
            return Err(invalid("Signal effect: name1..80"));
        }
        Ok(Arc::new(Signal(p.name)))
    }
}
impl EffectOp for Signal {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Signal {
            name: self.0.clone(),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusParams {
    status: String,
    #[serde(default)]
    ticks: Option<Value>,
}
struct StatusKind;
struct StatusEffect(StatusParams);
impl EffectKind for StatusKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: StatusParams = parse(params, "Status effect")?;
        if let Some(t) = &p.ticks {
            t.validate(0)?;
        }
        Ok(Arc::new(StatusEffect(p)))
    }
}
impl EffectOp for StatusEffect {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Status {
            status: self.0.status.clone(),
            ticks: self
                .0
                .ticks
                .as_ref()
                .map(|t| t.eval(cx).clamp(1., 3_600_000.) as u32),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DispelParams {
    tags: Vec<String>,
    #[serde(default)]
    max: Option<u8>,
}
struct DispelKind;
struct Dispel(Vec<String>, Option<u8>);
impl EffectKind for DispelKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: DispelParams = parse(params, "Dispel effect")?;
        if p.tags.is_empty()
            || p.tags.len() > 16
            || !p.tags.iter().all(|t| super::label(t))
            || p.max == Some(0)
        {
            return Err(invalid("Dispel effect: 1..16 label tags, max >= 1"));
        }
        Ok(Arc::new(Dispel(p.tags, p.max)))
    }
}
impl EffectOp for Dispel {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Dispel {
            tags: self.0.clone(),
            max: self.1,
        });
    }
}

struct StealKind;
struct Steal(Vec<String>, Option<u8>);
impl EffectKind for StealKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: DispelParams = parse(params, "Steal effect")?;
        if p.tags.is_empty()
            || p.tags.len() > 16
            || !p.tags.iter().all(|t| super::label(t))
            || p.max == Some(0)
        {
            return Err(invalid("Steal effect: 1..16 label tags, max >= 1"));
        }
        Ok(Arc::new(Steal(p.tags, p.max)))
    }
}
impl EffectOp for Steal {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Steal {
            tags: self.0.clone(),
            max: self.1,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CooldownParams {
    #[serde(default)]
    programs: Vec<String>,
    change_ticks: Value,
}
struct CooldownKind;
struct CooldownChange(Vec<String>, Value);
impl EffectKind for CooldownKind {
    fn compile(&self, params: &serde_json::Value, scene: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: CooldownParams = parse(params, "Cooldown effect")?;
        p.change_ticks.validate(0)?;
        if p.programs.len() > 16
            || p
                .programs
                .iter()
                .any(|id| scene.programs.program(id).is_none())
        {
            return Err(invalid("Cooldown effect: at most 16 known programs"));
        }
        Ok(Arc::new(CooldownChange(p.programs, p.change_ticks)))
    }
}
impl EffectOp for CooldownChange {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        let v = self.1.eval(cx);
        let ticks = if v.is_finite() {
            v.round().clamp(-(super::TICKS as f64), super::TICKS as f64) as i64
        } else {
            0
        };
        out.push(Action::Cooldown {
            programs: self.0.clone(),
            change_ticks: ticks,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TameParams {
    #[serde(default)]
    ticks: Option<u32>,
    #[serde(default)]
    limit: u8,
}
struct TameKind;
struct Tame(Option<u32>, u8);
impl EffectKind for TameKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: TameParams = parse(params, "Tame effect")?;
        if p.ticks.is_some_and(|t| !(1..=super::TICKS).contains(&t)) {
            return Err(invalid("Tame effect: ticks1..3600000"));
        }
        Ok(Arc::new(Tame(p.ticks, p.limit)))
    }
}
impl EffectOp for Tame {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Tame {
            ticks: self.0,
            limit: self.1,
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TauntParams {
    ticks: u32,
}
struct TauntKind;
struct Taunt(u32);
impl EffectKind for TauntKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: TauntParams = parse(params, "Taunt effect")?;
        if !(1..=super::TICKS).contains(&p.ticks) {
            return Err(invalid("Taunt effect: ticks1..3600000"));
        }
        Ok(Arc::new(Taunt(p.ticks)))
    }
}
impl EffectOp for Taunt {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Taunt { ticks: self.0 });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BoardParams {
    #[serde(default)]
    vehicle: Option<String>,
    #[serde(default)]
    seat: Option<String>,
}
struct BoardKind;
struct Board(Option<String>, Option<String>);
impl EffectKind for BoardKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: BoardParams = parse(params, "Board effect")?;
        if [&p.vehicle, &p.seat]
            .iter()
            .any(|s| s.as_deref().is_some_and(|s| !super::label(s)))
        {
            return Err(invalid("Board effect: vehicle and seat are labels"));
        }
        Ok(Arc::new(Board(p.vehicle, p.seat)))
    }
}
impl EffectOp for Board {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Board {
            vehicle: self.0.clone(),
            seat: self.1.clone(),
        });
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AlightParams {}
struct AlightKind;
struct Alight;
impl EffectKind for AlightKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let _: AlightParams = parse(params, "Alight effect")?;
        Ok(Arc::new(Alight))
    }
}
impl EffectOp for Alight {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Alight);
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviveParams {
    #[serde(default)]
    units: Option<Value>,
}
struct ReviveKind;
struct Revive(Option<Value>);
impl EffectKind for ReviveKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: ReviveParams = parse(params, "Revive effect")?;
        if let Some(u) = &p.units {
            u.validate(0)?;
        }
        Ok(Arc::new(Revive(p.units)))
    }
}
impl EffectOp for Revive {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Revive {
            units: self
                .0
                .as_ref()
                .map(|u| crate::influence::value::units(u.eval(cx))),
        });
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DisplaceParams {
    #[serde(default)]
    who: super::Mover,
    motion: super::Motion,
}
struct DisplaceKind;
struct Displace(DisplaceParams);
impl EffectKind for DisplaceKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: DisplaceParams = parse(params, "Displace effect")?;
        let ok = match &p.motion {
            super::Motion::Teleport { distance, max_drop } => {
                if let Some(d) = distance {
                    d.validate(0)?;
                }
                bounded(*max_drop, 0., 100.)
            }
            super::Motion::Dash {
                distance, ticks, ..
            } => {
                distance.validate(0)?;
                (1..=600).contains(ticks)
            }
            super::Motion::Swap => p.who == super::Mover::Caster,
            super::Motion::Pull {
                ticks,
                stop_distance,
            } => (1..=600).contains(ticks) && bounded(*stop_distance, -3., 10.),
            super::Motion::Swing { ticks } => (1..=600).contains(ticks),
            super::Motion::Ride { ticks, offset, .. } => {
                (1..=360_000).contains(ticks) && offset.iter().all(|v| bounded(*v, -5., 5.))
            }
            super::Motion::Release {} => true,
            super::Motion::Carry { ticks, offset } => {
                (1..=360_000).contains(ticks)
                    && offset.iter().all(|v| bounded(*v, -5., 5.))
                    && p.who == super::Mover::Targets
            }
            super::Motion::Throw {
                speed,
                pitch_degrees,
                ticks,
            } => {
                speed.validate(0)?;
                bounded(*pitch_degrees, -45., 85.) && (1..=600).contains(ticks)
            }
        };
        if !ok {
            return Err(invalid(
                "Displace effect: teleport max_drop0..100m, dash, pull and swing 1..600 ticks, pull stop -3..10m, ride 1..360000 ticks with offset ±5m, swap moves the caster, carry 1..360000 ticks with offset ±5m moves targets, throw pitch -45..85° over 1..600 ticks",
            ));
        }
        Ok(Arc::new(Displace(p)))
    }
}
impl EffectOp for Displace {
    fn actions(&self, cx: &EmitContext<'_>, out: &mut Vec<Action>) {
        let motion = match &self.0.motion {
            super::Motion::Teleport { distance, max_drop } => Move::Teleport {
                distance: distance
                    .as_ref()
                    .map(|d| d.eval(cx).clamp(0., f64::from(super::MAX_RANGE)) as f32),
                max_drop: *max_drop,
            },
            super::Motion::Dash {
                heading,
                distance,
                ticks,
            } => Move::Dash {
                heading: *heading,
                distance: distance.eval(cx).clamp(-500., 500.) as f32,
                ticks: *ticks,
            },
            super::Motion::Swap => Move::Swap,
            super::Motion::Pull {
                ticks,
                stop_distance,
            } => Move::Pull {
                ticks: *ticks,
                stop: *stop_distance,
            },
            super::Motion::Swing { ticks } => Move::Swing { ticks: *ticks },
            super::Motion::Ride {
                ticks,
                offset,
                steer,
            } => Move::Ride {
                ticks: *ticks,
                offset: *offset,
                steer: *steer,
            },
            super::Motion::Release {} => Move::Release,
            super::Motion::Carry { ticks, offset } => Move::Carry {
                ticks: *ticks,
                offset: *offset,
            },
            super::Motion::Throw {
                speed,
                pitch_degrees,
                ticks,
            } => Move::Throw {
                speed: speed.eval(cx).clamp(0., 100.) as f32,
                pitch_degrees: *pitch_degrees,
                ticks: *ticks,
            },
        };
        out.push(Action::Displace {
            who: self.0.who,
            motion,
        });
    }
}

struct StimulusKind;
struct StimulusEffect(super::Stimulus);
impl EffectKind for StimulusKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let p: super::Stimulus = parse(params, "Stimulus effect")?;
        p.validate()?;
        Ok(Arc::new(StimulusEffect(p)))
    }
}
impl EffectOp for StimulusEffect {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Stimulus(self.0.clone()));
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InterruptParams {}
struct InterruptKind;
struct InterruptEffect;
impl EffectKind for InterruptKind {
    fn compile(&self, params: &serde_json::Value, _: &Scene) -> Result<Arc<dyn EffectOp>> {
        let _: InterruptParams = parse(params, "Interrupt effect")?;
        Ok(Arc::new(InterruptEffect))
    }
}
impl EffectOp for InterruptEffect {
    fn actions(&self, _: &EmitContext<'_>, out: &mut Vec<Action>) {
        out.push(Action::Interrupt);
    }
}
