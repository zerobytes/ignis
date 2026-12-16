//! Local surface nets. Sample only occupied tiles with a one-cell halo.
//! Tiles own edges, so an edge crossing emits one quad even on a boundary.
use super::{Document, l};
use crate::render_earthwork::{Chunk, WATER};
use glam::{IVec3, Vec3};
use std::{collections::BTreeMap, sync::Arc};

const TILE: i32 = 10;
const N: usize = TILE as usize + 2;
const SIZE: usize = N * N * N;
const STRIDE: [usize; 3] = [1, N, N * N];
const ISO: f32 = 0.49;

#[derive(Default)]
struct Geometry {
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
}

struct Sample {
    centre: Vec3,
    axis: Vec3,
    stretch: f32,
    radius: f32,
    seed: f32,
}

pub(super) fn append(
    out: &mut Vec<Chunk>,
    doc: &Document,
    g: &l::Grains,
    r: f32,
    spray: &[super::Drop],
) {
    let mut groups = BTreeMap::<u16, Vec<usize>>::new();
    for (i, &k) in g.kind.iter().enumerate() {
        groups.entry(k).or_default().push(i);
    }
    if !spray.is_empty() {
        groups.entry(l::WATER).or_default();
    }
    for (kind, ids) in groups {
        let water = kind == l::WATER;
        let wet = ids.iter().map(|&i| g.moisture[i]).sum::<f32>() / ids.len().max(1) as f32;
        let color = if water {
            doc.water
                .as_ref()
                .map_or([0.12, 0.3, 0.45], |w| w.shallow_color)
        } else {
            doc.materials[kind as usize]
                .color
                .map(|c| c * (1. - 0.45 * wet))
        };
        let step = if g.len() > 1500 { r } else { 0.68 * r };
        let origin = ids.first().map_or_else(|| spray[0].p, |&i| g.x[i]);
        let mut geo = Geometry::default();
        let mut tiles = BTreeMap::<[i32; 3], Vec<usize>>::new();
        let mut samples = Vec::with_capacity(ids.len());
        let support = 2.55 * r / step;
        for &i in &ids {
            let centre = (g.x[i] - origin + g.entry.get(i).copied().unwrap_or_default()) / step;
            let free = g.flags[i] & (l::HELD | l::TOUCHED_GROUND) == 0;
            let stretch = if free {
                1. + (g.v[i].length() * 0.11).min(if water { 0.85 } else { 0.25 })
            } else {
                1.
            };
            let axis = g.v[i].normalize_or_zero();
            let seed = (i as f32 * 2.39996).sin();
            // Dry sand loses its bridges during a fall. Damp, cohesive
            // clods keep a broader common surface until they pull apart.
            let shrink = if free && !water {
                let bond = doc.materials[kind as usize].cohesion.unwrap_or(0.);
                let speed = (-g.v[i].y - 0.5).clamp(0., 4.);
                0.085 * speed * (1. - g.moisture[i]) / (1. + 0.25 * bond)
            } else {
                0.
            };
            let sample = Sample {
                centre,
                axis,
                stretch,
                radius: support * (1. - shrink),
                seed,
            };
            let bound = 1. + support * stretch;
            let min = ((centre - bound) / TILE as f32).floor().as_ivec3();
            let max = ((centre + bound) / TILE as f32).floor().as_ivec3();
            // Avoid an unlimited field for widely scattered debris.
            if tiles.len() >= 192
                && (min.z..=max.z).any(|z| {
                    (min.y..=max.y)
                        .any(|y| (min.x..=max.x).any(|x| !tiles.contains_key(&[x, y, z])))
                })
            {
                fragment(&mut geo, centre, r / step, seed);
                continue;
            }
            for z in min.z..=max.z {
                for y in min.y..=max.y {
                    for x in min.x..=max.x {
                        tiles.entry([x, y, z]).or_default().push(samples.len());
                    }
                }
            }
            samples.push(sample);
            if free && !water && g.v[i].y < -1. && i % 3 == 0 {
                // Fines shed from a falling clod are cosmetic and follow it.
                let offset = Vec3::new(seed, 1., (i as f32).cos());
                fragment(
                    &mut geo,
                    centre + offset * 1.55 * r / step,
                    0.26 * r / step,
                    seed,
                );
            }
        }
        for (tile, indices) in tiles {
            let base = IVec3::from(tile).as_vec3() * TILE as f32 - 1.;
            let mut field = [-ISO; SIZE];
            for i in indices {
                splat(&mut field, base, &samples[i], water);
            }
            mesh(&mut geo, &field, base);
        }
        if water {
            for drop in spray {
                fragment(
                    &mut geo,
                    (drop.p - origin) / step,
                    (0.32 - 0.4 * drop.age) * r / step,
                    0.,
                );
            }
        }
        if geo.triangles.is_empty() {
            continue;
        }
        // Use the terrain GPU streams directly. The load may change every
        // frame but this leaves the scene asset list and static chunks alone.
        let mut vertices = Vec::with_capacity(geo.triangles.len() * 3);
        let weights = if water {
            let alpha = doc.water.as_ref().map_or(0.6, |w| {
                w.opacity + (1. - w.opacity) * (1. - (-2. * r / w.clarity_m).exp())
            });
            // The closed surface generally contributes a front and back
            // intersection to the transparency pass.
            [1. - (1. - alpha).sqrt(), 0., 0.]
        } else {
            doc.materials[kind as usize].surface.packed()
        };
        let face = |tri: [u32; 3]| {
            let [a, b, c] = tri.map(|i| Vec3::from(geo.positions[i as usize]));
            (b - a).cross(c - a)
        };
        let mut normals = Vec::new();
        if water {
            normals.resize(geo.positions.len(), Vec3::ZERO);
            for &tri in &geo.triangles {
                let n = face(tri);
                for i in tri {
                    normals[i as usize] += n;
                }
            }
        }
        for &tri in &geo.triangles {
            let Some(n) = face(tri).try_normalize() else {
                continue;
            };
            for i in tri {
                let normal = if water {
                    normals[i as usize].normalize_or(n)
                } else {
                    n
                };
                let local = Vec3::from(geo.positions[i as usize]) * step;
                vertices.push(crate::render::Vertex {
                    position: (origin + local).to_array(),
                    normal: normal.to_array(),
                    color,
                    rest_position: local.to_array(),
                    material: 0,
                    material_projection_weights: weights,
                });
            }
        }
        // Reserve bit 62 for dynamic loads, disjoint from (site, chunk).
        let key = (1u64 << 62) | u64::from(kind) | if water { WATER } else { 0 };
        if !vertices.is_empty() {
            out.push(Chunk {
                key,
                revision: crate::earthwork::drawn::next_revision(),
                level: 0,
                centre: origin,
                vertices: Arc::new(vertices),
            });
        }
    }
}

fn splat(field: &mut [f32; SIZE], base: Vec3, s: &Sample, water: bool) {
    let support = s.radius;
    let centre = s.centre - base;
    let size = support * s.stretch;
    let lo = (centre - size).ceil().max(Vec3::ZERO).as_uvec3();
    let hi = (centre + size)
        .floor()
        .min(Vec3::splat(N as f32 - 1.))
        .as_uvec3();
    for z in lo.z..=hi.z {
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let v = Vec3::new(x as f32, y as f32, z as f32) - centre;
                let along = s.axis * v.dot(s.axis);
                let d = (v - along) * s.stretch.sqrt() + along / s.stretch;
                let mut w = 1. - d.length_squared() / (support * support);
                if w <= 0. {
                    continue;
                }
                if !water {
                    // Grain-local lobes move with the clod, not with the camera.
                    w *= 1.
                        + 0.12
                            * (d.x * 1.8 + d.z * 0.7 + s.seed * 4.).sin()
                            * (d.y * 2.2 - d.z).cos();
                }
                field[x as usize + N * (y as usize + N * z as usize)] += w * w * w;
            }
        }
    }
}

fn mesh(geo: &mut Geometry, f: &[f32; SIZE], base: Vec3) {
    let mut ids = [u32::MAX; SIZE];
    for z in 0..N - 1 {
        for y in 0..N - 1 {
            for x in 0..N - 1 {
                let i = x + N * (y + N * z);
                let offsets = [0, 1, N, N + 1, N * N, N * N + 1, N * N + N, N * N + N + 1];
                let inside = f[i] > 0.;
                if offsets.iter().all(|o| (f[i + o] > 0.) == inside) {
                    continue;
                }
                let mut p = Vec3::ZERO;
                let mut n = 0.;
                for (a, &stride) in STRIDE.iter().enumerate() {
                    for (b, &off) in offsets.iter().enumerate() {
                        if b & (1 << a) != 0 {
                            continue;
                        }
                        let (u, v) = (f[i + off], f[i + off + stride]);
                        if (u > 0.) == (v > 0.) {
                            continue;
                        }
                        let mut pt =
                            Vec3::new((b & 1) as f32, ((b >> 1) & 1) as f32, (b >> 2) as f32);
                        pt[a] = u / (u - v);
                        p += pt;
                        n += 1.;
                    }
                }
                ids[i] = geo.positions.len() as u32;
                let local = (p / n).clamp(Vec3::splat(0.025), Vec3::splat(0.975));
                geo.positions
                    .push((base + Vec3::new(x as f32, y as f32, z as f32) + local).to_array());
                if x == 0 || y == 0 || z == 0 {
                    continue;
                }
                for (a, &stride) in STRIDE.iter().enumerate() {
                    if (f[i + stride] > 0.) == inside {
                        continue;
                    }
                    let b = STRIDE[(a + 1) % 3];
                    let c = STRIDE[(a + 2) % 3];
                    let mut quad = [ids[i], ids[i - b], ids[i - b - c], ids[i - c]];
                    if !inside {
                        quad.reverse();
                    }
                    let [u, v, w, t] = quad;
                    geo.triangles.extend([[u, v, w], [u, w, t]]);
                }
            }
        }
    }
}

fn fragment(geo: &mut Geometry, p: Vec3, r: f32, seed: f32) {
    let i = geo.positions.len() as u32;
    for v in [Vec3::Y, -Vec3::Y, Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z] {
        geo.positions
            .push((p + r * Vec3::new(v.x + 0.28 * seed * v.y, v.y * 1.15, v.z * 0.78)).to_array());
    }
    for k in 0..4 {
        let (a, b) = (i + 2 + k, i + 2 + (k + 1) % 4);
        geo.triangles.extend([[i, b, a], [i + 1, a, b]]);
    }
}
