//! Local boot impressions adapted from dxu/wobble-fx snow/docs/snow/tracks.mjs (MIT).
//! The ground column remains the owner of snow water equivalent.
use crate::procedural_fields::noise;
use glam::Vec2;
use std::sync::Arc;

pub(crate) const SIDE: usize = 96;
pub(crate) const COUNT: usize = 24;
const CELL: f32 = 14. / 2048.;
const AREA: usize = SIDE * SIDE;

#[derive(Default)]
pub(super) struct Tracks {
    last: Option<Vec2>,
    stride: f32,
    left: bool,
    prints: std::collections::VecDeque<Print>,
}
struct Print {
    center: Vec2,
    cells: Vec<[f32; 3]>,
    scratch: Vec<f32>,
    holds: Vec<f32>,
    settling: u8,
    cover: f32,
    packed: Arc<Vec<[u16; 4]>>,
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn grain(p: Vec2) -> f32 {
    noise(glam::DVec3::new(p.x as f64, 0., p.y as f64), 0x57ed) as f32
}
fn sole(q: Vec2) -> f32 {
    let toe = Vec2::new(
        q.x - 0.006 * (1. - q.y * 6.),
        ((q.y - 0.062).abs() - 0.045).max(0.),
    )
    .length()
        - 0.048;
    let heel = Vec2::new(q.x, ((q.y + 0.098).abs() - 0.018).max(0.)).length() - 0.036;
    let arch = (q.x.abs() - 0.027).max((q.y + 0.03).abs() - 0.06);
    toe.min(heel).min(arch)
}
impl Print {
    fn press(center: Vec2, forward: Vec2, sign: f32, depth: f32) -> Self {
        let mut cells = vec![[0.; 3]; AREA];
        let mut holds = vec![0.; AREA];
        for (i, cell) in cells.iter_mut().enumerate() {
            let v = (Vec2::new((i % SIDE) as f32, (i / SIDE) as f32)
                - Vec2::splat((SIDE - 1) as f32 * 0.5))
                * CELL;
            let p = center + v;
            holds[i] = 0.8 + 0.55 * smooth((grain(p * 3.5 + Vec2::splat(9.)) + 0.4) / 0.8);
            let q = Vec2::new(v.dot(forward.perp()) * sign, v.dot(forward));
            let edge = sole(q) + 0.006 * grain(p * 13.) + 0.0012 * grain(p * 41.);
            let ahead = smooth(q.y / 0.16);
            if edge < 0. {
                let tread = 0.006
                    * smooth(2. * (q.y * 260. + 2.2 * q.x.abs() * 60.).sin())
                    * smooth(-edge / 0.010);
                let floor = (-depth.min(0.085) + tread + 0.05 * q.y).clamp(-depth, 0.);
                cell[0] = floor * smooth(-edge / 0.016);
                cell[1] = smooth(-floor / 0.05);
            } else if edge < 0.13 {
                let outward = edge / (0.026 + 0.022 * ahead);
                let rough = grain(p * 27.);
                let ragged =
                    (0.25 + 0.55 * (rough * rough).min(1.7) + 0.7 * grain(p * 34.).max(0.))
                        * smooth((0.13 - edge - 0.03 * grain(p * 9.)) / 0.095)
                        * smooth(depth / 0.04);
                cell[0] = (0.007 + 0.009 * ahead) * outward * (1. - outward).exp() * ragged;
                cell[2] = (0.6 * (-0.7 * outward).exp() * ragged).min(1.);
            }
        }
        Self {
            center,
            cells,
            scratch: vec![0.; AREA],
            holds,
            settling: 66,
            cover: 0.,
            packed: Default::default(),
        }
    }
    fn settle(&mut self) {
        if self.settling == 0 {
            return;
        }
        self.settling -= 1;
        for _ in 0..3 {
            for z in 1..SIDE - 1 {
                for x in 1..SIDE - 1 {
                    let i = z * SIDE + x;
                    let a = self.cells[i];
                    let mut gained = 0.;
                    for (k, j) in [
                        i - 1,
                        i + 1,
                        i - SIDE,
                        i + SIDE,
                        i - SIDE - 1,
                        i - SIDE + 1,
                        i + SIDE - 1,
                        i + SIDE + 1,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let b = self.cells[j];
                        let drop = b[0] - a[0];
                        if drop.abs() <= 0.72 * CELL {
                            continue;
                        }
                        let firm = a[1].max(b[1]);
                        let loose = smooth((a[2].max(b[2]) - 0.15) / 0.55) * (1. - firm);
                        let limit = 0.5 * (self.holds[i] + self.holds[j]) + 2.2 * firm * firm;
                        let gap = if k < 4 {
                            CELL
                        } else {
                            CELL * std::f32::consts::SQRT_2
                        };
                        let slides = (drop.abs() - ((1. - loose) * limit + 0.72 * loose) * gap)
                            .max(0.)
                            * 0.12;
                        gained += drop.signum() * slides;
                    }
                    self.scratch[i] = gained;
                }
            }
            for (c, d) in self.cells.iter_mut().zip(&self.scratch) {
                c[0] += d;
                c[2] = (c[2] + 90. * d.abs()).min(1.);
            }
        }
        let data = Arc::make_mut(&mut self.packed);
        data.resize(AREA, [0; 4]);
        for (i, out) in data.iter_mut().enumerate().take(AREA - SIDE).skip(SIDE) {
            let slope = |j: usize| (self.cells[i + j][0] - self.cells[i - j][0]) / (2. * CELL);
            *out = [self.cells[i][0], slope(1), slope(SIDE), self.cells[i][1]]
                .map(|v| half::f16::from_f32(v).to_bits());
        }
        if self.settling == 0 {
            self.cells = Vec::new();
            self.holds = Vec::new();
            self.scratch = Vec::new();
        }
    }
}
impl Tracks {
    pub(super) fn step(&mut self, point: Vec2, depth: f32, on_ground: bool) {
        if on_ground && depth > 0.002 {
            if let Some(last) = self.last {
                let motion = point - last;
                let distance = motion.length();
                if (0.0001..0.5).contains(&distance) {
                    self.stride += distance;
                    if self.stride >= 0.61 {
                        self.stride -= 0.61;
                        self.left = !self.left;
                        let axis = motion / distance;
                        let sign = if self.left { -1. } else { 1. };
                        let center = point + axis.perp() * sign * 0.105;
                        if self.prints.len() == COUNT {
                            self.prints.pop_front();
                        }
                        self.prints
                            .push_back(Print::press(center, axis, sign, depth));
                    }
                }
            }
            self.last = Some(point);
        } else {
            self.last = None;
            self.stride = 0.;
        }
        for mark in &mut self.prints {
            mark.settle();
        }
    }
    pub(super) fn bury(&mut self, fresh: f32, remaining: f32) {
        if remaining < 0.002 {
            *self = Self::default();
            return;
        }
        for mark in &mut self.prints {
            mark.cover += fresh;
        }
        self.prints.retain(|m| m.cover < 0.085);
    }
    pub(super) fn mapping(&self) -> [[f32; 4]; COUNT] {
        let mut map = [[0.; 4]; COUNT];
        for (dst, m) in map.iter_mut().zip(&self.prints) {
            *dst = [
                m.center.x,
                m.center.y,
                1. / (SIDE as f32 * CELL),
                1. - smooth(m.cover / 0.085),
            ];
        }
        map
    }
    pub(super) fn samples(&self) -> Vec<Arc<Vec<[u16; 4]>>> {
        self.prints.iter().map(|p| p.packed.clone()).collect()
    }
}
