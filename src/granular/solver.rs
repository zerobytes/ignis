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
}

impl Stone {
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
}

pub struct MaterialData {
    pub id: String,
    pub tags: Vec<String>,
    density_scale: f32,
    pub friction: f32,
    events: [bool; 3],
    impact_speed: f32,
}
impl MaterialData {
    fn reports(&self, kind: EventKind) -> bool {
        match kind {
            EventKind::Removed => self.events[0],
            EventKind::CameToRest => self.events[1],
            EventKind::Impact => self.events[2],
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
    gravity: f32,
    linear_damping: f32,
    angular_damping: f32,
    rest_speed: f32,
    rest_ticks: u32,
    /// Container in solver units.
    floor: f32,
    walls: Option<[f32; 4]>,
    domain_min: Vec3,
    domain_max: Vec3,
    cell: f32,
    max_radius: f32,
    next_id: u64,
    spawn_calls: u64,
    grid: HashMap<(i32, i32, i32), usize>,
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
    Ok((
        TemplateData {
            id: t.id.clone(),
            geometry: Arc::new(geometry),
            radius,
            inverse_mass: mass.inv_mass,
            inverse_inertia,
            volume_m3: unit_m.powi(3) / mass.inv_mass,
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
                friction: m.friction,
                events: [
                    m.events.contains(&EventKind::Removed),
                    m.events.contains(&EventKind::CameToRest),
                    m.events.contains(&EventKind::Impact),
                ],
                impact_speed: m.impact_speed,
            })
            .collect();
        let max_radius = templates.iter().map(|t| t.radius).fold(0., f32::max);
        let c = &document.container;
        let to_units = |p: [f32; 3]| Vec3::from(p) / unit_m;
        let (min, max) = (to_units(c.min), to_units(c.max));
        let margin = Vec3::splat(DOMAIN_MARGIN_M / unit_m);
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
            floor: min.y,
            walls: c.walls.then_some([min.x, max.x, min.z, max.z]),
            domain_min: min - margin,
            domain_max: max + margin,
            cell: 2. * max_radius + CONTACT_MARGIN + 0.01,
            max_radius,
            next_id: 1,
            spawn_calls: 0,
            grid: HashMap::new(),
            next: Vec::new(),
            pairs: Vec::new(),
            contacts: Vec::new(),
            contact_origins: Vec::new(),
            contact_bounds: Vec::new(),
            contact_templates: Vec::new(),
            query_pool: pool,
        };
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
            .fold(self.floor, f32::max)
            * self.unit_m
    }

    /// Container floor and half extents for presentation, solver units.
    pub fn floor(&self) -> f32 {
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
        let data = &self.templates[template];
        let (base_mass, base_inertia) = (data.inverse_mass, data.inverse_inertia);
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
                inverse_mass: base_mass / density,
                inverse_inertia: base_inertia / density,
                observed_velocity: Vec3::ZERO,
                still_ticks: 0,
                rest_reported: false,
                impact_cooldown: 0,
            });
            self.next_id += 1;
        }
        count.min(columns * layers * rows)
    }

    fn kill(&mut self, index: usize, cause: Option<&str>) {
        let s = &mut self.stones[index];
        if !s.alive {
            return;
        }
        s.alive = false;
        self.removed_total += 1;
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
        let mut touched = 0;
        for stone in self.stones.iter_mut().filter(|s| s.alive) {
            let d = stone.position - center;
            let distance = d.length();
            if distance < radius {
                stone.velocity +=
                    (d.normalize_or_zero() + Vec3::Y * up) * (1. - distance / radius) * speed
                        / self.unit_m;
                stone.rest_reported = false;
                stone.still_ticks = 0;
                touched += 1;
            }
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
        for (i, s) in self.stones.iter().enumerate().filter(|(_, s)| s.alive) {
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
                                if j > i && s.position.distance_squared(o.position) < reach * reach
                                {
                                    let (a_min, a_max) = self.contact_bounds[i];
                                    let (b_min, b_max) = self.contact_bounds[j];
                                    let gap = (a_min - b_max).max(b_min - a_max).max(Vec3::ZERO);
                                    if gap.length_squared() <= (CONTACT_MARGIN + 0.00001).powi(2) {
                                        self.pairs.push((i, j));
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
        self.contact_bounds.clear();
        for stone in &self.stones {
            let mut minimum = Vec3::splat(f32::INFINITY);
            let mut maximum = Vec3::splat(f32::NEG_INFINITY);
            if stone.alive {
                for &vertex in &self.templates[stone.template as usize].geometry.positions {
                    let p = stone.position + stone.rotation * Vec3::from(vertex);
                    minimum = minimum.min(p);
                    maximum = maximum.max(p);
                }
            }
            self.contact_bounds.push((minimum, maximum));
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
        self.stats.narrowphase_ms += narrow_started.elapsed().as_secs_f64() * 1000.;
        self.stats.contact_refreshes += 1;
        Ok(())
    }

    fn contacts_drifted(&self) -> bool {
        self.stones
            .iter()
            .zip(&self.contact_origins)
            .any(|(s, &(p, q))| {
                if !s.alive {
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
        let dt = self.step_seconds / self.substeps as f32;
        let gravity = self.gravity / self.unit_m;
        let mut planes = vec![(Vec3::Y, self.floor)];
        if let Some([x0, x1, z0, z1]) = self.walls {
            planes.extend([
                (Vec3::X, x0),
                (-Vec3::X, -x1),
                (Vec3::Z, z0),
                (-Vec3::Z, -z1),
            ]);
        }
        for _ in 0..self.substeps {
            for s in self.stones.iter_mut().filter(|s| s.alive) {
                s.previous_position = s.position;
                s.previous_rotation = s.rotation;
                s.velocity.y -= gravity * dt;
                s.position += s.velocity * dt;
                s.rotation =
                    (Quat::from_scaled_axis(s.angular_velocity * dt) * s.rotation).normalize();
            }
            self.prepare_contacts()?;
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
                    let friction_coefficient = (self.materials[a.material as usize].friction
                        * self.materials[b.material as usize].friction)
                        .sqrt()
                        * self.friction_scale;
                    let n = contact.normal;
                    let pa = a.position + a.rotation * contact.local_a;
                    let pb = b.position + b.rotation * contact.local_b;
                    let depth = -(pa - pb).dot(n) - SKIN;
                    if depth > 0. {
                        self.stats.contacts += 1;
                        self.stats.maximum_penetration = self.stats.maximum_penetration.max(depth);
                        let relative = (pa - a.old_point(pa)) - (pb - b.old_point(pb));
                        let ga = a.gradient(pa, n);
                        let gb = b.gradient(pb, -n);
                        let lambda = depth / (ga.weight + gb.weight);
                        a.correct(ga, lambda);
                        b.correct(gb, lambda);
                        let tangent = relative - n * relative.dot(n);
                        let length = tangent.length();
                        if length > 1e-7 {
                            let t = tangent / length;
                            let ga = a.gradient(pa, -t);
                            let gb = b.gradient(pb, t);
                            let friction = (length / (ga.weight + gb.weight))
                                .min(friction_coefficient * lambda);
                            a.correct(ga, friction);
                            b.correct(gb, friction);
                        }
                    }
                }
                // Convex vertices against the floor and containment planes.
                // Multiple floor contacts support the stone's actual flat faces.
                for s in self.stones.iter_mut().filter(|s| s.alive) {
                    let template = &self.templates[s.template as usize];
                    let friction_coefficient =
                        self.materials[s.material as usize].friction * self.friction_scale;
                    for &(n, offset) in &planes {
                        if n.dot(s.position) - template.radius > offset {
                            continue;
                        }
                        for vertex in &template.geometry.positions {
                            let p = s.position + s.rotation * Vec3::from(*vertex);
                            let depth = offset - n.dot(p) - SKIN;
                            if depth <= 0. {
                                continue;
                            }
                            self.stats.contacts += 1;
                            self.stats.maximum_penetration =
                                self.stats.maximum_penetration.max(depth);
                            let relative = p - s.old_point(p);
                            let g = s.gradient(p, n);
                            let lambda = depth / g.weight;
                            s.correct(g, lambda);
                            let tangent = relative - n * relative.dot(n);
                            let length = tangent.length();
                            if length > 1e-7 {
                                let t = tangent / length;
                                let g = s.gradient(p, -t);
                                let friction =
                                    (length / g.weight).min(friction_coefficient * lambda);
                                s.correct(g, friction);
                            }
                        }
                    }
                }
            }
            for s in self.stones.iter_mut().filter(|s| s.alive) {
                s.velocity =
                    (s.position - s.previous_position) / dt * (-self.linear_damping * dt).exp();
                let mut delta = s.rotation * s.previous_rotation.conjugate();
                if delta.w < 0. {
                    delta = -delta;
                }
                s.angular_velocity =
                    delta.to_scaled_axis() / dt * (-self.angular_damping * dt).exp();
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
                s.alive && (s.velocity.length() > still || s.angular_velocity.length() > 0.1)
            })
            .count();
        self.stats.simulated_seconds += f64::from(self.step_seconds);
        self.stats.milliseconds = start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }

    /// Per-tick observation: rest and impact events for materials that report them.
    pub fn observe(&mut self) {
        let still = self.rest_speed / self.unit_m;
        let rearm = still * 4.;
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
            if speed <= still && s.angular_velocity.length() <= 0.1 {
                s.still_ticks = s.still_ticks.saturating_add(1);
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
