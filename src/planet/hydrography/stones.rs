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
) -> Result<(usize, Vec<super::Obstacle>)> {
    let Some(g) = map.geology() else {
        return Ok((0, Vec::new()));
    };
    let Some(step) = g.stone_spacing_m else {
        return Ok((0, Vec::new()));
    };
    if layers.is_empty() {
        return Ok((0, Vec::new()));
    }
    let mut candidates = Vec::new();
    let adaptive = g.stone_detail == 3;
    let budget = (if adaptive { 165_000 } else { 96_000 })
        .min(300_000usize.saturating_sub(mesh.positions.len()));
    let minimum = match g.stone_detail {
        0 => 12,
        2 => 162,
        _ => 42,
    };
    let mut work = 0;
    let original = mesh.positions.len();
    let mut faces = Vec::new();
    for &tri in &mesh.triangles {
        // Skip triangles outside the channel and littoral sediments.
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
                if (candidates.len() + 1) * minimum > budget {
                    return Err(invalid(
                        "River stone vertex budget exceeded; increase stone_spacing_m or reduce stone_detail",
                    ));
                }
                candidates.push((diameter, seed, kind, center, unit, thickness, blocks, water));
            }
        }
    }

    // Reserve each silhouette before refining larger fragments. Size and
    // seed determine priority even when triangle traversal order changes.
    if adaptive {
        candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    let count = candidates.len();
    let medium = candidates
        .iter()
        .take_while(|c| c.0 >= 0.85)
        .count()
        .min((budget - count * minimum) / 120);
    let large = medium.min((budget - count * minimum - medium * 120) / 480);
    let mut obstacles = Vec::with_capacity(count);
    for (index, (diameter, seed, kind, center, unit, thickness, blocks, water)) in
        candidates.into_iter().enumerate()
    {
        let r = |i: u64| random(seed ^ i.wrapping_mul(0x9e3779b97f4a7c15));
        let detail = if !adaptive {
            g.stone_detail
        } else if index < large && diameter >= 1.65 {
            3
        } else if index < medium {
            2
        } else {
            1
        };
        let mut recipe = Recipe {
            kind,
            seed,
            size: Some([
                diameter as f32,
                thickness as f32,
                (diameter * (0.57 + 0.42 * r(7))) as f32,
            ]),
            detail: Some(detail),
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
        if adaptive {
            // The coarse preset rounds away most fractures on a small mesh.
            // Keep plane breaks on jointed masses and soften transported clasts.
            if matches!(kind, Kind::Boulder) {
                recipe.roundness = Some((0.18 + 0.34 * r(11)) as f32);
                recipe.fractures = Some(7 + (r(12) * 6.) as u8);
                recipe.fracture_depth = Some((0.13 + 0.1 * r(13)) as f32);
                recipe.erosion = Some((0.06 + 0.12 * r(14)) as f32);
                recipe.noise = Some((0.077 + 0.054 * r(15)) as f32);
                recipe.noise_scale = Some((3.3 + 2.6 * r(18)) as f32);
            } else if matches!(kind, Kind::RiverStone) {
                recipe.roundness = Some((0.6 + 0.38 * r(11)) as f32);
                recipe.fractures = Some(2 + (r(12) * 4.) as u8);
                recipe.fracture_depth = Some(0.14);
                recipe.erosion = Some(if detail == 1 { 0.27 } else { 0.55 });
                recipe.noise = Some(0.045);
            }
        }
        let rock = crate::rocks::generate(&recipe)?.geometry;
        let base = mesh.positions.len() as u32;
        if mesh.positions.len() + rock.positions.len() > original + budget {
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
        // A static splash-zone estimate. Mobile pebbles and fast, scoured
        // sites have little attached growth even above the mean stage.
        let speed = DVec2::from(water.velocity_m_s).length();
        let moss = g.moss_cover * ((diameter - 0.30) / 0.80).clamp(0., 1.)
            * (1. - 0.10 * speed.min(5.)) * (0.45 + 0.80 * r(20));
        let mut ns = vec![Vec3::ZERO; rock.positions.len()];
        crate::mesh_normals::accumulate(&rock.triangles, &rock.positions, &mut ns);
        for (pos, n) in rock.positions.into_iter().zip(ns) {
            let delta = rotation * Vec3::from(pos).as_dvec3();
            let local = origin + delta;
            mesh.positions.push(local.as_vec3().to_array());
            normals.push((rotation * n.as_dvec3()).as_vec3().to_array());
            coordinates.push((anchor.unproject(local).0 * 4096.).as_vec3().to_array());
            // Distinct from the ground's 23-bit bed mask. The renderer
            // projects the mineral in three planes in immutable tile space.
            let height = (local - center).dot(up) - water.depth_m;
            let growth = moss * ((height + 0.025) / 0.12).clamp(0., 1.)
                * (1. - (height - 0.62).max(0.) / 1.4).max(0.);
            // Decode the constant tint and varying moss potential in the
            // vertex stage, before interpolation. Legacy tints stay in 0..1.
            let tint = if moss > 0. {
                2. + (255. * r(17)).round() + 0.5 * growth
            } else {
                r(17)
            };
            layers.push([
                -8_388_616. - g.rock as u8 as f32,
                // Exactly representable even after conversion to f32. The
                // shader rounds away interpolation noise before hashing.
                (r(16) * 65535.).round() as f32,
                tint as f32,
            ]);
        }
        // Cache a hydraulic footprint from the actual tilted, eroded mass.
        // The water height is relative to the sampled bed at its centre.
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for &p in &mesh.positions[base as usize..] {
            lo = lo.min(p.into());
            hi = hi.max(p.into());
        }
        let depth = water.depth_m as f32;
        let surface = center.y as f32 + depth;
        if let Some(body) = super::Obstacle::wet(
            lo,
            hi,
            surface,
            depth,
            Vec3::ZERO,
            map.current(anchor, water),
            map.gravity,
        ) {
            obstacles.push(super::Obstacle { seed, ..body });
        }
        faces.extend(rock.triangles.into_iter().map(|f| f.map(|i| base + i)));
    }
    mesh.triangles.extend(faces);
    Ok((count, obstacles))
}
