//! Nested shallow-water grids. Each column owns its area exactly once.
//! The interior of a coarser grid is a hole, not a second simulation of
//! the refined area. Shared faces exchange cubic metres, never depths.
use super::{Grid, WET, Water};
use crate::earthwork::{Document, Site};
use glam::{IVec2, Vec2};

pub(crate) const SIDE: usize = 32;
pub(crate) const COUNT: usize = SIDE * SIDE;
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
    pub start: IVec2,
    pub stores: Vec<Stores>,
    pub active: Vec<bool>,
    // Keep actual ground heights also for covered columns.
    pub bed: Vec<f32>,
    links: Vec<Link>,
}
#[derive(Clone, Copy)]
struct LinkData {
    fine: usize,
    coarse: usize,
}
struct Link {
    cells: LinkData,
    flux: f32,
}
pub(crate) fn xy(i: usize) -> IVec2 {
    IVec2::new((i % SIDE) as i32, (i / SIDE) as i32)
}
pub(crate) fn parent(p: IVec2) -> IVec2 {
    IVec2::new(p.x.div_euclid(RATIO), p.y.div_euclid(RATIO))
}
impl Level {
    pub fn index(&self, p: IVec2) -> Option<usize> {
        let d = p - self.start;
        (d.min_element() >= 0 && d.max_element() < SIDE as i32)
            .then(|| d.y as usize * SIDE + d.x as usize)
    }
    pub fn new(start: IVec2, spacing: f32, params: &Water) -> Self {
        let origin = start.as_vec2() * spacing;
        let site = Site {
            origin: [origin.x, 0., origin.y],
            cell_size: spacing,
            cells: [SIDE as u32; 2],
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
        grid.water.excluded.resize(COUNT, 0.);
        Self {
            grid,
            start,
            stores: vec![Stores::default(); COUNT],
            active: vec![true; COUNT],
            bed: vec![0.; COUNT],
            links: Vec::new(),
        }
    }
    pub fn centre(&self, i: usize) -> Vec2 {
        ((self.start + xy(i)).as_vec2() + Vec2::splat(0.5)) * self.grid.cell
    }
    pub fn connect(&mut self, outer: &mut Self) {
        for i in 0..COUNT {
            let p = self.start + xy(i);
            let j = outer.index(parent(p)).unwrap();
            outer.active[j] = false;
            outer.grid.columns[j].height = 1e12;
            for d in [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y] {
                if self.index(p + d).is_none() {
                    let coarse = outer.index(parent(p + d)).unwrap();
                    self.links.push(Link {
                        cells: LinkData { fine: i, coarse },
                        flux: 0.,
                    });
                }
            }
        }
    }
    pub fn exchange(&mut self, outer: &mut Self, dt: f32, damping: f32) -> [f64; 2] {
        let mut transfer = [0.; 2];
        let a = &mut self.grid;
        let b = &mut outer.grid;
        let aa = a.cell * a.cell;
        let ab = b.cell * b.cell;
        for link in &mut self.links {
            let LinkData { fine: i, coarse: j } = link.cells;
            let da = a.water.depth[i];
            let db = b.water.depth[j];
            if da <= WET && db <= WET {
                link.flux = 0.;
                continue;
            }
            let head = (a.columns[i].height - b.columns[j].height) + (da - db);
            // Signed virtual pipe, width of the smaller face. Cap both
            // directions by available volume and the equilibrium head.
            let q = link.flux * damping + 9.81 * dt * a.cell * head;
            let limit = head.abs() / (aa.recip() + ab.recip());
            let vol = (dt * q).clamp(
                -((db - WET).max(0.) * ab).min(limit),
                ((da - WET).max(0.) * aa).min(limit),
            );
            transfer[usize::from(vol > 0.)] += f64::from(vol.abs());
            link.flux = vol / dt;
            a.water.depth[i] -= vol / aa;
            b.water.depth[j] += vol / ab;
        }
        transfer
    }
}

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
        for i in 0..COUNT {
            if !outer.active[i] {
                let mut sum = Inventory::default();
                for p in children(outer.start + xy(i)) {
                    let s = self.inventory(self.index(p).unwrap());
                    sum.liquid += s.liquid / 16.;
                    sum.stores.soil += s.stores.soil / 16.;
                    sum.stores.canopy += s.stores.canopy / 16.;
                    sum.stores.remainder += s.stores.remainder / 16.;
                }
                outer.assign(i, sum);
            }
        }
    }
    // Prolong a coarse column into its lowest subcells at a common
    // surface elevation. Retain the stationary film across the footprint.
    pub fn refine(&mut self, p: IVec2, stock: Inventory) {
        let mut indices = children(p).map(|q| self.index(q).unwrap());
        let film = stock.liquid.min(f64::from(WET));
        let mut mobile = (stock.liquid - film) * 16.;
        if mobile > 0. {
            indices.sort_unstable_by(|a, b| self.bed[*a].total_cmp(&self.bed[*b]));
        }
        for k in (0..16).rev() {
            let i = indices[k];
            let fill = if mobile > 0. {
                let relief: f64 = indices[..k]
                    .iter()
                    .map(|&j| f64::from(self.bed[i] - self.bed[j]))
                    .sum();
                ((mobile - relief) / (k + 1) as f64).max(0.)
            } else {
                0.
            };
            mobile -= fill;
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
        for i in 0..COUNT {
            if !self.active[i] {
                self.assign(i, Inventory::default());
            }
        }
    }
}
fn children(p: IVec2) -> [IVec2; 16] {
    std::array::from_fn(|i| p * RATIO + IVec2::new(i as i32 % RATIO, i as i32 / RATIO))
}

/// At a refinement edge all four short segments must lie on the same
/// line as the adjacent coarse face. Only modify the presentation mesh.
pub(crate) fn stitch(
    inner: &Level,
    outer: &Level,
    fine: &mut [crate::render::Vertex],
    coarse: &[crate::render::Vertex],
) {
    if fine.is_empty() {
        return;
    }
    let mut border = [[None; SIDE + 1]; SIDE + 1];
    let cell = inner.grid.cell;
    let origin = inner.start.as_vec2() * cell;
    let local = |p: [f32; 3]| ((Vec2::new(p[0], p[2]) - origin) / cell).round().as_ivec2();
    let side = SIDE as i32;
    let on_rim = |p: IVec2| {
        p.min_element() >= 0
            && p.max_element() <= side
            && (p.min_element() == 0 || p.max_element() == side)
    };
    for v in coarse {
        let p = local(v.position);
        if on_rim(p) {
            border[p.y as usize][p.x as usize] = Some(v.position[1]);
        }
    }
    let ratio = (outer.grid.cell / cell) as i32;
    let height = |p: IVec2| border[p.y as usize][p.x as usize];
    for v in fine {
        let p = local(v.position);
        if !on_rim(p) {
            continue;
        }
        let lo = p / ratio * ratio;
        let t = (p - lo).max_element() as f32 / ratio as f32;
        let hi = lo + (p - lo).min(IVec2::ONE) * ratio;
        if let (Some(a), Some(b)) = (height(lo), height(hi)) {
            v.position[1] = a + (b - a) * t;
        } else {
            // The adjacent sheet is too shallow for a separate surface.
            v.material_projection_weights[0] = 0.;
        }
    }
}
