//! Position-based rigid contact solver for many convex stones.
//!
//! Coordinates are solver units: one unit is the size of the largest template
//! (`unit_m` meters). That keeps contact tolerances and the grid well
//! conditioned from gravel to boulders; everything the world reports is
//! converted back to meters and seconds.
use super::document::{self as doc, Document, Region};
use crate::mechanics::EventKind;
use glam::{Mat3, Quat, Vec3};
use rapier3d::{
    na,
    parry::{query, shape::SharedShape},
};
use std::{collections::HashMap, sync::Arc, time::Instant};

const SKIN: f32 = 0.0004;
// Speculative witnesses cover the maximum combined surface drift permitted
// before the next narrow-phase refresh. This is not a swept/CCD guarantee.
const CONTACT_MARGIN: f32 = 0.08;
/// Stones farther than this outside the container are removed (meters).
const DOMAIN_MARGIN_M: f32 = 10.;
/// Penetration (solver units) by an awake neighbour that wakes a sleeping stone.
const WAKE_DEPTH: f32 = 0.01;

#[derive(Clone, Copy)]
pub(super) struct Contact {
    pub(super) a: usize,
    pub(super) b: usize,
    pub(super) local_a: Vec3,
    pub(super) local_b: Vec3,
    pub(super) normal: Vec3,
}

struct Gradient {
    direction: Vec3,
    angular: Vec3,
    weight: f32,
}

#[derive(Clone)]
pub struct Stone {
    pub id: u64,
    pub position: Vec3,
    pub rotation: Quat,
    pub template: u16,
    pub material: u16,
    pub alive: bool,
    previous_position: Vec3,
    previous_rotation: Quat,
    velocity: Vec3,
    angular_velocity: Vec3,
    inverse_mass: f32,
    inverse_inertia: Mat3,
    /// Event bookkeeping, per 60 Hz tick.
    observed_velocity: Vec3,
    still_ticks: u32,
    rest_reported: bool,
    impact_cooldown: u8,
    /// Held in place until disturbed; skipped by integration.
    sleeping: bool,
    /// Where the current rest window started; jitter around it still counts as rest.
    anchor: Vec3,
    /// Fixed in place: sleeping that only a strong enough disturbance ends.
    anchored: bool,
    /// Becomes anchored the first time it falls asleep (anchored generators).
    anchor_on_sleep: bool,
}

impl Stone {
    pub fn sleeping(&self) -> bool {
        self.sleeping
    }
    pub fn anchored(&self) -> bool {
        self.anchored
    }
    fn wake(&mut self) {
        if self.sleeping && !self.anchored {
            self.sleeping = false;
            self.still_ticks = 0;
            self.anchor = self.position;
        }
    }
    fn inertia(&self, v: Vec3) -> Vec3 {
        self.rotation * (self.inverse_inertia * (self.rotation.conjugate() * v))
    }
    fn gradient(&self, point: Vec3, direction: Vec3) -> Gradient {
        let r = point - self.position;
        let torque = r.cross(direction);
        let angular = self.inertia(torque);
        Gradient {
            direction,
            angular,
            weight: self.inverse_mass + torque.dot(angular),
        }
    }
    fn correct(&mut self, gradient: Gradient, lambda: f32) {
        let angular = gradient.angular * lambda;
        self.position += (gradient.direction * lambda) * self.inverse_mass;
        self.rotation =
            (Quat::from_scaled_axis(angular.clamp_length_max(0.25)) * self.rotation).normalize();
    }
    fn old_point(&self, point: Vec3) -> Vec3 {
        self.previous_position
            + self.previous_rotation * (self.rotation.conjugate() * (point - self.position))
    }
    fn isometry(&self) -> na::Isometry3<f32> {
        isometry(self.position, self.rotation)
    }
    /// Linear velocity in solver units per second.
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }
    pub fn resting(&self) -> bool {
        self.rest_reported
    }
}

pub(super) fn isometry(p: Vec3, q: Quat) -> na::Isometry3<f32> {
    na::Isometry3::from_parts(
        na::Translation3::new(p.x, p.y, p.z),
        na::UnitQuaternion::new_normalize(na::Quaternion::new(q.w, q.x, q.y, q.z)),
    )
}

#[derive(Default, Clone)]
pub struct Stats {
    pub milliseconds: f64,
    pub candidates: usize,
    pub contacts: usize,
    pub moving: usize,
    pub maximum_penetration: f32,
    pub simulated_seconds: f64,
    pub contact_refreshes: usize,
    pub workers: usize,
    pub broadphase_ms: f64,
    pub narrowphase_ms: f64,
    /// Part of `narrowphase_ms` spent against scene colliders.
    pub scene_ms: f64,
    /// Time in the constraint iterations, all substeps.
    pub solve_ms: f64,
}

/// A template resolved into solver units.
pub struct TemplateData {
    pub id: String,
    pub geometry: Arc<crate::meshes::Geometry>,
    radius: f32,
    inverse_mass: f32,
    inverse_inertia: Mat3,
    /// Volume in m³, for reporting mass.
    pub volume_m3: f32,
    /// The same hull in meters, for queries against scene colliders.
    meter_shape: SharedShape,
    /// Hull vertices (solver units): plane contacts and bounds. The render
    /// geometry may carry far more detail than the hull.
    points: Vec<Vec3>,
    /// Render with smooth normals (worn procedural rocks).
    pub smooth: bool,
}

pub struct MaterialData {
    pub id: String,
    pub tags: Vec<String>,
    density_scale: f32,
    /// kg/m³.
    pub density: f32,
    pub friction: f32,
    events: [bool; 5],
    impact_speed: f32,
    /// m/s, solver-independent.
    release_speed: f32,
}
impl MaterialData {
    fn reports(&self, kind: EventKind) -> bool {
        match kind {
            EventKind::Removed => self.events[0],
            EventKind::CameToRest => self.events[1],
            EventKind::Impact => self.events[2],
            EventKind::Released => self.events[3],
            EventKind::Anchored => self.events[4],
            _ => false,
        }
    }
}

/// An event observed by the solver, before it enters the shared stream.
pub struct StoneEvent {
    pub kind: EventKind,
    pub stone: u64,
    pub material: u16,
    /// Meters.
    pub position: Vec3,
    /// Impact: velocity change in m/s. Otherwise 0.
    pub value: f32,
    /// Removal cause.
    pub cause: Option<String>,
}

/// A scene collider stones may touch this tick, posed in meters.
pub struct External {
    pub shape: SharedShape,
    pub pose: na::Isometry3<f32>,
    /// Bounds in solver units.
    pub min: Vec3,
    pub max: Vec3,
    /// Moves (character, kinematic or dynamic body): may push sleeping stones.
    pub movable: bool,
    /// Receives reaction impulses.
    pub dynamic: bool,
    pub friction: f32,
    /// kg; infinite for fixed and kinematic colliders.
    pub mass: f32,
    /// Linear velocity of the body, m/s.
    pub velocity: Vec3,
}

struct Watch {
    supporter: usize,
    origin: Vec3,
    dependents: Vec<usize>,
}

/// A fluid volume in meters (from the mechanics media).
pub struct Medium {
    pub min: Vec3,
    pub max: Vec3,
    /// kg/m³.
    pub density: f32,
    pub drag_coefficient: f32,
    /// m/s.
    pub flow: Vec3,
}

/// A scene collider approximated as a plane near one stone (solver units).
#[derive(Clone, Copy)]
struct ExternalPlane {
    stone: usize,
    external: usize,
    normal: Vec3,
    offset: f32,
}

pub struct World {
    pub stones: Vec<Stone>,
    pub templates: Vec<TemplateData>,
    pub materials: Vec<MaterialData>,
    pub stats: Stats,
    /// Meters per solver unit (size of the largest template).
    pub unit_m: f32,
    /// Real seconds per solver step.
    pub step_seconds: f32,
    pub steps_per_tick: u32,
    pub iterations: usize,
    pub substeps: usize,
    /// Multiplies every material friction (a live tuning control).
    pub friction_scale: f32,
    pub query_workers: usize,
    pub capacity: usize,
    pub removed_total: u64,
    pub events: Vec<StoneEvent>,
    /// Scene colliders near the stones; refreshed by the simulation each tick.
    pub externals: Vec<External>,
    /// Per external: accumulated impulse (N·s) and impulse-weighted point (m).
    /// Per external collider this tick: (push from stone momentum, support
    /// holding the body up, weighted contact point, weight). The runtime caps
    /// the support so it only stops the body, never launches it.
    pub reactions: Vec<(Vec3, Vec3, Vec3, f32)>,
    pub media: Vec<Medium>,
    /// Per stone index: a fluid column it is in (earthwork water), this tick.
    pub stone_media: Vec<Option<Medium>>,
    pub collide_scene: bool,
    sleep_ticks: u32,
    anchor_on_rest: bool,
    cascade_limit: u32,
    /// m/s.
    separation_speed: f32,
    /// Anchored stones hit hard enough during this step: (index, m/s).
    pending_releases: Vec<(usize, f32)>,
    /// Released stones still holding anchored ones up: if the supporter moves
    /// away (or is removed) before settling, its dependents come loose too.
    watches: Vec<Watch>,
    external_planes: Vec<ExternalPlane>,
    gravity: f32,
    linear_damping: f32,
    angular_damping: f32,
    rest_speed: f32,
    rest_ticks: u32,
    /// Container in solver units.
    floor: Option<f32>,
    walls: Option<[f32; 4]>,
    domain_min: Vec3,
    domain_max: Vec3,
    cell: f32,
    max_radius: f32,
    next_id: u64,
    spawn_calls: u64,
    grid: HashMap<(i32, i32, i32), usize, CellHash>,
    next: Vec<usize>,
    pairs: Vec<(usize, usize)>,
    contacts: Vec<Contact>,
    contact_origins: Vec<(Vec3, Quat)>,
    contact_bounds: Vec<(Vec3, Vec3)>,
    contact_templates: Vec<u16>,
    query_pool: super::queries::Pool,
}

fn template_data(t: &doc::Template, unit_m: f32) -> anyhow::Result<(TemplateData, SharedShape)> {
    let linear = t.linear.map(|m| Mat3::from_cols_array_2d(&m).transpose());
    let apply = |p: [f32; 3]| linear.map_or(p, |m| (m * Vec3::from(p)).to_array());
    let mut geometry = match &t.shape {
        doc::Shape::ChamferedBox { extents, bevel } => {
            let mut g =
                crate::mesh_chamfer_boxes::generate(&[crate::mesh_chamfer_boxes::BoxSpec {
                    center: [0.; 3],
                    size: *extents,
                    rotation: Quat::IDENTITY.to_array(),
                    bevel: *bevel,
                }])?;
            for p in &mut g.positions {
                *p = apply(*p);
            }
            g
        }
        doc::Shape::Rock { recipe } => {
            let mut g = crate::rocks::generate(recipe)?.geometry;
            g.material_coordinates = None;
            for p in &mut g.positions {
                *p = apply(*p);
            }
            g
        }
        doc::Shape::Hull { points } => {
            let points: Vec<_> = points.iter().map(|&p| na::Point3::from(apply(p))).collect();
            let (vertices, triangles) = rapier3d::parry::transformation::convex_hull(&points);
            anyhow::ensure!(
                vertices.len() >= 4,
                "Template {}: hull points are degenerate",
                t.id
            );
            crate::meshes::Geometry {
                positions: vertices.iter().map(|p| [p.x, p.y, p.z]).collect(),
                triangles,
                material_coordinates: None,
                material_edge: None,
            }
        }
    };
    let hull = |g: &crate::meshes::Geometry| {
        let points: Vec<_> = g.positions.iter().map(|p| na::Point3::from(*p)).collect();
        SharedShape::convex_hull(&points)
            .ok_or_else(|| anyhow::anyhow!("Template {}: invalid convex hull", t.id))
    };
    // Center on the center of mass, then scale the largest extent to `size`.
    let center = hull(&geometry)?.mass_properties(1.).local_com;
    let mut minimum = Vec3::splat(f32::INFINITY);
    let mut maximum = Vec3::splat(f32::NEG_INFINITY);
    for p in &mut geometry.positions {
        for (k, v) in p.iter_mut().enumerate() {
            *v -= center[k];
        }
        minimum = minimum.min(Vec3::from(*p));
        maximum = maximum.max(Vec3::from(*p));
    }
    let span = (maximum - minimum).max_element();
    anyhow::ensure!(span > 1e-6, "Template {}: zero extent", t.id);
    let scale = t.size / unit_m / span;
    for p in &mut geometry.positions {
        *p = (Vec3::from(*p) * scale).to_array();
    }
    geometry.material_coordinates = Some(geometry.positions.clone());
    geometry.validate()?;
    let shape = hull(&geometry)?;
    let points: Vec<Vec3> = shape
        .as_convex_polyhedron()
        .map(|c| {
            c.points()
                .iter()
                .map(|p| Vec3::new(p.x, p.y, p.z))
                .collect()
        })
        .unwrap_or_default();
    let mass = shape.mass_properties(1.);
    anyhow::ensure!(
        mass.inv_mass.is_finite() && mass.inv_mass > 0.,
        "Template {}: zero volume",
        t.id
    );
    let inverse_inertia = Mat3::from_cols_array(
        mass.reconstruct_inverse_inertia_matrix()
            .as_slice()
            .try_into()?,
    );
    let radius = geometry
        .positions
        .iter()
        .map(|p| Vec3::from(*p).length())
        .fold(0., f32::max);
    let meter_shape = {
        let points: Vec<_> = geometry
            .positions
            .iter()
            .map(|p| na::Point3::from((Vec3::from(*p) * unit_m).to_array()))
            .collect();
        SharedShape::convex_hull(&points)
            .ok_or_else(|| anyhow::anyhow!("Template {}: invalid metric hull", t.id))?
    };
    Ok((
        TemplateData {
            id: t.id.clone(),
            geometry: Arc::new(geometry),
            radius,
            inverse_mass: mass.inv_mass,
            inverse_inertia,
            volume_m3: unit_m.powi(3) / mass.inv_mass,
            meter_shape,
            points,
            smooth: matches!(&t.shape, doc::Shape::Rock { recipe } if recipe.smooth()),
        },
        shape,
    ))
}

impl World {
    pub(super) fn query_worker_limit(&self) -> usize {
        self.query_pool.worker_limit()
    }

    /// Build the world from a validated document and run its start generators.
    pub fn new(document: &Document) -> anyhow::Result<Self> {
        let unit_m = document.unit_m();
        anyhow::ensure!(unit_m > 0., "Granular world needs at least one template");
        let mut templates = Vec::with_capacity(document.templates.len());
        let mut shapes = Vec::with_capacity(document.templates.len());
        for t in &document.templates {
            let (data, shape) = template_data(t, unit_m)?;
            templates.push(data);
            shapes.push(shape);
        }
        let materials = document
            .materials
            .iter()
            .map(|m| MaterialData {
                id: m.id.clone(),
                tags: m.tags.clone(),
                density_scale: m.density / 1000.,
                density: m.density,
                friction: m.friction,
                events: [
                    m.events.contains(&EventKind::Removed),
                    m.events.contains(&EventKind::CameToRest),
                    m.events.contains(&EventKind::Impact),
                    m.events.contains(&EventKind::Released),
                    m.events.contains(&EventKind::Anchored),
                ],
                impact_speed: m.impact_speed,
                release_speed: m.release_speed,
            })
            .collect();
        let max_radius = templates.iter().map(|t| t.radius).fold(0., f32::max);
        let to_units = |p: [f32; 3]| Vec3::from(p) / unit_m;
        let margin = Vec3::splat(DOMAIN_MARGIN_M / unit_m);
        let (floor, walls, domain_min, domain_max) = match &document.container {
            Some(c) => {
                let (min, max) = (to_units(c.min), to_units(c.max));
                (
                    Some(min.y),
                    c.walls.then_some([min.x, max.x, min.z, max.z]),
                    (min - margin)
                        .with_y((min.y - margin.y).max(document.solver.kill_below / unit_m)),
                    max + margin,
                )
            }
            None => (
                None,
                None,
                Vec3::new(-1e5, document.solver.kill_below, -1e5) / unit_m,
                Vec3::splat(1e5) / unit_m,
            ),
        };
        let steps_per_tick = document.steps_per_tick();
        let s = &document.solver;
        let pool = super::queries::Pool::new(shapes)?;
        let workers = if s.query_workers == 0 {
            pool.worker_limit()
        } else {
            usize::from(s.query_workers).min(pool.worker_limit())
        };
        let step_seconds = crate::model::FIXED_DT / steps_per_tick as f32;
        let mut world = Self {
            stones: Vec::with_capacity(document.capacity as usize),
            templates,
            materials,
            stats: Stats::default(),
            unit_m,
            step_seconds,
            steps_per_tick,
            iterations: usize::from(s.iterations),
            substeps: usize::from(s.substeps),
            friction_scale: 1.,
            query_workers: workers,
            capacity: document.capacity as usize,
            removed_total: 0,
            events: Vec::new(),
            gravity: s.gravity,
            linear_damping: s.linear_damping,
            angular_damping: s.angular_damping,
            rest_speed: s.rest_speed,
            rest_ticks: (s.rest_seconds / crate::model::FIXED_DT).round() as u32,
            floor,
            walls,
            domain_min,
            domain_max,
            externals: Vec::new(),
            reactions: Vec::new(),
            media: Vec::new(),
            stone_media: Vec::new(),
            collide_scene: s.collide_scene,
            anchor_on_rest: s.anchor_on_rest,
            separation_speed: s.separation_speed,
            cascade_limit: s.cascade_limit,
            pending_releases: Vec::new(),
            watches: Vec::new(),
            sleep_ticks: if s.sleep_seconds > 0. {
                ((s.sleep_seconds.max(s.rest_seconds)) / crate::model::FIXED_DT)
                    .round()
                    .max(1.) as u32
            } else {
                u32::MAX
            },
            external_planes: Vec::new(),
            cell: 2. * max_radius + CONTACT_MARGIN + 0.01,
            max_radius,
            next_id: 1,
            spawn_calls: 0,
            grid: HashMap::default(),
            next: Vec::new(),
            pairs: Vec::new(),
            contacts: Vec::new(),
            contact_origins: Vec::new(),
            contact_bounds: Vec::new(),
            contact_templates: Vec::new(),
            query_pool: pool,
        };
        world.place(document);
        for g in document.generators.iter().filter(|g| g.on_start) {
            world.spawn(document, g, g.count, false);
        }
        Ok(world)
    }

    pub fn alive(&self) -> usize {
        self.stones.iter().filter(|s| s.alive).count()
    }

    /// Highest live stone center, meters (container floor when empty).
    pub fn top_m(&self) -> f32 {
        self.stones
            .iter()
            .filter(|s| s.alive)
            .map(|s| s.position.y)
            .fold(self.floor.unwrap_or(f32::NEG_INFINITY), f32::max)
            .max(-1e5)
            * self.unit_m
    }

    /// Bounds of the live stones in meters, grown by `margin_m`.
    pub fn bounds_m(&self, margin_m: f32) -> Option<(Vec3, Vec3)> {
        let mut alive = self.stones.iter().filter(|s| s.alive).peekable();
        alive.peek()?;
        let (min, max) = alive.fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(a, b), s| (a.min(s.position), b.max(s.position)),
        );
        let grow = Vec3::splat(self.max_radius + margin_m / self.unit_m);
        Some(((min - grow) * self.unit_m, (max + grow) * self.unit_m))
    }

    pub fn sleeping_count(&self) -> usize {
        self.stones.iter().filter(|s| s.alive && s.sleeping).count()
    }

    /// Wake stones whose centers lie within `radius` of `center` (solver units).
    fn wake_near(&mut self, center: Vec3, radius: f32) {
        for s in self.stones.iter_mut().filter(|s| s.alive && s.sleeping) {
            if s.position.distance_squared(center) <= radius * radius {
                s.wake();
            }
        }
    }

    pub fn anchored_count(&self) -> usize {
        self.stones.iter().filter(|s| s.alive && s.anchored).count()
    }

    /// Anchored stones resting on stone `i`: touching it, centres above its base.
    fn supported_by(&self, i: usize, out: &mut Vec<usize>) {
        let s = &self.stones[i];
        let ri = self.templates[s.template as usize].radius;
        let mut consider = |j: usize| {
            let o = &self.stones[j];
            if j != i && o.alive && o.anchored && o.position.y > s.position.y - ri * 0.25 {
                let reach = (ri + self.templates[o.template as usize].radius) * 0.95;
                if o.position.distance_squared(s.position) < reach * reach {
                    out.push(j);
                }
            }
        };
        if self.next.len() != self.stones.len() || self.grid.is_empty() {
            (0..self.stones.len()).for_each(consider);
            return;
        }
        let c = (s.position / self.cell).floor().as_ivec3();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let mut j = self.grid.get(&(c.x + x, c.y + y, c.z + z)).copied();
                    while let Some(k) = j.filter(|&k| k != usize::MAX) {
                        consider(k);
                        j = Some(self.next[k]);
                    }
                }
            }
        }
    }

    /// Free an anchored stone. The anchored stones it holds up are watched:
    /// they come loose too if it moves away before settling. Returns 1 if freed.
    pub fn release(&mut self, index: usize, value: f32, cause: &str) -> usize {
        let s = &mut self.stones[index];
        if !s.alive || !s.anchored {
            return 0;
        }
        // Generator-anchored stones fix again when they next come to rest.
        s.anchored = false;
        s.rest_reported = false;
        s.wake();
        if self.materials[s.material as usize].reports(EventKind::Released) {
            self.events.push(StoneEvent {
                kind: EventKind::Released,
                stone: s.id,
                material: s.material,
                position: s.position * self.unit_m,
                value,
                cause: Some(cause.to_owned()),
            });
        }
        if self.cascade_limit > 0 {
            let mut dependents = Vec::new();
            self.supported_by(index, &mut dependents);
            if !dependents.is_empty() {
                self.watches.push(Watch {
                    supporter: index,
                    origin: self.stones[index].position,
                    dependents,
                });
            }
        }
        1
    }

    /// Release the dependents of supporters that moved away or were removed;
    /// forget supporters that settled where they were.
    fn check_supports(&mut self) {
        let mut budget = self.cascade_limit as usize;
        let watches = std::mem::take(&mut self.watches);
        let mut keep = Vec::new();
        for w in watches {
            let s = &self.stones[w.supporter];
            let reach = 0.2 * self.templates[s.template as usize].radius;
            if !s.alive || s.position.distance(w.origin) > reach {
                for j in w.dependents {
                    if budget == 0 {
                        break;
                    }
                    budget -= self.release(j, 0., "support").min(budget);
                }
            } else if !s.sleeping {
                keep.push(w);
            }
        }
        // Releases above may have added watches; keep both.
        keep.append(&mut self.watches);
        self.watches = keep;
    }

    /// Free anchored stones whose centres are in `region` (metres).
    pub fn release_region(&mut self, region: &Region, cause: Option<&str>) -> usize {
        let chosen: Vec<usize> = (0..self.stones.len())
            .filter(|&i| {
                let s = &self.stones[i];
                s.alive && s.anchored && region.contains((s.position * self.unit_m).to_array())
            })
            .collect();
        chosen
            .into_iter()
            .map(|i| self.release(i, 0., cause.unwrap_or("released")))
            .sum()
    }

    /// Fix every live stone whose centre is in `region` (metres) where it is.
    pub fn anchor_region(&mut self, region: &Region) -> usize {
        let mut count = 0;
        for s in self.stones.iter_mut().filter(|s| s.alive && !s.anchored) {
            if !region.contains((s.position * self.unit_m).to_array()) {
                continue;
            }
            s.anchored = true;
            s.sleeping = true;
            s.velocity = Vec3::ZERO;
            s.angular_velocity = Vec3::ZERO;
            s.observed_velocity = Vec3::ZERO;
            count += 1;
            if self.materials[s.material as usize].reports(EventKind::Anchored) {
                self.events.push(StoneEvent {
                    kind: EventKind::Anchored,
                    stone: s.id,
                    material: s.material,
                    position: s.position * self.unit_m,
                    value: 0.,
                    cause: None,
                });
            }
        }
        count
    }

    /// Container floor and half extents for presentation, solver units.
    pub fn floor(&self) -> Option<f32> {
        self.floor
    }
    pub fn walls(&self) -> Option<[f32; 4]> {
        self.walls
    }

    /// Place up to `count` stones from a generator; returns how many were placed.
    pub fn spawn(
        &mut self,
        document: &Document,
        g: &doc::Generator,
        count: u32,
        above_pile: bool,
    ) -> usize {
        self.stones.retain(|s| s.alive);
        // Indices moved: per-index caches are stale.
        self.contact_bounds.clear();
        self.grid.clear();
        self.next.clear();
        // Watched indices moved too; their supporters already came loose.
        self.watches.clear();
        let room = self.capacity - self.stones.len();
        let count = (count as usize).min(room);
        let template = document.template(&g.template).expect("validated template");
        let size = document.templates[template].size;
        let [columns, layers, rows] = doc::grid_shape(g, size);
        let pitch = g.spacing * size / self.unit_m;
        let lift = if above_pile {
            (self.top_m() - g.min[1]).max(0.) / self.unit_m + pitch
        } else {
            0.
        };
        let origin = Vec3::from(g.min) / self.unit_m + Vec3::splat(pitch * 0.5) + Vec3::Y * lift;
        let weights: f32 = g.materials.iter().map(|w| w.weight).sum();
        let materials: Vec<(u16, f32)> = g
            .materials
            .iter()
            .scan(0., |sum, w| {
                *sum += w.weight / weights;
                Some((
                    document.material(&w.material).expect("validated") as u16,
                    *sum,
                ))
            })
            .collect();
        self.spawn_calls += 1;
        let mut random = Random::new(g.seed ^ self.spawn_calls.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let jitter = g.jitter * size / self.unit_m;
        for i in 0..count.min(columns * layers * rows) {
            let layer = i / (columns * rows);
            let x = i % columns;
            let z = (i / columns) % rows;
            let position = origin
                + Vec3::new(x as f32, layer as f32, z as f32) * pitch
                + Vec3::new(random.signed(), 0., random.signed()) * jitter;
            let rotation = if g.random_rotation {
                Quat::from_euler(
                    glam::EulerRot::XYZ,
                    random.unit() * std::f32::consts::TAU,
                    random.unit() * std::f32::consts::TAU,
                    random.unit() * std::f32::consts::TAU,
                )
            } else {
                Quat::IDENTITY
            };
            let pick = random.unit();
            let material = materials
                .iter()
                .find(|(_, edge)| pick <= *edge)
                .unwrap_or(materials.last().expect("validated weights"))
                .0;
            self.push_stone(template, material, position, rotation, g.anchored);
        }
        count.min(columns * layers * rows)
    }

    /// Add a stone at rest (solver units).
    fn push_stone(
        &mut self,
        template: usize,
        material: u16,
        position: Vec3,
        rotation: Quat,
        anchor_on_sleep: bool,
    ) {
        let data = &self.templates[template];
        let density = self.materials[material as usize].density_scale;
        self.stones.push(Stone {
            id: self.next_id,
            position,
            rotation,
            template: template as u16,
            material,
            alive: true,
            previous_position: position,
            previous_rotation: rotation,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            inverse_mass: data.inverse_mass / density,
            inverse_inertia: data.inverse_inertia / density,
            observed_velocity: Vec3::ZERO,
            still_ticks: 0,
            anchor: position,
            anchored: false,
            anchor_on_sleep,
            rest_reported: false,
            impact_cooldown: 0,
            sleeping: false,
        });
        self.next_id += 1;
    }

    /// Authored placements: anchored ones start fixed where they are.
    fn place(&mut self, document: &Document) {
        for p in &document.placements {
            if self.stones.len() >= self.capacity {
                break;
            }
            let template = document.template(&p.template).expect("validated template");
            let material = document.material(&p.material).expect("validated material") as u16;
            let rotation = Quat::from_array(p.rotation).normalize();
            self.push_stone(
                template,
                material,
                Vec3::from(p.position) / self.unit_m,
                rotation,
                p.anchored,
            );
            if p.anchored {
                let s = self.stones.last_mut().expect("just pushed");
                s.anchored = true;
                s.sleeping = true;
            }
        }
    }

    /// Removes one live stone without waking its neighbours: what replaces
    /// it (ground under it) keeps holding them.
    pub fn remove_quietly(&mut self, index: usize, cause: &str) {
        let s = &mut self.stones[index];
        if !s.alive {
            return;
        }
        s.alive = false;
        self.removed_total += 1;
        let s = &self.stones[index];
        if self.materials[s.material as usize].reports(EventKind::Removed) {
            self.events.push(StoneEvent {
                kind: EventKind::Removed,
                stone: s.id,
                material: s.material,
                position: s.position * self.unit_m,
                value: 0.,
                cause: Some(cause.to_owned()),
            });
        }
    }

    fn kill(&mut self, index: usize, cause: Option<&str>) {
        let s = &mut self.stones[index];
        if !s.alive {
            return;
        }
        s.alive = false;
        let (position, template) = (s.position, s.template);
        self.removed_total += 1;
        let reach = self.templates[template as usize].radius + 2. * self.max_radius;
        self.wake_near(position, reach);
        // Fixed stones it held up lose their support.
        let mut supported = Vec::new();
        self.supported_by(index, &mut supported);
        for j in supported {
            self.release(j, 0., cause.unwrap_or("removed"));
        }
        let s = &self.stones[index];
        if self.materials[s.material as usize].reports(EventKind::Removed) {
            self.events.push(StoneEvent {
                kind: EventKind::Removed,
                stone: s.id,
                material: s.material,
                position: s.position * self.unit_m,
                value: 0.,
                cause: cause.map(str::to_owned),
            });
        }
    }

    /// Remove stones whose centers are in `region` (meters); nearest first.
    pub fn remove_region(
        &mut self,
        document: &Document,
        region: &Region,
        materials: &[String],
        limit: Option<u32>,
        cause: Option<&str>,
    ) -> usize {
        let center = Vec3::from(region.center());
        let mut chosen: Vec<(usize, f32)> = self
            .stones
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.alive
                    && document.material_matches(s.material as usize, materials)
                    && region.contains((s.position * self.unit_m).to_array())
            })
            .map(|(i, s)| (i, (s.position * self.unit_m).distance_squared(center)))
            .collect();
        chosen.sort_by(|a, b| a.1.total_cmp(&b.1));
        if let Some(limit) = limit {
            chosen.truncate(limit as usize);
        }
        for &(i, _) in &chosen {
            self.kill(i, cause);
        }
        chosen.len()
    }

    /// Remove the stone at `index` and live stones within `radius_m` of it.
    pub fn remove(&mut self, index: usize, radius_m: f32, cause: Option<&str>) -> usize {
        let center = self.stones[index].position;
        let radius = radius_m / self.unit_m;
        let mut removed = 0;
        for i in 0..self.stones.len() {
            let s = &self.stones[i];
            if s.alive && (i == index || s.position.distance(center) < radius) {
                self.kill(i, cause);
                removed += 1;
            }
        }
        removed
    }

    /// Radial velocity change in m/s at `center_m`, falling linearly to zero at `radius_m`.
    pub fn impulse(&mut self, center_m: Vec3, radius_m: f32, speed: f32, up: f32) -> usize {
        let center = center_m / self.unit_m;
        let radius = radius_m / self.unit_m;
        let changes: Vec<(usize, Vec3)> = self
            .stones
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alive && s.position.distance(center) < radius)
            .map(|(i, s)| {
                let d = s.position - center;
                let falloff = 1. - d.length() / radius;
                (i, (d.normalize_or_zero() + Vec3::Y * up) * falloff * speed)
            })
            .collect();
        self.push_stones(changes, "impulse")
    }

    /// An explosion: impulse in N·s at `center_m`, falling linearly to zero at
    /// `radius_m`, divided by each stone's mass.
    pub fn explode(&mut self, center_m: Vec3, radius_m: f32, impulse: f32) -> usize {
        let center = center_m / self.unit_m;
        let radius = radius_m / self.unit_m;
        let changes: Vec<(usize, Vec3)> = self
            .stones
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alive && s.position.distance(center) < radius)
            .map(|(i, s)| {
                let d = s.position - center;
                let distance = d.length();
                let mass = self.materials[s.material as usize].density
                    * self.templates[s.template as usize].volume_m3;
                let direction = if distance > 1e-6 {
                    d / distance
                } else {
                    Vec3::Y
                };
                (i, direction * impulse * (1. - distance / radius) / mass)
            })
            .collect();
        self.push_stones(changes, "explosion")
    }

    /// Apply velocity changes (m/s). Fixed stones move only if the change
    /// reaches their material's release speed; they are released first.
    fn push_stones(&mut self, changes: Vec<(usize, Vec3)>, cause: &str) -> usize {
        let mut touched = 0;
        for (i, change) in changes {
            let speed = change.length();
            if self.stones[i].anchored {
                if speed < self.materials[self.stones[i].material as usize].release_speed {
                    continue;
                }
                self.release(i, speed, cause);
            }
            let stone = &mut self.stones[i];
            stone.velocity += change / self.unit_m;
            stone.rest_reported = false;
            stone.wake();
            touched += 1;
        }
        touched
    }

    /// First stone hit by a ray in solver units: (index, distance in units).
    pub fn pick(&self, origin: Vec3, direction: Vec3) -> Option<(usize, f32)> {
        let direction = direction.normalize_or_zero();
        let ray = query::Ray::new(
            na::Point3::from(origin.to_array()),
            na::Vector3::from(direction.to_array()),
        );
        self.stones
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alive)
            .filter_map(|(i, s)| {
                let radius = self.templates[s.template as usize].radius;
                let relative = s.position - origin;
                let projection = relative.dot(direction);
                if projection < -radius
                    || (relative - direction * projection).length_squared()
                        > (radius + 0.0001).powi(2)
                {
                    return None;
                }
                self.query_pool
                    .shape(s.template)
                    .cast_ray(&s.isometry(), &ray, 1e6, true)
                    .map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn broadphase(&mut self) {
        self.grid.clear();
        self.next.clear();
        self.next.resize(self.stones.len(), usize::MAX);
        let cell = self.cell;
        for (i, s) in self.stones.iter().enumerate().filter(|(_, s)| s.alive) {
            let c = (s.position / cell).floor().as_ivec3();
            self.next[i] = self.grid.insert((c.x, c.y, c.z), i).unwrap_or(usize::MAX);
        }
        self.pairs.clear();
        // Only awake stones look for partners; sleeping pairs never interact.
        for (i, s) in self
            .stones
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alive && !s.sleeping)
        {
            let c = (s.position / cell).floor().as_ivec3();
            let ri = self.templates[s.template as usize].radius;
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        if let Some(&head) = self.grid.get(&(c.x + x, c.y + y, c.z + z)) {
                            let mut j = head;
                            while j != usize::MAX {
                                let o = &self.stones[j];
                                let reach = ri
                                    + self.templates[o.template as usize].radius
                                    + CONTACT_MARGIN;
                                if (j > i || o.sleeping)
                                    && j != i
                                    && s.position.distance_squared(o.position) < reach * reach
                                {
                                    let (a_min, a_max) = self.contact_bounds[i];
                                    let (b_min, b_max) = self.contact_bounds[j];
                                    let gap = (a_min - b_max).max(b_min - a_max).max(Vec3::ZERO);
                                    if gap.length_squared() <= (CONTACT_MARGIN + 0.00001).powi(2) {
                                        self.pairs.push((i.min(j), i.max(j)));
                                    }
                                }
                                j = self.next[j];
                            }
                        }
                    }
                }
            }
        }
        self.stats.candidates += self.pairs.len();
    }

    fn prepare_contacts(&mut self) -> anyhow::Result<()> {
        let broadphase_started = Instant::now();
        // Sleeping stones keep last step's bounds (they have not moved).
        self.contact_bounds.resize(
            self.stones.len(),
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        );
        for (k, stone) in self.stones.iter().enumerate() {
            if stone.sleeping && stone.alive && self.contact_bounds[k].0.x.is_finite() {
                continue;
            }
            let mut minimum = Vec3::splat(f32::INFINITY);
            let mut maximum = Vec3::splat(f32::NEG_INFINITY);
            if stone.alive {
                for &vertex in &self.templates[stone.template as usize].points {
                    let p = stone.position + stone.rotation * vertex;
                    minimum = minimum.min(p);
                    maximum = maximum.max(p);
                }
            }
            self.contact_bounds[k] = (minimum, maximum);
        }
        self.broadphase();
        self.stats.broadphase_ms += broadphase_started.elapsed().as_secs_f64() * 1000.;
        self.contacts.clear();
        self.contact_origins.clear();
        self.contact_origins
            .extend(self.stones.iter().map(|s| (s.position, s.rotation)));
        self.contact_templates.clear();
        self.contact_templates
            .extend(self.stones.iter().map(|s| s.template));
        let narrow_started = Instant::now();
        let workers = self.query_pool.run(
            &self.pairs,
            &self.contact_origins,
            &self.contact_templates,
            CONTACT_MARGIN,
            self.query_workers,
            &mut self.contacts,
        )?;
        self.stats.workers = self.stats.workers.max(workers);
        self.external_planes.clear();
        let scene_started = Instant::now();
        if self.collide_scene {
            for (i, stone) in self.stones.iter().enumerate() {
                if !stone.alive {
                    continue;
                }
                let (min, max) = self.contact_bounds[i];
                for (k, e) in self.externals.iter().enumerate() {
                    if (stone.sleeping && !e.movable)
                        || (min - e.max).max(e.min - max).max_element() > CONTACT_MARGIN
                    {
                        continue;
                    }
                    let shape = &self.templates[stone.template as usize].meter_shape;
                    let Ok(Some(c)) = query::contact(
                        &isometry(stone.position * self.unit_m, stone.rotation),
                        shape.as_ref(),
                        &e.pose,
                        e.shape.as_ref(),
                        CONTACT_MARGIN * self.unit_m,
                    ) else {
                        continue;
                    };
                    // Locally the collider is a plane through its witness point.
                    let normal = -Vec3::from(<[f32; 3]>::from(*c.normal1));
                    let point = Vec3::from(<[f32; 3]>::from(c.point2)) / self.unit_m;
                    self.external_planes.push(ExternalPlane {
                        stone: i,
                        external: k,
                        normal,
                        offset: normal.dot(point),
                    });
                }
            }
        }
        self.stats.scene_ms += scene_started.elapsed().as_secs_f64() * 1000.;
        self.stats.narrowphase_ms += narrow_started.elapsed().as_secs_f64() * 1000.;
        self.stats.contact_refreshes += 1;
        Ok(())
    }

    fn contacts_drifted(&self) -> bool {
        self.stones
            .iter()
            .zip(&self.contact_origins)
            .any(|(s, &(p, q))| {
                if !s.alive || s.sleeping {
                    return false;
                }
                let cosine = s.rotation.dot(q).abs().min(1.);
                let surface_drift = s.position.distance(p)
                    + 2. * self.templates[s.template as usize].radius
                        * (1. - cosine * cosine).max(0.).sqrt();
                surface_drift > CONTACT_MARGIN * 0.5
            })
    }

    /// One solver step of `step_seconds`.
    pub fn step(&mut self) -> anyhow::Result<()> {
        let start = Instant::now();
        self.stats.candidates = 0;
        self.stats.contacts = 0;
        self.stats.maximum_penetration = 0.;
        self.stats.contact_refreshes = 0;
        self.stats.workers = 1;
        self.stats.broadphase_ms = 0.;
        self.stats.narrowphase_ms = 0.;
        self.stats.scene_ms = 0.;
        self.stats.solve_ms = 0.;
        if self.reactions.len() != self.externals.len() {
            self.reactions.clear();
            self.reactions.resize(
                self.externals.len(),
                (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.),
            );
        }
        let dt = self.step_seconds / self.substeps as f32;
        let gravity = self.gravity / self.unit_m;
        let mut planes = Vec::with_capacity(5);
        if let Some(floor) = self.floor {
            planes.push((Vec3::Y, floor));
        }
        if let Some([x0, x1, z0, z1]) = self.walls {
            planes.extend([
                (Vec3::X, x0),
                (-Vec3::X, -x1),
                (Vec3::Z, z0),
                (-Vec3::Z, -z1),
            ]);
        }
        // Impulse (N·s) per solver-unit correction of one normalized mass.
        let impulse_scale = 1000. * self.unit_m.powi(4) / dt;
        let wake_speed = 4. * self.rest_speed / self.unit_m;
        let separation = self.separation_speed / self.unit_m;
        for _ in 0..self.substeps {
            for (i, s) in self.stones.iter_mut().enumerate() {
                if !s.alive || s.sleeping {
                    continue;
                }
                s.previous_position = s.position;
                s.previous_rotation = s.rotation;
                s.velocity.y -= gravity * dt;
                // Buoyancy and drag in fluid volumes, at the stone's center.
                let center = s.position * self.unit_m;
                let own = self.stone_media.get(i).and_then(Option::as_ref);
                for m in self.media.iter().chain(own) {
                    if center.cmpge(m.min).all() && center.cmple(m.max).all() {
                        let density = self.materials[s.material as usize].density;
                        let ratio = m.density / density;
                        s.velocity.y += gravity * ratio * dt;
                        let flow = m.flow / self.unit_m;
                        let k = 1. - (-m.drag_coefficient * ratio * 3. * dt).exp();
                        s.velocity -= (s.velocity - flow) * k;
                        s.angular_velocity *= 1. - k;
                    }
                }
                s.position += s.velocity * dt;
                s.rotation =
                    (Quat::from_scaled_axis(s.angular_velocity * dt) * s.rotation).normalize();
            }
            self.prepare_contacts()?;
            let solving = Instant::now();
            let refreshing = self.stats.broadphase_ms + self.stats.narrowphase_ms;
            for iteration in 0..self.iterations {
                // Reuse local surface anchors while correcting the constraints.
                // Large translations/rotations invalidate the cache immediately.
                if iteration > 0 && self.contacts_drifted() {
                    self.prepare_contacts()?;
                }
                // Alternate traversal to avoid always favoring the same ID.
                for k in 0..self.contacts.len() {
                    let k = if iteration % 2 == 0 {
                        k
                    } else {
                        self.contacts.len() - 1 - k
                    };
                    let contact = self.contacts[k];
                    let (left, right) = self.stones.split_at_mut(contact.b);
                    let a = &mut left[contact.a];
                    let b = &mut right[0];
                    let n = contact.normal;
                    let pa = a.position + a.rotation * contact.local_a;
                    let pb = b.position + b.rotation * contact.local_b;
                    let depth = -(pa - pb).dot(n) - SKIN;
                    if depth <= 0. {
                        continue;
                    }
                    // A sleeping stone is held in place unless an approaching
                    // neighbour pushes in deep.
                    if depth > WAKE_DEPTH && a.sleeping != b.sleeping {
                        let approach = (b.velocity - a.velocity).dot(n).abs();
                        let (sleeper, index) = if a.sleeping {
                            (&*a, contact.a)
                        } else {
                            (&*b, contact.b)
                        };
                        if sleeper.anchored {
                            let speed = approach * self.unit_m;
                            if speed >= self.materials[sleeper.material as usize].release_speed {
                                self.pending_releases.push((index, speed));
                            }
                        } else if approach > wake_speed {
                            a.wake();
                            b.wake();
                        }
                    }
                    let (move_a, move_b) = (!a.sleeping, !b.sleeping);
                    if !move_a && !move_b {
                        continue;
                    }
                    let friction_coefficient = (self.materials[a.material as usize].friction
                        * self.materials[b.material as usize].friction)
                        .sqrt()
                        * self.friction_scale;
                    self.stats.contacts += 1;
                    self.stats.maximum_penetration = self.stats.maximum_penetration.max(depth);
                    let relative = (pa - a.old_point(pa)) - (pb - b.old_point(pb));
                    let ga = a.gradient(pa, n);
                    let gb = b.gradient(pb, -n);
                    let weight =
                        if move_a { ga.weight } else { 0. } + if move_b { gb.weight } else { 0. };
                    let lambda = depth / weight;
                    if move_a {
                        a.correct(ga, lambda);
                    }
                    if move_b {
                        b.correct(gb, lambda);
                    }
                    let tangent = relative - n * relative.dot(n);
                    let length = tangent.length();
                    if length > 1e-7 {
                        let t = tangent / length;
                        let ga = a.gradient(pa, -t);
                        let gb = b.gradient(pb, t);
                        let weight = if move_a { ga.weight } else { 0. }
                            + if move_b { gb.weight } else { 0. };
                        let friction = (length / weight).min(friction_coefficient * lambda);
                        if move_a {
                            a.correct(ga, friction);
                        }
                        if move_b {
                            b.correct(gb, friction);
                        }
                    }
                }
                // Convex vertices against the container planes and against the
                // local planes of scene colliders. Multiple vertex contacts
                // support the stone's actual flat faces.
                for s in self.stones.iter_mut().filter(|s| s.alive && !s.sleeping) {
                    let template = &self.templates[s.template as usize];
                    let friction_coefficient =
                        self.materials[s.material as usize].friction * self.friction_scale;
                    for &(n, offset) in &planes {
                        if n.dot(s.position) - template.radius > offset {
                            continue;
                        }
                        Self::resolve_plane(
                            s,
                            template,
                            n,
                            offset,
                            friction_coefficient,
                            &mut self.stats,
                        );
                    }
                }
                for plane in &self.external_planes {
                    let s = &mut self.stones[plane.stone];
                    let e = &self.externals[plane.external];
                    if s.sleeping {
                        // Only movable colliders reach sleeping stones; a real
                        // push wakes them.
                        let deepest = self.templates[s.template as usize]
                            .points
                            .iter()
                            .map(|v| plane.offset - plane.normal.dot(s.position + s.rotation * *v))
                            .fold(f32::NEG_INFINITY, f32::max);
                        if deepest > WAKE_DEPTH {
                            s.wake();
                        }
                        if s.sleeping {
                            // Anchored stones hold against scene colliders and
                            // carry bodies resting on them.
                            if e.dynamic && e.mass.is_finite() && deepest > 0. {
                                // Capped by the runtime to what stops the body.
                                let support = e.mass
                                    * (e.velocity.dot(plane.normal).max(0.) + self.gravity * dt);
                                let r = &mut self.reactions[plane.external];
                                r.1 -= plane.normal * support;
                                r.2 += s.position * self.unit_m * support;
                                r.3 += support;
                            }
                            continue;
                        }
                    }
                    let template = &self.templates[s.template as usize];
                    let friction_coefficient =
                        (self.materials[s.material as usize].friction * e.friction).sqrt()
                            * self.friction_scale;
                    // Momentum a stone can hand over: its approach speed plus one
                    // step of gravity, so penetration recovery does not launch bodies.
                    let approach = (-s.velocity.dot(plane.normal)).max(0.) + gravity * dt;
                    // Stones treat colliders as immovable, so a light body would take
                    // the stone's whole correction: share it by mass instead.
                    let stone_kg = 1000. * self.unit_m.powi(3) / s.inverse_mass;
                    let share = if e.mass.is_finite() {
                        e.mass / (e.mass + stone_kg)
                    } else {
                        1.
                    };
                    let limit = 2. * approach * self.unit_m * stone_kg * share;
                    let (correction, point) = Self::resolve_plane(
                        s,
                        template,
                        plane.normal,
                        plane.offset,
                        friction_coefficient,
                        &mut self.stats,
                    );
                    if e.dynamic && correction > 0. {
                        let total = correction * impulse_scale;
                        let push = total.min(limit);
                        // The rest holds the body up against this stone.
                        let support = if e.mass.is_finite() { total - push } else { 0. };
                        let r = &mut self.reactions[plane.external];
                        r.0 -= plane.normal * push;
                        r.1 -= plane.normal * support;
                        r.2 += point * self.unit_m * (push + support);
                        r.3 += push + support;
                    }
                }
            }
            // Contact refreshes inside the iterations count as queries, not solve.
            self.stats.solve_ms += solving.elapsed().as_secs_f64() * 1000.
                - (self.stats.broadphase_ms + self.stats.narrowphase_ms - refreshing);
            for s in self.stones.iter_mut().filter(|s| s.alive && !s.sleeping) {
                // Corrections may add at most `separation_speed` to the speed a
                // stone had before the solve: a stone squeezed between two
                // immovable surfaces is pushed out, not shot out.
                let before = s.velocity.length();
                let angular_before = s.angular_velocity.length();
                let mut velocity =
                    (s.position - s.previous_position) / dt * (-self.linear_damping * dt).exp();
                velocity = velocity.clamp_length_max(before + separation);
                s.velocity = velocity;
                let mut delta = s.rotation * s.previous_rotation.conjugate();
                if delta.w < 0. {
                    delta = -delta;
                }
                let radius = self.templates[s.template as usize].radius.max(1e-3);
                s.angular_velocity = (delta.to_scaled_axis() / dt
                    * (-self.angular_damping * dt).exp())
                .clamp_length_max(angular_before + 2. * separation / radius);
                anyhow::ensure!(
                    s.position.is_finite()
                        && s.rotation.is_finite()
                        && s.velocity.is_finite()
                        && s.angular_velocity.is_finite(),
                    "Stone {} left the numerical domain; granular simulation halted",
                    s.id
                );
            }
        }
        // Stones far outside the container leave the world instead of halting it.
        for i in 0..self.stones.len() {
            let p = self.stones[i].position;
            if self.stones[i].alive
                && (p.cmplt(self.domain_min).any() || p.cmpgt(self.domain_max).any())
            {
                self.kill(i, Some("out_of_bounds"));
            }
        }
        let still = self.rest_speed / self.unit_m;
        self.stats.moving = self
            .stones
            .iter()
            .filter(|s| {
                s.alive
                    && !s.sleeping
                    && (s.velocity.length() > still || s.angular_velocity.length() > 0.1)
            })
            .count();
        for (i, speed) in std::mem::take(&mut self.pending_releases) {
            self.release(i, speed, "impact");
        }
        self.stats.simulated_seconds += f64::from(self.step_seconds);
        self.stats.milliseconds = start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }

    /// Push a stone's vertices out of a plane; returns the summed normal
    /// correction (normalized mass × units) and the mean corrected point.
    fn resolve_plane(
        s: &mut Stone,
        template: &TemplateData,
        n: Vec3,
        offset: f32,
        friction_coefficient: f32,
        stats: &mut Stats,
    ) -> (f32, Vec3) {
        let mut total = 0.;
        let mut point_sum = Vec3::ZERO;
        for vertex in &template.points {
            let p = s.position + s.rotation * *vertex;
            let depth = offset - n.dot(p) - SKIN;
            if depth <= 0. {
                continue;
            }
            stats.contacts += 1;
            stats.maximum_penetration = stats.maximum_penetration.max(depth);
            let relative = p - s.old_point(p);
            let g = s.gradient(p, n);
            let lambda = depth / g.weight;
            s.correct(g, lambda);
            total += lambda;
            point_sum += p * lambda;
            let tangent = relative - n * relative.dot(n);
            let length = tangent.length();
            if length > 1e-7 {
                let t = tangent / length;
                let g = s.gradient(p, -t);
                let friction = (length / g.weight).min(friction_coefficient * lambda);
                s.correct(g, friction);
            }
        }
        let point = if total > 0. {
            point_sum / total
        } else {
            s.position
        };
        (total, point)
    }

    /// Per-tick observation: rest and impact events for materials that report them.
    pub fn observe(&mut self) {
        let still = self.rest_speed / self.unit_m;
        let rearm = still * 4.;
        let tolerance = still * self.rest_ticks as f32 * crate::model::FIXED_DT * 0.5;
        let anchor_on_rest = self.anchor_on_rest;
        self.check_supports();
        for s in self.stones.iter_mut().filter(|s| s.alive) {
            let material = &self.materials[s.material as usize];
            let speed = s.velocity.length();
            if material.reports(EventKind::Impact) {
                let change = (s.velocity - s.observed_velocity).length() * self.unit_m;
                if s.impact_cooldown > 0 {
                    s.impact_cooldown -= 1;
                } else if change >= material.impact_speed && s.observed_velocity.length() > still {
                    s.impact_cooldown = 10;
                    self.events.push(StoneEvent {
                        kind: EventKind::Impact,
                        stone: s.id,
                        material: s.material,
                        position: s.position * self.unit_m,
                        value: change,
                        cause: None,
                    });
                }
            }
            s.observed_velocity = s.velocity;
            if s.sleeping {
                continue;
            }
            // Rest is judged over a window: piles jitter in place, so a stone whose
            // position stays near its anchor is resting even if its speed flickers.
            let drift = (s.position - s.anchor).length();
            if (speed <= still && s.angular_velocity.length() <= 0.1) || drift <= tolerance {
                s.still_ticks = s.still_ticks.saturating_add(1);
                if s.still_ticks >= self.sleep_ticks {
                    s.sleeping = true;
                    s.velocity = Vec3::ZERO;
                    s.angular_velocity = Vec3::ZERO;
                    s.observed_velocity = Vec3::ZERO;
                    if s.anchor_on_sleep || anchor_on_rest {
                        s.anchored = true;
                        if material.reports(EventKind::Anchored) {
                            self.events.push(StoneEvent {
                                kind: EventKind::Anchored,
                                stone: s.id,
                                material: s.material,
                                position: s.position * self.unit_m,
                                value: 0.,
                                cause: None,
                            });
                        }
                    }
                }
                if !s.rest_reported && s.still_ticks >= self.rest_ticks {
                    s.rest_reported = true;
                    if material.reports(EventKind::CameToRest) {
                        self.events.push(StoneEvent {
                            kind: EventKind::CameToRest,
                            stone: s.id,
                            material: s.material,
                            position: s.position * self.unit_m,
                            value: 0.,
                            cause: None,
                        });
                    }
                }
            } else {
                s.still_ticks = 0;
                s.anchor = s.position;
                if speed > rearm {
                    s.rest_reported = false;
                }
            }
        }
    }

    #[allow(dead_code)]
    pub(super) fn max_radius(&self) -> f32 {
        self.max_radius
    }
}

/// Multiplicative hash for grid cells; SipHash dominates the broadphase otherwise.
#[derive(Default, Clone, Copy)]
struct CellHash;
impl std::hash::BuildHasher for CellHash {
    type Hasher = CellHasher;
    fn build_hasher(&self) -> CellHasher {
        CellHasher(0)
    }
}
struct CellHasher(u64);
impl std::hash::Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u64(v as u32 as u64);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

/// xorshift64; deterministic per generator seed and spawn call.
struct Random(u64);
impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.max(1) ^ 0x6a09_e667_f3bc_c909)
    }
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u32 << 24) as f32
    }
    fn signed(&mut self) -> f32 {
        self.unit() - 0.5
    }
}
