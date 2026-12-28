//! Read-only views of the hydraulic lattice. The complete coarse surface
//! exists underneath each finer view, including cells owned by children.
//! Draw each triangle once, subdividing the coarse triangle exactly at the
//! edge and introducing detail only inside the circular overlap.
use super::{Level, RATIO, SIDE, Vertex, WET, xy};
use glam::{IVec2, Vec2, Vec3};

#[derive(Default, Clone, Copy)]
pub(crate) struct Sample {
    pub depth: f32,
    pub velocity: Vec2,
    pub soil: f32,
    head: f32,
}

pub(crate) struct View {
    origin: IVec2,
    start: IVec2,
    cell: f32,
    side: usize,
    samples: Vec<Sample>,
    quads: Vec<Option<[Surface; 4]>>,
}

impl View {
    pub(crate) fn new(level: &Level) -> Self {
        Self {
            origin: level.start,
            start: level.start,
            cell: level.grid.cell,
            side: level.grid.nx,
            samples: vec![Sample::default(); level.active.len()],
            quads: Vec::new(),
        }
    }

    fn index(&self, p: IVec2) -> usize {
        let d = p - self.origin;
        d.y as usize * self.side + d.x as usize
    }

    pub(crate) fn at(&self, i: usize) -> Sample {
        self.samples[self.index(self.start + xy(i, SIDE))]
    }

    // Restrict by area for depth and soil, and by water volume for
    // velocity and surface height. Never average a dry hill into a lake.
    fn reduced(&self, p: IVec2) -> Sample {
        let first = self.index(p * RATIO);
        let mut s = Sample::default();
        let mut mobile = 0.;
        for z in 0..RATIO as usize {
            let row = first + z * self.side;
            for child in &self.samples[row..row + RATIO as usize] {
                s.soil += child.soil;
                s.depth += child.depth;
                if child.depth > WET {
                    mobile += child.depth;
                    s.head += child.head * child.depth;
                    s.velocity += child.velocity * child.depth;
                }
            }
        }
        if mobile > 0. {
            s.head /= mobile;
            s.velocity /= mobile;
        }
        s.depth /= (RATIO * RATIO) as f32;
        s.soil /= (RATIO * RATIO) as f32;
        s
    }

    pub(crate) fn update(&mut self, level: &Level, inner: Option<&Self>, start: IVec2) {
        self.origin = level.start;
        self.start = start;
        let grid = &level.grid;
        for (i, dst) in self.samples.iter_mut().enumerate() {
            if level.active[i] {
                let depth = grid.water.depth[i];
                *dst = Sample {
                    depth,
                    head: grid.column_top(i) + depth + grid.water.exclusion(i),
                    velocity: if depth > WET {
                        level.velocity(i)
                    } else {
                        Vec2::ZERO
                    },
                    soil: level.stores[i].soil as f32,
                };
            } else {
                *dst = inner.unwrap().reduced(level.start + xy(i, self.side));
            }
        }
    }

    // The permanent mesh already carries the excess stage of these cells.
    // Mask only the drawing copy, after all reductions and atlas reads.
    pub(crate) fn mask_perennial(&mut self, level: &Level) {
        for (s, &base) in self.samples.iter_mut().zip(&level.base_depth) {
            if base > WET {
                s.depth = 0.;
            }
        }
    }

    fn covers(&self, p: IVec2) -> bool {
        let q = p - self.start;
        q.min_element() >= 0 && q.max_element() < SIDE as i32
    }

    // Both meshes use the same 0-to-2 diagonal. Barycentric interpolation
    // keeps the geometry, normals and transmission of the actual parent
    // triangle even when a view snaps by a full parent cell.
    fn subdivide(&self, p: IVec2) -> Option<[Surface; 4]> {
        let base = super::parent(p);
        if !self.covers(base) {
            return None;
        }
        let q = base - self.start;
        let [a, b, c, d] = self.quads[q.y as usize * SIDE + q.x as usize]?;
        Some(CORNERS.map(|offset| {
            let f = (p - base * RATIO + offset).as_vec2() / RATIO as f32;
            let side = if f.x > f.y { b } else { d };
            let edge = f.max_element();
            if edge == 0. {
                a
            } else {
                a.blend(side.blend(c, f.min_element() / edge), edge)
            }
        }))
    }
}

const CORNERS: [IVec2; 4] = [IVec2::ZERO, IVec2::X, IVec2::ONE, IVec2::Y];

#[derive(Clone, Copy)]
struct Surface {
    height: f32,
    normal: Vec3,
    motion: Vec3,
    depth: f32,
    coverage: f32,
}

impl Surface {
    fn blend(self, other: Self, t: f32) -> Self {
        Self {
            height: self.height * (1. - t) + other.height * t,
            normal: self.normal.lerp(other.normal, t),
            motion: self.motion.lerp(other.motion, t),
            depth: self.depth * (1. - t) + other.depth * t,
            coverage: self.coverage * (1. - t) + other.coverage * t,
        }
    }

    fn fade(mut self, weight: f32) -> Self {
        self.coverage *= weight;
        self
    }
}

fn detail(p: Vec2) -> f32 {
    let t = ((p.length_squared() - 36.) / (121. - 36.)).clamp(0., 1.);
    1. - t * t * (3. - 2. * t)
}

pub(crate) fn draw(views: &mut [View], centre: Vec2, out: &mut Vec<Vertex>) {
    let mut corners = Vec::with_capacity((SIDE + 1) * (SIDE + 1));
    for l in (0..views.len()).rev() {
        let (inner, rest) = views.split_at_mut(l);
        let (view, outer) = rest.split_first_mut().unwrap();
        // A shallow film stays on the receiver. Keep this cutoff independent
        // of mesh spacing so a pool does not disappear on a change of LOD.
        let threshold = 0.018;
        let stride = SIDE + 1;
        corners.clear();
        let at = |i| {
            let s = view.at(i);
            (s.head, s.depth)
        };
        for z in 0..=SIDE {
            for x in 0..=SIDE {
                let p = view.start + IVec2::new(x as i32, z as i32);
                let weight = detail(p.as_vec2() - centre / view.cell);
                let (y, normal, depth, split, motion) = super::super::surface_corner(
                    [x, z], [SIDE, SIDE], view.cell, threshold, at, |i| view.at(i).velocity,
                );
                let surface = Surface {
                    height: y,
                    normal,
                    motion,
                    depth,
                    coverage: ((depth - threshold) / threshold).clamp(0., 1.),
                };
                corners.push((surface, weight, split));
            }
        }
        view.quads.clear();
        for i in 0..SIDE * SIDE {
            let local = xy(i, SIDE);
            let p = view.start + local;
            let sample = view.at(i);
            let parent = outer.first().and_then(|v| v.subdivide(p));
            // Extend the last wet head into the adjacent dry cell, fading
            // only its outside corners. The actual terrain depth then cuts
            // the shore instead of terminating it at a cell boundary.
            let corner = |k: usize| {
                let q = local + CORNERS[k];
                corners[q.y as usize * stride + q.x as usize]
            };
            let bank = if sample.depth <= threshold {
                (0..4)
                    .map(&corner)
                    .filter(|(s, _, split)| !split && s.depth > threshold)
                    .map(|(s, _, _)| s.height)
                    .min_by(f32::total_cmp)
            } else {
                Some(sample.head)
            };
            if bank.is_none() && parent.is_none() {
                view.quads.push(None);
                continue;
            }
            // If these are separate surfaces, switch the whole face at
            // zero opacity. Choosing a different height at each corner
            // would stretch a vertical sheet between unrelated pools.
            let separate = parent.is_some_and(|coarse| {
                bank.is_some_and(|head| {
                    coarse
                        .iter()
                        .any(|s| (s.height - head).abs() > view.cell * 0.5)
                })
            });
            let face_weight = detail(p.as_vec2() + Vec2::splat(0.5) - centre / view.cell);
            let quad = std::array::from_fn(|k| {
                let (mut own, weight, split) = corner(k);
                let Some(head) = bank else {
                    return parent.unwrap()[k].fade(1. - weight);
                };
                // Never connect separate pools across a high bank.
                if split || own.depth <= threshold || (own.height - head).abs() > 0.5 * view.cell {
                    own.height = head;
                    own.depth = 0.;
                    own.normal = Vec3::Y;
                    own.motion = Vec3::ZERO;
                    own.coverage = 0.;
                }
                let Some(coarse) = parent.map(|v| v[k]) else {
                    return own.fade(weight);
                };
                if separate {
                    if face_weight < 0.5 {
                        coarse.fade(1. - 2. * face_weight)
                    } else {
                        own.fade(2. * face_weight - 1.)
                    }
                } else {
                    coarse.blend(own, weight)
                }
            });
            view.quads.push(Some(quad));
            if inner.last().is_some_and(|v| v.covers(p * RATIO))
                || quad.iter().all(|s| s.coverage == 0.)
            {
                continue;
            }
            for k in [0, 2, 1, 0, 3, 2] {
                let q = (p + CORNERS[k]).as_vec2() * view.cell;
                let s = quad[k];
                let mut v =
                    super::super::super::vertex([q.x, s.height, q.y], s.normal.to_array(), [1.; 3]);
                v.rest_position = s.motion.to_array();
                v.material_projection_weights = [s.coverage, s.depth, 1.];
                out.push(v);
            }
        }
    }
}
