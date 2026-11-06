//! Sparse uniform-resolution boundary extraction. Empty/full octants are pruned;
//! all intersecting cells share a lattice and tetrahedra, avoiding LOD cracks.
use super::*;
use std::collections::{BTreeMap, HashMap};
type Grid = [i32; 3];
type Edge = (Grid, Grid);
pub(crate) struct SurfaceMesh {
    pub positions: Vec<DVec3>,
    pub triangles: Vec<[u32; 3]>,
    pub sites: Vec<(usize, f64)>,
    pub keys: Vec<String>,
    pub uv: Vec<[f32; 3]>,
}
struct Extract<'a> {
    field: &'a Skin,
    mesh: SurfaceMesh,
    samples: HashMap<Grid, f64>,
    edges: HashMap<Edge, u32>,
    visited: usize,
}
impl Skin {
    pub fn mesh(&self) -> Result<SurfaceMesh> {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for c in &self.capsules {
            let r = c.envelope() + self.margin + self.cell * 2.;
            lo = lo.min(c.a.min(c.a + c.ab) - DVec3::splat(r));
            hi = hi.max(c.a.max(c.a + c.ab) + DVec3::splat(r));
        }
        let start = (lo / self.cell).floor().as_ivec3().to_array();
        let count = ((hi - lo).max_element() / self.cell).ceil() + 4.;
        if !count.is_finite() || count > 1_048_576. {
            return Err(invalid(
                "Cable lattice precision budget exceeded; increase cell size",
            ));
        }
        let size = (count as u32).next_power_of_two();
        let mut e = Extract {
            field: self,
            mesh: SurfaceMesh {
                positions: vec![],
                triangles: vec![],
                sites: vec![],
                keys: vec![],
                uv: vec![],
            },
            samples: HashMap::new(),
            edges: HashMap::new(),
            visited: 0,
        };
        e.cell(start, size)?;
        if e.mesh.triangles.is_empty() {
            return Err(invalid("Cable lattice has no surface; decrease cell size"));
        }
        e.mesh.refine_knots(self)?;
        Ok(e.mesh)
    }
}
impl Extract<'_> {
    fn position(&self, g: Grid) -> DVec3 {
        DVec3::new(g[0] as f64, g[1] as f64, g[2] as f64) * self.field.cell
    }
    fn value(&mut self, g: Grid) -> f64 {
        if let Some(v) = self.samples.get(&g) {
            return *v;
        }
        let d = self.field.sample(self.position(g)).d;
        self.samples.insert(g, d);
        d
    }
    fn cell(&mut self, start: Grid, size: u32) -> Result<()> {
        self.visited += 1;
        if self.visited > 2_000_000 {
            return Err(invalid(format!(
                "Cable sparse lattice budget exceeded (cell {}m, derivative bound {}); revise sampling or cell size",
                self.field.cell, self.field.lipschitz
            )));
        }
        let center = self.position(start) + DVec3::splat(size as f64 * self.field.cell * 0.5);
        let bound = size as f64 * self.field.cell * 0.8660254037844386 * self.field.lipschitz
            + self.field.error * 2.;
        if self.field.sample(center).d.abs()
            > bound
                + self
                    .field
                    .detail_bound(center, size as f64 * self.field.cell * 0.5)
        {
            return Ok(());
        }
        if size > 1 {
            let half = (size / 2) as i32;
            for z in [0, half] {
                for y in [0, half] {
                    for x in [0, half] {
                        self.cell([start[0] + x, start[1] + y, start[2] + z], size / 2)?;
                    }
                }
            }
            return Ok(());
        }
        let offsets = [
            [0, 0, 0],
            [1, 0, 0],
            [1, 1, 0],
            [0, 1, 0],
            [0, 0, 1],
            [1, 0, 1],
            [1, 1, 1],
            [0, 1, 1],
        ];
        let g = offsets.map(|p| [start[0] + p[0], start[1] + p[1], start[2] + p[2]]);
        let values = g.map(|v| self.value(v));
        if values.iter().all(|v| *v >= 0.) || values.iter().all(|v| *v < 0.) {
            return Ok(());
        }
        for tet in [
            [0, 1, 2, 6],
            [0, 2, 3, 6],
            [0, 3, 7, 6],
            [0, 7, 4, 6],
            [0, 4, 5, 6],
            [0, 5, 1, 6],
        ] {
            let inside: Vec<usize> = tet.iter().copied().filter(|i| values[*i] < 0.).collect();
            let outside: Vec<usize> = tet.iter().copied().filter(|i| values[*i] >= 0.).collect();
            match inside.len() {
                1 | 3 => {
                    let (tip, opposite) = if inside.len() == 1 {
                        (inside[0], &outside)
                    } else {
                        (outside[0], &inside)
                    };
                    let a = self.edge(g[tip], g[opposite[0]], values[tip], values[opposite[0]])?;
                    let b = self.edge(g[tip], g[opposite[1]], values[tip], values[opposite[1]])?;
                    let c = self.edge(g[tip], g[opposite[2]], values[tip], values[opposite[2]])?;
                    self.face([a, b, c])?;
                }
                2 => {
                    let mut q = [0; 4];
                    for (slot, (a, b)) in [
                        (inside[0], outside[0]),
                        (inside[0], outside[1]),
                        (inside[1], outside[1]),
                        (inside[1], outside[0]),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        q[slot] = self.edge(g[a], g[b], values[a], values[b])?;
                    }
                    self.face([q[0], q[1], q[2]])?;
                    self.face([q[0], q[2], q[3]])?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn edge(&mut self, a: Grid, b: Grid, da: f64, db: f64) -> Result<u32> {
        let t = (da / (da - db)).clamp(0., 1.);
        let key = if t < 1e-7 {
            (a, a)
        } else if t > 1. - 1e-7 {
            (b, b)
        } else if a < b {
            (a, b)
        } else {
            (b, a)
        };
        if let Some(index) = self.edges.get(&key) {
            return Ok(*index);
        }
        if self.mesh.positions.len() >= 600_000 {
            return Err(invalid(
                "Cable boundary vertex budget exceeded; increase cell size",
            ));
        }
        let mut p = if key.0 == key.1 {
            self.position(key.0)
        } else {
            self.position(a).lerp(self.position(b), t)
        };
        if key.0 != key.1 && self.field.sample(p).d.abs() > self.field.error {
            let mut lo = 0.;
            let mut hi = 1.;
            for _ in 0..20 {
                let mid = (lo + hi) * 0.5;
                p = self.position(a).lerp(self.position(b), mid);
                let d = self.field.sample(p).d;
                if d.abs() <= self.field.error {
                    break;
                }
                if (d < 0.) == (da < 0.) {
                    lo = mid
                } else {
                    hi = mid
                }
            }
        }
        if !p.is_finite() || p.abs().max_element() > 10000. {
            return Err(invalid("Cable boundary exceeds coordinate domain"));
        }
        let hit = self.field.sample(p);
        let index = self.mesh.positions.len() as u32;
        self.mesh.positions.push(p);
        self.mesh.sites.push((hit.organ, hit.u));
        self.mesh.uv.push(hit.uv);
        let address=format!(
            "bundle-grid-v1:{}:{:?}:{:?}",
            self.field.cell.to_bits(),
            key.0,
            key.1
        );
        self.mesh.keys.push(self.field.address.as_ref().map_or_else(||address.clone(),|a|format!("network:{a}:{address}")));
        self.edges.insert(key, index);
        Ok(index)
    }
    fn face(&mut self, mut f: [u32; 3]) -> Result<()> {
        if f[0] == f[1] || f[1] == f[2] || f[2] == f[0] {
            return Ok(());
        }
        let [a, b, c] = f.map(|i| self.mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        if n.length_squared() < 1e-24 {
            return Ok(());
        }
        if n.dot(self.field.sample((a + b + c) / 3.).g) < 0. {
            f.swap(1, 2)
        }
        if self.mesh.triangles.len() >= 1_200_000 {
            return Err(invalid(
                "Cable boundary triangle budget exceeded; increase cell size",
            ));
        }
        self.mesh.triangles.push(f);
        Ok(())
    }
}

impl SurfaceMesh {
    fn refine_knots(&mut self, field: &Skin) -> Result<()> {
        for level in 0..3 {
            let mut edges = BTreeMap::new();
            for f in &self.triangles {
                for [a, b] in [[f[0], f[1]], [f[1], f[2]], [f[2], f[0]]] {
                    if field.detail_level(
                        (self.positions[a as usize] + self.positions[b as usize]) * 0.5,
                    ) > level
                    {
                        edges.entry((a.min(b), a.max(b))).or_insert(0u32);
                    }
                }
            }
            if edges.is_empty() {
                break;
            }
            if self.positions.len() + edges.len() > 600_000 {
                return Err(invalid(
                    "Knot detail exceeds macro vertex budget; reduce local refinement",
                ));
            }
            for (&(a, b), index) in &mut edges {
                let p = field.project_detail(
                    (self.positions[a as usize] + self.positions[b as usize]) * 0.5,
                )?;
                if !p.is_finite() || p.abs().max_element() > 10000. {
                    return Err(invalid("Knot detail exceeds coordinate domain"));
                }
                let h = field.sample(p);
                *index = self.positions.len() as u32;
                self.positions.push(p);
                self.sites.push((h.organ, h.u));
                self.uv.push(h.uv);
                let (a, b) = if self.keys[a as usize] < self.keys[b as usize] {
                    (a, b)
                } else {
                    (b, a)
                };
                self.keys.push(format!(
                    "bundle-knot-v1:{level}:{}",
                    crate::character_editor::sha256(
                        format!("{}\0{}", self.keys[a as usize], self.keys[b as usize]).as_bytes()
                    )
                ));
            }
            let faces = std::mem::take(&mut self.triangles);
            for [a, b, c] in faces {
                let edge = |x: u32, y: u32| edges.get(&(x.min(y), x.max(y))).copied();
                let sub = match (edge(a, b), edge(b, c), edge(c, a)) {
                    (None, None, None) => vec![[a, b, c]],
                    (Some(x), None, None) => vec![[a, x, c], [x, b, c]],
                    (None, Some(y), None) => vec![[b, y, a], [y, c, a]],
                    (None, None, Some(z)) => vec![[c, z, b], [z, a, b]],
                    (Some(x), Some(y), None) => vec![[b, y, x], [a, x, c], [x, y, c]],
                    (Some(x), None, Some(z)) => vec![[a, x, z], [x, b, c], [x, c, z]],
                    (None, Some(y), Some(z)) => vec![[c, z, y], [a, b, z], [b, y, z]],
                    (Some(x), Some(y), Some(z)) => vec![[a, x, z], [x, b, y], [z, y, c], [x, y, z]],
                };
                self.triangles.extend(sub);
                if self.triangles.len() > 1_200_000 {
                    return Err(invalid(
                        "Knot detail exceeds macro triangle budget; reduce local refinement",
                    ));
                }
            }
        }
        Ok(())
    }
}
