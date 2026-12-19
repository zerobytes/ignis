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
}

struct Tree {
    blocking_radius_m: f32,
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
        if !profile.solid_wood {
            self.trees.remove(&asset);
            return Ok(());
        }
        let mut spans = vec![];
        let mut bounds = vec![];
        for pose in botany::bake::history_poses(recipe)? {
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
            for (i, pair) in pose.samples.windows(2).enumerate() {
                let a = pair[0].p.as_vec3();
                let b = pair[1].p.as_vec3();
                let radius = radius(i).max(radius(i + 1));
                if radius <= 0. || a == b {
                    continue;
                }
                let r = Vec3::splat(radius);
                bounds.push(Aabb::new(
                    (a.min(b) - r).to_array().into(),
                    (a.max(b) + r).to_array().into(),
                ));
                self.reach = self.reach.max(a.length().max(b.length()) + radius);
                spans.push(Span { a, b, radius });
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
                    blocking_radius_m: profile.blocking_radius_m,
                },
            );
        }
        Ok(())
    }

    pub fn nearby(
        &self,
        instances: &[meshes::Instance],
        center: Vec3,
        extent: Vec3,
    ) -> Vec<(Isometry<f32>, SharedShape)> {
        let mut shapes = vec![];
        if self.trees.is_empty() {
            return shapes;
        }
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
            let point = |p: Vec3| (pos + q * (p * scale)).to_array().into();
            for id in tree.index.intersect_aabb(&query) {
                let span = &tree.spans[id as usize];
                if span.radius * scale < tree.blocking_radius_m {
                    continue;
                }
                shapes.push((
                    Isometry::identity(),
                    SharedShape::capsule(point(span.a), point(span.b), span.radius * scale),
                ));
            }
        }
        shapes
    }
}
