//! Small posed solids. Coordinates are metres in the moving support frame.
//! Positive rest tetrahedra supply lumped mass, bulk energy and the render boundary.
use crate::model::{Result, invalid};
use glam::DVec3 as V;
use std::collections::{BTreeMap, BTreeSet};

const SUBSTEPS: usize = 4;
const H: f64 = 1. / (60 * SUBSTEPS) as f64;

#[derive(Default)]
pub(super) struct Domain {
    pub points: Vec<V>,
    pub fixed: BTreeSet<usize>,
    pub cells: Vec<[usize; 4]>,
    pub probe: usize,
}

impl Domain {
    // Extrude a triangle to a prism. Sort the local indices so neighbours
    // choose the same diagonal even at the angular seam.
    pub fn prism(&mut self, mut base: [usize; 3], stride: usize) {
        base.sort_unstable();
        let [a, b, c] = base;
        let [d, e, f] = base.map(|i| i + stride);
        self.cells
            .extend([[a, b, c, f], [a, b, e, f], [a, d, e, f]]);
    }
}

struct Edge {
    i: usize,
    j: usize,
    length: f64,
    lambda: f64,
}
struct Cell {
    ids: [usize; 4],
    volume: f64,
    lambda: f64,
}

pub(super) struct Solid {
    pub x: Vec<V>,
    pub rest: Vec<V>,
    pub probe: usize,
    pub faces: Vec<[u32; 3]>,
    pub mass: f64,
    pub volume: f64,
    cells: Vec<Cell>,
    edges: Vec<Edge>,
    w: Vec<f64>,
    velocity: Vec<V>,
    old: Vec<V>,
}

fn volume([a, b, c, d]: [V; 4]) -> f64 {
    (b - a).cross(c - a).dot(d - a) / 6.
}

impl Solid {
    pub fn new(domain: Domain, density: f64) -> Result<Self> {
        let Domain {
            points: x,
            fixed,
            cells: indices,
            probe,
        } = domain;
        let n = x.len();
        if n > 256 || probe >= n || fixed.contains(&probe) {
            return Err(invalid("Invalid tissue sample or probe"));
        }
        let mut cells = Vec::new();
        let mut boundary = BTreeMap::new();
        let mut pairs = BTreeSet::new();
        let mut masses = vec![0.; n];
        let mut total = 0.;
        for mut ids in indices {
            let v = volume(ids.map(|i| x[i]));
            if !v.is_finite() || v.abs() < 1e-14 {
                return Err(invalid("Degenerate tissue element in this pose"));
            }
            if v < 0. {
                ids.swap(1, 2);
            }
            let v = v.abs();
            total += v;
            for i in ids {
                masses[i] += density * v / 4.;
                for j in ids {
                    if i < j {
                        pairs.insert((i, j));
                    }
                }
            }
            let [a, b, c, d] = ids;
            for face in [[a, c, b], [a, b, d], [a, d, c], [b, c, d]] {
                let mut key = face;
                key.sort_unstable();
                if let Some(other) = boundary.remove(&key) {
                    let [u, v, w]: [usize; 3] = other;
                    if [[u, v, w], [v, w, u], [w, u, v]].contains(&face) {
                        return Err(invalid(
                            "Folded tissue section. Choose another pose or bundle",
                        ));
                    }
                } else {
                    boundary.insert(key, face);
                }
            }
            cells.push(Cell {
                ids,
                volume: v,
                lambda: 0.,
            });
        }
        let w = masses
            .iter()
            .enumerate()
            .map(|(i, m)| if fixed.contains(&i) { 0. } else { 1. / m })
            .collect();
        let edges = pairs
            .into_iter()
            .map(|(i, j)| Edge {
                i,
                j,
                length: x[i].distance(x[j]),
                lambda: 0.,
            })
            .collect();
        Ok(Self {
            rest: x.clone(),
            old: x.clone(),
            x,
            velocity: vec![V::ZERO; n],
            w,
            edges,
            cells,
            probe,
            faces: boundary
                .into_values()
                .map(|face| face.map(|i| i as u32))
                .collect(),
            mass: total * density,
            volume: total,
        })
    }

    pub fn volumes(&self) -> (f64, f64) {
        self.cells.iter().fold((0., 1.), |(sum, min), c| {
            let v = volume(c.ids.map(|i| self.x[i]));
            (sum + v, min.min(v / c.volume))
        })
    }

    pub fn tick(&mut self, accel: V, force: V, stiffness: f64, damping: f64) -> Result<()> {
        let drag = (-damping * H).exp();
        let alpha = 1. / (stiffness * H * H);
        for _ in 0..SUBSTEPS {
            self.old.copy_from_slice(&self.x);
            for (i, p) in self.x.iter_mut().enumerate() {
                if self.w[i] == 0. {
                    continue;
                }
                let external = if i == self.probe {
                    force * self.w[i]
                } else {
                    V::ZERO
                };
                *p += self.velocity[i] * (drag * H) + (accel + external) * (H * H);
            }
            for e in &mut self.edges {
                e.lambda = 0.;
            }
            for c in &mut self.cells {
                c.lambda = 0.;
            }
            for _ in 0..8 {
                for e in &mut self.edges {
                    let (i, j) = (e.i, e.j);
                    let delta = self.x[i] - self.x[j];
                    let l = delta.length();
                    if l < 1e-12 {
                        continue;
                    }
                    let dl = (e.length - l - alpha * e.lambda) / (self.w[i] + self.w[j] + alpha);
                    e.lambda += dl;
                    let correction = delta * (dl / l);
                    self.x[i] += self.w[i] * correction;
                    self.x[j] -= self.w[j] * correction;
                }
                for c in &mut self.cells {
                    let [a, b, cx, d] = c.ids.map(|i| self.x[i]);
                    let (u, v, t) = (b - a, cx - a, d - a);
                    let b = v.cross(t) / 6.;
                    let c_grad = t.cross(u) / 6.;
                    let d = u.cross(v) / 6.;
                    let gradients = [-b - c_grad - d, b, c_grad, d];
                    // E_bulk = K (V - V0)^2 / (2 V0).
                    let compliance = c.volume / (350_000. * H * H);
                    let mut denom = compliance;
                    for (i, g) in c.ids.into_iter().zip(gradients) {
                        denom += self.w[i] * g.length_squared();
                    }
                    let dl = (c.volume - u.dot(b) - compliance * c.lambda) / denom;
                    c.lambda += dl;
                    for (i, g) in c.ids.into_iter().zip(gradients) {
                        self.x[i] += g * (dl * self.w[i]);
                    }
                }
            }
            for (i, p) in self.x.iter().enumerate() {
                self.velocity[i] = (*p - self.old[i]) / H;
                if !p.is_finite() || p.distance(self.rest[i]) > 0.25 {
                    return Err(invalid(
                        "Unstable tissue motion. Reduce load or acceleration",
                    ));
                }
            }
            if self.volumes().1 < 0.05 {
                return Err(invalid("Tissue element collapsed. Reduce loading"));
            }
        }
        Ok(())
    }
}
