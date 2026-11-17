use glam::{Mat3, Quat, Vec3};
use rapier3d::{
    na,
    parry::{query, shape::SharedShape},
};
use std::{collections::HashMap, sync::Arc, time::Instant};

pub const DT: f32 = 1. / 60.;
pub const GRAVITY: f32 = 9.81;
pub const CAPACITY: usize = 4096;
pub const HALF_WIDTH: f32 = 7.5;
const CELL: f32 = 1.3;
const SKIN: f32 = 0.0004;
// Speculative witnesses cover the maximum combined surface drift permitted
// before the next narrow-phase refresh. This is not a swept/CCD guarantee.
const CONTACT_MARGIN: f32 = 0.08;

#[derive(Clone, Copy)]
struct Contact {
    a: usize,
    b: usize,
    local_a: Vec3,
    local_b: Vec3,
    normal: Vec3,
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
    fn weight(&self, point: Vec3, direction: Vec3) -> f32 {
        let r = point - self.position;
        self.inverse_mass + r.cross(direction).dot(self.inertia(r.cross(direction)))
    }
    fn correct(&mut self, point: Vec3, impulse: Vec3) {
        let angular = self.inertia((point - self.position).cross(impulse));
        self.position += impulse * self.inverse_mass;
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
}

pub struct World {
    pub stones: Vec<Stone>,
    pub geometry: Arc<crate::meshes::Geometry>,
    pub friction: f32,
    pub iterations: usize,
    pub substeps: usize,
    pub stats: Stats,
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
}

impl World {
    pub fn new(count: usize) -> anyhow::Result<Self> {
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
        let mut world = Self {
            stones: Vec::with_capacity(CAPACITY),
            geometry: Arc::new(geometry),
            shape,
            radius,
            inverse_inertia,
            next_id: 1,
            random: 0x6a09e667f3bcc909,
            friction: 0.65,
            iterations: 6,
            substeps: 3,
            stats: Stats::default(),
            grid: HashMap::new(),
            next: Vec::new(),
            pairs: Vec::new(),
            contacts: Vec::new(),
            contact_origins: Vec::new(),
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
            let x = (i % 8) as f32 - 3.5;
            let z = ((i / 8) % 8) as f32 - 3.5;
            let position = Vec3::new(
                x * 1.14 + (self.rand() - 0.5) * 0.04,
                top + 1.4 + (i / 64) as f32 * 1.14,
                z * 1.14 + (self.rand() - 0.5) * 0.04,
            );
            let rotation = Quat::from_euler(
                glam::EulerRot::XYZ,
                self.rand() * std::f32::consts::TAU,
                self.rand() * std::f32::consts::TAU,
                self.rand() * std::f32::consts::TAU,
            );
            let vein = (x * 0.6 + z * 0.4 + (i / 64) as f32 * 0.23).abs();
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
                    (d.normalize_or_zero() + Vec3::Y * 0.6) * (1. - distance / 3.) * 6.;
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
                                    self.pairs.push((i, j));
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
        self.broadphase();
        self.contacts.clear();
        self.contact_origins.clear();
        self.contact_origins
            .extend(self.stones.iter().map(|s| (s.position, s.rotation)));
        for &(i, j) in &self.pairs {
            let a = &self.stones[i];
            let b = &self.stones[j];
            if let Some(c) = query::contact(
                &a.isometry(),
                self.shape.as_ref(),
                &b.isometry(),
                self.shape.as_ref(),
                CONTACT_MARGIN,
            )
            .map_err(|_| anyhow::anyhow!("Unsupported stone contact"))?
            {
                let pa = Vec3::from(<[f32; 3]>::from(c.point1));
                let pb = Vec3::from(<[f32; 3]>::from(c.point2));
                self.contacts.push(Contact {
                    a: i,
                    b: j,
                    local_a: a.rotation.conjugate() * (pa - a.position),
                    local_b: b.rotation.conjugate() * (pb - b.position),
                    normal: -Vec3::from(<[f32; 3]>::from(*c.normal1)),
                });
            }
        }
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
        let dt = DT / self.substeps as f32;
        for _ in 0..self.substeps {
            for s in self.stones.iter_mut().filter(|s| s.alive) {
                s.previous_position = s.position;
                s.previous_rotation = s.rotation;
                s.velocity.y -= GRAVITY * dt;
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
                        let lambda = depth / (a.weight(pa, n) + b.weight(pb, n));
                        a.correct(pa, n * lambda);
                        b.correct(pb, -n * lambda);
                        let tangent = relative - n * relative.dot(n);
                        let length = tangent.length();
                        if length > 1e-7 {
                            let t = tangent / length;
                            let friction = (length / (a.weight(pa, t) + b.weight(pb, t)))
                                .min(self.friction * lambda);
                            a.correct(pa, -t * friction);
                            b.correct(pb, t * friction);
                        }
                    }
                }
                // Convex vertices against the floor and four containment planes.
                // Multiple floor contacts support the stone's actual flat faces.
                let planes = [
                    (Vec3::Y, 0.),
                    (Vec3::X, -HALF_WIDTH),
                    (-Vec3::X, -HALF_WIDTH),
                    (Vec3::Z, -HALF_WIDTH),
                    (-Vec3::Z, -HALF_WIDTH),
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
                            let lambda = depth / s.weight(p, n);
                            s.correct(p, n * lambda);
                            let tangent = relative - n * relative.dot(n);
                            let length = tangent.length();
                            if length > 1e-7 {
                                let t = tangent / length;
                                let friction =
                                    (length / s.weight(p, t)).min(self.friction * lambda);
                                s.correct(p, -t * friction);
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
                s.alive && (s.velocity.length() > 0.05 || s.angular_velocity.length() > 0.1)
            })
            .count();
        self.stats.simulated_seconds += f64::from(DT);
        self.stats.milliseconds = start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
}
