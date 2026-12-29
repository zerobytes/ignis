//! Refine just the stem inside a fused network. A split belongs to an edge,
//! including on triangles that share the edge with a root or a collar.
use super::*;
use crate::botany::wood_bundle::skin_mesh::SurfaceMesh;
use cable_network::{Network, TrunkQuality};
use std::collections::HashMap;

fn refine(m: &mut SurfaceMesh, stem: usize, limit: f64) -> Result<()> {
    let mut mids = HashMap::new();
    let old = std::mem::take(&mut m.triangles);
    for face in old {
        let mut cuts = [None; 3];
        for j in 0..3 {
            let a = face[j] as usize;
            let b = face[(j + 1) % 3] as usize;
            if m.sites[a].0 != stem
                || m.sites[b].0 != stem
                || m.positions[a].distance_squared(m.positions[b]) <= limit * limit
            {
                continue;
            }
            let pair = (a.min(b), a.max(b));
            if m.positions.len() >= MAX_VERTICES {
                return Err(invalid("Trunk refinement exceeds botanical vertex budget"));
            }
            cuts[j] = Some(*mids.entry(pair).or_insert_with(|| {
                let index = m.positions.len() as u32;
                m.positions.push((m.positions[a] + m.positions[b]) * 0.5);
                m.sites.push((stem, (m.sites[a].1 + m.sites[b].1) * 0.5));
                m.uv.push(std::array::from_fn(|k| (m.uv[a][k] + m.uv[b][k]) * 0.5));
                m.keys
                    .push(format!("trunk-mid:{}:{}", m.keys[pair.0], m.keys[pair.1]));
                index
            }));
        }
        let out = &mut m.triangles;
        split_face(face, cuts, &m.positions, out);
        if out.len() > MAX_TRIANGLES {
            return Err(invalid(
                "Trunk refinement exceeds botanical triangle budget",
            ));
        }
    }
    Ok(())
}

fn ramp(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

pub(super) fn shape(
    m: &mut SurfaceMesh,
    poses: &[Pose],
    recipe: &Recipe,
    cfg: &Network,
) -> Result<()> {
    let level = match cfg.trunk_quality {
        TrunkQuality::Economy => 0,
        TrunkQuality::Intermediate => 1,
        TrunkQuality::Aaa => 2,
    };
    if level == 0 && cfg.trunk_relief == 0. {
        return Ok(());
    }
    let stem = poses
        .iter()
        .position(|p| recipe.source.organs[p.source].id == cfg.stem)
        .ok_or_else(|| invalid("Missing trunk pose"))?;
    let p = &poses[stem];
    let mut edge = cfg.cell_m * recipe.settings.scale;
    for _ in 0..level {
        edge *= 0.55;
        refine(m, stem, edge)?;
    }
    if cfg.trunk_relief == 0. {
        return Ok(());
    }
    let phase = TAU * cable_network::random(cfg.seed, "bark");
    let scars: [(f64, f64); 4] = std::array::from_fn(|i| {
        let h = cable_network::random(cfg.seed, &format!("bud-{i}"));
        (0.12 + 0.17 * (i as f64 + h), phase + 2.399963 * i as f64)
    });
    // Use a common cylindrical chart across cord ownership changes. Taper the
    // deformation into roots and the first crown before the open branch ports.
    let end = poses
        .iter()
        .filter(|q| {
            q.parent == Some(stem) && recipe.source.organs[q.source].connection != Connection::Basal
        })
        .map(|q| q.insertion)
        .fold(1., f64::min);
    let origin = p.at(0.).p;
    let axis = p.at(1.).p - origin;
    if axis.length_squared() < 1e-12 {
        return Err(invalid("Degenerate trunk axis"));
    }
    for (idx, point) in m.positions.iter_mut().enumerate() {
        let mut u = (*point - origin).dot(axis) / axis.length_squared();
        for _ in 0..3 {
            let f = p.at(u);
            u = u.clamp(0., 1.) + (*point - f.p).dot(f.t) / p.length;
        }
        let fade = ramp(u / 0.14) * ramp((end - u) / 0.15);
        if fade == 0. {
            continue;
        }
        let f = p.at(u);
        let d = *point - f.p;
        let radial = d - f.t * d.dot(f.t);
        let r = p.radius_at(&recipe.source, u).0;
        let rho = radial.length();
        if r <= 1e-8 || rho < 0.15 * r || rho > 1.8 * r {
            continue;
        }
        let a = radial.dot(f.b()).atan2(radial.dot(f.n));
        let z = u * p.length / p.radius;
        let mut bend = 0.;
        let mut scar = 0.;
        for (v, b) in scars {
            let x = (a - b).sin();
            let y = (u - v) * p.length / r;
            let dist = 2. * (1. - (a - b).cos()) + 0.40 * y * y;
            let w = (-dist * 5.).exp();
            bend += x * w * 1.1;
            scar += 0.9 * w - 1.1 * (-dist * 95.).exp()
                + 0.42 * (-((dist - 0.045) * 42.).powi(2)).exp();
        }
        let t =
            a + phase + bend + 0.085 * (1.25 * z + 2. * a).sin() + 0.04 * (2.2 * z - 3. * a).sin();
        let mut relief = 0.62 * (5. * t + z * 0.26).sin() + 0.32 * (9. * t - z * 0.34).sin() + scar;
        if level >= 1 {
            relief += 0.18 * (14. * t + z * 0.85 + 0.7 * (z * 3. + a).sin()).sin();
        }
        if level >= 2 {
            let groove = (28. * t + 0.9 * (z * 4. + a * 6.).sin() - z * 1.2).cos();
            relief -= 0.16 * (0.5 + 0.5 * groove).powi(4);
            relief += 0.045 * (49. * t + z * 3. + (z * 6. + a * 5.).cos()).sin();
        }
        let mask = fade * ramp((rho / r - 0.15) / 0.32) * ramp((1.8 - rho / r) / 0.6);
        *point += radial * (mask * cfg.trunk_relief * r * relief / rho);
        if recipe
            .settings
            .bark_material
            .as_ref()
            .is_some_and(super::super::surface::BarkMaterial::follows_axes)
        {
            let chart = [
                ((a + bend).sin() * p.radius) as f32,
                (u * p.length) as f32,
                ((a + bend).cos() * p.radius) as f32,
            ];
            for (v, target) in m.uv[idx].iter_mut().zip(chart) {
                *v += (target - *v) * mask as f32;
            }
        }
    }
    Ok(())
}

fn split_face(
    face: [u32; 3],
    cuts: [Option<u32>; 3],
    positions: &[DVec3],
    out: &mut Vec<[u32; 3]>,
) {
    let count = cuts.iter().flatten().count();

    match count {
        0 => out.push(face),
        3 => {
            let [a, b, c] = face;
            let [x, y, z] = cuts.map(Option::unwrap);
            out.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
        }
        _ => {
            let j = (0..3)
                .find(|&j| cuts[j].is_some() && cuts[(j + 2) % 3].is_none())
                .unwrap();
            let (a, b, c) = (face[j], face[(j + 1) % 3], face[(j + 2) % 3]);
            let x = cuts[j].unwrap();
            if let Some(y) = cuts[(j + 1) % 3] {
                out.push([x, b, y]);
                if positions[x as usize].distance_squared(positions[c as usize])
                    < positions[a as usize].distance_squared(positions[y as usize])
                {
                    out.extend([[a, x, c], [x, y, c]]);
                } else {
                    out.extend([[a, x, y], [a, y, c]]);
                }
            } else {
                out.extend([[a, x, c], [x, b, c]]);
            }
        }
    }
}

// Native grafts already share the rim. Refine those exact edges, including
// the transition triangles, so the stem and its branches cannot drift apart.
pub(super) fn refine_axes(
    b: &mut Builder,
    poses: &[Pose],
    recipe: &Recipe,
    detail: Option<Detail>,
) -> Result<()> {
    let passes = match recipe.settings.wood_quality {
        Some(TrunkQuality::Aaa) => 2,
        Some(TrunkQuality::Intermediate) => 1,
        _ => return Ok(()),
    };
    let tolerance = detail.map_or(0., |d| d.tolerance);
    for pass in 0..passes {
        let limit: f64 = if pass == 0 { 0.034 } else { 0.016 };
        if tolerance > limit / 6. {
            continue;
        }
        let min_radius = if pass == 0 { 0.028 } else { 0.115 };
        let positions: Vec<_> = b
            .positions
            .iter()
            .map(|p| DVec3::from_array(p.map(f64::from)))
            .collect();
        let radii: Vec<_> = b
            .vertices
            .iter()
            .map(|v| poses[v.organ].radius_at(&recipe.source, v.u).0)
            .collect();
        let mut normals = vec![DVec3::ZERO; positions.len()];
        for f in &b.triangles {
            let [a, c, d] = f.map(|i| positions[i as usize]);
            let n = (c - a).cross(d - a).normalize_or_zero();
            for &i in f {
                normals[i as usize] += n;
            }
        }
        for n in &mut normals {
            *n = n.normalize_or_zero();
        }
        let mut mids = HashMap::new();
        let mut points = positions.clone();
        let mut faces = Vec::with_capacity(4);
        let old = std::mem::take(&mut b.triangles);
        let owners = std::mem::take(&mut b.owners);
        for (face, owner) in old.into_iter().zip(owners) {
            let mut cuts = [None; 3];
            for j in 0..3 {
                let a = face[j].min(face[(j + 1) % 3]) as usize;
                let c = face[j].max(face[(j + 1) % 3]) as usize;
                let edge = positions[c] - positions[a];
                let radius = radii[a].min(radii[c]);
                if radius < min_radius || edge.length_squared() < limit * limit {
                    continue;
                }
                if let Some(&index) = mids.get(&(a, c)) {
                    cuts[j] = Some(index);
                    continue;
                }
                let va = &b.vertices[a];
                let vc = &b.vertices[c];
                let organ = va.organ;
                let u = if organ == vc.organ {
                    (va.u + vc.u) * 0.5
                } else {
                    va.u
                };
                // Cubic Hermite midpoint using tangents projected onto both
                // endpoint tangent planes. Bound the bulge on long thin faces.
                let na = normals[a];
                let nc = normals[c];
                let delta = (nc * nc.dot(edge) - na * na.dot(edge)) * 0.125;
                let point =
                    (positions[a] + positions[c]) * 0.5 + delta.clamp_length_max(0.035 * radius);
                let key = format!("refine{pass}:{}:{}", va.key, vc.key);
                let uv = |k: usize| {
                    b.flow_coordinates
                        .get(&(k as u32))
                        .copied()
                        .unwrap_or_else(|| wood_coordinate(&b.vertices[k], poses, recipe))
                };
                let (left, right) = (uv(a), uv(c));
                let index = b.vertex(organ, &poses[organ], u, point, key, recipe)?;
                points.push(point);
                b.flow_coordinates
                    .insert(index, std::array::from_fn(|k| 0.5 * (left[k] + right[k])));
                cuts[j] = Some(index);
                mids.insert((a, c), index);
            }
            faces.clear();
            split_face(face, cuts, &points, &mut faces);
            for &[a, c, d] in &faces {
                b.face(a, c, d, owner)?;
            }
        }
    }
    Ok(())
}
