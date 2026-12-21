//! Move the hydraulic state between aligned grids without making a new
//! pressure front at the edge of a travelling patch.
use super::{COUNT, Level, RATIO, SIDE, WET, children, parent, xy};
use glam::{IVec2, Vec2};

// Interpolate discharge between opposite faces, then split it by width.
// Adjacent subcells share the same flux with opposite signs. Each outer
// face sums back to the parent and a uniform current stays uniform.
pub(super) fn subcell_faces(p: IVec2, faces: [f32; 4]) -> [f32; 4] {
    let n = RATIO as f32;
    let at = |axis: usize, k: i32| {
        let t = k as f32 / n;
        (faces[axis] * t - faces[axis + 1] * (1. - t)) / n
    };
    [at(0, p.x + 1), -at(0, p.x), at(2, p.y + 1), -at(2, p.y)]
}

impl Level {
    pub(crate) fn inherit(&mut self, i: usize, old: &Level, j: usize) {
        self.assign(i, old.inventory(j));
        self.faces[i] = old.faces[j];
    }

    // Store a single net discharge for each shared face. Rebuilds and
    // velocity queries use the same state, including the cross-grid pipes.
    pub(crate) fn record_faces(&mut self) {
        let flux = &self.grid.water.flux;
        self.faces.fill([0.; 4]);
        for i in 0..COUNT {
            if !self.active[i] {
                continue;
            }
            for (face, j) in [(0, i + 1), (2, i + SIDE)] {
                if j >= COUNT || (face == 0 && j % SIDE == 0) || !self.active[j] {
                    continue;
                }
                let q = flux[i][face] - flux[j][face + 1];
                self.faces[i][face] = q;
                self.faces[j][face + 1] = -q;
            }
        }
    }

    pub(crate) fn record_links(&mut self, outer: &mut Level) {
        for link in &self.links {
            let c = link.cells;
            self.faces[c.fine][c.face] = link.flux;
            outer.faces[c.coarse][c.face ^ 1] -= link.flux;
        }
    }

    pub(crate) fn velocity(&self, i: usize) -> Vec2 {
        super::super::face_velocity(&self.grid, i, self.faces[i])
    }

    fn restore_flux(&mut self, old: &Level) {
        for (i, out) in self.grid.water.flux.iter_mut().enumerate() {
            // The ordinary solver owns only local faces and masks the rest
            // in its flux pass. Never inject old momentum from a dry bed.
            *out = if self.active[i] && self.grid.water.depth[i] > WET {
                self.faces[i].map(|q| q.max(0.))
            } else {
                [0.; 4]
            };
            // Preserve even counter-flowing pipes on unchanged local faces.
            let p = self.start + xy(i);
            if self.active[i]
                && let Some(j) = old.index(p)
                && old.active[j]
            {
                for (face, d) in super::DIRECTIONS.into_iter().enumerate() {
                    if old.index(p + d).is_some_and(|k| old.active[k]) {
                        out[face] = old.grid.water.flux[j][face];
                    }
                }
            }
        }
        for link in &mut self.links {
            let c = link.cells;
            link.flux = self.faces[c.fine][c.face];
        }
    }

    fn head(&self, i: usize) -> f64 {
        f64::from(self.grid.columns[i].height) + f64::from(self.grid.water.depth[i])
    }
}

// Recover the old surface only on a change of resolution. At a shoreline,
// keep the conservative fill of the lowest children instead of lifting a
// thin film to the height of a lake on the other side of a bank.
fn previous_head(old: &[Level], l: usize, p: IVec2) -> Option<f64> {
    if let Some(i) = old[l].index(p) {
        if old[l].active[i] {
            return None;
        }
        let fine = &old[l - 1];
        let mut sum = 0.;
        for child in children(p) {
            let j = fine.index(child)?;
            if !fine.active[j] || fine.grid.water.depth[j] <= WET {
                return None;
            }
            sum += fine.head(j);
        }
        Some(sum / f64::from(RATIO * RATIO))
    } else {
        let outer = old.get(l + 1)?;
        let j = outer.index(parent(p))?;
        (outer.active[j] && outer.grid.water.depth[j] > WET).then(|| outer.head(j))
    }
}

#[derive(Clone, Copy, Default)]
struct Correction {
    shift: f64,
    capacity: f64,
    volume: f64,
    weight: f64,
}

fn root(indices: &mut [usize], mut i: usize) -> usize {
    while indices[i] != i {
        indices[i] = indices[indices[i]];
        i = indices[i];
    }
    i
}

// A parent samples a different bed than its children. Merely conserving
// depth times area therefore creates a step in the free surface. Project the
// change onto the old head, subtracting its volume-weighted offset within
// each connected pool. A flat flooded lake gets one common level shift.
// Never move water across a dry face or use the immobile film as capacity.
pub(crate) fn reconcile(old: &[Level], levels: &mut [Level]) {
    let n = levels.len() * COUNT;
    let mut changes = vec![Correction::default(); n];
    let mut changed = false;
    for (l, level) in levels.iter_mut().enumerate() {
        level.restore_flux(&old[l]);
        for i in 0..COUNT {
            let depth = level.grid.water.depth[i];
            if !level.active[i] || depth <= WET {
                continue;
            }
            let change = &mut changes[l * COUNT + i];
            // Reserve room for both the local shift and its compensation.
            change.capacity = f64::from(((depth - WET) * 0.45).min(level.grid.cell * 0.25));
            if let Some(head) = previous_head(old, l, level.start + xy(i)) {
                change.shift = (head - level.head(i)).clamp(-change.capacity, change.capacity);
                changed |= change.shift != 0.;
            }
        }
    }
    if !changed {
        return;
    }
    let mut pools: Vec<_> = (0..n).collect();
    let mut join = |a: usize, b: usize| {
        if changes[a].capacity == 0. || changes[b].capacity == 0. {
            return;
        }
        let x = &levels[a / COUNT];
        let y = &levels[b / COUNT];
        let (i, j) = (a % COUNT, b % COUNT);
        let lower = x.head(i).min(y.head(j));
        let sill = x.grid.columns[i].height.max(y.grid.columns[j].height);
        if lower > f64::from(sill) + f64::from(WET) {
            let u = root(&mut pools, a);
            let v = root(&mut pools, b);
            pools[v] = u;
        }
    };
    for (l, level) in levels.iter().enumerate() {
        let start = l * COUNT;
        for i in 0..COUNT {
            if i % SIDE != 0 {
                join(start + i - 1, start + i);
            }
            if i >= SIDE {
                join(start + i - SIDE, start + i);
            }
        }
        for link in &level.links {
            join(start + link.cells.fine, start + COUNT + link.cells.coarse);
        }
    }
    for k in 0..n {
        let pool = root(&mut pools, k);
        pools[k] = pool;
        let area = f64::from(levels[k / COUNT].grid.cell).powi(2);
        changes[pool].volume += changes[k].shift * area;
        changes[pool].weight += changes[k].capacity * area;
    }
    for k in 0..n {
        let change = changes[k];
        if change.capacity > 0. {
            let pool = changes[pools[k]];
            let delta = change.shift - change.capacity * (pool.volume / pool.weight);
            if delta != 0. {
                let level = &mut levels[k / COUNT];
                let i = k % COUNT;
                let mut stock = level.inventory(i);
                stock.liquid += delta;
                level.assign(i, stock);
            }
        }
    }
}
