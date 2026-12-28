//! Local free-surface approximation in the same tangent frame as the river.
//! Base discharge and collision remain independent of the visual tessellation.
use super::{Obstacle, Point};
use crate::render::Vertex;
use glam::{Vec2, Vec3, Vec3Swizzles};

const SIDE: usize = 32;
const MAX_CELL: usize = 24;
const CELL: f32 = 6.;
const REACH: f32 = 6.5;

#[derive(Default)]
pub(crate) struct Wakes {
    cells: Vec<Vec<Obstacle>>,
    active: bool,
    seconds: f32,
}

fn cell(x: f32) -> usize {
    ((x / CELL).floor() as i32 + SIDE as i32 / 2).clamp(0, SIDE as i32 - 1) as usize
}

pub(super) fn fade(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Wakes {
    pub(crate) fn prepare(&mut self, bodies: &[Obstacle], seconds: f32) {
        self.seconds = seconds;
        self.active = false;
        if bodies.is_empty() {
            return;
        }
        self.cells.resize_with(SIDE * SIDE, Vec::new);
        for list in &mut self.cells {
            list.clear();
        }
        for &b in bodies {
            if b.head <= 0. || b.blockage <= 0. {
                continue;
            }
            self.active = true;
            let p = b.center;
            let reach = b.radius * REACH + 0.6;
            for z in cell(p.z - reach)..=cell(p.z + reach) {
                for x in cell(p.x - reach)..=cell(p.x + reach) {
                    let list = &mut self.cells[z * SIDE + x];
                    if list.len() < MAX_CELL {
                        list.push(b);
                    }
                }
            }
        }
    }

    pub(super) fn active(&self) -> bool {
        self.active
    }

    fn nearby(&self, p: Vec2) -> &[Obstacle] {
        &self.cells[cell(p.y) * SIDE + cell(p.x)]
    }

    // An edge's two neighbours must agree on every midpoint, including
    // across batch boundaries. Never use face centres or camera direction.
    fn split(&self, a: Point, b: Point) -> bool {
        let mid = (a.pos.xz() + b.pos.xz()) * 0.5;
        let dist2 = mid.length_squared();
        if dist2 > 32. * 32. {
            return false;
        }
        let len2 = a.pos.xz().distance_squared(b.pos.xz());
        let floor = 0.055 + dist2 * 0.00048;
        if len2 <= floor * floor {
            return false;
        }
        self.nearby(mid).iter().any(|o| {
            let r = o.radius;
            let d2 = mid.distance_squared(o.center.xz());
            let target = floor.max(0.23 * r + 0.014 * d2 / r);
            d2 < (4.4 * r).powi(2) + 0.5 * len2 && len2 > target * target
        })
    }

    fn vertex(&self, p: Point, foam_strength: f32) -> Vertex {
        let x = p.pos.xz();
        let mut slope = Vec2::ZERO;
        let mut change = Vec2::ZERO;
        let mut rise = 0.;
        let mut agitation = 0.;
        let mut whitewater = 0.;
        let mut weight = 0.;
        if x.length_squared() < 94. * 94. && p.depth > 0.001 {
            for b in self.nearby(x) {
                let r = b.radius;
                let d = (x - b.center.xz()) / r;
                let d2 = d.length_squared();
                if d2 >= REACH * REACH {
                    continue;
                }
                let current = b.current.xz();
                let axis = current.normalize_or_zero();
                let across = axis.perp();
                let u = axis.dot(d);
                let v = across.dot(d);
                let distance = x.length();
                let support = fade((94. - distance) / 34.)
                    * fade((REACH - d2.sqrt()) / 1.5)
                    * fade((p.depth - 0.001) / 0.12)
                    * fade(
                        (0.28 + (2.2 + u.abs()) * r - (p.pos.y - b.center.y).abs()) / (0.14 + r),
                    );
                if support <= 0. {
                    continue;
                }
                // A stagnation bulge upstream, shoulders beside the body,
                // and a broader pressure deficit recovering downstream.
                // Each lobe returns height and its two analytic derivatives.
                let lobe = |a: f32, b: f32, k: f32, m: f32| {
                    let h = (-k * a * a - m * b * b).exp();
                    Vec3::new(h, -2. * k * a * h, -2. * m * b * h)
                };
                let front = lobe(u + 1.09, v, 0.94, 0.74);
                let lee = lobe(u - 1.88, v, 0.29, 1.05);
                let sides = lobe(u + 0.28, v.abs() - 1., 1.15, 4.);
                let mut shape =
                    front - 0.62 * lee + 0.29 * Vec3::new(sides.x, sides.y, sides.z * v.signum());

                // A pair of oblique crests leaves the two shoulders. A small
                // travelling modulation breaks up the reflection without
                // adding white colour. Include the chain rule for the tilted
                // coordinates and the phase in both surface derivatives.
                let mut shear = 0.;
                if u > -1.5 && distance < 32. {
                    let spread = 0.27;
                    let arm = lobe(u - 2.15, v.abs() - 0.89 - spread * u, 0.205, 4.4);
                    let (sine, cosine) =
                        (3.4 * u - self.seconds * (1.25 * std::f32::consts::TAU)).sin_cos();
                    let pulse = 0.27 + 0.105 * sine * v.signum();
                    let gain = fade((32. - distance) / 16.) * fade((u + 1.5) / 1.2);
                    shape += gain
                        * Vec3::new(
                            arm.x * pulse,
                            (arm.y - spread * arm.z) * pulse + arm.x * 0.357 * cosine * v.signum(),
                            arm.z * v.signum() * pulse,
                        );
                    shear = gain * arm.x;
                }
                let amount = support * b.blockage;
                let amplitude = amount * b.head;
                rise += amplitude * shape.x;
                slope += (axis * shape.y + across * shape.z) * (amplitude / r);
                // Remove the incident radial component on the wetted face.
                // The body velocity cannot rotate or invert this field.
                let radial = d / d2.sqrt().max(0.001);
                change += amount
                    * ((current - 2. * radial * current.dot(radial)) / d2.max(1.)
                        - 0.76 * lee.x * current);
                agitation += amount * (sides.x + shear + 0.65 * lee.x + 0.32 * front.x);
                // Breaking shoulders and the two shear layers seed a
                // widening streak in the lee. No foam ring around the body.
                let breaking = fade((current.length() - 0.45) / 1.5)
                    * fade((b.head / r - 0.035) / 0.22);
                let trail = lobe(u - 2.45, v, 0.18, 1.45).x;
                whitewater += amount * breaking
                    * (0.7 * sides.x + 0.77 * shear + 0.56 * trail + 0.29 * front.x);
                weight += amount / d2.max(1.);
            }
        }
        let scale = 1. / weight.max(1.);
        let dy = (rise * scale).clamp((-0.55 * p.depth.max(0.)).max(-0.36), 0.36);
        let mut vertex = crate::earthwork::vertex(
            (p.pos + p.normal * dy).to_array(),
            p.normal.to_array(),
            (p.current + Vec3::new(change.x, 0., change.y) * scale).to_array(),
        );
        let grad = (slope * scale).clamp_length_max(0.8);
        vertex.rest_position = [grad.x, agitation.min(1.), grad.y];
        let foam = p.aeration + (1. - p.aeration) * (whitewater * scale).min(1.);
        vertex.material_projection_weights = [1., p.depth + dy, 2. + foam * foam_strength];
        vertex
    }

    pub(super) fn emit(&self, tri: [Point; 3], levels: u8, foam_strength: f32, out: &mut Vec<Vertex>) {
        if levels > 0 {
            let marked = [0, 1, 2].map(|i| self.split(tri[i], tri[(i + 1) % 3]));
            let count = marked.iter().filter(|&&v| v).count();
            if count > 0 {
                let start = match count {
                    1 => marked.iter().position(|&s| s).unwrap(),
                    2 => (marked.iter().position(|&s| !s).unwrap() + 1) % 3,
                    _ => 0,
                };
                let [a, b, c] = [0, 1, 2].map(|i| tri[(start + i) % 3]);
                let mid = |a: Point, b: Point| Point {
                    pos: (a.pos + b.pos) * 0.5,
                    normal: (a.normal + b.normal) * 0.5,
                    depth: (a.depth + b.depth) * 0.5,
                    current: (a.current + b.current) * 0.5,
                    aeration: (a.aeration + b.aeration) * 0.5,
                };
                let ab = mid(a, b);
                let mut emit = |f| self.emit(f, levels - 1, foam_strength, out);
                if count == 1 {
                    emit([a, ab, c]);
                    emit([ab, b, c]);
                } else {
                    let bc = mid(b, c);
                    emit([ab, b, bc]);
                    if count == 2 {
                        emit([a, ab, c]);
                        emit([ab, bc, c]);
                    } else {
                        let ca = mid(c, a);
                        emit([a, ab, ca]);
                        emit([ca, bc, c]);
                        emit([ab, bc, ca]);
                    }
                }
                return;
            }
        }
        out.extend(tri.map(|p| self.vertex(p, foam_strength)));
    }
}
