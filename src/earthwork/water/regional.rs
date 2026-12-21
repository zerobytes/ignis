//! Nested shallow-water grids. Each column owns its area exactly once.
//! The interior of a coarser grid is a hole, not a second simulation of
//! the refined area. Shared faces exchange cubic metres, never depths.
use super::{Grid, WET, Water};
use crate::earthwork::{Document, Site};
use crate::render::Vertex;
use glam::{IVec2, Vec2, Vec3};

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
    pub fn step(&mut self, params: &Water, dt: f32) {
        self.grid.water.wet.fill(true);
        super::step_columns(&mut self.grid, params, &[], dt, Some(&self.active));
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

// At the rim one coarse edge spans RATIO fine edges. The rasterizer
// interpolates all these attributes, not just elevation. Preserve the
// interpolated normal length until the fragment shader normalizes it.
#[derive(Clone, Copy)]
struct Surface {
    height: f32,
    normal: Vec3,
    color: Vec3,
    coverage: f32,
}
impl Surface {
    fn read(v: &Vertex) -> Self {
        Self {
            height: v.position[1],
            normal: Vec3::from(v.normal),
            color: Vec3::from(v.color),
            coverage: v.material_projection_weights[0],
        }
    }

    fn blend(self, other: Self, t: f32) -> Self {
        Self {
            height: self.height * (1. - t) + other.height * t,
            normal: self.normal.lerp(other.normal, t),
            color: self.color.lerp(other.color, t),
            coverage: self.coverage * (1. - t) + other.coverage * t,
        }
    }

    fn write(self, v: &mut Vertex) {
        v.position[1] = self.height;
        v.normal = self.normal.to_array();
        v.color = self.color.to_array();
        v.material_projection_weights[0] = self.coverage;
    }
}

/// Match the entire rendered surface across a refinement boundary. The
/// transition covers one coarse cell on the inner side. Neither hydraulic
/// grid is modified and no overlapping transparent triangles are added.
pub(crate) fn stitch(inner: &Level, threshold: f32, fine: &mut [Vertex], coarse: &mut [Vertex]) {
    const LAST: usize = SIDE / RATIO as usize;
    let mut border = [[None; LAST + 1]; LAST + 1];
    let cell = inner.grid.cell;
    let max_lift = 0.5 * cell;
    let origin = inner.start.as_vec2() * cell;
    let local = |v: &Vertex| ((Vec2::new(v.position[0], v.position[2]) - origin) / cell).round();
    let side = SIDE as i32;
    let half = SIDE as f32 * 0.5;
    let radius = |p: Vec2| (p - Vec2::splat(half)).abs().max_element();

    for v in coarse {
        let p = local(v);
        if radius(p) != half {
            continue;
        }
        let p = p.as_ivec2();
        // When only the outer grid has a sheet, fade its open edge into
        // the ground film too. A corner can belong to up to four columns.
        let joined = ((p.y - 1).max(0)..p.y.min(side)).any(|z| {
            ((p.x - 1).max(0)..p.x.min(side)).any(|x| {
                let i = z as usize * SIDE + x as usize;
                let depth = inner.grid.water.depth[i];
                let head = inner.grid.column_top(i) + depth + inner.grid.water.exclusion(i);
                depth > threshold && (head - v.position[1]).abs() <= max_lift
            })
        });
        if !joined {
            v.material_projection_weights[0] = 0.;
            continue;
        }
        border[(p.y / RATIO) as usize][(p.x / RATIO) as usize] = Some(Surface::read(v));
    }

    let ratio = RATIO as f32;
    for v in fine {
        let p = local(v);
        let r = radius(p);
        let distance = half - r;
        if distance >= ratio {
            continue;
        }
        // Project towards the rim from the centre. This gives a single
        // continuous target even where two transition bands meet.
        let q = ((p - Vec2::splat(half)) * (half / r) + Vec2::splat(half)) / ratio;
        let q = q.clamp(Vec2::ZERO, Vec2::splat(LAST as f32));
        let lo = q.floor().as_uvec2();
        let hi = q.ceil().as_uvec2();
        let a = border[lo.y as usize][lo.x as usize];
        let b = border[hi.y as usize][hi.x as usize];
        let t = distance / ratio;
        let keep = t * t * (3. - 2. * t);
        let original = Surface::read(v);
        // A shallow-water mesh cannot represent a vertical connection.
        // A missing or incompatible neighbour only changes opacity, never
        // elevation. Keep split corners at their own column's height.
        if let (Some(a), Some(b)) = (a, b)
            && original.coverage > 0.
            && a.coverage > 0.
            && b.coverage > 0.
        {
            let target = a.blend(b, q.fract().max_element());
            if (target.height - original.height).abs() <= max_lift {
                target.blend(original, keep).write(v);
                continue;
            }
        }
        v.material_projection_weights[0] *= keep;
    }
}
