//! Things held by other things: anchors on entities (sockets), parametric links
//! and assemblies.
//!
//! A link is one family of constraints between two anchors. Rope, chain, rod,
//! hinge, spring, slider and weld are parameter values, not types. The solver is
//! chosen by the parameters: `segments >= 2` is a flexible chain solved by the
//! XPBD rope; otherwise the link is a Rapier joint whose locked axes, limits and
//! motors come from `distance`, `bend`, `twist`, `hinge_axis`, `slide_axis`,
//! `spring` and `stretch_compliance`.
//!
//! An assembly is a graph of bodies and links authored as one object and
//! instantiated whole (nunchaku, fishing rod, chair). Contract: `docs/links.md`.
use super::{Anchor, Attachment, bounded, coordinate, label, tags};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_SOCKETS: usize = 64;
pub const MAX_LINK_TEMPLATES: usize = 64;
pub const MAX_LINKS: usize = 128;
pub const MAX_ASSEMBLIES: usize = 32;
pub const MAX_PARTS: usize = 16;
pub const MAX_INSTANCES: usize = 64;
pub const MAX_PROPAGATION: usize = 8;
/// Links that pass attributes along one path (propagation depth).
pub const MAX_PROPAGATION_DEPTH: usize = 4;
/// Named collision groups a document may use (bits 1..30).
pub const MAX_COLLISION_GROUPS: usize = 30;
/// Reserved group of every mechanics body (bit 32).
pub const BODY_GROUP: &str = "body";
/// Reserved group of scene colliders that declare nothing, once a document
/// names any group (bit 31).
pub const DEFAULT_GROUP: &str = "default";

/// Collision membership and filter by named groups. Two colliders touch only
/// when each belongs to a group the other does not ignore.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Collision {
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub ignores: Vec<String>,
}

/// Collision groups of a scene entity (an actor, a door, a chair).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EntityCollision {
    pub entity: String,
    pub collision: Collision,
}

fn one() -> f64 {
    1.
}
fn reach() -> f32 {
    2.
}
fn link_density() -> f32 {
    0.05
}
fn link_damping() -> f32 {
    0.02
}
fn link_radius() -> f32 {
    0.01
}
fn material_density() -> f32 {
    7850.
}
fn yes() -> bool {
    true
}
fn link_color() -> [f32; 3] {
    [0.6, 0.6, 0.62]
}

/// A named point on a scene entity, in the entity's body frame ("right_hand").
/// The simulation does not read animated poses: a socket is a fixed offset.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Socket {
    pub entity: String,
    pub name: String,
    #[serde(default)]
    pub offset: [f32; 3],
}

/// Freedom of a rotational degree of freedom.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Angular {
    #[default]
    Free,
    Locked,
    /// Limited range in degrees.
    Limit {
        min_degrees: f32,
        max_degrees: f32,
    },
}

/// Allowed distance between the two anchor points, metres. `min == max == 0`
/// pins them together; `min < max` leaves slack (a rope joint); `min == max > 0`
/// is a rigid rod.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Distance {
    #[serde(default)]
    pub min: f32,
    #[serde(default)]
    pub max: f32,
}

/// A spring towards `target` (metres along the link, or degrees about a hinge).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spring {
    /// N/m, or N·m/rad about a hinge.
    pub stiffness: f32,
    #[serde(default)]
    pub damping: f32,
    #[serde(default)]
    pub target: f32,
}

fn motor_stiffness() -> f32 {
    4000.
}
fn motor_damping() -> f32 {
    200.
}

/// A joint motor of a hinge (about its axis) or a slider (along it). Its
/// gains act on acceleration (scaled by the joint's effective mass), so the
/// same values suit most machines: `stiffness` (1/s²) pulls towards a
/// position, `damping` (1/s) towards a velocity; the defaults hold a loaded
/// arm within about a degree. `max_force` (N along a slider, N·m about a
/// hinge) is the most it applies: a heavy load stalls it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Motor {
    pub max_force: f32,
    #[serde(default = "motor_stiffness")]
    pub stiffness: f32,
    #[serde(default = "motor_damping")]
    pub damping: f32,
}

/// The link can change length at runtime (`reel` action).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Reel {
    pub min: f32,
    pub max: f32,
    /// Reeling in stalls while tension exceeds this, N.
    #[serde(default)]
    pub force: Option<f32>,
}

/// Direction in which attributes flow through a link.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    /// From what holds the start anchor to what holds the end anchor.
    #[default]
    StartToEnd,
    EndToStart,
    Both,
}

/// Influence attributes this link passes on: the wielder's strength reaches the
/// weapon, the ring's resistance reaches the wearer. Contributions add to the
/// receiver's own value, multiplied by `factor` (and by every factor along a
/// chain of links, up to four links).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Propagation {
    pub attributes: Vec<String>,
    #[serde(default)]
    pub direction: Flow,
    #[serde(default = "one")]
    pub factor: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LinkTemplate {
    pub id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Allowed distance between the anchors. For flexible links `max` is the
    /// initial length.
    #[serde(default)]
    pub distance: Distance,
    /// 0 solves the link as one joint. 2..256 simulates a flexible chain of that
    /// many particles (rope, chain, line).
    #[serde(default)]
    pub segments: u16,
    /// Elasticity in m/N. Flexible: XPBD stretch compliance. Joint: the distance
    /// becomes a spring of stiffness 1/compliance towards `distance.max`.
    #[serde(default)]
    pub stretch_compliance: f32,
    /// Rotation about the two axes across the link (flexion).
    #[serde(default)]
    pub bend: Angular,
    /// Flexible chains only: bending compliance when `bend` is locked (0 = stiff rod).
    #[serde(default)]
    pub bend_compliance: f32,
    /// Rotation about the link axis (torsion); about the hinge axis for hinges.
    #[serde(default)]
    pub twist: Angular,
    /// Hinge axis in the start body's frame: only rotation about it stays free,
    /// within `twist`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge_axis: Option<[f32; 3]>,
    /// Slider axis in the start body's frame: translation along it within `distance`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_axis: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spring: Option<Spring>,
    /// A driven hinge or slider (scene 152): the `drive` action sets where it
    /// goes or how fast; `max_force` is what it can push with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motor: Option<Motor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reel: Option<Reel>,
    /// The link breaks when its force exceeds this, N.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_force: Option<f32>,
    /// Emits `link_tension` each time the force rises above this, N.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension_event: Option<f32>,
    /// Flexible chains: kg/m.
    #[serde(default = "link_density")]
    pub linear_density: f32,
    #[serde(default = "link_damping")]
    pub damping: f32,
    #[serde(default = "link_radius")]
    pub radius: f32,
    #[serde(default = "material_density")]
    pub material_density: f32,
    #[serde(default = "yes")]
    pub collides: bool,
    #[serde(default)]
    pub propagate: Vec<Propagation>,
    #[serde(default = "link_color")]
    pub color: [f32; 3],
}
impl LinkTemplate {
    pub fn flexible(&self) -> bool {
        self.segments >= 2
    }
    /// Length bounds a reel may reach.
    pub fn length_bounds(&self) -> (f32, f32) {
        match self.reel {
            Some(r) => (r.min, r.max),
            None => (self.distance.max, self.distance.max),
        }
    }
    /// The same parameters as a rope template, for the flexible solver.
    pub fn rope(&self) -> super::RopeTemplate {
        let (min, max) = self.length_bounds();
        super::RopeTemplate {
            id: self.id.clone(),
            tags: self.tags.clone(),
            particles: self.segments,
            linear_density: self.linear_density,
            stretch_compliance: self.stretch_compliance,
            damping: self.damping,
            break_tension: self.break_force,
            reel_force: self.reel.and_then(|r| r.force),
            tension_event: self.tension_event,
            radius: self.radius,
            material_density: self.material_density,
            collides: self.collides,
            min_length: min.max(0.01),
            max_length: max.max(min.max(0.01)),
            color: self.color,
            bend_limit_degrees: match self.bend {
                Angular::Free => None,
                Angular::Locked => Some(0.),
                Angular::Limit {
                    min_degrees,
                    max_degrees,
                } => Some(min_degrees.abs().max(max_degrees.abs()).min(179.)),
            },
            bend_compliance: self.bend_compliance,
        }
    }
}

/// A link between two anchors. In an assembly, `body` anchors name parts and
/// `point` anchors are relative to the assembly origin.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlacedLink {
    pub id: String,
    pub template: String,
    pub start: Anchor,
    pub end: Anchor,
    /// Initial length (flexible) or maximum distance (joint); defaults to `distance.max`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f32>,
    /// Bodies held along a flexible link (fixed or sliding).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: String,
    /// Body template.
    pub template: String,
    #[serde(default)]
    pub offset: [f32; 3],
    /// Euler XYZ, degrees.
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default)]
    pub fixed: bool,
}

/// Where hands hold the assembly by default.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Grip {
    pub part: String,
    #[serde(default)]
    pub offset: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Assembly {
    pub id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub links: Vec<PlacedLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grip: Option<Grip>,
    /// Parts of one instance touch each other (false: a chain of links that
    /// must pass through itself, a folding tool).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub self_collision: bool,
}
fn is_yes(v: &bool) -> bool {
    *v
}

/// An assembly present when the simulation starts. Parts are named `{id}.{part}`
/// and links `{id}.{link}`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlacedAssembly {
    pub id: String,
    pub assembly: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: [f32; 3],
}

/// Runtime grab: the holder's socket (or offset) is linked to the target.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GrabSpec {
    /// Entity that holds (becomes the instigator of what it holds).
    pub holder: String,
    /// Socket of the holder; otherwise `offset` from its centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    #[serde(default)]
    pub offset: [f32; 3],
    /// Mechanics body (an assembly part grabs the whole assembly by its grip).
    pub target: String,
    /// Link template of the grip.
    pub template: String,
    /// Link ID; defaults to `{holder}.grip`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Maximum distance from the hand to the grip point, metres.
    #[serde(default = "reach")]
    pub reach: f32,
}

pub fn euler(rotation: [f32; 3]) -> glam::Quat {
    let r = rotation.map(f32::to_radians);
    glam::Quat::from_euler(glam::EulerRot::XYZ, r[0], r[1], r[2])
}

fn angular(a: Angular) -> bool {
    match a {
        Angular::Limit {
            min_degrees,
            max_degrees,
        } => {
            bounded(min_degrees, -180., 180.)
                && bounded(max_degrees, -180., 180.)
                && min_degrees <= max_degrees
        }
        _ => true,
    }
}
fn axis(a: Option<[f32; 3]>) -> bool {
    a.is_none_or(|a| a.iter().all(|v| v.is_finite()) && glam::Vec3::from(a).length_squared() > 1e-6)
}

impl LinkTemplate {
    fn validate(&self) -> Result<()> {
        let d = self.distance;
        let flexible = self.flexible();
        let ok = label(&self.id)
            && tags(&self.tags)
            && (self.segments == 0 || (2..=super::MAX_PARTICLES as u16).contains(&self.segments))
            && bounded(d.min, 0., 10000.)
            && bounded(d.max, d.min, 10000.)
            && bounded(self.stretch_compliance, 0., 1.)
            && bounded(self.bend_compliance, 0., 1.)
            && angular(self.bend)
            && angular(self.twist)
            && axis(self.hinge_axis)
            && axis(self.slide_axis)
            && !(self.hinge_axis.is_some() && self.slide_axis.is_some())
            && self.spring.is_none_or(|s| {
                bounded(s.stiffness, 0., 1e9)
                    && bounded(s.damping, 0., 1e9)
                    && bounded(s.target, -10000., 10000.)
            })
            && self.motor.is_none_or(|m| {
                bounded(m.max_force, 0.001, 1e10)
                    && bounded(m.stiffness, 0., 1e6)
                    && bounded(m.damping, 0., 1e6)
                    && (self.hinge_axis.is_some() || self.slide_axis.is_some())
                    && self.spring.is_none()
            })
            && self.reel.is_none_or(|r| {
                bounded(r.min, 0.01, 10000.)
                    && bounded(r.max, r.min, 10000.)
                    && r.force.is_none_or(|f| bounded(f, 0.001, 1e9))
            })
            && self.break_force.is_none_or(|v| bounded(v, 0.001, 1e9))
            && self.tension_event.is_none_or(|v| bounded(v, 0.001, 1e9))
            && bounded(self.linear_density, 0.00001, 1000.)
            && bounded(self.damping, 0., 100.)
            && bounded(self.radius, 0.001, 1.)
            && bounded(self.material_density, 1., 30000.)
            && self.propagate.len() <= MAX_PROPAGATION
            && self.propagate.iter().all(|p| {
                !p.attributes.is_empty()
                    && p.attributes.len() <= 16
                    && p.attributes.iter().all(|a| label(a))
                    && p.factor.is_finite()
                    && (-100. ..=100.).contains(&p.factor)
            })
            && self.color.iter().all(|v| bounded(*v, 0., 1.))
            && if flexible {
                // A chain has no orientation: no hinge, slider, torsion or spring;
                // `bend` limits the angle between its segments.
                self.hinge_axis.is_none()
                    && self.slide_axis.is_none()
                    && self.spring.is_none()
                    && self.twist == Angular::Free
                    && (d.max >= 0.01 || self.reel.is_some())
            } else {
                true
            };
        if ok {
            Ok(())
        } else {
            Err(invalid(format!(
                "Link template {}: segments0 or 2..256, 0<=min<=max<=10000m, compliance0..1, angle limits within ±180°, nonzero axes, hinge or slider (not both), a motor only on a hinge or slider without a spring, reel0.01..10000m, propagation<=8 rules of labels with |factor|<=100; flexible links take no hinge, slider, spring or torsion (bend limits their bending)",
                self.id
            )))
        }
    }
}

impl super::Document {
    pub fn link_template(&self, id: &str) -> Option<&LinkTemplate> {
        self.link_templates.iter().find(|t| t.id == id)
    }
    pub fn assembly(&self, id: &str) -> Option<&Assembly> {
        self.assemblies.iter().find(|a| a.id == id)
    }
    pub fn socket(&self, entity: &str, name: &str) -> Option<&Socket> {
        self.sockets
            .iter()
            .find(|s| s.entity == entity && s.name == name)
    }
    /// Uses version-2 features (sockets, links, assemblies).
    pub fn uses_links(&self) -> bool {
        !self.sockets.is_empty()
            || !self.link_templates.is_empty()
            || !self.links.is_empty()
            || !self.assemblies.is_empty()
            || !self.instances.is_empty()
            || !self.entity_collision.is_empty()
            || self.body_templates.iter().any(|t| t.collision.is_some())
    }
    /// Cylinders, belts or link motors (scene 152).
    pub fn uses_structure(&self) -> bool {
        self.body_templates.iter().any(|t| t.piece.is_some())
    }
    /// Lowest scene version that holds what this document uses.
    pub fn scene_version(&self) -> u32 {
        use super::*;
        if self.body_templates.iter().any(|t| !t.parts.is_empty()) {
            PARTS_SCENE_VERSION
        } else if self.uses_bonded() {
            BONDED_SCENE_VERSION
        } else if self.uses_structure() {
            STRUCTURE_SCENE_VERSION
        } else if self.uses_traction() {
            TRACTION_SCENE_VERSION
        } else if self.uses_links() {
            LINKS_SCENE_VERSION
        } else {
            SCENE_VERSION
        }
    }
    pub fn uses_bonded(&self) -> bool {
        self.body_templates.iter().any(|t| t.piece.is_some_and(|p| p.bonded))
    }
    pub fn uses_traction(&self) -> bool {
        self.body_templates.iter().any(|t| {
            t.belt.is_some() || matches!(t.shape, super::Shape::Cylinder { .. })
        }) || self.link_templates.iter().any(|t| t.motor.is_some())
    }
    /// Named groups in bit order: declared names sorted, reserved ones apart.
    pub fn collision_groups(&self) -> Vec<String> {
        let mut names = BTreeSet::new();
        let all = self
            .body_templates
            .iter()
            .filter_map(|t| t.collision.as_ref())
            .chain(self.entity_collision.iter().map(|e| &e.collision));
        for c in all {
            names.extend(c.groups.iter().chain(&c.ignores).cloned());
        }
        names.remove(BODY_GROUP);
        names.remove(DEFAULT_GROUP);
        names.into_iter().collect()
    }

    /// Validates sockets, link templates, placed links, assemblies and instances.
    /// `body_ids` are the placed bodies; instance parts are added here.
    pub(crate) fn validate_links(
        &self,
        scene: &crate::model::Scene,
        body_ids: &mut BTreeSet<String>,
        taken: &BTreeSet<String>,
    ) -> Result<()> {
        if self.sockets.len() > MAX_SOCKETS
            || self.link_templates.len() > MAX_LINK_TEMPLATES
            || self.links.len() > MAX_LINKS
            || self.assemblies.len() > MAX_ASSEMBLIES
            || self.instances.len() > MAX_INSTANCES
        {
            return Err(invalid(
                "Mechanics: sockets<=64, link templates<=64, links<=128, assemblies<=32, instances<=64",
            ));
        }
        let groups = self.collision_groups();
        let mut entities = BTreeSet::new();
        let collisions = self
            .body_templates
            .iter()
            .filter_map(|t| t.collision.as_ref())
            .chain(self.entity_collision.iter().map(|e| &e.collision));
        for c in collisions {
            if c.groups.len() > 8
                || c.ignores.len() > 8
                || !c.groups.iter().chain(&c.ignores).all(|g| label(g))
            {
                return Err(invalid("Collision: groups<=8 and ignores<=8, labels"));
            }
        }
        if groups.len() > MAX_COLLISION_GROUPS || self.entity_collision.len() > 256 {
            return Err(invalid(
                "Collision: up to 30 named groups besides body and default; entity rules<=256",
            ));
        }
        for e in &self.entity_collision {
            if !entities.insert(e.entity.as_str())
                || !scene
                    .entities
                    .iter()
                    .any(|x| x.id == e.entity && x.body.is_some())
            {
                return Err(invalid(format!(
                    "Entity collision {}: one rule per physical entity",
                    e.entity
                )));
            }
        }
        let mut sockets = BTreeSet::new();
        for s in &self.sockets {
            if !label(&s.name)
                || !sockets.insert((s.entity.as_str(), s.name.as_str()))
                || !scene
                    .entities
                    .iter()
                    .any(|e| e.id == s.entity && e.body.is_some())
                || !s.offset.iter().all(|v| bounded(*v, -100., 100.))
            {
                return Err(invalid(format!(
                    "Socket {}.{}: unique name on a physical entity, offset ±100m",
                    s.entity, s.name
                )));
            }
        }
        let mut ids = BTreeSet::new();
        for t in &self.link_templates {
            t.validate()?;
            if !ids.insert(t.id.as_str()) {
                return Err(invalid(format!("Link template {}: duplicate ID", t.id)));
            }
        }
        let mut assembly_ids = BTreeSet::new();
        for a in &self.assemblies {
            if !label(&a.id)
                || !assembly_ids.insert(a.id.as_str())
                || !tags(&a.tags)
                || a.parts.is_empty()
                || a.parts.len() > MAX_PARTS
                || a.links.len() > MAX_PARTS
            {
                return Err(invalid(format!(
                    "Assembly {}: unique ID, 1..16 parts, links<=16",
                    a.id
                )));
            }
            let mut parts = BTreeSet::new();
            for p in &a.parts {
                let template = self.template(&p.template);
                if !label(&p.id)
                    || p.id.contains('.')
                    || !parts.insert(p.id.as_str())
                    || template.is_none_or(|t| t.representation != super::Representation::Rigid)
                    || !p.offset.iter().all(|v| bounded(*v, -100., 100.))
                    || !p.rotation.iter().all(|v| bounded(*v, -360., 360.))
                {
                    return Err(invalid(format!(
                        "Assembly {} part {}: unique ID without dots, rigid body template, offset ±100m, rotation ±360°",
                        a.id, p.id
                    )));
                }
            }
            if let Some(g) = &a.grip
                && (!parts.contains(g.part.as_str())
                    || !g.offset.iter().all(|v| bounded(*v, -100., 100.)))
            {
                return Err(invalid(format!(
                    "Assembly {}: grip on one of its parts, offset ±100m",
                    a.id
                )));
            }
            let mut link_ids = BTreeSet::new();
            for l in &a.links {
                if !link_ids.insert(l.id.as_str()) || parts.contains(l.id.as_str()) {
                    return Err(invalid(format!(
                        "Assembly {} link {}: unique among parts and links",
                        a.id, l.id
                    )));
                }
                self.validate_link(l, scene, &|id| parts.contains(id), true)?;
            }
        }
        for i in &self.instances {
            let Some(a) = self.assembly(&i.assembly) else {
                return Err(invalid(format!(
                    "Assembly instance {}: unknown assembly {}",
                    i.id, i.assembly
                )));
            };
            if !label(&i.id)
                || i.id.contains('.')
                || taken.contains(&i.id)
                || body_ids.contains(&i.id)
                || !coordinate(i.position)
                || !i.rotation.iter().all(|v| bounded(*v, -360., 360.))
            {
                return Err(invalid(format!(
                    "Assembly instance {}: unique ID without dots, finite position, rotation ±360°",
                    i.id
                )));
            }
            for p in &a.parts {
                if !body_ids.insert(format!("{}.{}", i.id, p.id)) {
                    return Err(invalid(format!(
                        "Assembly instance {}: part {} collides with a body ID",
                        i.id, p.id
                    )));
                }
            }
        }
        let mut link_ids = BTreeSet::new();
        for l in &self.links {
            if !link_ids.insert(l.id.as_str()) || taken.contains(&l.id) || body_ids.contains(&l.id)
            {
                return Err(invalid(format!(
                    "Link {}: unique among bodies, ropes and links",
                    l.id
                )));
            }
            self.validate_link(l, scene, &|id| body_ids.contains(id), false)?;
        }
        Ok(())
    }

    pub(crate) fn validate_link(
        &self,
        l: &PlacedLink,
        scene: &crate::model::Scene,
        body: &dyn Fn(&str) -> bool,
        relative: bool,
    ) -> Result<()> {
        let Some(t) = self.link_template(&l.template) else {
            return Err(invalid(format!(
                "Link {}: unknown template {}",
                l.id, l.template
            )));
        };
        let (min, max) = if t.flexible() {
            let (a, b) = t.length_bounds();
            (a.max(0.01), b.max(0.01))
        } else {
            (t.distance.min, t.reel.map_or(t.distance.max, |r| r.max))
        };
        let length_ok = l.length.is_none_or(|v| bounded(v, min, max.max(min)));
        let ends = [&l.start, &l.end];
        let free = ends.iter().filter(|a| matches!(a, Anchor::Free)).count();
        if !label(&l.id)
            || !length_ok
            || l.attachments.len() > super::MAX_ATTACHMENTS
            || (!t.flexible() && (free > 0 || !l.attachments.is_empty()))
            || free == 2
            || !relative
                && ends
                    .iter()
                    .all(|a| matches!(a, Anchor::Point { .. } | Anchor::Free))
        {
            return Err(invalid(format!(
                "Link {}: label ID, length within the template, joints need two bound anchors and no attachments, at least one anchor on a body or entity",
                l.id
            )));
        }
        for anchor in ends {
            if relative && let Anchor::Point { position } = anchor {
                if !position.iter().all(|v| bounded(*v, -100., 100.)) {
                    return Err(invalid("Assembly point anchors are offsets within ±100m"));
                }
                continue;
            }
            self.validate_anchor(anchor, scene, body)?;
        }
        for a in &l.attachments {
            if !body(&a.body) || !bounded(a.at, 0., 10000.) {
                return Err(invalid(format!(
                    "Link {} attachment: known body and position >= 0",
                    l.id
                )));
            }
        }
        Ok(())
    }
}
