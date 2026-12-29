//! Local free-surface approximation in the same tangent frame as the river.
//! Base discharge and collision remain independent of the visual tessellation.
use super::{Obstacle, Point, Whitewater};
use crate::render::Vertex;
use glam::{Vec2, Vec3, Vec3Swizzles};

const SIDE: usize = 32;
const MAX_CELL: usize = 24;
const CELL: f32 = 6.;
const REACH: f32 = 6.5;

// Only the undeformed point may guide a split. The evaluated vertex is
// shared by all incident children, including the travelling wave phase.
struct Corner {
    point: Point,
    vertex: Vertex,
}

#[derive(Clone, Copy)]
struct Influence {
    body: Obstacle,
    axis: Vec2,
    breaking: f32,
    phase: Vec2,
}

#[derive(Default)]
pub(crate) struct Wakes {
    cells: Vec<Vec<Influence>>,
    active: bool,
    hull_waves: bool,
}

fn cell(x: f32) -> usize {
    ((x / CELL).floor() as i32 + SIDE as i32 / 2).clamp(0, SIDE as i32 - 1) as usize
}

pub(super) fn fade(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Wakes {
    pub(crate) fn prepare(&mut self, bodies: &[Obstacle], seconds: f32, hull_waves: bool) {
        self.hull_waves = hull_waves;
        self.active = hull_waves;
        if bodies.is_empty() && !hull_waves {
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
            let seed = crate::procedural_fields::random(b.seed) as f32;
            let clock = seconds * (std::f32::consts::TAU / 600.);
            let influence = Influence {
                body: b,
                axis: b.current.xz().normalize_or_zero(),
                breaking: b.breaking(),
                phase: Vec2::new(
                    19. * seed - clock * (804. + (seed * 319.).round()),
                    43. * seed - clock * (1387. - (seed * 241.).round()),
                ),
            };
            for z in cell(p.z - reach)..=cell(p.z + reach) {
                for x in cell(p.x - reach)..=cell(p.x + reach) {
                    let list = &mut self.cells[z * SIDE + x];
                    if list.len() < MAX_CELL {
                        list.push(influence);
                    }
                }
            }
        }
    }

    pub(super) fn active(&self) -> bool {
        self.active
    }

    fn nearby(&self, p: Vec2) -> &[Influence] {
        if !self.active { return &[]; }
        &self.cells[cell(p.y) * SIDE + cell(p.x)]
    }

    // An edge's two neighbours must agree on every midpoint, including
    // across batch boundaries. Never use face centres or camera direction.
    fn split(&self, a: Point, b: Point, lake: u32) -> bool {
        let mid = (a.pos.xz() + b.pos.xz()) * 0.5;
        let dist2 = mid.length_squared();
        if dist2 > 32. * 32. {
            return false;
        }
        let len2 = a.pos.xz().distance_squared(b.pos.xz());
        // The beach is coarser than the permanent waterline. Refine
        // the moving front on the same edges even without any bodies.
        if lake != 0 && (a.rim.lake == lake || b.rim.lake == lake)
            && dist2 < 23.*23. && a.depth.min(b.depth) < 3.
            && len2 > (0.27 + 0.00065 * dist2).powi(2) {
            return true;
        }
        let floor = 0.032 + dist2 * 0.0015;
        if len2 <= floor * floor {
            return false;
        }
        // Resolve the travelling field even after the last foam patch has
        // disappeared. The texture supplies finer slopes beyond this radius.
        if self.hull_waves && len2 > (0.38 + 0.0016 * dist2).powi(2) {
            return true;
        }
        self.nearby(mid).iter().any(|influence| {
            let o = &influence.body;
            let r = o.radius;
            let d2 = mid.distance_squared(o.center.xz());
            // Resolve the crests near the body, then relax spacing across
            // the broad lee. Identical world edges use identical thresholds.
            let target = floor.max((0.23 - 0.136 * influence.breaking) * r + 0.022 * d2 / r);
            d2 < (4.4 * r).powi(2) + 0.5 * len2 && len2 > target * target
        })
    }

    fn vertex(&self, p: Point, optics: Whitewater) -> Vertex {
        let x = p.pos.xz();
        let mut slope = Vec2::ZERO;
        let mut change = Vec2::ZERO;
        let mut rise = 0.;
        let mut agitation = 0.;
        let mut bubbles = 0.;
        let mut caps = 0.;
        let mut weight = 0.;
        if x.length_squared() < 94. * 94. && p.depth > 0.001 {
            for influence in self.nearby(x) {
                let b = &influence.body;
                let r = b.radius;
                let d = (x - b.center.xz()) / r;
                let d2 = d.length_squared();
                if d2 >= REACH * REACH {
                    continue;
                }
                let current = b.current.xz();
                let axis = influence.axis;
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
                if let Some(age) = b.trail_age {
                    // Only the bubbles follow the old stern samples. Heights
                    // and normals now travel independently in the wave field.
                    let cross = v.abs() - (0.88 + 1.85 * age);
                    let shoulder = lobe(u, cross, 1.3, 7.) - 0.48 * lobe(u, cross + 0.51, 1.3, 6.);
                    let wash = lobe(u, v, 1.3, 2.4 / (1. + age)).x * (-1.65 * age).exp();
                    let amount = support * b.blockage;
                    bubbles += amount * (0.33 * shoulder.x.max(0.) + 0.92 * wash);
                    caps += amount * (0.42 * shoulder.x.max(0.) + 0.28 * wash);
                    agitation += amount * (wash + shoulder.x.abs());
                    change += axis * (amount * wash * 2.);
                    continue;
                }
                // Keep the stagnation mound attached to the upstream face.
                // The breaking waves start beside the obstacle, so their
                // troughs cannot cancel the mound or whiten its whole face.
                let front = lobe(u + 1.12, v, 1.30, 0.88);
                let lee = lobe(u - 1.88, v, 0.29, 1.05);
                let sides = lobe(u + 0.28, v.abs() - 1., 1.15, 4.);
                let mut shape = 1.18 * front - 0.62 * lee
                    + 0.36 * Vec3::new(sides.x, sides.y, sides.z * v.signum());

                let breaking = influence.breaking;
                let mut shear = 0.;
                let mut cap = 0.;
                if u > -1. && distance < 32. {
                    // Oblique standing waves. A raised lip and adjacent
                    // trough follow a curved line from each shoulder. The
                    // pulse travels along that line, not across the bow.
                    let near = fade((32. - distance) / 16.);
                    let t = ((u + 1.) / 1.35).min(1.);
                    let gain = near * fade(t);
                    let dg = near * 6. * t * (1. - t) / 1.35;
                    let side = v.signum();
                    let phase = if v < 0. { influence.phase.y } else { influence.phase.x };
                    let (pulse, dp) = (3.45 * u + phase).sin_cos();
                    let spread = 0.22 + 0.035 * u;
                    let cross = v.abs() - 1.02 - u * spread - 0.065 * pulse;
                    let dc = -spread - 0.035 * u - 0.065 * 3.45 * dp;
                    let lip = lobe(u - 1.08, cross, 0.19, 12.);
                    let trough = lobe(u - 1.36, cross - 0.44, 0.21, 7.);
                    let arm = lip - 0.42 * trough;
                    let steepness = (0.32 * r / b.head).min(1.);
                    let height = 0.27 + steepness * breaking * (0.54 + 0.21 * pulse);
                    let dh = steepness * breaking * 0.21 * 3.45 * dp;
                    shape += Vec3::new(
                        gain * height * arm.x,
                        gain * height * (arm.y + dc * arm.z) + (dg * height + gain * dh) * arm.x,
                        gain * height * arm.z * side,
                    );
                    shear = gain * lip.x;
                    cap = breaking * shear * fade((arm.x - 0.22) / 0.60)
                        * (0.76 + 0.24 * pulse);

                    // The two jets rejoin in the lee. Long transverse rolls
                    // have broad troughs and shorter positive peaks. Use the
                    // same height derivative for the refracted and reflected ray.
                    if breaking > 0. && u > 0. {
                        let envelope = lobe(u - 2.85, v, 0.32, 0.67);
                        let (a, ca) = (3.7 * u + 0.84 * v * v + influence.phase.x).sin_cos();
                        let (b, cb) = (5.1 * u - 1.8 * v + influence.phase.y).sin_cos();
                        let wave = 0.69 * a + 0.31 * b;
                        let lift = 0.58 * wave + 0.33 * (wave * wave - 0.28);
                        let scale = near * breaking * fade(u);
                        let ds = near * breaking * 6. * u * (1. - u).max(0.);
                        let tangent = (0.58 + 0.66 * wave) * envelope.x;
                        shape += scale * Vec3::new(
                            envelope.x * lift,
                            envelope.y * lift + tangent * (2.553 * ca + 1.581 * cb),
                            envelope.z * lift + tangent * (1.1592 * v * ca - 0.558 * cb),
                        ) + Vec3::Y * (ds * envelope.x * lift);
                        cap += scale * envelope.x * fade((wave - 0.32) / 0.58);
                    }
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
                // Submerged bubbles trail a breaking wave. Surface foam
                // belongs to the lip itself, not the whole pressure field.
                let trail = lobe(u - 2.45, v, 0.18, 1.45).x;
                bubbles += amount * (0.74 * cap + breaking
                    * (0.10 * sides.x + 0.21 * shear + 0.16 * trail));
                caps += amount * cap;
                weight += amount / d2.max(1.);
            }
        }
        let scale = 1. / weight.max(1.);
        let dy = (rise * scale).clamp((-0.55 * p.depth.max(0.)).max(-0.36), 0.36);
        let mut vertex = crate::earthwork::vertex(
            (p.pos + p.normal * dy).to_array(),
            p.surface_normal().to_array(),
            (p.current + Vec3::new(change.x, 0., change.y) * scale).to_array(),
        );
        let grad = (slope * scale).clamp_length_max(1.45);
        vertex.material = p.rim.packed();
        vertex.rest_position = [grad.x, agitation.min(1.).max(p.mixing), grad.y];
        let air = p.aeration + (1. - p.aeration) * (bubbles * scale).min(1.);
        let foam = p.aeration + (1. - p.aeration) * (caps * scale).min(1.);
        vertex.material_projection_weights = optics.weights(p.depth + dy, air, foam);
        vertex
    }

    pub(super) fn emit(&self, tri: [Point; 3], optics: Whitewater, out: &mut Vec<Vertex>) {
        let corners = tri.map(|point| Corner { point, vertex: self.vertex(point, optics) });
        self.refine(corners.each_ref(), 4, optics, out);
    }

    fn refine(&self, tri: [&Corner; 3], levels: u8, optics: Whitewater, out: &mut Vec<Vertex>) {
        if levels > 0 {
            let marked = [0, 1, 2].map(|i| self.split(tri[i].point, tri[(i + 1) % 3].point, optics.active_lake));
            let count = marked.iter().filter(|&&v| v).count();
            if count > 0 {
                let start = match count {
                    1 => marked.iter().position(|&s| s).unwrap(),
                    2 => (marked.iter().position(|&s| !s).unwrap() + 1) % 3,
                    _ => 0,
                };
                let [a, b, c] = [0, 1, 2].map(|i| tri[(start + i) % 3]);
                let mid = |a: &Corner, b: &Corner| {
                    let (a, b) = (a.point, b.point);
                    let point = Point {
                        rim: a.rim.midpoint(b.rim),
                        pos: (a.pos + b.pos) * 0.5,
                        normal: (a.normal + b.normal) * 0.5,
                        fall: (a.fall + b.fall) * 0.5,
                        depth: (a.depth + b.depth) * 0.5,
                        current: (a.current + b.current) * 0.5,
                        aeration: (a.aeration + b.aeration) * 0.5,
                        mixing: (a.mixing + b.mixing) * 0.5,
                    };
                    Corner { point, vertex: self.vertex(point, optics) }
                };
                let ab = &mid(a, b);
                let mut emit = |f: [&Corner; 3]| self.refine(f, levels - 1, optics, out);
                if count == 1 {
                    emit([a, ab, c]);
                    emit([ab, b, c]);
                } else {
                    let bc = &mid(b, c);
                    emit([ab, b, bc]);
                    if count == 2 {
                        emit([a, ab, c]);
                        emit([ab, bc, c]);
                    } else {
                        let ca = &mid(c, a);
                        emit([a, ab, ca]);
                        emit([ca, bc, c]);
                        emit([ab, bc, ca]);
                    }
                }
                return;
            }
        }
        out.extend(tri.map(|p| p.vertex));
    }
}
