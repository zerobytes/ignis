//! Plane-preserving union for the piecewise-planar rock model. No voxel corners.
use super::*;
use boolmesh::prelude::{Manifold, OpType, compute_boolean};
fn hull(c: &Convex, clip: &Convex) -> Result<Option<Manifold>> {
    let mut planes = Vec::<(DVec3, f64)>::new();
    for &(n, d) in c.planes.iter().chain(&clip.planes) {
        if !planes
            .iter()
            .any(|&(m, e)| n.distance_squared(m) < 1e-18 && (d - e).abs() < 1e-9)
        {
            planes.push((n, d));
        }
    }
    let mut ps = Vec::<DVec3>::new();
    let eps = 1e-8;
    for a in 0..planes.len() {
        for b in a + 1..planes.len() {
            for c in b + 1..planes.len() {
                let [(na, da), (nb, db), (nc, dc)] = [planes[a], planes[b], planes[c]];
                let det = na.dot(nb.cross(nc));
                if det.abs() < 1e-12 {
                    continue;
                }
                let p = (da * nb.cross(nc) + db * nc.cross(na) + dc * na.cross(nb)) / det;
                if planes.iter().all(|&(n, d)| n.dot(p) <= d + eps)
                    && !ps.iter().any(|q| q.distance_squared(p) < eps * eps)
                {
                    ps.push(p);
                }
            }
        }
    }
    if ps.len() < 4 {
        return Ok(None);
    }
    let mut tris = Vec::<usize>::new();
    for &(normal, offset) in &planes {
        let mut face = (0..ps.len())
            .filter(|&i| (normal.dot(ps[i]) - offset).abs() < eps * 4.)
            .collect::<Vec<_>>();
        if face.len() < 3 {
            continue;
        }
        let center = face.iter().map(|&i| ps[i]).sum::<DVec3>() / face.len() as f64;
        let reference = if normal.x.abs() < 0.8 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let u = normal.cross(reference).normalize();
        let v = normal.cross(u);
        face.sort_by(|&a, &b| {
            let a = ps[a] - center;
            let b = ps[b] - center;
            a.dot(v)
                .atan2(a.dot(u))
                .total_cmp(&b.dot(v).atan2(b.dot(u)))
        });
        for i in 1..face.len() - 1 {
            let [a, b, c] = [face[0], face[i], face[i + 1]];
            if (ps[b] - ps[a]).cross(ps[c] - ps[a]).length_squared() > 1e-20 {
                tris.extend([a, b, c]);
            }
        }
    }
    let positions = ps.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>();
    Manifold::new(&positions, &tris)
        .map(Some)
        .map_err(|e| invalid(format!("Planar rock hull: {e}")))
}
pub(super) fn extract(
    blocks: &[Convex],
    core: &Convex,
    clip: &Convex,
) -> Result<crate::meshes::Geometry> {
    let mut parts = Vec::new();
    for part in std::iter::once(core).chain(blocks) {
        if let Some(m) = hull(part, clip)? {
            parts.push(m);
        }
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Manifold> {
        while parts.len() > 1 {
            let mut next = Vec::with_capacity(parts.len().div_ceil(2));
            let mut iter = parts.into_iter();
            while let Some(a) = iter.next() {
                let m = if let Some(b) = iter.next() {
                    if a.ps.len().saturating_mul(b.ps.len()) > 32_000_000 {
                        return Err(invalid("Planar rock Boolean work budget exceeded"));
                    }
                    compute_boolean(&a, &b, OpType::Add)
                        .map_err(|e| invalid(format!("Planar rock union: {e}")))?
                } else {
                    a
                };
                if m.ps.len() > crate::volume_terrain::MAX_VERTICES
                    || m.hs.len() / 3 > crate::volume_terrain::MAX_TRIANGLES
                {
                    return Err(invalid("Planar rock output budget exceeded"));
                }
                next.push(m);
            }
            parts = next;
        }
        parts.pop().ok_or_else(|| invalid("Empty planar rock"))
    }))
    .map_err(|_| invalid("Planar rock union refused a numerical intersection"))??;
    let geometry = crate::meshes::Geometry {
        positions: result
            .ps
            .iter()
            .map(|p| [p.x as f32, p.y as f32, p.z as f32])
            .collect(),
        triangles: result
            .hs
            .chunks_exact(3)
            .map(|t| [t[0].tail as u32, t[1].tail as u32, t[2].tail as u32])
            .collect(),
        material_edge: None, material_coordinates: None,
    };
    geometry.validate()?;
    Ok(geometry)
}
