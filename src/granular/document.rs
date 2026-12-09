//! Authored granular document: stone templates, materials, container, generators
//! and solver parameters. Stored in the scene; the runtime is rebuilt from it.
use crate::mechanics::{EventFilter, EventKind, bounded};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};

pub const VERSION: u16 = 1;
pub const SCENE_VERSION: u32 = 141;
/// Hard ceiling for live stones; a document chooses its own capacity below it.
pub const MAX_CAPACITY: u32 = 20_000;
pub const MAX_TEMPLATES: usize = 16;
pub const MAX_MATERIALS: usize = 32;
pub const MAX_GENERATORS: usize = 32;
/// Loose stones are many; keep their meshes light.
pub const MAX_ROCK_DETAIL: u8 = 3;
pub const MAX_HULL_POINTS: usize = 256;
pub const MAX_ACTIONS_PER_TICK: usize = 64;
pub const MAX_INSPECT_STONES: u32 = 2000;
const MAX_COORDINATE: f32 = 100_000.;
/// Smallest template size relative to the largest one, so one contact grid fits all.
pub const MIN_SIZE_RATIO: f32 = 0.05;

fn version() -> u16 {
    VERSION
}
fn capacity() -> u32 {
    4096
}
fn yes() -> bool {
    true
}
fn density() -> f32 {
    2600.
}
fn friction() -> f32 {
    0.65
}
fn roughness() -> f32 {
    0.85
}
fn stone_color() -> [f32; 3] {
    [0.44, 0.43, 0.39]
}
fn impact_speed() -> f32 {
    1.
}
fn separation_speed() -> f32 {
    2.
}
fn cascade_limit() -> u32 {
    2000
}
fn release_speed() -> f32 {
    2.
}
fn spacing() -> f32 {
    1.14
}
fn jitter() -> f32 {
    0.02
}
fn iterations() -> u8 {
    6
}
fn substeps() -> u8 {
    3
}
fn gravity() -> f32 {
    9.81
}
fn linear_damping() -> f32 {
    0.04
}
fn angular_damping() -> f32 {
    0.1
}
fn rest_speed() -> f32 {
    0.05
}
fn rest_seconds() -> f32 {
    0.5
}
fn sleep_seconds() -> f32 {
    1.
}
fn kill_below() -> f32 {
    -100.
}
fn container_color() -> [f32; 3] {
    [0.16, 0.19, 0.18]
}
fn inspect_limit() -> u32 {
    200
}
fn up() -> f32 {
    0.6
}

/// Scene-level document. Empty by default; omitted from saved scenes when empty.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default = "version")]
    pub version: u16,
    /// Most live stones this world admits (1..=20000).
    #[serde(default = "capacity")]
    pub capacity: u32,
    /// Convex stone shapes. One geometry per template is shared by rendering,
    /// picking and contacts.
    #[serde(default)]
    pub templates: Vec<Template>,
    /// Physical and visual properties; `tags` are reported in events.
    #[serde(default)]
    pub materials: Vec<Material>,
    /// Optional box with a floor and walls. Without it stones rest on the
    /// scene's own colliders (ground, terrain, surfaces, bodies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<Container>,
    /// Seeded placements. `on_start` generators run when the simulation starts;
    /// the `spawn` action runs any generator again.
    #[serde(default)]
    pub generators: Vec<Generator>,
    #[serde(default)]
    pub solver: Solver,
    /// Individual stones placed by authoring tools such as `rocks.scatter`,
    /// created when the simulation starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placements: Vec<Placement>,
}

/// One stone at an exact pose (meters).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Authoring group (a scatter replaces its own group).
    #[serde(default)]
    pub group: String,
    pub template: String,
    pub material: String,
    pub position: [f32; 3],
    /// Quaternion x, y, z, w.
    #[serde(default = "identity")]
    pub rotation: [f32; 4],
    /// Fixed in place where placed, and again whenever it comes to rest.
    #[serde(default)]
    pub anchored: bool,
}
fn identity() -> [f32; 4] {
    [0., 0., 0., 1.]
}
impl Default for Document {
    fn default() -> Self {
        Self {
            version: VERSION,
            capacity: capacity(),
            templates: vec![],
            materials: vec![],
            container: None,
            generators: vec![],
            solver: Solver::default(),
            placements: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub id: String,
    pub shape: Shape,
    /// Optional row-major linear map applied to the shape's points (shear,
    /// squash, skew) before it is centered and sized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear: Option<[[f32; 3]; 3]>,
    /// Largest extent of the finished stone along its local axes, meters.
    pub size: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    /// Box with chamfered edges. Units are arbitrary; `size` scales the result.
    ChamferedBox { extents: [f32; 3], bevel: f32 },
    /// Convex hull of the given points (4..=256). Units are arbitrary.
    Hull { points: Vec<[f32; 3]> },
    /// Procedural rock (see `rocks`). Its render mesh keeps the detail; contacts
    /// use its convex hull. `size` rescales its largest extent.
    Rock { recipe: crate::rocks::Recipe },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// kg/m³. Sets mass and inertia from the template volume.
    #[serde(default = "density")]
    pub density: f32,
    /// Coulomb coefficient; a pair uses the geometric mean of both materials.
    #[serde(default = "friction")]
    pub friction: f32,
    #[serde(default = "stone_color")]
    pub color: [f32; 3],
    #[serde(default = "roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub metallic: f32,
    /// Events this material reports: `removed`, `came_to_rest`, `impact`,
    /// `released`, `anchored`.
    /// Empty by default so large piles do not flood the event stream.
    #[serde(default)]
    pub events: Vec<EventKind>,
    /// Velocity change within one tick, m/s, that counts as an impact.
    #[serde(default = "impact_speed")]
    pub impact_speed: f32,
    /// Velocity change, m/s, that frees a fixed (anchored) stone: from an
    /// explosion, an impulse or a hit by a loose stone.
    #[serde(default = "release_speed")]
    pub release_speed: f32,
}

/// Axis-aligned container in meters: a floor at `min.y` and, with `walls`,
/// four vertical walls at the x/z limits. Stones that leave the box by more
/// than 10 m are removed with cause `out_of_bounds`. Scene colliders still
/// apply inside it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Container {
    pub min: [f32; 3],
    pub max: [f32; 3],
    #[serde(default = "yes")]
    pub walls: bool,
    /// Draw the floor slab.
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default = "container_color")]
    pub color: [f32; 3],
}
impl Default for Container {
    fn default() -> Self {
        Self {
            min: [-5., 0., -5.],
            max: [5., 20., 5.],
            walls: true,
            visible: true,
            color: container_color(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weighted {
    pub material: String,
    pub weight: f32,
}

/// Places stones on a jittered grid inside `region` (meters), layer by layer
/// from `region.min.y` upward. Deterministic for the same seed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Generator {
    pub id: String,
    pub template: String,
    /// Material choice by weight, drawn from the seed.
    pub materials: Vec<Weighted>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub count: u32,
    #[serde(default)]
    pub seed: u64,
    /// Grid pitch as a multiple of the template size.
    #[serde(default = "spacing")]
    pub spacing: f32,
    /// Random offset per stone as a multiple of the template size.
    #[serde(default = "jitter")]
    pub jitter: f32,
    #[serde(default = "yes")]
    pub random_rotation: bool,
    #[serde(default = "yes")]
    pub on_start: bool,
    /// Stones settle under gravity, then become fixed (anchored) the first time
    /// they fall asleep: a stable outcrop or wall until dug, blasted or hit.
    #[serde(default)]
    pub anchored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Solver {
    /// Constraint iterations per substep.
    #[serde(default = "iterations")]
    pub iterations: u8,
    /// Substeps per solver step.
    #[serde(default = "substeps")]
    pub substeps: u8,
    /// Solver steps per 60 Hz tick. 0 chooses ceil(1/sqrt(size_m)) for the
    /// largest template, which keeps travel per step proportional to stone size.
    #[serde(default)]
    pub steps_per_tick: u8,
    /// m/s², downward.
    #[serde(default = "gravity")]
    pub gravity: f32,
    /// Exponential velocity decay per second.
    #[serde(default = "linear_damping")]
    pub linear_damping: f32,
    #[serde(default = "angular_damping")]
    pub angular_damping: f32,
    /// Contact query threads. 0 picks up to 4 from the machine.
    #[serde(default)]
    pub query_workers: u8,
    /// Speed below which a stone counts as still, m/s.
    #[serde(default = "rest_speed")]
    pub rest_speed: f32,
    /// Time a stone must stay still before `came_to_rest`, seconds.
    #[serde(default = "rest_seconds")]
    pub rest_seconds: f32,
    /// Still time after which a stone sleeps (stops integrating and is held
    /// by its neighbours until something disturbs it), seconds. 0 disables.
    #[serde(default = "sleep_seconds")]
    pub sleep_seconds: f32,
    /// Collide with the scene's colliders: static geometry, terrain, bodies
    /// and characters. Dynamic bodies receive the reaction impulses.
    #[serde(default = "yes")]
    pub collide_scene: bool,
    /// Stones below this height (meters) leave the world as `out_of_bounds`.
    #[serde(default = "kill_below")]
    pub kill_below: f32,
    /// Every loose stone that falls asleep becomes fixed (anchored).
    #[serde(default)]
    pub anchor_on_rest: bool,
    /// Fixed stones released by one disturbance, cascading to those they
    /// supported (0 disables the cascade).
    #[serde(default = "cascade_limit")]
    pub cascade_limit: u32,
    /// Most speed, m/s, that resolving overlaps may add to a stone in one
    /// substep; larger values push wedged stones out harder.
    #[serde(default = "separation_speed")]
    pub separation_speed: f32,
}
impl Default for Solver {
    fn default() -> Self {
        Self {
            iterations: iterations(),
            substeps: substeps(),
            steps_per_tick: 0,
            gravity: gravity(),
            linear_damping: linear_damping(),
            angular_damping: angular_damping(),
            query_workers: 0,
            rest_speed: rest_speed(),
            rest_seconds: rest_seconds(),
            sleep_seconds: sleep_seconds(),
            collide_scene: true,
            kill_below: kill_below(),
            anchor_on_rest: false,
            cascade_limit: cascade_limit(),
            separation_speed: separation_speed(),
        }
    }
}

/// A volume in meters selecting stones by their centers.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    Sphere { center: [f32; 3], radius: f32 },
    Box { min: [f32; 3], max: [f32; 3] },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Remove (dig out) stones whose centers lie in `region`. `materials` keeps
    /// only stones whose material ID or tags match; `limit` caps the count,
    /// nearest to the region center first. `cause` is reported in events.
    Remove {
        region: Region,
        #[serde(default)]
        materials: Vec<String>,
        #[serde(default)]
        limit: Option<u32>,
        #[serde(default)]
        cause: Option<String>,
    },
    /// Remove the first stone hit by a ray, plus stones within `radius` meters
    /// of it (a tool strike).
    RemoveRay {
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default)]
        radius: f32,
        #[serde(default)]
        cause: Option<String>,
    },
    /// Radial velocity change, m/s at the center falling to zero at `radius`;
    /// `up` adds that fraction of the push upward.
    Impulse {
        center: [f32; 3],
        radius: f32,
        speed: f32,
        #[serde(default = "up")]
        up: f32,
    },
    /// Free fixed (anchored) stones whose centers lie in `region`, and those
    /// they supported. `cause` is reported in `released` events.
    Release {
        region: Region,
        #[serde(default)]
        cause: Option<String>,
    },
    /// Fix every stone whose center lies in `region` where it is now.
    Anchor { region: Region },
    /// Run a generator again. `count` overrides its count; `above_pile` lifts
    /// its region so the lowest layer starts above the highest live stone.
    Spawn {
        generator: String,
        #[serde(default)]
        count: Option<u32>,
        #[serde(default)]
        above_pile: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Summary, statistics and, with `stones`, live stones (optionally only
    /// those in `region`, at most `limit`).
    Inspect {
        #[serde(default)]
        stones: bool,
        #[serde(default)]
        region: Option<Region>,
        #[serde(default = "inspect_limit")]
        limit: u32,
    },
    /// Replace the authored document (paused scene; resets the runtime).
    Replace { document: Arc<Document> },
    /// Queue runtime actions for the next tick; all are validated first.
    Act { actions: Vec<Action> },
    /// First stone hit by a ray, without changing anything.
    Pick {
        origin: [f32; 3],
        direction: [f32; 3],
    },
    /// Events after `after`. Granular events share the mechanics event stream;
    /// their subjects are `stone:<id>` and carry the material tags plus `granular`.
    Events {
        #[serde(default)]
        after: u64,
        #[serde(default)]
        filter: Option<EventFilter>,
    },
}

pub fn document_empty(d: &Arc<Document>) -> bool {
    d.is_empty()
}
fn label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64
}
fn tags(t: &[String]) -> bool {
    t.len() <= 16 && t.iter().all(|s| label(s))
}
fn coordinate(p: [f32; 3]) -> bool {
    p.iter()
        .all(|v| bounded(*v, -MAX_COORDINATE, MAX_COORDINATE))
}
fn ordered(min: [f32; 3], max: [f32; 3]) -> bool {
    coordinate(min) && coordinate(max) && (0..3).all(|a| max[a] > min[a])
}

impl Region {
    pub fn validate(&self) -> Result<()> {
        let ok = match *self {
            Self::Sphere { center, radius } => coordinate(center) && bounded(radius, 0., 1000.),
            Self::Box { min, max } => ordered(min, max),
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Region: sphere radius 0..1000 m or box with min<max, within ±100 km",
            ))
        }
    }
    pub fn center(&self) -> [f32; 3] {
        match *self {
            Self::Sphere { center, .. } => center,
            Self::Box { min, max } => std::array::from_fn(|a| (min[a] + max[a]) * 0.5),
        }
    }
    pub fn contains(&self, p: [f32; 3]) -> bool {
        match *self {
            Self::Sphere { center, radius } => {
                (0..3).map(|a| (p[a] - center[a]).powi(2)).sum::<f32>() <= radius * radius
            }
            Self::Box { min, max } => (0..3).all(|a| p[a] >= min[a] && p[a] <= max[a]),
        }
    }
}

impl Document {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn template(&self, id: &str) -> Option<usize> {
        self.templates.iter().position(|t| t.id == id)
    }
    pub fn material(&self, id: &str) -> Option<usize> {
        self.materials.iter().position(|m| m.id == id)
    }
    pub fn generator(&self, id: &str) -> Option<&Generator> {
        self.generators.iter().find(|g| g.id == id)
    }
    /// Whether a filter entry names this material by ID or tag.
    pub fn material_matches(&self, material: usize, filter: &[String]) -> bool {
        let m = &self.materials[material];
        filter.is_empty() || filter.iter().any(|f| *f == m.id || m.tags.contains(f))
    }
    /// Size of the largest template, meters. Solver units are this length.
    pub fn unit_m(&self) -> f32 {
        self.templates.iter().map(|t| t.size).fold(0., f32::max)
    }
    pub fn steps_per_tick(&self) -> u32 {
        if self.solver.steps_per_tick > 0 {
            return u32::from(self.solver.steps_per_tick);
        }
        let unit = self.unit_m();
        if unit >= 1. {
            1
        } else {
            ((1. / unit.sqrt()).ceil() as u32).clamp(1, 16)
        }
    }
    pub fn validate(&self, scene_version: u32) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        if scene_version < SCENE_VERSION {
            return Err(invalid("Granular worlds require scene141"));
        }
        let s = &self.solver;
        if self.version != VERSION
            || !(1..=MAX_CAPACITY).contains(&self.capacity)
            || self.templates.is_empty()
            || self.templates.len() > MAX_TEMPLATES
            || self.materials.is_empty()
            || self.materials.len() > MAX_MATERIALS
            || self.generators.len() > MAX_GENERATORS
            || !(1..=16).contains(&s.iterations)
            || !(1..=8).contains(&s.substeps)
            || s.steps_per_tick > 16
            || s.query_workers > 8
            || !bounded(s.gravity, 0., 50.)
            || !bounded(s.linear_damping, 0., 10.)
            || !bounded(s.angular_damping, 0., 10.)
            || !bounded(s.rest_speed, 0., 10.)
            || !bounded(s.rest_seconds, 0., 60.)
            || !bounded(s.sleep_seconds, 0., 600.)
            || !bounded(s.kill_below, -MAX_COORDINATE, MAX_COORDINATE)
            || s.cascade_limit > MAX_CAPACITY
            || !bounded(s.separation_speed, 0.01, 100.)
        {
            return Err(invalid(
                "Granular version1, capacity1..20000, templates1..16, materials1..32, generators<=32, iterations1..16, substeps1..8, steps_per_tick0..16, query_workers0..8, gravity0..50, damping0..10, rest_speed0..10, rest_seconds0..60, sleep_seconds0..600, kill_below within ±100 km, cascade_limit<=20000, separation_speed0.01..100",
            ));
        }
        let mut ids = BTreeSet::new();
        for t in &self.templates {
            let shape_ok = match &t.shape {
                Shape::ChamferedBox { extents, bevel } => {
                    extents.iter().all(|e| bounded(*e, 1e-3, 1e3))
                        && bounded(
                            *bevel,
                            0.,
                            extents.iter().copied().fold(f32::MAX, f32::min) * 0.45,
                        )
                }
                Shape::Hull { points } => {
                    (4..=MAX_HULL_POINTS).contains(&points.len())
                        && points
                            .iter()
                            .all(|p| p.iter().all(|v| bounded(*v, -1e3, 1e3)))
                }
                Shape::Rock { recipe } => {
                    recipe
                        .validate()
                        .map_err(|e| invalid(format!("Template {}: {}", t.id, e)))?;
                    if recipe.resolve().detail > MAX_ROCK_DETAIL {
                        return Err(invalid(format!(
                            "Template {}: loose rock detail is at most {MAX_ROCK_DETAIL}",
                            t.id
                        )));
                    }
                    true
                }
            };
            let linear_ok = t
                .linear
                .is_none_or(|m| m.iter().flatten().all(|v| bounded(*v, -10., 10.)));
            if !label(&t.id)
                || !ids.insert(t.id.as_str())
                || !shape_ok
                || !linear_ok
                || !bounded(t.size, 0.001, 20.)
            {
                return Err(invalid(format!(
                    "Template {}: unique ID, box extents 0.001..1000 with bevel below 45% of the smallest, or hull of 4..256 points; linear entries ±10; size 0.001..20 m",
                    t.id
                )));
            }
        }
        let unit = self.unit_m();
        if self
            .templates
            .iter()
            .any(|t| t.size < unit * MIN_SIZE_RATIO)
        {
            return Err(invalid(
                "Granular templates must be at least 5% of the largest template's size",
            ));
        }
        let mut ids = BTreeSet::new();
        for m in &self.materials {
            let events_ok = m.events.iter().all(|e| {
                matches!(
                    e,
                    EventKind::Removed
                        | EventKind::CameToRest
                        | EventKind::Impact
                        | EventKind::Released
                        | EventKind::Anchored
                )
            });
            if !label(&m.id)
                || !ids.insert(m.id.as_str())
                || !tags(&m.tags)
                || !bounded(m.density, 1., 30_000.)
                || !bounded(m.friction, 0., 2.)
                || !m.color.iter().all(|c| bounded(*c, 0., 1.))
                || !bounded(m.roughness, 0., 1.)
                || !bounded(m.metallic, 0., 1.)
                || !events_ok
                || !bounded(m.impact_speed, 0., 1000.)
                || !bounded(m.release_speed, 0., 1000.)
            {
                return Err(invalid(format!(
                    "Material {}: unique ID, tags<=16, density1..30000 kg/m³, friction0..2, color/roughness/metallic0..1, events removed|came_to_rest|impact|released|anchored, impact_speed and release_speed 0..1000",
                    m.id
                )));
            }
        }
        if let Some(c) = &self.container {
            if !ordered(c.min, c.max) || !c.color.iter().all(|v| bounded(*v, 0., 1.)) {
                return Err(invalid("Container: min<max within ±100 km"));
            }
            if (0..3).any(|a| c.max[a] - c.min[a] > 2000.) {
                return Err(invalid("Container: each side at most 2 km"));
            }
        }
        let mut ids = BTreeSet::new();
        for g in &self.generators {
            let Some(template) = self.template(&g.template) else {
                return Err(invalid(format!(
                    "Generator {}: unknown template {}",
                    g.id, g.template
                )));
            };
            if !label(&g.id)
                || !ids.insert(g.id.as_str())
                || g.materials.is_empty()
                || g.materials.len() > MAX_MATERIALS
                || g.materials
                    .iter()
                    .any(|w| self.material(&w.material).is_none() || !bounded(w.weight, 0., 1e6))
                || g.materials.iter().map(|w| w.weight).sum::<f32>() <= 0.
                || !ordered(g.min, g.max)
                || (0..3).any(|a| g.max[a] - g.min[a] > 2000.)
                || !(1..=self.capacity).contains(&g.count)
                || !bounded(g.spacing, 1., 10.)
                || !bounded(g.jitter, 0., 0.5)
            {
                return Err(invalid(format!(
                    "Generator {}: unique ID, known materials with weights summing above 0, min<max, count1..capacity, spacing1..10, jitter0..0.5",
                    g.id
                )));
            }
            if let Some(c) = &self.container
                && !(0..3).all(|a| g.min[a] >= c.min[a] && g.max[a] <= c.max[a])
            {
                return Err(invalid(format!(
                    "Generator {}: region must lie inside the container",
                    g.id
                )));
            }
            let fit = grid_capacity(g, self.templates[template].size);
            if fit < g.count as usize {
                return Err(invalid(format!(
                    "Generator {}: region holds {fit} stones at spacing {}; enlarge it or lower count",
                    g.id, g.spacing
                )));
            }
        }
        let initial: u32 = self
            .generators
            .iter()
            .filter(|g| g.on_start)
            .map(|g| g.count)
            .sum();
        for (k, p) in self.placements.iter().enumerate() {
            let norm: f32 = p.rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
            if self.template(&p.template).is_none()
                || self.material(&p.material).is_none()
                || p.group.len() > 64
                || !coordinate(p.position)
                || !p.rotation.iter().all(|v| v.is_finite())
                || (norm - 1.).abs() > 1e-3
            {
                return Err(invalid(format!(
                    "Placement {k}: known template and material, group<=64 chars, finite position and unit rotation"
                )));
            }
        }
        let initial = initial as usize + self.placements.len();
        if initial > self.capacity as usize {
            return Err(invalid(format!(
                "Start generators and placements make {initial} stones above capacity {}",
                self.capacity
            )));
        }
        Ok(())
    }
}

/// Columns, rows and layers of a generator's grid at its spacing.
pub fn grid_shape(g: &Generator, size: f32) -> [usize; 3] {
    let pitch = g.spacing * size;
    std::array::from_fn(|a| (((g.max[a] - g.min[a]) / pitch).floor() as usize).max(1))
}
fn grid_capacity(g: &Generator, size: f32) -> usize {
    let [x, y, z] = grid_shape(g, size);
    x.saturating_mul(y).saturating_mul(z)
}

impl Action {
    pub fn validate(&self, document: &Document) -> Result<()> {
        let cause_ok = |c: &Option<String>| c.as_deref().is_none_or(label);
        match self {
            Self::Remove {
                region,
                materials,
                limit,
                cause,
            } => {
                region.validate()?;
                if materials.len() > MAX_MATERIALS
                    || !materials.iter().all(|m| label(m))
                    || limit.is_some_and(|l| l == 0 || l > MAX_CAPACITY)
                    || !cause_ok(cause)
                {
                    return Err(invalid(
                        "Remove: materials<=32 labels, limit1..20000, cause<=64 chars",
                    ));
                }
            }
            Self::RemoveRay {
                origin,
                direction,
                radius,
                cause,
            } => {
                let d: f32 = direction.iter().map(|v| v * v).sum::<f32>().sqrt();
                if !coordinate(*origin)
                    || !direction.iter().all(|v| v.is_finite())
                    || d < 1e-6
                    || !bounded(*radius, 0., 100.)
                    || !cause_ok(cause)
                {
                    return Err(invalid(
                        "Remove ray: finite origin, nonzero direction, radius0..100 m",
                    ));
                }
            }
            Self::Impulse {
                center,
                radius,
                speed,
                up,
            } => {
                if !coordinate(*center)
                    || !bounded(*radius, 0.001, 1000.)
                    || !bounded(*speed, -100., 100.)
                    || !bounded(*up, -10., 10.)
                {
                    return Err(invalid(
                        "Impulse: radius0.001..1000 m, speed ±100 m/s, up ±10",
                    ));
                }
            }
            Self::Release { region, cause } => {
                region.validate()?;
                if !cause_ok(cause) {
                    return Err(invalid("Release: cause<=64 chars"));
                }
            }
            Self::Anchor { region } => region.validate()?,
            Self::Spawn {
                generator, count, ..
            } => {
                let Some(g) = document.generator(generator) else {
                    return Err(invalid(format!("Spawn: unknown generator {generator}")));
                };
                if let Some(n) = *count {
                    let template = document.template(&g.template).expect("validated");
                    let fit = grid_capacity(g, document.templates[template].size);
                    if n == 0 || n as usize > fit {
                        return Err(invalid(format!(
                            "Spawn {generator}: count1..{fit} (the generator region's grid)"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}
