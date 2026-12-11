//! Named registry of creature part kinds and behaviours (extension model,
//! option a). The engine's own pieces register through the same calls a game
//! makes before loading a creature:
//!
//! ```ignore
//! ignis::creature::registry::register(|r| {
//!     r.behavior("my_game.flicker", std::sync::Arc::new(Flicker));
//! });
//! ```
use super::{Part, RigView, Side, bounded};
use crate::avatar_ik::Chain;
use crate::meshes::{Asset, MAX_BONES, Rig};
use crate::model::{Result, invalid};
use glam::{Mat4, Quat, Vec3};
use serde::de::DeserializeOwned;
use std::{
    any::Any,
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock, RwLockReadGuard},
};

pub const MAX_SUPPORTS: usize = 8;

/// A limb after binding. Distances are metres at the document's reference
/// height; the pipeline scales them by the actor's height.
#[derive(Debug, Clone)]
pub struct Limb {
    pub chain: Chain,
    /// Takes part in gaits and stands on the ground.
    pub support: bool,
    /// Width and length of the sole checked for full support.
    pub footprint: [f32; 2],
    /// Minimum clearance of a swinging effector over the ground below it.
    pub clearance: f32,
    /// Largest distance the effector may be moved from its animated place.
    pub reach: f32,
    /// Largest step up or down handled by the leg rather than refused.
    pub step: f32,
    /// Outline of the sole in the effector bone's space (asset units): the
    /// lowest skinned vertices of the effector and its children at rest.
    /// Contact resolution keeps every one of them above the ground.
    pub sole: Vec<Vec3>,
}

/// A registered part kind checks the binding and may compile limb data.
pub trait PartKind: Send + Sync {
    fn compile(
        &self,
        part: &Part,
        bones: &[u8],
        rig: &RigView<'_>,
        asset: &Asset,
    ) -> Result<Option<Limb>>;
}

/// What a behaviour may read and write while one actor's pose is built.
pub struct Context<'a> {
    pub rig: &'a Rig,
    /// Bone local transforms; behaviours edit them in place.
    pub locals: &'a mut [Mat4; MAX_BONES],
    /// Asset space to world space.
    pub world: Mat4,
    /// Bones of the part, base to tip.
    pub bones: &'a [u8],
    pub side: Side,
    pub dt: f32,
    pub signals: &'a Signals,
    /// The creature's frame in asset space (unit vectors).
    pub forward: Vec3,
    pub up: Vec3,
    pub right: Vec3,
}
impl Context<'_> {
    pub fn globals(&self) -> [Mat4; MAX_BONES] {
        crate::avatar_ik::globals(self.rig, self.locals)
    }
    /// Rotates a bone by `delta`, expressed in asset space, about its pivot.
    pub fn rotate_global(&mut self, bone: u8, delta: Quat) {
        let globals = self.globals();
        let parent = self.rig.bones[bone as usize]
            .parent
            .map_or(Quat::IDENTITY, |p| {
                globals[p as usize].to_scale_rotation_translation().1
            });
        let (_, rotation, translation) = self.locals[bone as usize].to_scale_rotation_translation();
        let global = parent * rotation;
        let next = (parent.inverse() * delta * global).normalize();
        self.locals[bone as usize] = Mat4::from_rotation_translation(next, translation);
    }
}

/// Inputs behaviours react to. Named signals come from physics, an NPC mind
/// or the game; unknown names read as zero.
#[derive(Debug, Clone, Default)]
pub struct Signals {
    /// Horizontal speed, metres per second.
    pub speed: f32,
    /// Speed over the fastest gait's speed at this height, 0..1+.
    pub pace: f32,
    /// Heading change, radians per second (positive turns left).
    pub turn: f32,
    /// Ground slope along the heading, radians (positive climbs).
    pub slope: f32,
    /// Ground slope across the heading, radians (positive: left side higher).
    pub bank: f32,
    /// Asset-space point to look at.
    pub look: Option<Vec3>,
    pub named: BTreeMap<String, f32>,
}
impl Signals {
    pub fn get(&self, name: &str) -> f32 {
        match name {
            "speed" => self.speed,
            "pace" => self.pace,
            "turn" => self.turn,
            "slope" => self.slope,
            "bank" => self.bank,
            "none" => 0.,
            other => self.named.get(other).copied().unwrap_or(0.),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Before supports and limb IK (body posture).
    Posture,
    /// After IK (secondary motion, gaze, breathing).
    Secondary,
}

pub trait BehaviorOp: Send + Sync {
    fn stage(&self) -> Stage;
    /// Fresh per-actor state.
    fn state(&self) -> Box<dyn Any + Send>;
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send));
}
pub trait BehaviorKind: Send + Sync {
    fn compile(
        &self,
        params: &serde_json::Value,
        part: &Part,
        bones: &[u8],
        rig: &RigView<'_>,
    ) -> Result<Arc<dyn BehaviorOp>>;
}

#[derive(Default)]
pub struct Registry {
    parts: BTreeMap<String, Arc<dyn PartKind>>,
    behaviors: BTreeMap<String, Arc<dyn BehaviorKind>>,
}
impl Registry {
    pub fn part(&mut self, name: &str, kind: Arc<dyn PartKind>) -> &mut Self {
        self.parts.insert(name.into(), kind);
        self
    }
    pub fn behavior(&mut self, name: &str, kind: Arc<dyn BehaviorKind>) -> &mut Self {
        self.behaviors.insert(name.into(), kind);
        self
    }
    pub fn part_kind(&self, name: &str) -> Result<Arc<dyn PartKind>> {
        self.parts
            .get(name)
            .cloned()
            .ok_or_else(|| invalid(format!("Unregistered part kind {name}")))
    }
    pub fn behavior_kind(&self, name: &str) -> Result<Arc<dyn BehaviorKind>> {
        self.behaviors
            .get(name)
            .cloned()
            .ok_or_else(|| invalid(format!("Unregistered behaviour {name}")))
    }
    pub fn names(&self) -> serde_json::Value {
        serde_json::json!({
            "parts": self.parts.keys().collect::<Vec<_>>(),
            "behaviors": self.behaviors.keys().collect::<Vec<_>>(),
        })
    }
    fn native() -> Self {
        let mut r = Self::default();
        for (name, min) in [
            ("pelvis", 1),
            ("spine", 1),
            ("neck", 1),
            ("head", 1),
            ("jaw", 1),
            ("digits", 1),
            ("tail", 2),
            ("wing", 2),
            ("ear", 1),
            ("appendage", 1),
        ] {
            r.part(name, Arc::new(Chain_ { min }));
        }
        r.part("limb", Arc::new(LimbKind));
        super::behaviors::register(&mut r);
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
/// Register game pieces. Call before compiling creatures that use them.
pub fn register(f: impl FnOnce(&mut Registry)) {
    let mut r = cell().write().unwrap_or_else(|e| e.into_inner());
    f(&mut r);
}

pub(crate) fn parse<T: DeserializeOwned + Default>(params: &serde_json::Value) -> Result<T> {
    if params.is_null() {
        return Ok(T::default());
    }
    serde_json::from_value(params.clone()).map_err(|e| invalid(e.to_string()))
}

// ---------------------------------------------------------------- native kinds

#[allow(non_camel_case_types)]
struct Chain_ {
    min: usize,
}
impl PartKind for Chain_ {
    fn compile(
        &self,
        part: &Part,
        bones: &[u8],
        _: &RigView<'_>,
        _: &Asset,
    ) -> Result<Option<Limb>> {
        if bones.len() < self.min {
            return Err(invalid(format!(
                "Part {} ({}) needs at least {} bones",
                part.id, part.kind, self.min
            )));
        }
        if !(part.params.is_null() || part.params.as_object().is_some_and(|o| o.is_empty())) {
            return Err(invalid(format!(
                "Part {} ({}) takes no parameters",
                part.id, part.kind
            )));
        }
        Ok(None)
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Role {
    #[default]
    Support,
    Free,
    Wing,
}
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct LimbParams {
    role: Role,
    /// Bend direction of the middle joint, asset space. Default: from the
    /// rest pose, else forward (-Z).
    pole: Option<[f32; 3]>,
    footprint: Option<[f32; 2]>,
    clearance: Option<f32>,
    reach: Option<f32>,
    step: Option<f32>,
}
struct LimbKind;

/// Lowest rest vertices owned by the effector (or its children), reduced to
/// the extremes in eight ground directions, in the effector's bone space.
fn sole_outline(rig: &RigView<'_>, asset: &Asset, effector: u8) -> Vec<Vec3> {
    let Some(r) = asset.rig.as_ref() else {
        return vec![];
    };
    let owned: Vec<Vec3> = asset
        .geometry
        .positions
        .iter()
        .zip(&r.weights)
        .filter(|(_, w)| {
            let (j, _) = w
                .joints
                .iter()
                .zip(&w.weights)
                .fold(
                    (0u8, -1f32),
                    |m, (j, w)| if *w > m.1 { (*j, *w) } else { m },
                );
            j == effector || rig.descends(j, effector)
        })
        .map(|(p, _)| Vec3::from(*p))
        .collect();
    let Some(low) = owned.iter().map(|p| p.y).reduce(f32::min) else {
        return vec![];
    };
    let span = owned.iter().map(|p| p.y).fold(low, f32::max) - low;
    let band = (span * 0.15).max(0.005);
    let bottom: Vec<Vec3> = owned.into_iter().filter(|p| p.y <= low + band).collect();
    let inverse = rig.rest[effector as usize].inverse();
    let mut out: Vec<Vec3> = Vec::new();
    for k in 0..8 {
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        let d = Vec3::new(a.cos(), 0., a.sin());
        if let Some(p) = bottom.iter().max_by(|x, y| x.dot(d).total_cmp(&y.dot(d))) {
            let p = Vec3::new(p.x, low, p.z);
            if out.iter().all(|q| q.distance(p) > 0.005) {
                out.push(p);
            }
        }
    }
    out.into_iter()
        .map(|p| inverse.transform_point3(p))
        .collect()
}
impl PartKind for LimbKind {
    fn compile(
        &self,
        part: &Part,
        bones: &[u8],
        rig: &RigView<'_>,
        asset: &Asset,
    ) -> Result<Option<Limb>> {
        let p: LimbParams = parse(&part.params)?;
        if bones.len() < 3 {
            return Err(invalid(format!(
                "Limb {} binds at least 3 bones: base, middle joint, effector",
                part.id
            )));
        }
        let [a, b, c] = [bones[0], bones[1], bones[2]];
        let [pa, pb, pc] = [a, b, c].map(|i| rig.position(i));
        let pole = match p.pole {
            Some(v) => Vec3::from(v).normalize_or_zero(),
            None => {
                let axis = (pc - pa).normalize_or_zero();
                let off = (pb - pa) - axis * (pb - pa).dot(axis);
                if off.length() > 0.002 {
                    off.normalize()
                } else {
                    Vec3::NEG_Z
                }
            }
        };
        if pole == Vec3::ZERO {
            return Err(invalid(format!("Limb {}: pole must be nonzero", part.id)));
        }
        let floor = asset
            .geometry
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::INFINITY, f32::min);
        let rotation = rig.rest[c as usize].to_scale_rotation_translation().1;
        let normal_axis = (rotation.inverse() * Vec3::Y).normalize();
        let sole_offset = (pc.y - floor).max(0.);
        let footprint = p.footprint.unwrap_or([0.08, 0.14]);
        let clearance = p.clearance.unwrap_or(0.05);
        let reach = p.reach.unwrap_or(0.35);
        let step = p.step.unwrap_or(0.3);
        if !footprint.iter().all(|v| bounded(*v, 0., 2.))
            || !bounded(clearance, 0., 2.)
            || !bounded(reach, 0.01, 2.)
            || !bounded(step, 0., 2.)
        {
            return Err(invalid(format!(
                "Limb {}: footprint 0..2, clearance 0..2, reach 0.01..2, step 0..2 metres",
                part.id
            )));
        }
        let chain = Chain {
            bones: [a, b, c],
            pole: pole.to_array(),
            normal_axis: normal_axis.to_array(),
            probe_up: 0.5,
            probe_down: 0.8,
            max_correction: 2.,
            support_radius: 0.,
            support_tolerance: 0.03,
            sole_offset: sole_offset.min(1.),
            max_slope_degrees: 50.,
        };
        chain.validate_ancestry(rig.rig)?;
        let sole = sole_outline(rig, asset, c);
        Ok(Some(Limb {
            sole,
            chain,
            support: matches!(p.role, Role::Support),
            footprint,
            clearance,
            reach,
            step,
        }))
    }
}
