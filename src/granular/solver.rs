use glam::{Mat3, Quat, Vec3};
use rapier3d::{
    na,
    parry::{query, shape::SharedShape},
};
use std::{collections::HashMap, sync::Arc, time::Instant};

pub const DT: f32 = 1. / 60.;
pub const GRAVITY: f32 = 9.81;
pub const CAPACITY: usize = 20_000;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SizeProfile {
    Blocks,
    Gravel,
}
impl SizeProfile {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Blocos originais",
            Self::Gravel => "Brita 1 · ~18 mm",
        }
    }
}
const CELL: f32 = 1.3;
const SKIN: f32 = 0.0004;
// Speculative witnesses cover the maximum combined surface drift permitted
// before the next narrow-phase refresh. This is not a swept/CCD guarantee.
const CONTACT_MARGIN: f32 = 0.08;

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
    pub material: usize,
    pub alive: bool,
    previous_position: Vec3,
    previous_rotation: Quat,
    velocity: Vec3,
    angular_velocity: Vec3,
    inverse_mass: f32,
    inverse_inertia: Mat3,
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
        na::Isometry3::from_parts(
            na::Translation3::new(self.position.x, self.position.y, self.position.z),
            na::UnitQuaternion::new_normalize(na::Quaternion::new(
                self.rotation.w,
                self.rotation.x,
                self.rotation.y,
                self.rotation.z,
            )),
        )
    }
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

pub struct World {
    pub stones: Vec<Stone>,
    pub geometry: Arc<crate::meshes::Geometry>,
    pub friction: f32,
    pub iterations: usize,
    pub substeps: usize,
    pub stats: Stats,
    pub query_workers: usize,
    pub(super) profile: SizeProfile,
    // Geometry/render coordinates stay near unit stone size. All dimensions
    // exposed to the user are converted to SI; time is always real seconds.
    pub(super) meters_per_unit: f32,
    pub(super) half_width: f32,
    pub(super) tick_seconds: f32,
    spawn_side: usize,
    shape: SharedShape,
    radius: f32,
    inverse_inertia: Mat3,
    next_id: u64,
    random: u64,
    grid: HashMap<(i32, i32, i32), usize>,
    next: Vec<usize>,
    pairs: Vec<(usize, usize)>,
    contacts: Vec<Contact>,
    contact_origins: Vec<(Vec3, Quat)>,
    contact_bounds: Vec<(Vec3, Vec3)>,
    query_pool: super::queries::Pool,
}

impl World {
    pub(super) fn query_worker_limit(&self) -> usize {
        self.query_pool.worker_limit()
    }
    pub(super) fn new(count: usize, profile: SizeProfile) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (1..=CAPACITY).contains(&count),
            "Stone count must be 1..={CAPACITY}"
        );
        // Large planes and narrow chipped edges. One asymmetric convex template,
        // shared by the visual mesh, ray picking and every contact query.
        let mut geometry =
            crate::mesh_chamfer_boxes::generate(&[crate::mesh_chamfer_boxes::BoxSpec {
                center: [0.; 3],
                size: [0.78, 0.49, 0.64],
                rotation: Quat::IDENTITY.to_array(),
                bevel: 0.075,
            }])?;
        for p in &mut geometry.positions {
            let [x, y, z] = *p;
            *p = [x + y * 0.23 + z * 0.07, y + z * 0.09, z + x * 0.08];
        }
        let points: Vec<_> = geometry
            .positions
            .iter()
            .map(|p| na::Point3::from(*p))
            .collect();
        let shape = SharedShape::convex_hull(&points)
            .ok_or_else(|| anyhow::anyhow!("Invalid stone hull"))?;
        let mass = shape.mass_properties(1.);
        let center = mass.local_com;
        for p in &mut geometry.positions {
            for k in 0..3 {
                p[k] -= center[k];
            }
        }
        geometry.material_coordinates = Some(geometry.positions.clone());
        geometry.validate()?;
        let points: Vec<_> = geometry
            .positions
            .iter()
            .map(|p| na::Point3::from(*p))
            .collect();
        let shape = SharedShape::convex_hull(&points)
            .ok_or_else(|| anyhow::anyhow!("Invalid centered stone hull"))?;
        let mass = shape.mass_properties(1.);
        // Normalize mass to 1 for stone; material density scales mass AND inertia.
        let inertia = mass.reconstruct_inverse_inertia_matrix() / mass.inv_mass;
        let inverse_inertia = Mat3::from_cols_array(inertia.as_slice().try_into()?);
        let radius = geometry
            .positions
            .iter()
            .map(|p| Vec3::from(*p).length())
            .fold(0., f32::max);
        anyhow::ensure!(
            radius * 2. + CONTACT_MARGIN < CELL,
            "Grid cell must cover the largest stone diameter"
        );
        let mut minimum = Vec3::splat(f32::INFINITY);
        let mut maximum = Vec3::splat(f32::NEG_INFINITY);
        for &p in &geometry.positions {
            minimum = minimum.min(Vec3::from(p));
            maximum = maximum.max(Vec3::from(p));
        }
        let meters_per_unit = match profile {
            SizeProfile::Blocks => 1.,
            SizeProfile::Gravel => 0.018 / (maximum - minimum).max_element(),
        };
        let spawn_side = if profile == SizeProfile::Gravel || count > 4096 {
            32
        } else {
            8
        };
        let half_width = if spawn_side == 32 {
            spawn_side as f32 * 1.14 * 0.5 + 2.
        } else {
            7.5
        };
        // Similar spatial travel per integration step across length scales.
        // Gravity scales inversely with length, while time scales with sqrt(length).
        let tick_seconds = DT * meters_per_unit.sqrt();
        let mut world = Self {
            stones: Vec::with_capacity(CAPACITY),
            geometry: Arc::new(geometry),
            query_pool: super::queries::Pool::new(shape.clone())?,
            shape,
            radius,
            profile,
            meters_per_unit,
            half_width,
            tick_seconds,
            spawn_side,
            inverse_inertia,
            next_id: 1,
            random: 0x6a09e667f3bcc909,
            friction: 0.65,
            iterations: 6,
            substeps: 3,
            stats: Stats::default(),
            query_workers: std::thread::available_parallelism()
                .map_or(1, |n| usize::from(n).min(4)),
            grid: HashMap::new(),
            next: Vec::new(),
            pairs: Vec::new(),
            contacts: Vec::new(),
            contact_origins: Vec::new(),
            contact_bounds: Vec::new(),
        };
        world.add(count);
        Ok(world)
    }

    fn rand(&mut self) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 40) as f32 / (1u32 << 24) as f32
    }

    pub fn add(&mut self, count: usize) {
        self.stones.retain(|s| s.alive);
        let count = count.min(CAPACITY - self.stones.len());
        let top = self
            .stones
            .iter()
            .filter(|s| s.alive)
            .map(|s| s.position.y)
            .fold(0., f32::max);
        for i in 0..count {
            let side = self.spawn_side;
            let layer = i / (side * side);
            let x = (i % side) as f32 - (side - 1) as f32 * 0.5;
            let z = ((i / side) % side) as f32 - (side - 1) as f32 * 0.5;
            let position = Vec3::new(
                x * 1.14 + (self.rand() - 0.5) * 0.04,
                top + 1.4 + layer as f32 * 1.14,
                z * 1.14 + (self.rand() - 0.5) * 0.04,
            );
            let rotation = Quat::from_euler(
                glam::EulerRot::XYZ,
                self.rand() * std::f32::consts::TAU,
                self.rand() * std::f32::consts::TAU,
                self.rand() * std::f32::consts::TAU,
            );
            let vein = (x * 0.6 + z * 0.4 + layer as f32 * 0.23).abs();
            let material = if vein < 0.65 {
                1
            } else if vein > 2.6 {
                2
            } else {
                0
            };
            let inverse_mass = [1., 0.65, 0.8][material];
            self.stones.push(Stone {
                id: self.next_id,
                position,
                rotation,
                material,
                alive: true,
                previous_position: position,
                previous_rotation: rotation,
                velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
                inverse_mass,
                inverse_inertia: self.inverse_inertia * inverse_mass,
            });
            self.next_id += 1;
        }
    }

    pub fn alive(&self) -> usize {
        self.stones.iter().filter(|s| s.alive).count()
    }

    pub fn remove(&mut self, index: usize, radius: f32) -> usize {
        let center = self.stones[index].position;
        let mut removed = 0;
        for (i, stone) in self.stones.iter_mut().enumerate() {
            if stone.alive && (i == index || stone.position.distance(center) < radius) {
                stone.alive = false;
                removed += 1;
            }
        }
        removed
    }

    pub fn blast(&mut self, center: Vec3) {
        for stone in self.stones.iter_mut().filter(|s| s.alive) {
            let d = stone.position - center;
            let distance = d.length();
            if distance < 3. {
                stone.velocity +=
                    (d.normalize_or_zero() + Vec3::Y * 0.6) * (1. - distance / 3.) * 6.
                        / self.meters_per_unit.sqrt();
            }
        }
    }

    pub fn pick(&self, origin: Vec3, direction: Vec3) -> Option<(usize, f32)> {
        let ray = query::Ray::new(
            na::Point3::from(origin.to_array()),
            na::Vector3::from(direction.to_array()),
        );
        self.stones
            .iter()
            .enumerate()
            .filter(|(_, s)| s.alive)
            .filter_map(|(i, s)| {
                let relative = s.position - origin;
                let projection = relative.dot(direction);
                if projection < -self.radius
                    || (relative - direction * projection).length_squared()
                        > (self.radius + 0.0001).powi(2)
                {
                    return None;
                }
                self.shape
                    .cast_ray(&s.isometry(), &ray, 200., true)
                    .map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn broadphase(&mut self) {
        self.grid.clear();
        self.next.resize(self.stones.len(), usize::MAX);
        for (i, s) in self.stones.iter().enumerate().filter(|(_, s)| s.alive) {
            let cell = (s.position / CELL).floor().as_ivec3();
            self.next[i] = self
                .grid
                .insert((cell.x, cell.y, cell.z), i)
                .unwrap_or(usize::MAX);
        }
        self.pairs.clear();
        for (i, s) in self.stones.iter().enumerate().filter(|(_, s)| s.alive) {
            let cell = (s.position / CELL).floor().as_ivec3();
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        if let Some(&head) = self.grid.get(&(cell.x + x, cell.y + y, cell.z + z)) {
                            let mut j = head;
                            while j != usize::MAX {
                                if j > i
                                    && s.position.distance_squared(self.stones[j].position)
                                        < (2. * self.radius + CONTACT_MARGIN).powi(2)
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
                for &vertex in &self.geometry.positions {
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
        let narrow_started = Instant::now();
        let workers = self.query_pool.run(
            &self.pairs,
            &self.contact_origins,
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
                    + 2. * self.radius * (1. - cosine * cosine).max(0.).sqrt();
                surface_drift > CONTACT_MARGIN * 0.5
            })
    }

    pub fn step(&mut self) -> anyhow::Result<()> {
        let start = Instant::now();
        self.stats.candidates = 0;
        self.stats.contacts = 0;
        self.stats.maximum_penetration = 0.;
        self.stats.contact_refreshes = 0;
        self.stats.workers = 1;
        self.stats.broadphase_ms = 0.;
        self.stats.narrowphase_ms = 0.;
        let dt = self.tick_seconds / self.substeps as f32;
        for _ in 0..self.substeps {
            for s in self.stones.iter_mut().filter(|s| s.alive) {
                s.previous_position = s.position;
                s.previous_rotation = s.rotation;
                s.velocity.y -= GRAVITY / self.meters_per_unit * dt;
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
                            let friction =
                                (length / (ga.weight + gb.weight)).min(self.friction * lambda);
                            a.correct(ga, friction);
                            b.correct(gb, friction);
                        }
                    }
                }
                // Convex vertices against the floor and four containment planes.
                // Multiple floor contacts support the stone's actual flat faces.
                let planes = [
                    (Vec3::Y, 0.),
                    (Vec3::X, -self.half_width),
                    (-Vec3::X, -self.half_width),
                    (Vec3::Z, -self.half_width),
                    (-Vec3::Z, -self.half_width),
                ];
                for s in self.stones.iter_mut().filter(|s| s.alive) {
                    for &(n, offset) in &planes {
                        if n.dot(s.position) - self.radius > offset {
                            continue;
                        }
                        for vertex in &self.geometry.positions {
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
                                let friction = (length / g.weight).min(self.friction * lambda);
                                s.correct(g, friction);
                            }
                        }
                    }
                }
            }
            for s in self.stones.iter_mut().filter(|s| s.alive) {
                s.velocity = (s.position - s.previous_position) / dt * (-0.04 * dt).exp();
                let mut delta = s.rotation * s.previous_rotation.conjugate();
                if delta.w < 0. {
                    delta = -delta;
                }
                s.angular_velocity = delta.to_scaled_axis() / dt * (-0.1 * dt).exp();
                anyhow::ensure!(
                    s.position.is_finite()
                        && s.rotation.is_finite()
                        && s.velocity.is_finite()
                        && s.angular_velocity.is_finite()
                        && s.position.length() < 500.,
                    "Stone {} left the laboratory's numerical domain; simulation paused",
                    s.id
                );
            }
        }
        self.stats.moving = self
            .stones
            .iter()
            .filter(|s| {
                s.alive
                    && (s.velocity.length() * self.meters_per_unit > 0.05
                        || s.angular_velocity.length() > 0.1)
            })
            .count();
        self.stats.simulated_seconds += f64::from(self.tick_seconds);
        self.stats.milliseconds = start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
}
