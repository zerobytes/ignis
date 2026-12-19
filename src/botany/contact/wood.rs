//! Collision proxies follow the same grown axes as the wood mesh. Store one
//! index per botanical template, independent of the number of placements.
use crate::{botany, meshes, model::Result};
use glam::{Quat, Vec3};
use rapier3d::{
    parry::partitioning::{Bvh, BvhBuildStrategy},
    prelude::*,
};
use std::collections::HashMap;

struct Span {
    a: Vec3,
    b: Vec3,
    radius: f32,
    compliance: f32,
    mass: f32,
}

struct Tree {
    profile: super::Response,
    spans: Vec<Span>,
    index: Bvh,
}

#[derive(Default)]
pub struct Forest {
    trees: HashMap<String, Tree>,
    reach: f32,
}

impl Forest {
    pub fn insert(&mut self, asset: String, recipe: &botany::Recipe) -> Result<()> {
        let profile = recipe.settings.contact;
        profile.validate()?;
        if !profile.solid_wood && profile.wood_flex == 0. {
            self.trees.remove(&asset);
            return Ok(());
        }
        let mut spans = vec![];
        let mut bounds = vec![];
        let poses = botany::bake::history_poses(recipe)?;
        // Flexibility at an insertion moves the child even if its own lever
        // is short. Retain the parent values only during template generation.
        let mut supports: Vec<Vec<f64>> = vec![vec![]; poses.len()];
        for (index, pose) in poses.iter().enumerate() {
            if !matches!(
                recipe.source.organs[pose.source].shape,
                botany::Shape::Axis { .. }
            ) {
                continue;
            }
            let radius = |i: usize| {
                let u = i as f64 / (pose.samples.len() - 1) as f64;
                let (x, y) = pose.radius_at(&recipe.source, u);
                x.max(y) as f32
            };
            let organ = &recipe.source.organs[pose.source];
            let inherited = pose
                .parent
                .and_then(|parent| {
                    let samples = &supports[parent];
                    let x = pose.insertion * samples.len().saturating_sub(1) as f64;
                    let i = x as usize;
                    samples
                        .get(i)
                        .map(|v| v + (samples.get(i + 1).unwrap_or(v) - v) * x.fract())
                })
                .unwrap_or_default();
            let support = &mut supports[index];
            support.push(inherited);
            let mut beam = Beam::default();
            for (i, pair) in pose.samples.windows(2).enumerate() {
                let a = pair[0].p.as_vec3();
                let b = pair[1].p.as_vec3();
                let (start, end) = (radius(i), radius(i + 1));
                let radius = start.max(end);
                let length = pair[0].p.distance(pair[1].p);
                let r = (0.5 * (start + end) as f64).max(1e-6);
                let area = std::f64::consts::PI * r * r;
                let ei = organ.young * pose.stiffness * area * r * r / 4.;
                beam.extend(length, ei, organ.density * area);
                support.push(inherited + beam.compliance);
                if radius <= 0. || a == b {
                    continue;
                }
                let r = Vec3::splat(radius);
                bounds.push(Aabb::new(
                    (a.min(b) - r).to_array().into(),
                    (a.max(b) + r).to_array().into(),
                ));
                self.reach = self.reach.max(a.length().max(b.length()) + radius);
                spans.push(Span {
                    a,
                    b,
                    radius,
                    compliance: (inherited + beam.compliance).min(1e8) as f32,
                    mass: (0.236 * beam.mass) as f32,
                });
            }
        }
        if spans.is_empty() {
            self.trees.remove(&asset);
        } else {
            let index = Bvh::from_leaves(BvhBuildStrategy::Binned, &bounds);
            self.trees.insert(
                asset,
                Tree {
                    spans,
                    index,
                    profile,
                },
            );
        }
        Ok(())
    }

    pub fn nearby(
        &self,
        instances: &[meshes::Instance],
        body: Body,
        motion: &mut Motion,
    ) -> Vec<(Isometry<f32>, SharedShape)> {
        let mut shapes = vec![];
        if self.trees.is_empty() {
            return shapes;
        }
        let center = body.center;
        let extent = body.half + Vec3::splat(body.margin.max(0.15));
        let reach = extent.length();
        for instance in instances {
            let pos = Vec3::from(instance.position);
            let scale = instance.scale;
            if pos.distance_squared(center) > (self.reach * scale + reach).powi(2) {
                continue;
            }
            let Some(tree) = self.trees.get(&instance.asset) else {
                continue;
            };
            // Transform the swept player bounds into template coordinates.
            let q = Quat::from_array(instance.rotation).normalize();
            let inverse = q.conjugate();
            let local = inverse * (center - pos) / scale;
            let half = (inverse.mul_vec3(Vec3::X).abs() * extent.x
                + inverse.mul_vec3(Vec3::Y).abs() * extent.y
                + inverse.mul_vec3(Vec3::Z).abs() * extent.z)
                / scale;
            let query = Aabb::from_half_extents(local.to_array().into(), half.to_array().into());
            let point = |p: Vec3| pos + q * (p * scale);
            for id in tree.index.intersect_aabb(&query) {
                let span = &tree.spans[id as usize];
                let radius = span.radius * scale;
                let a = point(span.a);
                let b = point(span.b);
                let mut blocks = body.solid
                    && tree.profile.solid_wood
                    && radius >= tree.profile.blocking_radius_m;
                let mut offset = Vec3::ZERO;
                let flex = tree.profile.wood_flex * body.strength;
                if flex > 0. {
                    // Under uniform scaling L³/I scales as 1/s and mass as s³.
                    let compliance = span.compliance * tree.profile.wood_flex / scale;
                    let capacity = (body.strength * PUSH_NEWTONS * compliance).min(0.65);
                    let clearance = body.half.x.max(body.half.z) + radius;
                    blocks &= capacity < clearance;
                    if capacity > 0.0001 {
                        let mass = span.mass * scale.powi(3);
                        let rate = (1. / (compliance * mass).max(1e-6)).sqrt();
                        let (p, load) = body.load(a, b, radius, capacity);
                        if load != Vec3::ZERO {
                            offset = motion.press(
                                &instance.id,
                                id,
                                pos,
                                p,
                                load,
                                rate,
                                tree.profile.recovery,
                            );
                        } else if let Some(spring) = motion
                            .springs
                            .get(&instance.id)
                            .and_then(|spans| spans.get(&id))
                        {
                            offset = spring.displacement;
                        }
                    }
                }
                if blocks {
                    shapes.push((
                        Isometry::identity(),
                        SharedShape::capsule(
                            (a + offset).to_array().into(),
                            (b + offset).to_array().into(),
                            radius,
                        ),
                    ));
                } else if body.solid
                    && tree.profile.solid_wood
                    && radius >= tree.profile.blocking_radius_m
                {
                    motion.yielding += 1;
                }
            }
        }
        shapes
    }
}

// Integrate (L-x)^2/EI over piecewise cylindrical sections. Advancing the
// load point by d also increases the moment arm of every preceding section.
#[derive(Default)]
struct Beam {
    angle: f64,
    slope: f64,
    compliance: f64,
    mass: f64,
}
impl Beam {
    fn extend(&mut self, d: f64, ei: f64, linear_mass: f64) {
        let inverse = d / ei.max(1e-20);
        self.compliance += d * (2. * self.slope + d * (self.angle + inverse / 3.));
        self.slope += d * (self.angle + inverse / 2.);
        self.angle += inverse;
        self.mass += d * linear_mass;
    }
}

const PUSH_NEWTONS: f32 = 180.;
pub struct Body {
    pub center: Vec3,
    pub half: Vec3,
    pub margin: f32,
    pub velocity: Vec3,
    pub strength: f32,
    pub solid: bool,
}
impl Body {
    fn load(&self, a: Vec3, b: Vec3, r: f32, capacity: f32) -> (Vec3, Vec3) {
        let forward = self.velocity.normalize_or_zero();
        let target = self.center + forward * 0.06;
        let axis = b - a;
        // Closest pair on the beam and the upright controller's spine.
        let horizontal = axis * Vec3::new(1., 0., 1.);
        let t = (target - a).dot(horizontal) / horizontal.length_squared().max(1e-10);
        let y = (a + axis * t.clamp(0., 1.))
            .y
            .clamp(target.y - self.half.y, target.y + self.half.y);
        let spine = Vec3::new(target.x, y, target.z);
        let u = ((spine - a).dot(axis) / axis.length_squared().max(1e-10)).clamp(0., 1.);
        let p = a + axis * u;
        let relative = p - target;
        let gap = (relative.abs() - self.half).max_element() - r;
        let weight = (1. - gap / 0.085).clamp(0., 1.);
        let normal = (relative * Vec3::new(1., 0., 1.)).normalize_or_zero();
        let pressing = forward.dot(normal).max(0.);
        let direction = (normal + forward * pressing).normalize_or_zero();
        let deflection = (0.12 - gap + pressing * 0.18).min(capacity).max(0.);
        (p, direction * (weight * deflection))
    }
}

#[derive(Default)]
struct Spring {
    root: Vec3,
    point: Vec3,
    displacement: Vec3,
    velocity: Vec3,
    rate: f32,
    loaded: bool,
}
impl Spring {
    // Exact critically damped step, stable even for very stiff shafts.
    fn advance(&mut self, target: Vec3) {
        let dt = crate::model::FIXED_DT;
        let delta = self.displacement - target;
        let slope = self.velocity + delta * self.rate;
        let decay = (-self.rate * dt).exp();
        self.displacement = target + (delta + slope * dt) * decay;
        self.velocity = (self.velocity - slope * (self.rate * dt)) * decay;
    }
}

#[derive(Default)]
pub struct Motion {
    springs: HashMap<String, HashMap<u32, Spring>>,
    pub yielding: usize,
    pub loaded: usize,
    pub peak: f32,
}
impl Motion {
    fn press(
        &mut self,
        instance: &str,
        id: u32,
        root: Vec3,
        point: Vec3,
        load: Vec3,
        rate: f32,
        recovery: f32,
    ) -> Vec3 {
        if !self.springs.contains_key(instance) {
            self.springs.insert(instance.to_owned(), HashMap::new());
        }
        let spring = self
            .springs
            .get_mut(instance)
            .unwrap()
            .entry(id)
            .or_default();
        spring.point = point;
        spring.root = root;
        spring.rate = (rate * (0.5 + recovery)).clamp(6., 90.);
        spring.loaded = true;
        spring.advance(load);
        spring.displacement
    }
    pub fn step(&mut self, rotation: Quat, translation: Vec3) {
        self.loaded = 0;
        self.peak = 0.;
        self.springs.retain(|_, spans| {
            spans.retain(|_, s| {
                if s.loaded {
                    self.loaded += 1;
                    s.loaded = false;
                } else {
                    s.advance(Vec3::ZERO);
                }
                s.point = rotation * s.point + translation;
                s.root = rotation * s.root + translation;
                s.velocity = rotation * s.velocity;
                s.displacement = rotation * s.displacement;
                let distance = s.displacement.length();
                self.peak = self.peak.max(distance);
                s.point.length_squared() < 12.
                    && (distance > 0.0001 || s.velocity.length_squared() > 1e-5)
            });
            !spans.is_empty()
        });
    }
    pub(crate) fn influences(&self) -> [[f32; 4]; 24] {
        let mut result = [[0.; 4]; 24];
        let mut points: Vec<_> = self.springs.values().flat_map(|m| m.values()).collect();
        points.sort_unstable_by(|a, b| {
            b.displacement
                .length_squared()
                .total_cmp(&a.displacement.length_squared())
                .then_with(|| {
                    a.point
                        .to_array()
                        .partial_cmp(&b.point.to_array())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let mut count = 0;
        for s in points {
            if result[..count].chunks_exact(3).any(|p| {
                Vec3::from_slice(&p[0]).distance_squared(s.point) < 0.025
                    && Vec3::from_slice(&p[2]).distance_squared(s.root) < 0.001
            }) {
                continue;
            }
            result[count] = s.point.extend(1.).to_array();
            result[count + 1] = s.displacement.extend(0.).to_array();
            result[count + 2] = s.root.extend(0.).to_array();
            count += 3;
            if count == result.len() {
                break;
            }
        }
        result
    }
}
