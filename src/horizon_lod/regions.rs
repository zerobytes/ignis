//! Cold compilation of spatial triangle regions. Ordering and all vertex
//! attributes stay in the original stream; these bounds never stand in for
//! alpha coverage or claim that a box is an opaque surface.
use super::*;
use bytemuck::{Pod, Zeroable};
#[derive(Clone, Copy, Serialize, Deserialize, Pod, Zeroable)]
#[repr(C)]
pub struct Region {
    pub lo: [f32; 3],
    pub first: u32,
    pub hi: [f32; 3],
    pub count: u32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionSource {
    pub asset: String,
    pub hash: [u8; 32],
    pub triangles: usize,
    pub nodes: Arc<Vec<Region>>,
    pub face_ids: Arc<Vec<u32>>,
    pub triangle_regions: Arc<Vec<u32>>,
    /// Preorder bounds over contiguous source intervals. Internal nodes have
    /// count=0 and first=escape index; leaves retain original vertex ordinals.
    #[serde(default, skip_serializing_if = "ordered_empty")]
    pub ordered: Arc<Vec<Region>>,
}
fn geometry_digest(a: &Asset) -> [u8; 32] {
    let mut h = ring::digest::Context::new(&ring::digest::SHA256);
    h.update(b"IGL2 spatial source 1");
    h.update(&(a.geometry.positions.len() as u64).to_le_bytes());
    h.update(&(a.geometry.triangles.len() as u64).to_le_bytes());
    if cfg!(target_endian = "little") {
        h.update(bytemuck::cast_slice(&a.geometry.positions));
        h.update(bytemuck::cast_slice(&a.geometry.triangles));
    } else {
        for value in a.geometry.positions.iter().flatten() {
            h.update(&value.to_le_bytes());
        }
        for value in a.geometry.triangles.iter().flatten() {
            h.update(&value.to_le_bytes());
        }
    }
    h.finish().as_ref().try_into().unwrap()
}
impl RegionSource {
    pub(crate) fn matches(&self, a: &Asset) -> bool {
        self.hash == geometry_digest(a)
    }
    pub(crate) fn compile(a: &Asset) -> Option<Self> {
        if a.rig.is_some() || !a.clips.is_empty() || a.geometry.triangles.len() < 512 {
            return None;
        }
        // Physical index capacity is checked again against the device before
        // enabling the optional GPU path. Never truncate a source ordinal.
        u32::try_from(a.geometry.triangles.len().checked_mul(3)?).ok()?;
        let mut buckets: [Vec<(u32, Vec3)>; 6] = std::array::from_fn(|_| Vec::new());
        for (index, t) in a.geometry.triangles.iter().enumerate() {
            let p = t.map(|i| Vec3::from(a.geometry.positions[i as usize]));
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            let q = n.abs();
            let axis = if q.x >= q.y && q.x >= q.z {
                0
            } else if q.y >= q.z {
                1
            } else {
                2
            };
            buckets[axis * 2 + usize::from(n[axis] < 0.)]
                .push((index as u32, (p[0] + p[1] + p[2]) / 3.));
        }
        let mut nodes = Vec::new();
        let mut face_ids = Vec::new();
        let mut triangle_regions = vec![0; a.geometry.triangles.len()];
        fn split(
            faces: &mut [(u32, Vec3)],
            a: &Asset,
            nodes: &mut Vec<Region>,
            ids: &mut Vec<u32>,
            map: &mut [u32],
        ) {
            if faces.is_empty() {
                return;
            }
            if faces.len() > 64 {
                let lo = faces
                    .iter()
                    .fold(Vec3::splat(f32::INFINITY), |b, p| b.min(p.1));
                let hi = faces
                    .iter()
                    .fold(Vec3::splat(f32::NEG_INFINITY), |b, p| b.max(p.1));
                let span = hi - lo;
                let axis = if span.x >= span.y && span.x >= span.z {
                    0
                } else if span.y >= span.z {
                    1
                } else {
                    2
                };
                let mid = faces.len() / 2;
                faces.select_nth_unstable_by(mid, |a, b| {
                    a.1[axis].total_cmp(&b.1[axis]).then(a.0.cmp(&b.0))
                });
                let (l, r) = faces.split_at_mut(mid);
                split(l, a, nodes, ids, map);
                split(r, a, nodes, ids, map);
                return;
            }
            let first = ids.len() as u32 * 3;
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for (id, _) in faces.iter() {
                map[*id as usize] = nodes.len() as u32;
                ids.push(*id);
                for i in a.geometry.triangles[*id as usize] {
                    let p = Vec3::from(a.geometry.positions[i as usize]);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
            nodes.push(Region {
                lo: lo.to_array(),
                hi: hi.to_array(),
                first,
                count: faces.len() as u32 * 3,
            });
        }
        for b in &mut buckets {
            split(b, a, &mut nodes, &mut face_ids, &mut triangle_regions);
        }
        Some(Self {
            asset: a.id.clone(),
            hash: geometry_digest(a),
            triangles: a.geometry.triangles.len(),
            nodes: Arc::new(nodes),
            face_ids: Arc::new(face_ids),
            triangle_regions: Arc::new(triangle_regions),
            ordered: Arc::new(ordered_geometry(a)),
        })
    }
    pub(crate) fn validate(&self, a: &Asset) -> Result<()> {
        if !self.matches(a)
            || self.triangles != a.geometry.triangles.len()
            || self.nodes.is_empty()
            || self.nodes.len() > self.triangles
            || self.face_ids.len() != self.triangles
            || self.triangle_regions.len() != self.triangles
        {
            return Err(invalid("Region source identity/count mismatch"));
        }
        let mut first = 0usize;
        let mut seen = vec![false; self.triangles];
        for (region_index, r) in self.nodes.iter().enumerate() {
            let lo = Vec3::from(r.lo);
            let hi = Vec3::from(r.hi);
            if r.first as usize != first
                || r.count == 0
                || r.count % 3 != 0
                || r.count > 64 * 3
                || !lo.is_finite()
                || !hi.is_finite()
                || lo.cmpgt(hi).any()
                || first
                    .checked_add(r.count as usize)
                    .is_none_or(|end| end > self.triangles * 3)
            {
                return Err(invalid("Invalid spatial visibility region"));
            }
            for face in &self.face_ids[first / 3..(first + r.count as usize) / 3] {
                let id = *face as usize;
                if id >= self.triangles
                    || seen[id]
                    || self.triangle_regions[id] != region_index as u32
                {
                    return Err(invalid("Invalid spatial triangle membership"));
                }
                seen[id] = true;
                for i in &a.geometry.triangles[id] {
                    let p = Vec3::from(a.geometry.positions[*i as usize]);
                    if p.cmplt(lo).any() || p.cmpgt(hi).any() {
                        return Err(invalid("Visibility region does not enclose source"));
                    }
                }
            }
            first += r.count as usize;
        }
        if first != self.triangles * 3 {
            return Err(invalid("Visibility regions omit source triangles"));
        }
        if !self.ordered.is_empty() {
            // A cold import check: exact deterministic bounds/escapes establish
            // complete coverage and prohibit malformed skips without hotpath work.
            let expected = ordered_geometry(a);
            if bytemuck::cast_slice::<Region, u8>(&expected)
                != bytemuck::cast_slice::<Region, u8>(&self.ordered)
            {
                return Err(invalid("Invalid ordered visibility hierarchy"));
            }
        }
        Ok(())
    }
}
fn ordered_empty(nodes: &Arc<Vec<Region>>) -> bool {
    nodes.is_empty()
}

/// Geometry-only compilation, also used once for legacy sidecars. No LOD,
/// opacity, species, materials or authoring identifiers enter this hierarchy.
pub(crate) fn ordered_geometry(a: &Asset) -> Vec<Region> {
    let leaves: Vec<Region> = a
        .geometry
        .triangles
        .chunks(64)
        .enumerate()
        .map(|(i, faces)| {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for face in faces {
                for index in face {
                    let point = Vec3::from(a.geometry.positions[*index as usize]);
                    lo = lo.min(point);
                    hi = hi.max(point);
                }
            }
            Region {
                lo: lo.to_array(),
                hi: hi.to_array(),
                first: (i * 192) as u32,
                count: (faces.len() * 3) as u32,
            }
        })
        .collect();
    fn branch(leaves: &[Region], out: &mut Vec<Region>) {
        if leaves.len() == 1 {
            out.push(leaves[0]);
            return;
        }
        let index = out.len();
        let mut node = leaves[0];
        node.count = 0;
        for leaf in &leaves[1..] {
            for axis in 0..3 {
                node.lo[axis] = node.lo[axis].min(leaf.lo[axis]);
                node.hi[axis] = node.hi[axis].max(leaf.hi[axis]);
            }
        }
        out.push(node);
        let mid = leaves.len() / 2;
        branch(&leaves[..mid], out);
        branch(&leaves[mid..], out);
        out[index].first = out.len() as u32;
    }
    let mut out = Vec::with_capacity(leaves.len() * 2);
    // Independent roots permit parallel traversal; each encloses <=256 leaves.
    for group in leaves.chunks(256) {
        branch(group, &mut out);
    }
    out
}
