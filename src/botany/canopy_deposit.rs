//! A local receiver per branch, generated in rest space. The grid describes
//! relative retention, not a second inventory of water. The weather column
//! supplies the live depth and melt, shared by all instances of this pack.
use super::contact::wood::Tree;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default)]
struct Column {
    weight: f32,
    support: Vec3,
    top: f32,
    code: u32,
    peak: f32,
    ceiling: f32,
    hits: u32,
    depth: f32,
}

type Key = (i32, i32);
type Grid = BTreeMap<Key, Column>;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Sample {
    pub base: Vec3,
    pub relief: f32,
    pub normal: Vec3,
    pub code: u32,
}
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Surface {
    pub buried: Vec<u32>,
    /// Parallel to buried. Millimetres of relief and 32nds of coverage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub burial: Vec<[u8; 2]>,
    pub samples: Vec<Sample>,
    pub indices: Vec<u32>,
    #[serde(skip)]
    coarse: Vec<u32>,
}

// Like loose soil, move only the excess above a stable slope. The two
// columns exchange equal volumes. A fixed pass count bounds bake work.
fn settle(grid: &mut Grid, cell: f32) {
    let keys: Vec<_> = grid.keys().copied().collect();
    for c in grid.values_mut() {
        c.support /= c.weight;
        c.top = c.support.y;
        c.depth = 0.24 * (1. - (-0.7 * c.weight).exp());
    }
    // Follow the envelope of neighbouring tips instead of imprinting
    // individual needles and low insertions in the middle of a drift.
    for _ in 0..4 {
        for &(x, z) in &keys {
            let c = &grid[&(x, z)];
            let mut sum = 2. * c.top;
            let mut weight = 2.;
            for k in [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)] {
                if let Some(other) = grid.get(&k) {
                    let w = if other.top > c.top { 1.35 } else { 1. };
                    sum += w * other.top;
                    weight += w;
                }
            }
            grid.get_mut(&(x, z)).unwrap().support.y = sum / weight;
        }
        for c in grid.values_mut() {
            c.top = c.support.y.min(c.ceiling + 0.025);
        }
    }
    // Never concentrate the mass of a steep run into the last supported
    // column. Keep the excess upstream when the receiving column fills.
    for _ in 0..3 {
        for &(x, z) in &keys {
            for k in [(x + 1, z), (x, z + 1)] {
                let Some(b) = grid.get(&k) else { continue };
                let a = &grid[&(x, z)];
                let diff = a.top + a.depth - b.top - b.depth;
                let flow = (0.25 * diff.signum() * (diff.abs() - 0.65 * cell).max(0.)).clamp(
                    -b.depth.min((0.27 - a.depth).max(0.)),
                    a.depth.min((0.27 - b.depth).max(0.)),
                );
                if flow != 0. {
                    grid.get_mut(&(x, z)).unwrap().depth -= flow;
                    grid.get_mut(&k).unwrap().depth += flow;
                }
            }
        }
    }
}

// A vertical ray through the full-load mesh must hit the upper skin
// above and the underside below. Keep exposed tips and a small margin.
struct Skin(Vec<(Vec3, Vec3, Vec3, f32, Vec3)>);

// Upper bound for scene.wgsl drift_missing over the shoot footprint.
// Smooth interpolation never exceeds the largest lattice corner.
fn required_cover(lo: Vec3, hi: Vec3) -> u8 {
    let a = (lo * 2.5).floor().as_ivec3();
    let b = (hi * 2.5).floor().as_ivec3();
    if b.x.saturating_sub(a.x) > 8 || b.z.saturating_sub(a.z) > 8 {
        return 32;
    }
    let mut peak = 0;
    for x in a.x..=b.x.saturating_add(1) {
        for z in a.z..=b.z.saturating_add(1) {
            let mut h = (x as u32).wrapping_mul(1597334677)
                ^ (z as u32).wrapping_mul(2798796415)
                ^ 0xb41f583d;
            h = (h ^ (h >> 16)).wrapping_mul(2246822519);
            h = (h ^ (h >> 13)).wrapping_mul(3266489917);
            peak = peak.max((h ^ (h >> 16)) & 16777215);
        }
    }
    (peak * 32 / 16777215 + 1).min(32) as u8
}

impl Skin {
    fn new(samples: &[Sample], indices: &[u32]) -> Self {
        let point = |index: u32| {
            let v = &samples[index as usize];
            v.base + Vec3::Y * v.relief
        };
        Self(
            indices
                .chunks_exact(3)
                .filter_map(|t| {
                    let a = point(t[0]);
                    let b = point(t[1]) - a;
                    let c = point(t[2]) - a;
                    let area = b.cross(c).y;
                    (area.abs() > 1e-8).then(|| {
                        (
                            a,
                            b,
                            c,
                            area.recip(),
                            Vec3::new(
                                samples[t[0] as usize].relief,
                                samples[t[1] as usize].relief,
                                samples[t[2] as usize].relief,
                            ),
                        )
                    })
                })
                .collect(),
        )
    }

    // The vertex shader grows positive relief linearly and negative relief
    // with sqrt(growth) until saturation. Bound both conservatively while
    // keeping the same vertical ray (the rest XZ coordinates never move).
    fn required_growth(&self, point: Vec3) -> Option<f32> {
        let mut sides = (false, false);
        let mut growth = 0.0_f32;
        for &(a, b, c, inv, relief) in &self.0 {
            let q = point - a;
            let u = q.cross(c).y * inv;
            if !(0.0..=1.).contains(&u) {
                continue;
            }
            let v = b.cross(q).y * inv;
            if v < 0. || u + v > 1. {
                continue;
            }
            let dy = b.y * u + c.y * v - q.y;
            let weights = Vec3::new(1. - u - v, u, v);
            let up = weights.dot(relief.max(Vec3::ZERO));
            // Check every intersection, including the last 80% of extra
            // positive growth above nominal full load.
            if dy >= 0.008 {
                sides.0 |= inv > 0.;
                if up > 0. {
                    growth = growth.max(1. - (dy - 0.008) / up);
                }
            } else if dy + 0.8 * up <= -0.008 {
                sides.1 |= inv < 0.;
                let down = -weights.dot(relief);
                if down > 0. {
                    growth = growth.max(1. + (dy + 0.008) / down);
                }
            } else {
                return None;
            }
        }
        (sides.0 && sides.1).then_some(growth)
    }
}

impl Surface {
    fn patch(
        &mut self,
        mut grid: Grid,
        cell: f32,
        shoots: &[usize],
        placements: &[[f32; 8]],
        shoot_mesh: &[[f32; 3]],
    ) {
        // A single protruding tip must not carry a slice of the canopy.

        let supported: Vec<_> = grid
            .keys()
            .copied()
            .filter(|&(x, z)| {
                [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]
                    .iter()
                    .filter(|k| grid.contains_key(*k))
                    .count()
                    >= 2
            })
            .collect();
        if supported.len() < 3 {
            return;
        }
        grid.retain(|k, _| supported.binary_search(k).is_ok());
        settle(&mut grid, cell);
        let coarse_start = self.coarse.len();
        let start = self.samples.len();
        let first = self.indices.len();
        let mut corners = BTreeMap::new();
        for (&(x, z), c) in &grid {
            let mut ring = [[0u32; 2]; 4];
            for (j, key) in [(x, z), (x, z + 1), (x + 1, z + 1), (x + 1, z)]
                .into_iter()
                .enumerate()
            {
                ring[j] = *corners.entry(key).or_insert_with(|| {
                    let (i, k) = key;
                    let adjacent = [(i, k), (i - 1, k), (i, k - 1), (i - 1, k - 1)];
                    let cells: Vec<_> = adjacent.iter().filter_map(|p| grid.get(p)).collect();
                    let n = cells.len() as f32;
                    let mut pos = Vec3::new(i as f32 * cell, 0., k as f32 * cell);
                    let mut y = 0.;
                    let mut depth = 0.;
                    let mut centre = Vec3::ZERO;
                    let mut best = c;
                    for a in cells {
                        centre += a.support;
                        y += a.top;
                        depth += a.depth;
                        if a.peak > best.peak {
                            best = a;
                        }
                    }
                    // Pull the rim toward its supports and round it down.
                    let rim = 1. - n * 0.25;
                    pos = pos.lerp(centre / n, 0.9 * rim);
                    pos.y = y / n;
                    self.pair(pos, depth / n, rim, best.code)
                });
            }
            let centre = self.pair(
                Vec3::new((x as f32 + 0.5) * cell, c.top, (z as f32 + 0.5) * cell),
                c.depth,
                0.,
                c.code,
            );
            // Drop only the interior fan. Both levels share the entire
            // boundary, smoothed supports, normals and beam bindings.
            let [a, b, c, d] = ring;
            self.coarse.extend([
                a[0], b[0], c[0], a[0], c[0], d[0], a[1], c[1], b[1], a[1], d[1], c[1],
            ]);
            for j in 0..4 {
                let a = ring[j];
                let b = ring[(j + 1) % 4];
                self.indices
                    .extend([centre[0], a[0], b[0], centre[1], b[1], a[1]]);
                let neighbor = [(x - 1, z), (x, z + 1), (x + 1, z), (x, z - 1)][j];
                if !grid.contains_key(&neighbor) {
                    let wall = [a[0], a[1], b[1], a[0], b[1], b[0]];
                    self.indices.extend(wall);
                    self.coarse.extend(wall);
                }
            }
        }
        // Fair the connected skin once at bake time. Including wall edges
        // rolls the upper surface into the underside without changing the grid.
        let patch = &mut self.samples[start..];
        let mut sums = vec![(glam::Vec4::ZERO, 0f32); patch.len()];
        for _ in 0..3 {
            sums.fill((glam::Vec4::ZERO, 0.));
            for tri in self.indices[first..].chunks_exact(3) {
                for j in 0..3 {
                    let a = tri[j] as usize - start;
                    let b = &patch[tri[(j + 1) % 3] as usize - start];
                    sums[a].0 += b.base.extend(b.relief);
                    sums[a].1 += 1.;
                }
            }
            for (v, &(sum, n)) in patch.iter_mut().zip(&sums) {
                let q = v.base.extend(v.relief).lerp(sum / n.max(1.), 0.32);
                v.base = q.truncate();
                v.relief = q.w;
            }
        }
        self.round_patch(first, start);
        // Test the actual shoot vertices against both loaded skins. An
        // oriented box also includes empty space between the needles.
        let coarse = Skin::new(&self.samples, &self.coarse[coarse_start..]);
        let mut fine = None;
        for &id in shoots {
            let p = placements[id];
            let origin = Vec3::from_slice(&p);
            let rot = Quat::from_array([p[4], p[5], p[6], p[7]]);
            if shoot_mesh.is_empty() {
                continue;
            }
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            let mut threshold = |skin: &Skin| {
                shoot_mesh.iter().try_fold(0.0_f32, |growth, &v| {
                    let point = origin + rot * (Vec3::from(v) * p[3]);
                    lo = lo.min(point);
                    hi = hi.max(point);
                    Some(growth.max(skin.required_growth(point)?))
                })
            };
            if let Some(a) = threshold(&coarse)
                && let Some(b) = threshold(
                    fine.get_or_insert_with(|| Skin::new(&self.samples, &self.indices[first..])),
                )
            {
                self.buried.push(id as u32);
                self.burial.push([
                    (a.max(b) * 30.).ceil().clamp(1., 30.) as u8,
                    required_cover(lo, hi),
                ]);
            }
        }
        for tri in self.indices[first..].chunks_exact(3) {
            let point = |j: u32| {
                let v = &self.samples[j as usize];
                v.base + Vec3::Y * v.relief
            };
            let a = point(tri[0]);
            let normal = (point(tri[1]) - a).cross(point(tri[2]) - a);
            for &j in tri {
                self.samples[j as usize].normal += normal;
            }
        }
        for v in &mut self.samples[start..] {
            v.normal = v.normal.try_normalize().unwrap_or(Vec3::Y);
        }
    }
    // Both incident faces must agree to split an edge. Use the full-load
    // dihedral angle so flat areas stay cheap and the decision never changes
    // as snow accumulates. All interpolation includes the unloaded surface.
    fn round_patch(&mut self, first: usize, start: usize) {
        let triangles = self.indices.split_off(first);
        let mut edges = BTreeMap::new();
        let key = |a: u32, b: u32| (a.min(b), a.max(b));
        let point = |id: u32| {
            let v = &self.samples[id as usize];
            v.base.extend(v.relief)
        };
        let mut splits = BTreeMap::new();
        for face in triangles.chunks_exact(3) {
            let full = |i: usize| {
                let p = point(face[i]);
                p.truncate() + Vec3::Y * p.w
            };
            let n = (full(1) - full(0))
                .cross(full(2) - full(0))
                .normalize_or_zero();
            for j in 0..3 {
                let (a, b) = key(face[j], face[(j + 1) % 3]);
                let q = point(face[(j + 2) % 3]);
                if let Some((normal, other)) = edges.insert((a, b), (n, q)) {
                    if n.dot(normal) < 0.91 {
                        let mid = (point(a) + point(b)) * 0.375 + (q + other) * 0.125;
                        splits.insert((a, b), mid);
                    }
                }
            }
        }
        let mut ids = BTreeMap::new();
        for ((a, b), mid) in splits {
            ids.insert((a, b), self.samples.len() as u32);
            self.samples.push(Sample {
                base: mid.truncate(),
                relief: mid.w,
                normal: Vec3::ZERO,
                code: self.samples[a as usize].code,
            });
        }
        for face in triangles.chunks_exact(3) {
            let mid = [0, 1, 2].map(|j| ids.get(&key(face[j], face[(j + 1) % 3])).copied());
            let Some(j) = (0..3).find(|&i| mid[i].is_some() && mid[(i + 2) % 3].is_none()) else {
                if let [Some(x), Some(y), Some(z)] = mid {
                    self.indices
                        .extend([face[0], x, z, face[1], y, x, face[2], z, y, x, y, z]);
                } else {
                    self.indices.extend_from_slice(face);
                }
                continue;
            };
            let [a, b, c] = [0, 1, 2].map(|i| face[(j + i) % 3]);
            let x = mid[j].unwrap();
            self.indices.extend([a, x, c]);
            if let Some(y) = mid[(j + 1) % 3] {
                self.indices.extend([x, b, y, x, y, c]);
            } else {
                self.indices.extend([x, b, c]);
            }
        }
        // Relax the old corners as well as the newly inserted points. The
        // coarse mesh uses these same relaxed anchors at the transition.
        let mut sums = vec![(glam::Vec4::ZERO, 0f32); self.samples.len() - start];
        for tri in self.indices[first..].chunks_exact(3) {
            for j in 0..3 {
                let v = &self.samples[tri[(j + 1) % 3] as usize];
                let entry = &mut sums[tri[j] as usize - start];
                entry.0 += v.base.extend(v.relief);
                entry.1 += 1.;
            }
        }
        for (v, (sum, count)) in self.samples[start..].iter_mut().zip(sums) {
            let q = v.base.extend(v.relief).lerp(sum / count.max(1.), 0.38);
            v.base = q.truncate();
            v.relief = q.w;
        }
    }

    fn pair(&mut self, base: Vec3, depth: f32, rim: f32, code: u32) -> [u32; 2] {
        let i = self.samples.len() as u32;
        for relief in [
            depth * (1. - rim * rim) - 0.025 * rim,
            -0.086 - 0.24 * depth + 0.032 * rim,
        ] {
            self.samples.push(Sample {
                base,
                relief,
                normal: Vec3::ZERO,
                code,
            });
        }
        [i, i + 1]
    }
}

pub(crate) fn bake(
    tree: Option<&Tree>,
    placements: &[[f32; 8]],
    bindings: &[u32],
    max_cells: usize,
    shoot_mesh: &[[f32; 3]],
) -> [Surface; 2] {
    let cell = 0.20_f32;
    let mut groups = BTreeMap::new();
    let mut count = 0;
    let mut surface = Surface::default();
    // Work from the sky down. One upper support envelope per primary
    // branch replaces the stack of overlapping height bands.
    let mut tips: Vec<_> = placements
        .iter()
        .enumerate()
        .map(|(id, p)| {
            let dir = Quat::from_array([p[4], p[5], p[6], p[7]]) * Vec3::X;
            let point = Vec3::from_slice(p) + dir * (p[3] * 0.42);
            (id, point)
        })
        .collect();
    tips.sort_unstable_by(|a, b| b.1.y.total_cmp(&a.1.y).then(a.0.cmp(&b.0)));
    for (id, point) in tips {
        let p = &placements[id];
        let code = bindings[id];
        let axis = tree.and_then(|t| t.bough(code));
        let layer = if axis.is_none() {
            (point.y / 0.85).floor() as i32
        } else {
            0
        };
        let (grid, shoots) = groups
            .entry((axis, layer))
            .or_insert_with(|| (Grid::new(), Vec::new()));
        shoots.push(id);
        let radius = (p[3] * 0.85 + 0.105).clamp(0.18, 0.33).max(cell * 0.96);
        let reach = (radius / cell).ceil() as i32;
        let i = (point.x / cell).floor() as i32;
        let k = (point.z / cell).floor() as i32;
        for x in i - reach..=i + reach {
            for z in k - reach..=k + reach {
                let dx = (x as f32 + 0.5) * cell - point.x;
                let dz = (z as f32 + 0.5) * cell - point.z;
                let w = 1. - (dx * dx + dz * dz) / (radius * radius);
                if w <= 0. {
                    continue;
                }
                let c = grid.entry((x, z)).or_default();
                if c.weight == 0. {
                    count += 1;
                    // Leave the underlying material coverage intact if a
                    // sparse oversized canopy would exhaust the shared buffers.
                    if count > max_cells {
                        return Default::default();
                    }
                }
                if c.hits == 0 {
                    c.ceiling = point.y;
                } else if point.y < c.ceiling - 0.34 {
                    // Ignore unsupported outliers above the first genuine
                    // cluster, then stop at that cluster for this column.
                    if c.hits >= 3 && c.weight >= 1.45 && c.peak >= 0.46 {
                        continue;
                    }
                    *c = Column {
                        ceiling: point.y,
                        ..Default::default()
                    };
                }
                c.hits += 1;
                c.weight += w;
                c.support += point * w;
                if w > c.peak {
                    c.peak = w;

                    c.code = code;
                }
            }
        }
    }
    for ((axis, _), (mut grid, shoots)) in groups {
        let first = surface.samples.len();
        // Connected support in 3D. Adjacent projections can belong to two
        // different floors of a crown. Never bridge a step with a wall.
        grid.retain(|_, c| c.hits >= 3 && c.weight >= 1.45 && c.peak >= 0.46);
        while let Some((key, column)) = grid.pop_first() {
            let mut island = Grid::new();
            let mut stack = vec![(key, column)];
            while let Some(((x, z), c)) = stack.pop() {
                let h = c.support.y / c.weight;
                for k in [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)] {
                    if grid
                        .get(&k)
                        .is_some_and(|v| (v.support.y / v.weight - h).abs() < cell * 0.78 + 0.035)
                    {
                        stack.push((k, grid.remove(&k).unwrap()));
                    }
                }
                island.insert((x, z), c);
            }
            if island.len() >= 4 {
                surface.patch(island, cell, &shoots, placements, shoot_mesh);
            }
        }
        if let (Some(tree), Some(axis)) = (tree, axis) {
            for v in &mut surface.samples[first..] {
                v.code = tree.bind_bough(axis, v.base);
            }
        }
    }
    let mut records: Vec<_> = surface
        .buried
        .drain(..)
        .zip(surface.burial.drain(..))
        .collect();
    records.sort_unstable();
    records.dedup_by_key(|r| r.0);
    (surface.buried, surface.burial) = records.into_iter().unzip();
    let mut coarse = Surface {
        indices: std::mem::take(&mut surface.coarse),
        buried: surface.buried.clone(),
        burial: surface.burial.clone(),
        ..Default::default()
    };
    let mut remap = vec![None; surface.samples.len()];
    for i in &mut coarse.indices {
        let index = *i as usize;
        *i = *remap[index].get_or_insert_with(|| {
            coarse.samples.push(surface.samples[index].clone());
            coarse.samples.len() as u32 - 1
        });
    }
    [surface, coarse]
}
