//! Generic physical mechanisms for gameplay: media (water and other fluids),
//! thrown bodies, ropes and the event stream they produce.
//!
//! These are engine tools, not game concepts. A fishing rod, a harpoon, a
//! grenade or a rifle round are compositions of the same parameters. Games
//! give them purpose by reacting to events.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

pub(crate) mod deformable;
pub mod links;
pub use links::{
    Angular, Assembly, Distance, Flow, GrabSpec, Grip, LinkTemplate, Motor, Part,
    PlacedAssembly, PlacedLink, Propagation, Reel, Socket, Spring,
};

/// Version 2 adds sockets, links and assemblies; version-1 documents still load.
pub const VERSION: u16 = 2;
pub const SCENE_VERSION: u32 = 140;
/// Sockets, links and assemblies require this scene version.
pub const LINKS_SCENE_VERSION: u32 = 142;
/// Cylinders, belts and link motors (vehicles and arms) require this scene version.
pub const TRACTION_SCENE_VERSION: u32 = 152;
/// Scene version that adds bodies made of several shapes (`parts`).
pub const PARTS_SCENE_VERSION: u32 = 157;
/// Most extra shapes one body template has.
pub const MAX_PARTS: usize = 16;
/// Scene version that makes construction pieces loose unless `bonded`.
pub const BONDED_SCENE_VERSION: u32 = 156;
/// Scene version that adds construction pieces held up by structural support.
pub const STRUCTURE_SCENE_VERSION: u32 = 154;
pub const MAX_MEDIA: usize = 32;
pub const MAX_TEMPLATES: usize = 64;
pub const MAX_BODIES: usize = 256;
pub const MAX_POINTS: usize = 4096;
pub const MAX_ROPES: usize = 32;
pub const MAX_PARTICLES: usize = 256;
pub const MAX_ATTACHMENTS: usize = 16;
pub const EVENT_CAPACITY: usize = 1024;
pub const MAX_COORDINATE: f32 = 100_000.;
pub const MAX_ACTIONS_PER_TICK: usize = 64;

fn yes() -> bool {
    true
}
fn version() -> u16 {
    VERSION
}
fn substeps() -> u8 {
    16
}
fn air_density() -> f32 {
    1.225
}
fn one() -> f32 {
    1.
}
fn half() -> f32 {
    0.5
}
fn restitution() -> f32 {
    0.2
}
fn rope_damping() -> f32 {
    0.02
}
fn rope_radius() -> f32 {
    0.01
}
fn material_density() -> f32 {
    1150.
}
fn rope_color() -> [f32; 3] {
    [0.85, 0.82, 0.7]
}
fn body_color() -> [f32; 3] {
    [0.8, 0.3, 0.2]
}
fn medium_color() -> [f32; 3] {
    [0.1, 0.35, 0.6]
}
fn rest_speed() -> f32 {
    0.05
}

/// Scene-level document. Empty by default; omitted from saved scenes when empty.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default = "version")]
    pub version: u16,
    /// Density of the surrounding air, kg/m³. Used for drag outside media.
    #[serde(default = "air_density")]
    pub air_density: f32,
    /// Rope solver substeps per 60 Hz tick (small-step XPBD).
    #[serde(default = "substeps")]
    pub rope_substeps: u8,
    /// Axis-aligned fluid volumes such as water.
    #[serde(default)]
    pub media: Vec<Medium>,
    /// Reusable body definitions for placed and thrown bodies.
    #[serde(default)]
    pub body_templates: Vec<BodyTemplate>,
    /// Reusable rope definitions for placed and thrown ropes.
    #[serde(default)]
    pub rope_templates: Vec<RopeTemplate>,
    /// Bodies present when the simulation starts.
    #[serde(default)]
    pub bodies: Vec<PlacedBody>,
    /// Ropes present when the simulation starts.
    #[serde(default)]
    pub ropes: Vec<PlacedRope>,
    /// Named points on scene entities (hands, belt, muzzle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sockets: Vec<Socket>,
    /// Parametric links: rope, chain, rod, hinge, spring, slider, weld.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_templates: Vec<LinkTemplate>,
    /// Links present when the simulation starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<PlacedLink>,
    /// Graphs of bodies and links authored as one object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assemblies: Vec<Assembly>,
    /// Assemblies present when the simulation starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<PlacedAssembly>,
    /// Collision groups of scene entities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_collision: Vec<links::EntityCollision>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            version: VERSION,
            air_density: air_density(),
            rope_substeps: substeps(),
            media: vec![],
            body_templates: vec![],
            rope_templates: vec![],
            bodies: vec![],
            ropes: vec![],
            sockets: vec![],
            link_templates: vec![],
            links: vec![],
            assemblies: vec![],
            instances: vec![],
            entity_collision: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Medium {
    pub id: String,
    /// Free labels such as "water"; events report them so games can filter.
    #[serde(default)]
    pub tags: Vec<String>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// kg/m³. Water is about 1000.
    pub density: f32,
    /// Drag coefficient applied to motion relative to the medium (dimensionless).
    #[serde(default = "one")]
    pub drag_coefficient: f32,
    /// Angular velocity damping per second while submerged.
    #[serde(default = "half")]
    pub angular_damping: f32,
    /// Velocity of the medium itself, m/s (a current).
    #[serde(default)]
    pub flow: [f32; 3],
    /// Draw the top surface as a thin box.
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default = "medium_color")]
    pub color: [f32; 3],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Sphere { radius: f32 },
    Box { half_extents: [f32; 3] },
    /// About the body's Y axis (a wheel turns about it; scene 152).
    Cylinder { radius: f32, half_height: f32 },
}
impl Shape {
    pub fn volume(self) -> f32 {
        match self {
            Self::Sphere { radius } => 4. / 3. * std::f32::consts::PI * radius.powi(3),
            Self::Box { half_extents: h } => 8. * h[0] * h[1] * h[2],
            Self::Cylinder {
                radius,
                half_height,
            } => std::f32::consts::PI * radius * radius * 2. * half_height,
        }
    }
    /// Cross-section used for quadratic drag.
    pub fn area(self) -> f32 {
        match self {
            Self::Sphere { radius } => std::f32::consts::PI * radius * radius,
            Self::Box { half_extents: h } => 4. * h[0].max(h[2]) * h[1].max(h[0].min(h[2])),
            Self::Cylinder {
                radius,
                half_height,
            } => 4. * radius * half_height.max(radius),
        }
    }
    pub fn half_extents(self) -> [f32; 3] {
        match self {
            Self::Sphere { radius } => [radius; 3],
            Self::Box { half_extents } => half_extents,
            Self::Cylinder {
                radius,
                half_height,
            } => [radius, half_height, radius],
        }
    }
    fn validate(self) -> bool {
        match self {
            Self::Sphere { radius } => bounded(radius, 0.001, 50.),
            Self::Box { half_extents } => half_extents.iter().all(|v| bounded(*v, 0.001, 50.)),
            Self::Cylinder {
                radius,
                half_height,
            } => bounded(radius, 0.001, 50.) && bounded(half_height, 0.001, 50.),
        }
    }
}

/// One more shape of a body, placed in the body's frame: with several, a body
/// is hollow where its parts leave room (a bucket, a crate, a trough).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ShapePart {
    pub shape: Shape,
    #[serde(default)]
    pub offset: [f32; 3],
    /// Euler XYZ, degrees.
    #[serde(default)]
    pub rotation: [f32; 3],
}
impl ShapePart {
    pub fn rotation(&self) -> glam::Quat {
        let r = self.rotation.map(f32::to_radians);
        glam::Quat::from_euler(glam::EulerRot::XYZ, r[0], r[1], r[2])
    }
    /// Half extents of the part's box in the body's frame, around its offset.
    fn half_extents(&self) -> glam::Vec3 {
        let h = glam::Vec3::from(self.shape.half_extents());
        let m = glam::Mat3::from_quat(self.rotation());
        glam::Vec3::new(
            m.row(0).abs().dot(h),
            m.row(1).abs().dot(h),
            m.row(2).abs().dot(h),
        )
    }
}

/// How a body is simulated.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Representation {
    /// Full rigid body: collides, bounces, rolls, can carry ropes, floats.
    #[default]
    Rigid,
    /// Analytic ballistic point with a swept ray per tick. Cheap; for fast,
    /// numerous rounds. Cannot carry ropes and does not float.
    Point,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Explosion {
    pub radius: f32,
    /// Impulse at the centre, N·s, falling linearly to zero at the radius.
    pub impulse: f32,
}

impl BodyTemplate {
    /// Solid volume of all the body's shapes, m³.
    pub fn volume(&self) -> f32 {
        self.shape.volume() + self.parts.iter().map(|p| p.shape.volume()).sum::<f32>()
    }
    /// Half extents of a box about the body's origin holding all its shapes.
    pub fn half_extents(&self) -> [f32; 3] {
        self.parts
            .iter()
            .fold(glam::Vec3::from(self.shape.half_extents()), |h, p| {
                h.max(glam::Vec3::from(p.offset).abs() + p.half_extents())
            })
            .to_array()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BodyVisual {
    pub asset: String,
    pub color: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BodyTemplate {
    /// Rigid meshes in body-local coordinates, independent of contact geometry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visuals: Vec<BodyVisual>,
    pub id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub representation: Representation,
    pub shape: Shape,
    pub mass_kg: f32,
    #[serde(default = "restitution")]
    pub restitution: f32,
    #[serde(default = "half")]
    pub friction: f32,
    #[serde(default = "one")]
    pub gravity_scale: f32,
    /// Quadratic drag coefficient (sphere ≈ 0.47, bullet ≈ 0.3). Zero disables air drag.
    #[serde(default)]
    pub drag_coefficient: f32,
    /// Removed after this many ticks; None keeps it.
    #[serde(default)]
    pub lifetime_ticks: Option<u32>,
    /// Emits `fuse` (and explodes if configured) after this many ticks.
    #[serde(default)]
    pub fuse_ticks: Option<u32>,
    #[serde(default)]
    pub explosion: Option<Explosion>,
    /// Remove the body when its fuse fires.
    #[serde(default)]
    pub remove_on_fuse: bool,
    /// On impact, stick to what was hit and follow it (harpoon, arrow).
    #[serde(default)]
    pub stick_on_impact: bool,
    /// Remove on first impact (rounds).
    #[serde(default)]
    pub remove_on_impact: bool,
    /// Minimum relative speed change, m/s, that reports an impact.
    #[serde(default = "one")]
    pub impact_event_speed: f32,
    /// Speed below which the body is considered at rest (emits `came_to_rest`; it
    /// must exceed twice this speed before it can rest again).
    #[serde(default = "rest_speed")]
    pub rest_speed: f32,
    #[serde(default = "body_color")]
    pub color: [f32; 3],
    /// Collision groups; None keeps the default (touches the world, not other bodies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision: Option<links::Collision>,
    /// The body's surface runs along an axis, as a track or a conveyor does:
    /// what it touches is driven along it (scene 152). The speed is set by
    /// the `belt` action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub belt: Option<Belt>,
    /// More shapes of the body beside `shape` (scene 157): a bucket is a
    /// floor (`shape`) with a back and two sides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ShapePart>,
    /// A construction piece (scene 154): see [`Piece`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<Piece>,
}

/// A construction piece: a wall, column, beam, slab or stair. It stays fixed
/// while a chain of touching pieces ties it to the ground, falls (turns
/// dynamic) when it loses that support and breaks when it carries more than
/// it can. Every body touches pieces unless their template names groups. Support
/// is 1 on a foundation that touches the ground and drops by a loss for each
/// piece crossed, more sideways (a beam, a slab) than upward (a column, a
/// wall); load is the piece's mass plus what rests on it, passed down to the
/// pieces that support it.
///
/// A loose piece (the default, scene 156) only rests on what is under it, and
/// stands while its middle is over what holds it up: a beam on two columns
/// falls when one goes. A `bonded` piece is tied to every piece it touches
/// (reinforced concrete, welded steel) and can reach out sideways from them.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// Support lost reaching this piece from one beside it, (0, 1].
    #[serde(default = "piece_horizontal")]
    pub horizontal_loss: f32,
    /// Support lost reaching this piece from one under it, (0, 1].
    #[serde(default = "piece_vertical")]
    pub vertical_loss: f32,
    /// The piece falls below this support, 0..1.
    #[serde(default = "piece_min")]
    pub min_support: f32,
    /// Most mass the piece carries (its own, what rests on it and what the
    /// pieces it holds up pass down), kg; above it the piece breaks and is
    /// removed. None: unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_kg: Option<f32>,
    /// It may stand on the ground (terrain, earthwork, fixed scene bodies).
    #[serde(default)]
    pub foundation: bool,
    /// Tied to the pieces it touches: it takes support from beside it and
    /// can hang out over nothing (scene 156). Loose otherwise.
    #[serde(default)]
    pub bonded: bool,
}
fn piece_horizontal() -> f32 {
    0.25
}
fn piece_vertical() -> f32 {
    0.05
}
fn piece_min() -> f32 {
    0.1
}
/// A running surface: the direction, in the body's frame, its contacts are
/// driven along at the belt's speed (a track's ground side runs backwards
/// as the vehicle moves forwards).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Belt {
    pub axis: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RopeTemplate {
    pub id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Number of simulated particles along the rope (2..256).
    pub particles: u16,
    /// Mass per metre, kg/m.
    pub linear_density: f32,
    /// Stretch compliance in m/N (XPBD). Zero is inextensible; larger is more elastic.
    #[serde(default)]
    pub stretch_compliance: f32,
    /// Velocity damping per second.
    #[serde(default = "rope_damping")]
    pub damping: f32,
    /// The rope breaks when a segment's tension exceeds this, N.
    #[serde(default)]
    pub break_tension: Option<f32>,
    /// Reeling in stalls while tension exceeds this, N (a winch's pulling force).
    /// None reels at the requested speed whatever the load.
    #[serde(default)]
    pub reel_force: Option<f32>,
    /// Emits `rope_tension` each time tension rises above this threshold, N.
    #[serde(default)]
    pub tension_event: Option<f32>,
    /// Radius used for drawing, collision and drag, metres.
    #[serde(default = "rope_radius")]
    pub radius: f32,
    /// Density of the rope material, kg/m³ (nylon ≈ 1150, steel ≈ 7850); sets buoyancy.
    #[serde(default = "material_density")]
    pub material_density: f32,
    /// Collide rope particles with the world.
    #[serde(default = "yes")]
    pub collides: bool,
    pub min_length: f32,
    pub max_length: f32,
    #[serde(default = "rope_color")]
    pub color: [f32; 3],
    /// Bending: the largest angle between consecutive segments, degrees (0 keeps
    /// the line straight, a stiff rod). None bends freely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_limit_degrees: Option<f32>,
    /// Bending compliance (XPBD, 1/N): zero is rigid, larger is softer.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bend_compliance: f32,
}

/// Where a rope end or attachment is held.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Anchor {
    /// A fixed world point.
    Point { position: [f32; 3] },
    /// A scene entity (player, NPC, prop) plus an offset from its centre, in its frame.
    /// Dynamic entities are pulled by the rope; others act as fixed holders.
    Entity {
        id: String,
        #[serde(default)]
        offset: [f32; 3],
    },
    /// A mechanics body (placed or thrown) by its instance ID, plus an offset in its frame.
    Body {
        id: String,
        #[serde(default)]
        offset: [f32; 3],
    },
    /// A named socket of a scene entity (a hand).
    Socket { entity: String, name: String },
    /// Free end.
    Free,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    /// Mechanics body instance ID.
    pub body: String,
    /// Distance from the rope start, metres. Clamped to the rope.
    pub at: f32,
    /// Slide along the line instead of holding one place (a float, a bead).
    #[serde(default)]
    pub slide: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlacedBody {
    pub id: String,
    pub template: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub velocity: [f32; 3],
    /// Fixed bodies do not move; useful as holders.
    #[serde(default)]
    pub fixed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlacedRope {
    pub id: String,
    pub template: String,
    pub length: f32,
    pub start: Anchor,
    pub end: Anchor,
    /// Bodies held along the rope (floats, weights, beads).
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

/// Where a thrown body starts.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Origin {
    Point {
        position: [f32; 3],
    },
    Entity {
        id: String,
        #[serde(default)]
        offset: [f32; 3],
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThrowRope {
    pub template: String,
    /// Holder of the other end (rod tip, the thrower).
    pub anchor: Anchor,
    /// Line available to pay out (free spool) while the body flies; defaults to
    /// the template's max_length. The rope starts at the distance to the origin.
    #[serde(default)]
    pub length: Option<f32>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

/// Runtime actions. Validated when queued and applied at the start of the next tick.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
pub enum Action {
    /// Launch a body. With `rope`, a rope connects the anchor to the body.
    Throw {
        /// Instance ID for the new body (unique among live bodies).
        id: String,
        template: String,
        origin: Origin,
        direction: [f32; 3],
        speed: f32,
        /// Ignore collisions with this entity (the thrower).
        #[serde(default)]
        ignore_entity: Option<String>,
        #[serde(default)]
        rope: Option<ThrowRope>,
        /// Place extra bodies (floats, weights) before attaching them to the rope.
        #[serde(default)]
        companions: Vec<Companion>,
        /// A fixed body facing `direction` (a wall); rigid templates, no rope.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fixed: bool,
    },
    /// Change a rope's length continuously; positive shortens (reels in).
    Reel { rope: String, speed: f32 },
    /// Detach a rope end.
    Release { rope: String, end: RopeEnd },
    /// Remove a body or a rope.
    Remove { id: String },
    /// Add an instantaneous impulse to a body, N·s. With `at` (body frame) it
    /// also turns the body; `angular` adds an angular impulse, N·m·s.
    Impulse {
        body: String,
        impulse: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f32; 3]>,
        #[serde(default)]
        angular: [f32; 3],
    },
    /// Instantiate an assembly: parts `{id}.{part}`, links `{id}.{link}`.
    Spawn {
        id: String,
        assembly: String,
        position: [f32; 3],
        #[serde(default)]
        rotation: [f32; 3],
        #[serde(default)]
        velocity: [f32; 3],
        /// Entity credited with what the parts hit (the thrower).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instigator: Option<String>,
    },
    /// Create a link between two anchors now.
    Attach { link: PlacedLink },
    /// Remove a link (bodies stay).
    Detach { link: String },
    /// A holder takes a body (or the assembly it belongs to) by its grip.
    Grab(GrabSpec),
    /// The holder lets go of everything it holds.
    Drop { holder: String },
    /// Drive a link's motor (scene 152). `position` alone goes to and holds
    /// it (degrees about a hinge, metres along a slider); with `velocity`
    /// the held position moves there at that rate (an arm's cylinder);
    /// `velocity` alone turns or slides at that speed (a wheel, a winch).
    /// Neither leaves the joint free.
    Drive {
        link: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        velocity: Option<f32>,
    },
    /// Set a belt body's surface speed, m/s along its belt axis (scene 152).
    Belt { body: String, speed: f32 },
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Companion {
    pub id: String,
    pub template: String,
    /// Offset from the thrown body's origin.
    #[serde(default)]
    pub offset: [f32; 3],
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RopeEnd {
    Start,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Inspect,
    /// Replace the authored document (paused scene; resets the runtime like other scene edits).
    Replace {
        document: Arc<Document>,
    },
    /// Queue runtime actions for the next tick.
    Act {
        actions: Vec<Action>,
    },
    /// Events with sequence greater than `after` (use the returned `last` next time).
    Events {
        #[serde(default)]
        after: u64,
        #[serde(default)]
        filter: Option<EventFilter>,
    },
}

/// Filter for subscriptions. Every present field must match.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EventFilter {
    #[serde(default)]
    pub kinds: Vec<EventKind>,
    /// The event's subject (body or rope) must carry one of these tags.
    #[serde(default)]
    pub subject_tags: Vec<String>,
    /// The medium or the other object must carry one of these tags.
    #[serde(default)]
    pub other_tags: Vec<String>,
    #[serde(default)]
    pub subject: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    EnteredMedium,
    LeftMedium,
    Impact,
    Stuck,
    Fuse,
    Expired,
    CameToRest,
    RopeTension,
    RopeBroke,
    Removed,
    /// A fixed (anchored) granular stone came loose; `other` names the cause.
    Released,
    /// A loose granular stone became fixed.
    Anchored,
    /// A link was created at runtime (attach, grab).
    Attached,
    /// A link was removed (detach, drop, a removed body).
    Detached,
    LinkTension,
    LinkBroke,
    /// A construction piece lost its support and fell (`value` is the
    /// support), or carried more than its capacity and broke (`value` is the
    /// load, kg; the piece is removed).
    Collapsed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Event {
    pub sequence: u64,
    pub tick: u64,
    pub kind: EventKind,
    /// Body or rope instance ID.
    pub subject: String,
    pub subject_tags: Vec<String>,
    /// Medium, entity or body involved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_tags: Vec<String>,
    pub position: [f32; 3],
    /// Relative speed for impacts, tension (N) for rope events.
    #[serde(default)]
    pub value: f32,
    /// Entity that threw the subject body (origin entity or ignored thrower).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instigator: Option<String>,
    /// Mass of the subject body, kg (body events).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mass: f32,
    /// Impacts: unit normal of the surface hit, pointing back at the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<[f32; 3]>,
    /// Impacts: unit direction the body was travelling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming: Option<[f32; 3]>,
}
fn is_zero(v: &f32) -> bool {
    *v == 0.
}
impl EventFilter {
    pub fn matches(&self, e: &Event) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&e.kind))
            && self.subject.as_ref().is_none_or(|s| *s == e.subject)
            && (self.subject_tags.is_empty()
                || self.subject_tags.iter().any(|t| e.subject_tags.contains(t)))
            && (self.other_tags.is_empty()
                || self.other_tags.iter().any(|t| e.other_tags.contains(t)))
    }
}

pub fn document_empty(d: &Arc<Document>) -> bool {
    d.is_empty()
}
pub(crate) fn bounded(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}
pub(crate) fn coordinate(p: [f32; 3]) -> bool {
    p.iter()
        .all(|v| bounded(*v, -MAX_COORDINATE, MAX_COORDINATE))
}
pub(crate) fn label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64
}
pub(crate) fn tags(t: &[String]) -> bool {
    t.len() <= 16 && t.iter().all(|t| label(t))
}

impl Document {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn template(&self, id: &str) -> Option<&BodyTemplate> {
        self.body_templates.iter().find(|t| t.id == id)
    }
    pub fn rope_template(&self, id: &str) -> Option<&RopeTemplate> {
        self.rope_templates.iter().find(|t| t.id == id)
    }
    pub fn validate(&self, scene: &crate::model::Scene) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        if scene.version < SCENE_VERSION {
            return Err(invalid("Mechanics require scene140"));
        }
        if !(1..=VERSION).contains(&self.version)
            || self.version < 2 && self.uses_links()
            || self.uses_links() && scene.version < LINKS_SCENE_VERSION
            || self.uses_traction() && scene.version < TRACTION_SCENE_VERSION
            || self.uses_structure() && scene.version < STRUCTURE_SCENE_VERSION
            || self.uses_bonded() && scene.version < BONDED_SCENE_VERSION
            || self.body_templates.iter().any(|t| !t.parts.is_empty())
                && scene.version < PARTS_SCENE_VERSION
            || !bounded(self.air_density, 0., 20.)
            || !(1..=64).contains(&self.rope_substeps)
            || self.media.len() > MAX_MEDIA
            || self.body_templates.len() > MAX_TEMPLATES
            || self.rope_templates.len() > MAX_TEMPLATES
            || self.bodies.len() > MAX_BODIES
            || self.ropes.len() > MAX_ROPES
        {
            return Err(invalid(
                "Mechanics version1..2 (sockets, links and assemblies need version2 and scene142), air density0..20, rope substeps1..64, media32, templates64, bodies256, ropes32",
            ));
        }
        let mut ids = BTreeSet::new();
        for m in &self.media {
            if !label(&m.id)
                || !ids.insert(m.id.as_str())
                || !tags(&m.tags)
                || !coordinate(m.min)
                || !coordinate(m.max)
                || (0..3).any(|a| m.max[a] <= m.min[a])
                || !bounded(m.density, 0., 20000.)
                || !bounded(m.drag_coefficient, 0., 100.)
                || !bounded(m.angular_damping, 0., 100.)
                || !m.flow.iter().all(|v| bounded(*v, -100., 100.))
                || !m.color.iter().all(|v| bounded(*v, 0., 1.))
            {
                return Err(invalid(format!(
                    "Medium {}: unique ID, tags<=16, min<max within ±100km, density0..20000, drag0..100, flow ±100m/s",
                    m.id
                )));
            }
        }
        let mut template_ids = BTreeSet::new();
        for t in &self.body_templates {
            if !t.visuals.is_empty() {
                if scene.version < 161 || t.visuals.len() > 32 {
                    return Err(invalid("Body visuals require scene161 and at most 32 meshes"));
                }
                for visual in &t.visuals {
                    let asset = scene.meshes.asset(&visual.asset)?;
                    if asset.rig.is_some() || !visual.color.iter().all(|v| bounded(*v, 0., 1.)) {
                        return Err(invalid("Body visuals require rigid assets and colors in 0..1"));
                    }
                }
            }
            if !label(&t.id)
                || !template_ids.insert(t.id.as_str())
                || !tags(&t.tags)
                || !t.shape.validate()
                || !bounded(t.mass_kg, 0.0001, 100000.)
                || !bounded(t.restitution, 0., 1.)
                || !bounded(t.friction, 0., 10.)
                || !bounded(t.gravity_scale, -10., 10.)
                || !bounded(t.drag_coefficient, 0., 10.)
                || !bounded(t.impact_event_speed, 0., 10000.)
                || !bounded(t.rest_speed, 0., 100.)
                || t.lifetime_ticks.is_some_and(|v| v == 0 || v > 3_600_000)
                || t.fuse_ticks.is_some_and(|v| v == 0 || v > 3_600_000)
                || t.explosion.is_some_and(|e| {
                    !bounded(e.radius, 0.01, 1000.) || !bounded(e.impulse, 0., 1e7)
                })
                || !t.color.iter().all(|v| bounded(*v, 0., 1.))
                || t.representation == Representation::Point && t.stick_on_impact
                || t.belt.is_some_and(|b| {
                    t.representation == Representation::Point
                        || !b.axis.iter().all(|v| v.is_finite())
                        || glam::Vec3::from(b.axis).length() < 0.1
                })
                || t.parts.len() > MAX_PARTS
                || !t.parts.is_empty() && (t.representation == Representation::Point || t.piece.is_some())
                || t.parts.iter().any(|p| {
                    !p.shape.validate()
                        || !p.offset.iter().all(|v| bounded(*v, -50., 50.))
                        || !p.rotation.iter().all(|v| bounded(*v, -360., 360.))
                })
                || t.piece.is_some_and(|p| {
                    t.representation == Representation::Point
                        || !(p.horizontal_loss > 0. && p.horizontal_loss <= 1.)
                        || !(p.vertical_loss > 0. && p.vertical_loss <= 1.)
                        || !bounded(p.min_support, 0., 1.)
                        || p.capacity_kg.is_some_and(|c| !bounded(c, 0.001, 1e9))
                })
            {
                return Err(invalid(format!(
                    "Body template {}: unique ID, shape 0.001..50m, mass>0, restitution0..1, gravity ±10, drag0..10; point bodies cannot stick, run a belt, be a piece or have parts; up to 16 parts within 50 m, not on pieces; a belt axis is not zero; a piece's losses are in (0, 1], min support 0..1, capacity 0.001..1e9 kg",
                    t.id
                )));
            }
        }
        let mut rope_ids = BTreeSet::new();
        for t in &self.rope_templates {
            if !label(&t.id)
                || !rope_ids.insert(t.id.as_str())
                || !tags(&t.tags)
                || !(2..=MAX_PARTICLES as u16).contains(&t.particles)
                || !bounded(t.linear_density, 0.00001, 1000.)
                || !bounded(t.stretch_compliance, 0., 1.)
                || !bounded(t.damping, 0., 100.)
                || t.break_tension.is_some_and(|v| !bounded(v, 0.001, 1e9))
                || t.reel_force.is_some_and(|v| !bounded(v, 0.001, 1e9))
                || t.tension_event.is_some_and(|v| !bounded(v, 0.001, 1e9))
                || !bounded(t.radius, 0.001, 1.)
                || !bounded(t.material_density, 1., 30000.)
                || !bounded(t.min_length, 0.01, 10000.)
                || !bounded(t.max_length, t.min_length, 10000.)
                || !t.color.iter().all(|v| bounded(*v, 0., 1.))
                || t.bend_limit_degrees.is_some_and(|v| !bounded(v, 0., 179.))
                || !bounded(t.bend_compliance, 0., 1.)
            {
                return Err(invalid(format!(
                    "Rope template {}: unique ID, particles2..256, density>0, compliance0..1, bend limit0..179°, bend compliance0..1, radius0.001..1, 0.01<=min<=max<=10000m",
                    t.id
                )));
            }
        }
        let mut body_ids: BTreeSet<&str> = BTreeSet::new();
        for b in &self.bodies {
            let template = self.template(&b.template);
            if !label(&b.id)
                || !body_ids.insert(b.id.as_str())
                || !coordinate(b.position)
                || !b.velocity.iter().all(|v| bounded(*v, -2000., 2000.))
                || template.is_none_or(|t| t.representation == Representation::Point && b.fixed)
            {
                return Err(invalid(format!(
                    "Body {}: unique ID, known template, finite position/velocity; point bodies cannot be fixed",
                    b.id
                )));
            }
        }
        let mut placed_ropes = BTreeSet::new();
        for r in &self.ropes {
            let Some(t) = self.rope_template(&r.template) else {
                return Err(invalid(format!("Rope {}: unknown template", r.id)));
            };
            if !label(&r.id)
                || !placed_ropes.insert(r.id.as_str())
                || body_ids.contains(r.id.as_str())
                || !bounded(r.length, t.min_length, t.max_length)
                || r.attachments.len() > MAX_ATTACHMENTS
            {
                return Err(invalid(format!(
                    "Rope {}: unique ID, length within template limits, attachments<=16",
                    r.id
                )));
            }
            for anchor in [&r.start, &r.end] {
                self.validate_anchor(anchor, scene, &|id| body_ids.contains(id))?;
            }
            for a in &r.attachments {
                if !body_ids.contains(a.body.as_str()) || !bounded(a.at, 0., r.length) {
                    return Err(invalid(format!(
                        "Rope {} attachment: placed body and position within the rope",
                        r.id
                    )));
                }
            }
        }
        let mut all: BTreeSet<String> = body_ids.iter().map(|s| s.to_string()).collect();
        let taken: BTreeSet<String> = placed_ropes.iter().map(|s| s.to_string()).collect();
        self.validate_links(scene, &mut all, &taken)?;
        Ok(())
    }
    pub(crate) fn validate_anchor(
        &self,
        anchor: &Anchor,
        scene: &crate::model::Scene,
        body: &dyn Fn(&str) -> bool,
    ) -> Result<()> {
        let ok = match anchor {
            Anchor::Point { position } => coordinate(*position),
            Anchor::Entity { id, offset } => {
                scene
                    .entities
                    .iter()
                    .any(|e| e.id == *id && e.body.is_some())
                    && offset.iter().all(|v| bounded(*v, -100., 100.))
            }
            Anchor::Body { id, offset } => {
                body(id) && offset.iter().all(|v| bounded(*v, -100., 100.))
            }
            Anchor::Socket { entity, name } => self.socket(entity, name).is_some(),
            Anchor::Free => true,
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Anchor: finite point, physical scene entity with offset ±100m, known body with offset ±100m, or declared socket",
            ))
        }
    }
}
impl Action {
    /// Static validation; references to live objects are checked by the runtime.
    pub fn validate(&self, document: &Document, scene: &crate::model::Scene) -> Result<()> {
        let ok = match self {
            Self::Throw {
                id,
                template,
                origin,
                direction,
                speed,
                rope,
                companions,
                ignore_entity,
                fixed,
            } => {
                let origin_ok = match origin {
                    Origin::Point { position } => coordinate(*position),
                    Origin::Entity { id, offset } => {
                        scene
                            .entities
                            .iter()
                            .any(|e| e.id == *id && e.body.is_some())
                            && offset.iter().all(|v| bounded(*v, -100., 100.))
                    }
                };
                let t = document.template(template);
                label(id)
                    && t.is_some()
                    && (!*fixed
                        || rope.is_none()
                            && companions.is_empty()
                            && t.is_some_and(|t| t.representation == Representation::Rigid))
                    && origin_ok
                    && direction.iter().all(|v| v.is_finite())
                    && glam::Vec3::from(*direction).length_squared() > 1e-8
                    && bounded(*speed, 0., 2000.)
                    && ignore_entity
                        .as_ref()
                        .is_none_or(|e| scene.entities.iter().any(|x| x.id == *e))
                    && companions.len() <= MAX_ATTACHMENTS
                    && companions.iter().all(|c| {
                        label(&c.id)
                            && c.id != *id
                            && document
                                .template(&c.template)
                                .is_some_and(|t| t.representation == Representation::Rigid)
                            && c.offset.iter().all(|v| bounded(*v, -100., 100.))
                    })
                    && rope.as_ref().is_none_or(|r| {
                        document.rope_template(&r.template).is_some_and(|rt| {
                            r.length
                                .is_none_or(|l| bounded(l, rt.min_length, rt.max_length))
                        }) && t.is_some_and(|t| t.representation == Representation::Rigid)
                            && r.attachments.len() <= MAX_ATTACHMENTS
                            && r.attachments.iter().all(|a| bounded(a.at, 0., 10000.))
                            && document
                                .validate_anchor(&r.anchor, scene, &|_| true)
                                .is_ok()
                    })
            }
            Self::Reel { rope, speed } => label(rope) && bounded(*speed, -100., 100.),
            Self::Drive {
                link,
                position,
                velocity,
            } => {
                label(link)
                    && position.is_none_or(|p| bounded(p, -10000., 10000.))
                    && velocity.is_none_or(|v| bounded(v, -100000., 100000.))
            }
            Self::Belt { body, speed } => label(body) && bounded(*speed, -100., 100.),
            Self::Release { rope, .. } => label(rope),
            Self::Remove { id } => label(id),
            Self::Impulse {
                body,
                impulse,
                at,
                angular,
            } => {
                label(body)
                    && impulse.iter().all(|v| bounded(*v, -1e7, 1e7))
                    && angular.iter().all(|v| bounded(*v, -1e7, 1e7))
                    && at.is_none_or(|a| a.iter().all(|v| bounded(*v, -100., 100.)))
            }
            Self::Spawn {
                id,
                assembly,
                position,
                rotation,
                velocity,
                instigator,
            } => {
                instigator
                    .as_ref()
                    .is_none_or(|i| scene.entities.iter().any(|e| e.id == *i))
                    && label(id)
                    && document.assembly(assembly).is_some()
                    && coordinate(*position)
                    && rotation.iter().all(|v| bounded(*v, -360., 360.))
                    && velocity.iter().all(|v| bounded(*v, -2000., 2000.))
            }
            Self::Attach { link } => {
                return document.validate_link(link, scene, &|_| true, false);
            }
            Self::Detach { link } => label(link),
            Self::Grab(g) => {
                let t = document.link_template(&g.template);
                scene
                    .entities
                    .iter()
                    .any(|e| e.id == g.holder && e.body.is_some())
                    && g.socket
                        .as_ref()
                        .is_none_or(|s| document.socket(&g.holder, s).is_some())
                    && g.offset.iter().all(|v| bounded(*v, -100., 100.))
                    && label(&g.target)
                    && g.id.as_ref().is_none_or(|i| label(i))
                    && bounded(g.reach, 0., 100.)
                    && t.is_some_and(|t| !t.flexible() || t.distance.max >= 0.01)
            }
            Self::Drop { holder } => scene.entities.iter().any(|e| e.id == *holder),
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Mechanics action: known templates, assemblies, sockets and entities, nonzero direction, speed0..2000m/s, ropes only on rigid bodies, grab reach0..100m",
            ))
        }
    }
}

/// Queued action with the tick at which it was admitted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub tick: u64,
    pub action: Action,
}
