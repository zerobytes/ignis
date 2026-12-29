//! Join a sampled stem to its analytic branches through shared vertex indices.
use super::*;
use crate::botany::wood_bundle::skin_mesh::SurfaceMesh;

#[derive(Clone, Copy)]
pub(super) struct Port {
    pub start: f64,
    pub sewn: bool,
    entry: f64,
    cut: f64,
}

impl Port {
    pub fn new(
        p: &Pose,
        stem: &Pose,
        recipe: &Recipe,
        cfg: &cable_network::Network,
        detail: Option<Detail>,
    ) -> Self {
        let entry = cable_network::crown_entry(p, stem, &recipe.source);
        let reach = cable_network::collar_length(p, &recipe.source, entry, cfg);
        // Derived levels whose lattice cannot resolve a ring retain the
        // inset sweep. Never omit a sweep after opening its socket.
        let sewn = cfg.continuous_collars
            && detail.is_none_or(|d| {
                p.radius > 2. * cfg.cell_m * recipe.settings.scale && p.radius > d.tolerance
            });
        Self {
            entry,
            sewn,
            start: if sewn { p.offset(entry, reach) } else { entry },
            cut: p.offset(entry, reach * 0.68),
        }
    }
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn angle(p: &Pose, u: f64, point: DVec3) -> f64 {
    let frame = p.at(u);
    let q = frame.local(point - frame.p);
    q.z.atan2(q.y).rem_euclid(TAU)
}

fn chart(p: &Pose, u: f64, a: f64, offset: f64) -> [f32; 3] {
    [
        (a.sin() * p.radius) as f32,
        (u * p.length + offset) as f32,
        (a.cos() * p.radius) as f32,
    ]
}

pub(super) fn join(
    b: &mut Builder,
    poses: &[Pose],
    recipe: &Recipe,
    ports: &BTreeMap<usize, Port>,
    s: SurfaceMesh,
) -> Result<()> {
    // A port is a cross-section of one branch, never a cut through another
    // limb. Move past the last contact with a neighbouring field, if needed.
    let mut ports = ports.clone();
    for face in &s.triangles {
        let sites = face.map(|i| s.sites[i as usize]);
        if sites.iter().any(|v| v.0 != sites[0].0) {
            for (i, u) in sites {
                if let Some(port) = ports.get_mut(&i) {
                    port.cut = port.cut.max(u + 1e-6);
                }
            }
        }
    }
    let mut offsets = BTreeMap::<usize, (f64, usize)>::new();
    for (k, &(i, u)) in s.sites.iter().enumerate() {
        if let Some(port) = ports.get(&i)
            && u > port.entry
            && u < port.cut
        {
            let v = offsets.entry(i).or_default();
            v.0 += f64::from(s.uv[k][1]) - u * poses[i].length;
            v.1 += 1;
        }
    }
    let mut phase = BTreeMap::new();
    for (&i, port) in &ports {
        let id = &recipe.source.organs[poses[i].source].id;
        if port.cut >= port.start || !offsets.contains_key(&i) {
            return Err(invalid(format!(
                "No isolated collar at {id}; refine the wood grid or separate the branches"
            )));
        }
        let (sum, n) = offsets[&i];
        phase.insert(i, sum / n as f64);
    }
    // Carry the longitudinal material phase through the seam, easing it
    // back to the original branch chart before its distal fork.
    for (k, v) in b.vertices.iter().enumerate() {
        if let Some(port) = ports.get(&v.organ) {
            let mut uv = wood_coordinate(v, poses, recipe);
            let t = (v.u - port.start) / (1. - port.start);
            uv[1] += (phase[&v.organ] * (1. - ease(t * 1.4))) as f32;
            b.flow_coordinates.insert(k as u32, uv);
        }
    }
    let mut kept = Vec::with_capacity(s.positions.len());
    for (k, &point) in s.positions.iter().enumerate() {
        let (i, u) = s.sites[k];
        let p = &poses[i];
        let mut q = point;
        let mut uv = s.uv[k];
        if let Some(port) = ports.get(&i) {
            if u >= port.cut {
                kept.push(None);
                continue;
            }
            if u > port.entry {
                let a = angle(p, u, point);
                let t = (u - port.entry) / (port.cut - port.entry);
                let target = root_sections::point(p, &recipe.source, u, a);
                q = q.lerp(target, ease((t - 0.18) / 0.82));
                let to = chart(p, u, a, phase[&i]);
                let w = ease(t) as f32;
                uv = std::array::from_fn(|j| uv[j] * (1. - w) + to[j] * w);
            }
        }
        let idx = b.vertex(i, p, u, q, s.keys[k].clone(), recipe)?;
        b.flow_coordinates.insert(idx, uv);
        kept.push(Some(idx));
    }

    // Clip triangles at the same branch coordinate on both sides of every
    // edge. Each cut edge produces just one vertex, including across cells.
    let mut cuts = BTreeMap::new();
    let mut rims = BTreeMap::<usize, BTreeMap<u32, u32>>::new();
    for face in &s.triangles {
        let mut poly = Vec::with_capacity(4);
        let mut crossing = None;
        let mut leaving = None;
        for j in 0..3 {
            let x = face[j] as usize;
            let y = face[(j + 1) % 3] as usize;
            if let Some(k) = kept[x] {
                poly.push(k);
            }
            if kept[x].is_some() == kept[y].is_some() {
                continue;
            }
            let (i, u) = s.sites[x];
            let (other, v) = s.sites[y];
            if i != other {
                return Err(invalid("Collar cut crosses another organ"));
            }
            let p = &poses[i];
            let cut = ports[&i].cut;
            let key = (x.min(y), x.max(y));
            let k = if let Some(&idx) = cuts.get(&key) {
                idx
            } else {
                let point = s.positions[x].lerp(s.positions[y], (cut - u) / (v - u));
                let a = angle(p, cut, point);
                let q = root_sections::point(p, &recipe.source, cut, a);
                let idx = b.vertex(
                    i,
                    p,
                    cut,
                    q,
                    format!("rim:{}:{}", s.keys[key.0], s.keys[key.1]),
                    recipe,
                )?;
                b.flow_coordinates.insert(idx, chart(p, cut, a, phase[&i]));
                cuts.insert(key, idx);
                idx
            };
            poly.push(k);
            if kept[x].is_some() {
                leaving = Some(k)
            } else {
                crossing = Some((i, k))
            }
        }
        if let (Some((i, k)), Some(l)) = (crossing, leaving) {
            // Opposite winding to the retained face.
            if rims.entry(i).or_default().insert(k, l).is_some() {
                return Err(invalid("Inconsistent winding at the branch rim"));
            }
        }
        for j in 2..poly.len() {
            b.face(
                poly[0],
                poly[j - 1],
                poly[j],
                b.vertices[poly[0] as usize].organ,
            )?;
        }
    }
    for (i, port) in ports {
        let p = &poses[i];
        let mut edges = rims
            .remove(&i)
            .ok_or_else(|| invalid("Unresolved branch rim"))?;
        let first = *edges.keys().next().unwrap();
        let mut ring = vec![first];
        loop {
            let next = edges
                .remove(ring.last().unwrap())
                .ok_or_else(|| invalid("Open branch rim"))?;
            if next == first {
                break;
            }
            ring.push(next);
        }
        if !edges.is_empty() || ring.len() < 3 {
            return Err(invalid("Branch collar requires one closed contour"));
        }
        let n = root_sections::sides(p, recipe);
        let mut end = Vec::with_capacity(n);
        for j in 0..n {
            let key = surface_address(p, recipe, port.start, j);
            end.push(
                *b.keys
                    .get(&key)
                    .ok_or_else(|| invalid("Missing first branch ring"))?,
            );
        }
        // Two cyclic rings can have very different sample densities. Walk
        // both in material angle, advancing whichever edge ends first.
        let theta = |k: u32| {
            angle(
                p,
                port.cut,
                DVec3::from_array(b.positions[k as usize].map(f64::from)),
            )
        };
        let mut angles: Vec<_> = ring.iter().map(|&k| theta(k)).collect();
        let j = angles
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        angles.rotate_left(j);
        ring.rotate_left(j);
        let m = ring.len();
        let (mut a, mut c) = (0, 0);
        while a < m || c < n {
            let x = ring[a % m];
            let y = end[c % n];
            if a < m
                && (c == n
                    || angles.get(a + 1).copied().unwrap_or(angles[0] + TAU)
                        < TAU * (c + 1) as f64 / n as f64)
            {
                a += 1;
                b.face(x, ring[a % m], y, i)?;
            } else {
                c += 1;
                b.face(x, end[c % n], y, i)?;
            }
        }
    }
    Ok(())
}
