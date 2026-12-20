//! A local receiver per branch, generated in rest space. The grid describes
//! relative retention, not a second inventory of water. The weather column
//! supplies the live depth and melt, shared by all instances of this pack.
use super::contact::wood::Tree;
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

#[derive(Default)]
struct Column {
    weight: f32,
    support: Vec3,
    top: f32,
    code: u32,
    peak: f32,
    depth: f32,
}
type Key = (i32, i32);
type Grid = BTreeMap<Key, Column>;

pub(crate) struct Sample {
    pub base: Vec3,
    pub relief: f32,
    pub normal: Vec3,
    pub code: u32,
}
#[derive(Default)]
pub(crate) struct Surface {
    pub samples: Vec<Sample>,
    pub indices: Vec<u32>,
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
            c.top = c.support.y;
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

impl Surface {
    fn patch(&mut self, mut grid: Grid, cell: f32) {
        settle(&mut grid, cell);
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
                    pos = pos.lerp(centre / n, 0.53 * rim);
                    pos.y = y / n + 0.055;
                    self.pair(pos, depth / n, rim, best.code)
                });
            }
            let centre = self.pair(
                Vec3::new(
                    (x as f32 + 0.5) * cell,
                    c.top + 0.055,
                    (z as f32 + 0.5) * cell,
                ),
                c.depth,
                0.,
                c.code,
            );
            for j in 0..4 {
                let a = ring[j];
                let b = ring[(j + 1) % 4];
                self.indices
                    .extend([centre[0], a[0], b[0], centre[1], b[1], a[1]]);
                let neighbor = [(x - 1, z), (x, z + 1), (x + 1, z), (x, z - 1)][j];
                if !grid.contains_key(&neighbor) {
                    self.indices.extend([a[0], a[1], b[1], a[0], b[1], b[0]]);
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
                let q = v.base.extend(v.relief).lerp(sum / n.max(1.), 0.42);
                v.base = q.truncate();
                v.relief = q.w;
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
    fn pair(&mut self, base: Vec3, depth: f32, rim: f32, code: u32) -> [u32; 2] {
        let i = self.samples.len() as u32;
        for relief in [depth * (1. - rim) - 0.08 * rim, -0.038 - 0.08 * rim] {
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
    cell: f32,
    max_cells: usize,
) -> Surface {
    let mut groups = BTreeMap::new();
    // A bough can carry branches above one another. Separate its tip
    // layers before projecting onto XZ so an overhang cannot pull the
    // receiver underneath it up into a vertical curtain.
    let mut layers: BTreeMap<Option<usize>, Vec<f32>> = BTreeMap::new();
    let mut count = 0;
    let mut surface = Surface::default();
    for (p, &code) in placements.iter().zip(bindings) {
        let dir = Quat::from_array([p[4], p[5], p[6], p[7]]) * Vec3::X;
        let point = Vec3::from_slice(p) + dir * (p[3] * 0.52);
        let axis = tree.and_then(|t| t.bough(code));
        let bands = layers.entry(axis).or_default();
        let layer = if axis.is_none() {
            (point.y / 0.48).floor() as i32
        } else {
            let (id, delta) = bands
                .iter()
                .enumerate()
                .map(|(id, y)| (id, (point.y - y).abs()))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, f32::INFINITY));
            if delta > 0.48 {
                bands.push(point.y);
                (bands.len() - 1) as i32
            } else {
                id as i32
            }
        };
        let grid = groups.entry((axis, layer)).or_insert_with(Grid::new);
        let radius = (p[3] * 0.95 + 0.12).clamp(0.23, 0.42).max(cell * 0.92);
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
                        return Surface::default();
                    }
                }
                c.weight += w;
                c.support += point * w;
                if w > c.peak {
                    c.peak = w;
                    c.code = code;
                }
            }
        }
    }
    for ((axis, _), grid) in groups {
        let first = surface.samples.len();
        surface.patch(grid, cell);
        if let (Some(tree), Some(axis)) = (tree, axis) {
            for v in &mut surface.samples[first..] {
                v.code = tree.bind_bough(axis, v.base);
            }
        }
    }
    surface
}
