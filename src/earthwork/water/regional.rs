//! Nested shallow-water grids. Each column owns its area exactly once.
//! The interior of a coarser grid is a hole, not a second simulation of
//! the refined area. Shared faces exchange cubic metres, never depths.
use super::{Grid, WET, Water};
use crate::earthwork::{Document, Site};
use crate::render::Vertex;
use glam::{IVec2, Vec2, Vec3};

mod transfer;
pub(crate) use transfer::reconcile;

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
            faces: vec![[0.; 4]; COUNT],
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
        super::step_columns(&mut self.grid, params, &[], dt, Some(&self.active));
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
        for i in 0..COUNT {
            if !outer.active[i] {
                let mut sum = Inventory::default();
                let mut faces = [0.; 4];
                for p in children(outer.start + xy(i)) {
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
            let local = self.start + xy(i) - p * RATIO;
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

pub(crate) struct Sheet {
    pub centre: Vec2,
    pub threshold: f32,
    pub outermost: bool,
}

impl Sheet {
    // Follow the player continuously inside the overlap. At the nearest
    // possible grid edge both sheets already use the same optical cutoff.
    pub fn fade(&self, position: [f32; 3], cell: f32, depth: f32) -> f32 {
        let distance = Vec2::new(position[0], position[2]).distance(self.centre) / cell;
        let t = ((distance - 6.) / 5.).clamp(0., 1.);
        let blend = t * t * (3. - 2. * t);
        let threshold = self.threshold * (1. + (RATIO - 1) as f32 * blend);
        let coverage = ((depth - threshold) / threshold).clamp(0., 1.);
        if self.outermost {
            coverage * (1. - blend)
        } else {
            coverage
        }
    }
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

// Clockwise perimeter coordinate in fine cells. Every corner belongs to
// exactly one slot and the last interval wraps around to the first.
fn rim(p: Vec2) -> usize {
    let [x, z] = p.to_array().map(|v| v as usize);
    if z == 0 {
        x
    } else if x == SIDE {
        SIDE + z
    } else if z == SIDE {
        3 * SIDE - x
    } else {
        4 * SIDE - z
    }
}

/// Reconstruct a shared edge from the two actual meshes. Each mesh alone
/// has a one-sided sample there, with no slope across the missing face.
pub(crate) fn stitch(inner: &Level, fine: &mut [Vertex], coarse: &mut [Vertex]) {
    const LEN: usize = 4 * SIDE;
    const STRIDE: usize = RATIO as usize;
    let cell = inner.grid.cell;
    let origin = inner.start.as_vec2() * cell;
    let local = |v: &Vertex| ((Vec2::new(v.position[0], v.position[2]) - origin) / cell).round();
    let half = SIDE as f32 * 0.5;
    let center = Vec2::splat(half);
    let radius = |p: Vec2| (p - center).abs().max_element();
    let mut edge = [None; LEN];
    let mut shared = [None; LEN / STRIDE];
    for v in fine.iter() {
        let p = local(v);
        if radius(p) == half && v.material_projection_weights[0] > 0. {
            edge[rim(p)] = Some(Surface::read(v));
        }
    }
    let ratio = RATIO as f32;
    let span = 0.5 * cell * (1. + ratio);
    for v in coarse {
        let p = local(v);
        if radius(p) != half || v.material_projection_weights[0] == 0. {
            continue;
        }
        let k = rim(p);
        let outer = Surface::read(v);
        let Some(near) = edge[k].filter(|s| (outer.height - s.height).abs() <= 0.5 * span) else {
            v.material_projection_weights[0] = 0.;
            continue;
        };
        // The inner centre is closer to the interface by the grid ratio.
        // Interpolate by physical distance and recover the cross-edge slope.
        let mut joint = near.blend(outer, 1. / (1. + ratio));
        let slope = (outer.height - near.height) / span;
        let dir = (p - center) / half;
        if dir.x.abs() == 1. {
            joint.normal.x = -dir.x * slope * joint.normal.y;
        }
        if dir.y.abs() == 1. {
            joint.normal.z = -dir.y * slope * joint.normal.y;
        }
        joint.normal = joint.normal.normalize_or(Vec3::Y);
        joint.write(v);
        shared[k / STRIDE] = Some(joint);
    }

    for v in fine {
        let p = local(v);
        let r = radius(p);
        let distance = half - r;
        if distance >= ratio || v.material_projection_weights[0] == 0. {
            continue;
        }
        let k = rim(((p - center) * (half / r) + center).round());
        let a = k / STRIDE;
        let b = k.div_ceil(STRIDE) % shared.len();
        let t = distance / ratio;
        let keep = t * t * (3. - 2. * t);
        if let (Some(source), Some(left), Some(right)) = (edge[k], shared[a], shared[b]) {
            let mut target = left.blend(right, (k % STRIDE) as f32 / ratio);
            let delta = target.height - source.height;
            if delta.abs() <= 0.5 * cell {
                let original = Surface::read(v);
                // Extend only the correction into the interior. Copying the
                // rim height here flattens sloping water into a moving shelf.
                if distance > 0. {
                    target.height = original.height + delta;
                    target.coverage = original.coverage;
                    target.color = original.color;
                }
                target.blend(original, keep).write(v);
                continue;
            }
        }
        // Only an exposed edge fades. Never cut a transparent stripe into
        // the interior when the rim happens to cross a dry bank.
        if distance == 0. {
            v.material_projection_weights[0] = 0.;
        }
    }
}
