//! Nested shallow-water grids. Each column owns its area exactly once.
//! The interior of a coarser grid is a hole, not a second simulation of
//! the refined area. Shared faces exchange cubic metres, never depths.
use super::{Grid, WET, Water};
use crate::earthwork::{Document, Site};
use crate::render::Vertex;
use glam::{IVec2, Vec2};

mod transfer;
pub(crate) use transfer::reconcile;

pub(crate) const SIDE: usize = 32;
pub(crate) const RATIO: i32 = 4;

#[derive(Default, Clone, Copy)]
pub(crate) struct Stores {
    pub soil: f64,
    pub canopy: f64,
    // Keep water below the f32 precision of a deep lake.
    pub remainder: f64,
}
pub(crate) struct Level {
    pub grid: Grid,
    // Equilibrium water under the mobile inventory. Only the latter
    // crosses resolution boundaries or is deposited by a shower.
    pub base_depth: Vec<f32>,
    pub base_velocity: Vec<Vec2>,
    pub start: IVec2,
    pub stores: Vec<Stores>,
    pub active: Vec<bool>,
    // Signed outward discharge, including the faces between resolutions.
    faces: Vec<[f32; 4]>,
    links: Vec<Link>,
}
#[derive(Clone, Copy)]
struct LinkData {
    fine: usize,
    coarse: usize,
    face: usize,
}
struct Link {
    cells: LinkData,
    flux: f32,
}
pub(crate) fn xy(i: usize, side: usize) -> IVec2 {
    IVec2::new((i % side) as i32, (i / side) as i32)
}
pub(crate) fn parent(p: IVec2) -> IVec2 {
    IVec2::new(p.x.div_euclid(RATIO), p.y.div_euclid(RATIO))
}
impl Level {
    pub fn depth(&self, i: usize) -> f32 {
        self.base_depth[i] + self.grid.water.depth[i]
    }
    pub fn index(&self, p: IVec2) -> Option<usize> {
        let d = p - self.start;
        (d.min_element() >= 0 && d.max_element() < self.grid.nx as i32)
            .then(|| d.y as usize * self.grid.nx + d.x as usize)
    }
    pub fn new(start: IVec2, spacing: f32, side: usize, params: &Water) -> Self {
        let count = side * side;
        let origin = start.as_vec2() * spacing;
        let site = Site {
            origin: [origin.x, 0., origin.y],
            cell_size: spacing,
            cells: [side as u32; 2],
            id: "rain".into(),
            landscape: None,
            walls: false,
            layers: vec![],
            chunks: Default::default(),
            water: Default::default(),
        };
        let document = Document {
            water: Some(params.clone()),
            ..Default::default()
        };
        let mut grid = Grid::new(&site, &document).expect("empty in-memory water site");
        grid.water.excluded.resize(count, 0.);
        Self {
            grid,
            start,
            stores: vec![Stores::default(); count],
            base_depth: vec![0.; count],
            base_velocity: vec![Vec2::ZERO; count],
            active: vec![true; count],
            faces: vec![[0.; 4]; count],
            links: Vec::new(),
        }
    }
    pub fn centre(&self, i: usize) -> Vec2 {
        ((self.start + xy(i, self.grid.nx)).as_vec2() + Vec2::splat(0.5)) * self.grid.cell
    }
    pub fn connect(&mut self, outer: &mut Self) {
        for i in 0..self.active.len() {
            let p = self.start + xy(i, self.grid.nx);
            let j = outer.index(parent(p)).unwrap();
            outer.active[j] = false;
            for (face, d) in DIRECTIONS.into_iter().enumerate() {
                if self.index(p + d).is_none() {
                    let coarse = outer.index(parent(p + d)).unwrap();
                    self.links.push(Link {
                        cells: LinkData {
                            fine: i,
                            coarse,
                            face,
                        },
                        flux: 0.,
                    });
                }
            }
        }
    }
    pub fn step(&mut self, params: &Water, dt: f32) {
        self.grid.water.wet.fill(true);
        super::step_columns(&mut self.grid, params, &[], dt, Some(&self.active), None);
    }

    /// Depth-dependent face section for a forced, intermittently wet shore.
    pub(crate) fn step_shore(&mut self, params: &Water, dt: f32, gravity: f32) {
        self.grid.water.wet.fill(true);
        super::step_columns(&mut self.grid, params, &[], dt, Some(&self.active), Some(gravity));
        self.record_faces();
        // Keep a single momentum per shared face after opposing flows meet.
        for (flux, net) in self.grid.water.flux.iter_mut().zip(&self.faces) {
            *flux = net.map(|q| q.max(0.));
        }
    }
    pub fn exchange(&mut self, outer: &mut Self, dt: f32, damping: f32) -> [f64; 2] {
        let mut transfer = [0.; 2];
        let a = &mut self.grid;
        let b = &mut outer.grid;
        let aa = a.cell * a.cell;
        let ab = b.cell * b.cell;
        for link in &mut self.links {
            let LinkData {
                fine: i, coarse: j, ..
            } = link.cells;
            let da = a.water.depth[i];
            let db = b.water.depth[j];
            if da <= WET && db <= WET {
                link.flux = 0.;
                continue;
            }
            let head = (a.columns[i].height - b.columns[j].height) + (da - db);
            // Limit the pressure correction, not the existing current.
            // Equal surfaces can still carry water through this face.
            let limit = head.abs() / (aa.recip() + ab.recip());
            let pressure = (9.81 * dt * dt * a.cell * head).clamp(-limit, limit);
            let vol = (dt * link.flux * damping + pressure)
                .clamp(-(db - WET).max(0.) * ab, (da - WET).max(0.) * aa);
            transfer[usize::from(vol > 0.)] += f64::from(vol.abs());
            link.flux = vol / dt;
            a.water.depth[i] -= vol / aa;
            b.water.depth[j] += vol / ab;
        }
        transfer
    }
}

// Same face order as Field::flux. Opposite faces differ by one bit.
const DIRECTIONS: [IVec2; 4] = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y];

#[derive(Clone, Copy, Default)]
pub(crate) struct Inventory {
    pub liquid: f64,
    pub stores: Stores,
}

impl Level {
    pub fn inventory(&self, i: usize) -> Inventory {
        Inventory {
            liquid: f64::from(self.grid.water.depth[i]),
            stores: self.stores[i],
        }
    }
    pub fn assign(&mut self, i: usize, stock: Inventory) {
        self.grid.water.depth[i] = stock.liquid as f32;
        self.stores[i] = stock.stores;
        self.stores[i].remainder += stock.liquid - f64::from(self.grid.water.depth[i]);
    }
    // Restrict in children-first order. Remainders stay in the inventory.
    pub fn merge(&self, outer: &mut Self) {
        for i in 0..outer.active.len() {
            if !outer.active[i] {
                let mut sum = Inventory::default();
                let mut faces = [0.; 4];
                for p in children(outer.start + xy(i, outer.grid.nx)) {
                    let j = self.index(p).unwrap();
                    let s = self.inventory(j);
                    let q = p - parent(p) * RATIO;
                    for (face, edge) in [q.x == RATIO - 1, q.x == 0, q.y == RATIO - 1, q.y == 0]
                        .into_iter()
                        .enumerate()
                    {
                        if edge {
                            faces[face] += self.faces[j][face];
                        }
                    }
                    sum.liquid += s.liquid / 16.;
                    sum.stores.soil += s.stores.soil / 16.;
                    sum.stores.canopy += s.stores.canopy / 16.;
                    sum.stores.remainder += s.stores.remainder / 16.;
                }
                outer.assign(i, sum);
                outer.faces[i] = faces;
            }
        }
    }
    // Prolong a coarse column into its lowest subcells at a common
    // surface elevation. Retain the stationary film across the footprint.
    pub fn refine(&mut self, p: IVec2, outer: &Level, j: usize) {
        let stock = outer.inventory(j);
        let faces = outer.faces[j];
        let mut indices = children(p).map(|q| self.index(q).unwrap());
        let film = stock.liquid.min(f64::from(WET));
        let mut mobile = (stock.liquid - film) * 16.;
        if mobile > 0. {
            let bed = |i: usize| self.grid.columns[i].height;
            indices.sort_unstable_by(|&a, &b| bed(a).total_cmp(&bed(b)));
        }
        for k in (0..16).rev() {
            let i = indices[k];
            let fill = if mobile > 0. {
                let height = self.grid.columns[i].height;
                let relief: f64 = indices[..k]
                    .iter()
                    .map(|&j| f64::from(height - self.grid.columns[j].height))
                    .sum();
                ((mobile - relief) / (k + 1) as f64).max(0.)
            } else {
                0.
            };
            mobile -= fill;
            let local = self.start + xy(i, self.grid.nx) - p * RATIO;
            self.faces[i] = transfer::subcell_faces(local, faces);
            self.assign(
                i,
                Inventory {
                    liquid: film + fill,
                    ..stock
                },
            );
        }
    }
    pub fn clear_holes(&mut self) {
        for i in 0..self.active.len() {
            if !self.active[i] {
                self.assign(i, Inventory::default());
            }
        }
    }
}
fn children(p: IVec2) -> [IVec2; 16] {
    std::array::from_fn(|i| p * RATIO + IVec2::new(i as i32 % RATIO, i as i32 / RATIO))
}

mod view;
pub(crate) use view::{View, draw};
