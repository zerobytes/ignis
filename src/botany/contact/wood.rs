//! Collision proxies follow the same grown axes as the wood mesh. Store one
//! index per botanical template, independent of the number of placements.
use crate::{botany, contact_force::Shape, meshes, model::Result};
use glam::{Quat, Vec3};
use rapier3d::{
    parry::partitioning::{Bvh, BvhBuildStrategy},
    prelude::*,
};
use std::{collections::HashMap, sync::Arc};
mod beam;
use beam::Axis;
pub use beam::{Motion, Palette, ROW, ROWS};

struct Span {
    a: Vec3,
    b: Vec3,
    radius: f32,
    compliance: f32,
    joint: usize,
    axis: usize,
    start: f32,
    length: f32,
    inverse_ei: f32,
}

pub(crate) struct Tree {
    axes: Vec<Axis>,
    joints: usize,
    width: f32,
    profile: super::Response,
    spans: Vec<Span>,
    index: Bvh,
}

#[derive(Default)]
pub struct Forest {
    trees: HashMap<String, Arc<Tree>>,
    reach: f32,
}

impl Forest {
    pub(crate) fn rig(&self, asset: &str) -> Option<Arc<Tree>> {
        self.trees.get(asset).cloned()
    }
    pub fn insert(&mut self, asset: String, recipe: &botany::Recipe) -> Result<()> {
        let profile = recipe.settings.contact;
        profile.validate()?;
        if !profile.solid_wood && profile.wood_flex == 0. {
            self.trees.remove(&asset);
            return Ok(());
        }
        let mut spans = vec![];
        let mut bounds = vec![];
        let mut axes = vec![];
        let mut joints = 0;
        let mut width = 0f32;
        let poses = botany::bake::history_poses(recipe)?;
        // Flexibility at an insertion moves the child even if its own lever
        // is short. Retain the parent values only during template generation.
        let mut ids = vec![None; poses.len()];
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
            let first = spans.len();
            let mut arc = 0.;
            let parent = pose.parent.and_then(|p| ids[p]);
            let base = pose.samples[0].p.as_vec3();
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
                    axis: axes.len(),
                    joint: joints,
                    length: length as f32,
                    start: arc,
                    inverse_ei: (1. / ei.max(1e-20)) as f32,
                });
                width = width.max(a.x.hypot(a.z)).max(b.x.hypot(b.z));
                arc += length as f32;
                joints += 1;
            }
            if spans.len() > first {
                ids[index] = Some(axes.len());
                axes.push(Axis {
                    parent,
                    insertion: pose.insertion as f32,
                    base,
                    length: arc,
                    spans: first..spans.len(),
                    mass: (beam.mass * 0.236) as f32,
                    compliance: beam.compliance as f32,
                });
                joints += 1;
            }
        }
        if spans.is_empty() {
            self.trees.remove(&asset);
        } else {
            let index = Bvh::from_leaves(BvhBuildStrategy::Binned, &bounds);
            self.trees.insert(
                asset,
                Arc::new(Tree {
                    spans,
                    axes,
                    joints,
                    width,
                    index,
                    profile,
                }),
            );
        }
        Ok(())
    }

    pub fn nearby(
        &self,
        instances: &[meshes::Instance],
        body: Body,
        motion: &mut Motion,
        wind: impl Fn(Vec3) -> Vec3,
    ) -> Vec<(Isometry<f32>, SharedShape)> {
        motion.begin();
        let mut shapes = Vec::new();
        let reach = body.half.length() + body.margin + 4.;
        let mut candidates = Vec::new();
        for instance in instances {
            let pos = Vec3::from(instance.position);
            let distance = pos.distance_squared(body.center);
            if distance > (self.reach * instance.scale + reach).powi(2) {
                continue;
            }
            if let Some(tree) = self.trees.get(&instance.asset) {
                let edge = pos.x.hypot(pos.z) - tree.width * instance.scale;
                if edge <= reach {
                    candidates.push((edge, instance, tree));
                }
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (edge, instance, tree) in candidates {
            let pos = Vec3::from(instance.position);
            let scale = instance.scale;
            let q = Quat::from_array(instance.rotation).normalize();
            let inverse = q.conjugate();
            let local = inverse * (body.center - pos) / scale;
            let extent = body.half + Vec3::splat(body.margin.max(0.15));
            let half = (inverse.mul_vec3(Vec3::X).abs() * extent.x
                + inverse.mul_vec3(Vec3::Y).abs() * extent.y
                + inverse.mul_vec3(Vec3::Z).abs() * extent.z)
                / scale;
            let query = Aabb::from_half_extents(local.to_array().into(), half.to_array().into());
            let point = |p: Vec3| pos + q * (p * scale);
            let mut nearby: Vec<u32> = tree.index.intersect_aabb(&query).collect();
            let blend = ((4. - edge) / 3.).clamp(0., 1.);
            let pose = if body.flexible && blend > 0. && motion.fits(tree.joints) {
                let air = inverse * wind(pos);
                motion.solve(tree, instance, &body, air, blend, &mut nearby)
            } else {
                None
            };
            if !body.solid || !tree.profile.solid_wood {
                continue;
            }
            for id in nearby {
                let span = &tree.spans[id as usize];
                let radius = span.radius * scale;
                if radius < tree.profile.blocking_radius_m {
                    continue;
                }
                let (a, b) = pose.map_or((span.a, span.b), |base| {
                    let j = base + span.joint;
                    (motion.at(j, span.a), motion.at(j + 1, span.b))
                });
                // The controller's box encloses empty space between limbs.
                // Only release that space when the shaft is flexible
                // and clears every part of the articulated body.
                let a = point(a);
                let b = point(b);
                if pose.is_some()
                    && span.compliance * body.strength * tree.profile.wood_flex * PUSH_NEWTONS
                        / scale
                        > radius + 0.04
                    && body.clear(a, b, radius)
                {
                    motion.yielding += 1;
                    continue;
                }
                shapes.push((
                    Isometry::identity(),
                    SharedShape::capsule(a.to_array().into(), b.to_array().into(), radius),
                ));
            }
        }
        motion.end();
        shapes
    }
}

impl Tree {
    // Shoots sharing the same primary branch can support a continuous
    // deposit. Never join overlapping tiers just because their XZ agrees.
    pub(crate) fn bough(&self, code: u32) -> Option<usize> {
        let joint = (code & 0xfffff).checked_sub(1)? as usize;
        let span = self.spans.binary_search_by_key(&joint, |s| s.joint).ok()?;
        let mut axis = self.spans[span].axis;
        while let Some(parent) = self.axes[axis].parent {
            if self.axes[parent].parent.is_none() {
                return Some(axis);
            }
            axis = parent;
        }
        None
    }

    // Keep neighbouring columns on the same axis as it bends. Binding
    // each one to its nearest twig would tear the sheet in gusts.
    pub(crate) fn bind_bough(&self, axis: usize, point: Vec3) -> u32 {
        let mut best = f32::INFINITY;
        let mut code = 0;
        for s in &self.spans[self.axes[axis].spans.clone()] {
            let ab = s.b - s.a;
            let t = ((point - s.a).dot(ab) / ab.length_squared().max(1e-16)).clamp(0., 1.);
            let d = point.distance_squared(s.a + ab * t);
            if d < best {
                best = d;
                code = (s.joint as u32 + 1) | (((t * 4095.).round() as u32) << 20);
            }
        }
        code
    }

    pub(crate) fn valid_snow_joint(&self, code: u32) -> bool {
        let joint = (code & 0xfffff) as usize;
        joint > 0 && joint < self.joints
    }

    // Bind a generated vertex or a whole shoot to a segment once, in template
    // space. The packed address is independent of runtime contacts and LOD.
    pub(crate) fn bind(&self, p: Vec3) -> u32 {
        let mut best = f32::INFINITY;
        let mut binding = 0;
        for range in [0.015, 0.1, 0.5, 2.] {
            let query = Aabb::from_half_extents(p.to_array().into(), [range; 3].into());
            for id in self.index.intersect_aabb(&query) {
                let span = &self.spans[id as usize];
                let ab = span.b - span.a;
                let t = ((p - span.a).dot(ab) / ab.length_squared().max(1e-16)).clamp(0., 1.);
                let d = p.distance(span.a + t * ab) - span.radius;
                if d < best {
                    best = d;
                    binding = (span.joint as u32 + 1) | (((t * 4095.).round() as u32) << 20);
                }
            }
            if best < range {
                break;
            }
        }
        binding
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
    pub shapes: Vec<Shape>,
    pub half: Vec3,
    pub margin: f32,
    pub velocity: Vec3,
    pub strength: f32,
    pub solid: bool,
    pub flexible: bool,
}
// Closest material point on the shaft and its distance vector from
// the contacted part. Parry handles parallel and zero-length capsules.
fn separation(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> (f32, Vec3) {
    use rapier3d::parry::query::details::closest_points_segment_segment_with_locations_nD;
    let p = |v: Vec3| Point::from(v.to_array());
    let (u, v) = closest_points_segment_segment_with_locations_nD((&p(a), &p(b)), (&p(c), &p(d)));
    let t = u.barycentric_coordinates()[1];
    (t, a.lerp(b, t) - c.lerp(d, v.barycentric_coordinates()[1]))
}

impl Body {
    fn clear(&self, a: Vec3, b: Vec3, r: f32) -> bool {
        let center = self.center + self.velocity * crate::model::FIXED_DT;
        self.shapes.iter().all(|part| match *part {
            Shape::Box { .. } => false,
            Shape::Capsule { a: c, b: d, radius } => {
                separation(a, b, center + c, center + d).1.length_squared()
                    > (r + radius + 0.005).powi(2)
            }
        })
    }

    fn load(&self, a: Vec3, b: Vec3, r: f32) -> (f32, Vec3) {
        let forward = self.velocity.normalize_or_zero();
        let center = self.center + self.velocity * crate::model::FIXED_DT;
        let axis = (b - a).normalize_or_zero();
        let transverse = |v: Vec3| v - axis * axis.dot(v);

        let mut best = (0., Vec3::ZERO);
        let mut press = |t: f32, delta: Vec3, reach: f32, skin: f32| {
            let gap = delta.length() - reach;
            if gap >= skin {
                return;
            }
            let lateral = transverse(delta);
            let mut normal = if lateral.length_squared() > 1e-8 {
                lateral.normalize()
            } else {
                Vec3::ZERO
            };
            if normal == Vec3::ZERO {
                normal = if transverse(forward).length_squared() > 0.01 {
                    transverse(forward).normalize()
                } else if axis.y.abs() < 0.95 {
                    axis.cross(Vec3::Y).normalize()
                } else {
                    axis.any_orthonormal_vector()
                };
            }
            let push = normal * (skin - gap);
            if push.length_squared() > best.1.length_squared() {
                best = (t, push);
            }
        };
        // Never load both a proxy box and the articulated silhouette.
        // Stiff wood can stop the controller before the skin reaches it.
        if self.shapes.iter().any(|p| matches!(p, Shape::Box { .. })) {
            let up = Vec3::Y * self.half.y;
            let (t, delta) = separation(a, b, center - up, center + up);
            let n = delta.normalize_or_zero();
            let support = n.x.abs() * self.half.x + n.z.abs() * self.half.z;
            if ((a.lerp(b, t) - center).abs() - self.half).max_element() < r + 0.04 {
                press(t, delta, support + r, 0.04);
            }
        }
        for part in &self.shapes {
            if let Shape::Capsule { a: c, b: d, radius } = *part {
                let (t, delta) = separation(a, b, center + c, center + d);
                press(t, delta, r + radius, 0.035);
            }
        }
        best
    }
}
