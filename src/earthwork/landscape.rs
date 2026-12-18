//! A fixed, editable site with rooted ground cover and a visual horizon.
//! Only the grid owns mass. The apron samples the surrounding planet once.
use super::*;
use crate::{planet, render::Vertex, render_earthwork::Chunk};
use glam::DVec3;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Landscape {
    pub planet: planet::Document,
    pub pose: planet::Pose,
    pub seed: u32,
    pub turf: String,
    pub soil: String,
    pub blade_height: [f32; 2],
    pub root_color: [f32; 3],
    pub tip_color: [f32; 3],
    pub tree_density: f32,
}

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}

const STEPS: usize = 96;
const RINGS: usize = 40;
impl Landscape {
    pub(super) fn validate(&self, doc: &Document, version: u32) -> Result<()> {
        self.planet.validate()?;
        self.planet.budget(4 * (STEPS + 1) * RINGS)?;
        self.pose.frame()?;
        let Some((a, b)) = doc.material(&self.turf).zip(doc.material(&self.soil)) else {
            return Err(invalid("Landscape needs both turf and bare soil"));
        };
        if version < 161
            || a == b
            || doc.materials[a].density != doc.materials[b].density
            || !self.blade_height.iter().all(|v| (0.03..=2.).contains(v))
            || self.blade_height[0] > self.blade_height[1]
            || !self
                .tip_color
                .iter()
                .chain(&self.root_color)
                .all(|v| (0. ..=1.).contains(v))
            || !(0. ..=1.).contains(&self.tree_density)
        {
            return Err(invalid(
                "Landscape requires scene161, distinct turf/soil of equal density, ordered blade heights 0.03..2 m, colors and density 0..1",
            ));
        }
        Ok(())
    }

    pub(super) fn grass(&self, g: &Grid, c: usize, tier: usize) -> Vec<Vertex> {
        let mut rng = Random(self.seed ^ (c as u32).wrapping_mul(0x9e3779b9));
        let (x0, x1, z0, z1) =
            chunk_range([g.nx as u32, g.nz as u32], c % g.chunks_x, c / g.chunks_x);
        let mut v = Vec::new();
        let [lo, hi] = self.blade_height;
        let sod = g.sod.unwrap().0 as u8;
        let count = (g.cell * g.cell * if tier == 0 { 64. } else { 10. })
            .round()
            .clamp(1., 32.) as usize;
        for k in z0..z1 {
            for i in x0..x1 {
                let (x, z) = g.centre(i, k);
                // Per-cell seed keeps adjacent tufts fixed when a bucket passes.
                rng.0 = self.seed ^ (g.index(i, k) as u32).wrapping_mul(0x85ebca6b);
                if g.top_material(x, z) != Some(sod) {
                    continue;
                }
                let patch = (x * 0.42 + z * 0.17).sin() * (z * 0.64 - x * 0.13).cos();
                let color = Vec3::from(self.tip_color) * (1.12 + patch * 0.30);
                for _ in 0..count {
                    let x = x + g.cell * (rng.next() - 0.5);
                    let z = z + g.cell * (rng.next() - 0.5);
                    let Some(y) = g.height_at(x, z) else { continue };
                    let root = Vec3::new(x, y - 0.045, z);
                    let h = (lo + (hi - lo) * rng.next()) * (0.82 + 0.15 * patch);
                    let (s, c) = (rng.next() * std::f32::consts::TAU).sin_cos();
                    let across = Vec3::new(c, 0., s) * if tier == 0 { 0.024 } else { 0.055 };
                    let tip = root + Vec3::new(s * 0.38, 1., -c * 0.38) * h;
                    let n = Vec3::new(s, 1.8, -c).normalize().to_array();
                    let tint = if rng.next() < 0.058 {
                        Vec3::new(0.49, 0.42, 0.18)
                    } else {
                        color * (0.75 + 0.5 * rng.next())
                    };
                    for (p, t, bend) in [
                        (root - across, self.root_color, 0.),
                        (root + across, self.root_color, 0.),
                        (tip, tint.to_array(), h),
                    ] {
                        let mut blade = vertex(p.to_array(), n, t);
                        blade.material_projection_weights = [-2., bend, 0.];
                        v.push(blade);
                    }
                }
            }
        }
        v
    }

    pub(super) fn backdrop(&self, g: &Grid, site: usize) -> (Chunk, Vec<Vec3>) {
        let mut roots = Vec::new();
        let frame = self.pose.frame().unwrap();
        let up = DVec3::from(frame.up);
        let right = DVec3::from(frame.right);
        let forward = DVec3::from(frame.forward);
        let sampler = planet::Sampler::new(&self.planet).unwrap();
        let radius = self.planet.radius();
        let datum = sampler.height(up);
        let mut rng = Random(self.seed);
        let mut vertices = Vec::new();
        let half = Vec2::new((g.nx - 1) as f32, (g.nz - 1) as f32) * (0.5 * g.cell);
        let centre = Vec2::new(g.origin.x, g.origin.z) + half + Vec2::splat(0.5 * g.cell);
        let base = g.height_at(centre.x, centre.y).unwrap_or(0.);
        let mut triangle = |a: Vec3, b: Vec3, c: Vec3, color: Vec3| {
            let mut n = (b - a).cross(c - a).normalize_or_zero();
            if n.y < 0. {
                n = -n;
            }
            for p in [a, b, c] {
                vertices.push(vertex(p.to_array(), n.to_array(), color.to_array()));
            }
        };
        for side in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
            let mut last = Vec::new();
            for ring in 0..=RINGS {
                let distance = 5. * (1.21f32.powi(ring as i32) - 1.);
                let mut row = Vec::new();
                for j in 0..=STEPS {
                    let ray = side + side.perp() * (2. * j as f32 / STEPS as f32 - 1.);
                    let edge = centre + half * ray;
                    let p = edge + distance * ray;
                    let bank = g.height_at(edge.x, edge.y).unwrap_or(base);
                    let h = if ring == 0 {
                        bank - 0.18
                    } else {
                        let d = (up * radius + right * (p.x - centre.x) as f64
                            - forward * (p.y - centre.y) as f64)
                            .normalize();
                        let relief =
                            ((radius + sampler.height(d)) * d.dot(up) - radius - datum) as f32;
                        let folds = (p.x * 0.024 + p.y * 0.011).sin() * (p.y * 0.027).cos();
                        let foothills = (distance * 0.26).min(92.)
                            * (1. + folds * 0.52)
                            * (-distance / 880.).exp();
                        bank + (base + relief - bank) * (distance / 95.).min(1.) + foothills
                    };
                    let a = Vec3::new(p.x, h, p.y);
                    row.push(a);
                    if ring == 0 || j == 0 {
                        continue;
                    }
                    let b: Vec3 = last[j];
                    let c = last[j - 1];
                    let d = row[j - 1];
                    let tint = Vec3::new(0.105, 0.157, 0.056)
                        .lerp(Vec3::new(0.14, 0.17, 0.18), (distance / 500.).min(1.));
                    triangle(a, d, c, tint);
                    triangle(a, c, b, tint);
                    if distance > 3. && distance < 310. && rng.next() < self.tree_density {
                        let foot = a.lerp(c, rng.next()) - Vec3::Y;
                        roots.push(foot + Vec3::Y);
                        let height = 8. + rng.next() * 18.;
                        let width = height * (0.09 + 0.06 * rng.next());
                        let axis = Vec3::new(-ray.y, 0., ray.x).normalize();
                        let color = Vec3::new(0.027, 0.077, 0.042) * (0.5 + rng.next());
                        for t in 0..6 {
                            let u = t as f32 / 6.;
                            let root = foot + Vec3::Y * (u * 0.78 * height);
                            let span = axis * width * (1. - u * 0.87);
                            triangle(
                                root - span,
                                root + span,
                                root + Vec3::Y * height * (0.4 - u * 0.09),
                                color * (0.65 + u * 0.65),
                            );
                        }
                    }
                }
                last = row;
            }
        }
        let chunk = Chunk {
            key: (1 << 60) | site as u64,
            level: 0,
            centre: g.origin,
            revision: drawn::next_revision(),
            vertices: std::sync::Arc::new(vertices),
        };
        (chunk, roots)
    }
}
