//! Fixed clasts on the actual resident triangles. Candidates are addressed
//! by watershed cell, so changing tile order cannot change their identity.
use super::*;
use crate::procedural_fields::{noise, random};
use crate::rocks::{Kind, Recipe};
use glam::{DQuat, Vec3};

pub(in crate::planet) fn place(
    map: &Map,
    anchor: residency::Anchor,
    mesh: &mut crate::meshes::Geometry,
    layers: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    coordinates: &mut Vec<[f32; 3]>,
) -> Result<usize> {
    let Some(g) = map.geology() else { return Ok(0) };
    let Some(step) = g.stone_spacing_m else {
        return Ok(0);
    };
    if layers.is_empty() {
        return Ok(0);
    }
    let mut count = 0;
    let mut work = 0;
    let original = mesh.positions.len();
    let mut faces = Vec::new();
    for &tri in &mesh.triangles {
        // Blank land and lakes carry zero coverage in the low seven bits.
        let packed = tri.map(|i| layers[i as usize]);
        if packed.iter().all(|p| (-4. - p[0]) as u32 & 127 == 0) {
            continue;
        }
        let [a, b, c] = packed.map(|[_, x, z]| DVec2::new(f64::from(x), f64::from(z)));
        let (u, v) = (b - a, c - a);
        let det = u.perp_dot(v);
        if det.abs() < 1e-9 {
            continue;
        }
        let lo = (a.min(b).min(c) / step).floor().as_ivec2();
        let hi = (a.max(b).max(c) / step).floor().as_ivec2();
        for z in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                work += 1;
                if work > 4_000_000 {
                    return Err(invalid(
                        "Channel stone candidate budget exceeded; increase stone_spacing_m",
                    ));
                }
                let seed = ((x as u32 as u64) << 32 | z as u32 as u64)
                    ^ u64::from(g.seed).wrapping_mul(0x517cc1b727220a95);
                let r = |i: u64| random(seed ^ i.wrapping_mul(0x9e3779b97f4a7c15));
                let p = (DVec2::new(x as f64, z as f64) + DVec2::new(r(0), r(1))) * step;
                let s = (p - a).perp_dot(v) / det;
                let t = u.perp_dot(p - a) / det;
                if s < 0. || t < 0. || s + t >= 1. {
                    continue;
                }
                let [pa, pb, pc] = tri.map(|i| Vec3::from(mesh.positions[i as usize]).as_dvec3());
                let center = pa + (pb - pa) * s + (pc - pa) * t;
                let (unit, h) = anchor.unproject(center);
                let water = map.water(unit, h);
                let Some(bed) = water.bed else { continue };
                let cluster = noise(
                    DVec3::new(p.x, 0., p.y) / g.outcrop_scale_m,
                    u64::from(g.seed) + 8,
                );
                let coarse = f64::from(bed.gravel.max(bed.exposure));
                let chance = (0.22 + 0.22 * coarse + 0.72 * cluster).clamp(0.02, 0.9)
                    * f64::from(bed.cover)
                    * (0.18 + 0.82 * coarse);
                if r(2) > chance {
                    continue;
                }
                // Winnowing and jointed rock favour large blocks in patches.
                // Keep the size distribution independent of sampling density.
                let blocks = (coarse * (0.74 + 0.62 * cluster) + 0.38 * f64::from(bed.exposure))
                    .clamp(0., 1.);
                let size = r(3).powf(3. - 2.25 * blocks);
                let diameter = 0.18 + (g.boulder_diameter_m - 0.18) * (0.12 + 0.88 * blocks) * size;
                if water.depth_m > diameter * 0.65 + 0.18 {
                    continue;
                }
                let worn = bed.exposure < 0.45 && r(4) > 0.85 * blocks;
                let kind = if worn {
                    Kind::RiverStone
                } else if matches!(g.rock, Lithology::Gneiss | Lithology::Sandstone) && r(5) < 0.52
                {
                    Kind::Slab
                } else if diameter < 0.52 {
                    Kind::Scree
                } else {
                    Kind::Boulder
                };
                let thickness = diameter
                    * match kind {
                        Kind::Slab => 0.29,
                        Kind::RiverStone => 0.35 + 0.19 * r(6),
                        _ => 0.57 + 0.36 * r(6),
                    };
                let recipe = Recipe {
                    kind,
                    seed,
                    size: Some([
                        diameter as f32,
                        thickness as f32,
                        (diameter * (0.57 + 0.42 * r(7))) as f32,
                    ]),
                    detail: Some(g.stone_detail),
                    roundness: None,
                    fractures: None,
                    fracture_depth: None,
                    erosion: None,
                    noise: None,
                    noise_scale: None,
                    layers: None,
                    strata: None,
                    sides: None,
                    parts: None,
                };
                let rock = crate::rocks::generate(&recipe)?.geometry;
                let base = mesh.positions.len() as u32;
                if mesh.positions.len() + rock.positions.len() > (original + 96_000).min(300_000) {
                    return Err(invalid(
                        "River stone vertex budget exceeded; increase stone_spacing_m or reduce stone_detail",
                    ));
                }
                let up = anchor.basis.transpose() * unit;
                let tilt = DQuat::from_rotation_arc(DVec3::Y, up);
                let rotation = tilt
                    * DQuat::from_rotation_y(r(8) * std::f64::consts::TAU)
                    * DQuat::from_rotation_x((r(9) - 0.5) * 0.55);
                // Seat the base in the bed. Coarse piles stand proud while
                // smaller clasts remain embedded in the sediment.
                let origin = center + up * (thickness * (0.31 * blocks - 0.09 * r(10)));
                let mut ns = vec![Vec3::ZERO; rock.positions.len()];
                crate::mesh_normals::accumulate(&rock.triangles, &rock.positions, &mut ns);
                for (pos, n) in rock.positions.into_iter().zip(ns) {
                    let delta = rotation * Vec3::from(pos).as_dvec3();
                    let local = origin + delta;
                    mesh.positions.push(local.as_vec3().to_array());
                    normals.push((rotation * n.as_dvec3()).as_vec3().to_array());
                    coordinates.push((anchor.unproject(local).0 * 4096.).as_vec3().to_array());
                    // Oblique material coordinates carry grain around vertical faces.
                    let q = p + DVec2::new(delta.x + 0.38 * delta.y, delta.z - 0.57 * delta.y);
                    layers.push(bed_vertex(
                        g.rock,
                        Bed {
                            cover: 1.,
                            exposure: 1.,
                            ..bed
                        },
                        q,
                    ));
                }
                faces.extend(rock.triangles.into_iter().map(|f| f.map(|i| base + i)));
                count += 1;
            }
        }
    }
    mesh.triangles.extend(faces);
    Ok(count)
}
