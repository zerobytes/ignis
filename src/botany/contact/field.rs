//! Local mechanical response in metres. Independent of cameras, planet anchors
//! and the actor type. Each tick blends overlapping contacts per cell.
//! Two damped responses let plants share samples while recovering at different rates.
use crate::contact_force::{Sample, Shape};
use glam::{IVec3, Quat, Vec3};
use std::sync::Arc;
pub(crate) const SIDE: usize = 40;
pub(crate) const HEIGHT: usize = 24;
const COUNT: usize = SIDE * SIDE * HEIGHT;
pub(crate) const CELL: f32 = 0.1;
const START: Vec3 = Vec3::new(-2., -0.3, -2.);
const DT: f32 = crate::model::FIXED_DT;
fn index(p: IVec3) -> usize {
    (p.z as usize * HEIGHT + p.y as usize) * SIDE + p.x as usize
}
const LIMIT: IVec3 = IVec3::new(SIDE as i32, HEIGHT as i32, SIDE as i32);

#[derive(Clone, Copy, Default)]
struct Spring {
    offset: Vec3,
    velocity: Vec3,
}
#[derive(Clone, Copy, Default)]
struct Node {
    modes: [Spring; 2],
    target: Vec3,
    load: f32,
    weight: f32,
}

pub struct Field {
    pub(crate) origin: Vec3,
    nodes: Vec<Node>,
    scratch: Vec<Node>,
    pub(crate) pixels: Arc<Vec<[i8; 4]>>,
    pub active: usize,
    pub peak: f32,
}
impl Default for Field {
    fn default() -> Self {
        Self {
            origin: START,
            nodes: vec![Node::default(); COUNT],
            scratch: vec![Node::default(); COUNT],
            pixels: Arc::new(vec![[0; 4]; 2 * COUNT]),
            active: 0,
            peak: 0.,
        }
    }
}
impl Field {
    // Translate by whole cells only. Sub-cell motion stays in the origin,
    // avoiding accumulated interpolation blur while the player walks away.
    pub fn recenter(&mut self, rotation: Quat, translation: Vec3) {
        self.origin = rotation * self.origin + translation;
        let delta = (START - self.origin) / CELL;
        if !delta.is_finite() || delta.abs().cmpge(LIMIT.as_vec3()).any() {
            self.origin = START;
            self.nodes.fill(Node::default());
            return;
        }
        let shift = delta.round().as_ivec3();
        if shift == IVec3::ZERO {
            return;
        }
        self.origin += shift.as_vec3() * CELL;
        self.scratch.fill(Node::default());
        let from = (-shift).max(IVec3::ZERO);
        let to = (LIMIT - shift).min(LIMIT);
        if from.cmplt(to).all() {
            let len = (to.x - from.x) as usize;
            for z in from.z..to.z {
                for y in from.y..to.y {
                    let p = IVec3::new(from.x, y, z);
                    let dst = index(p);
                    let src = index(p + shift);
                    self.scratch[dst..dst + len].copy_from_slice(&self.nodes[src..src + len]);
                }
            }
        }
        std::mem::swap(&mut self.nodes, &mut self.scratch);
    }

    /// Step once at FIXED_DT after applying all external sources. An empty
    /// tick releases existing loads, so disabling an emitter leaves no ghost.
    pub fn integrate(&mut self) {
        self.active = 0;
        self.peak = 0.;
        let pixels = Arc::make_mut(&mut self.pixels);
        // A whole-cell shift changes the address of every retained sample.
        // Clear vacated texels even when their new nodes are asleep.
        pixels.fill([0; 4]);
        let (slow, fast) = pixels.split_at_mut(COUNT);
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if node.load == 0.
                && node
                    .modes
                    .iter()
                    .all(|m| m.offset == Vec3::ZERO && m.velocity == Vec3::ZERO)
            {
                continue;
            }
            self.active += usize::from(node.load > 0.);
            let k = 3600. * node.load;
            for (j, (rest, drag, pixel)) in [(38., 10., &mut slow[i]), (210., 22., &mut fast[i])]
                .into_iter()
                .enumerate()
            {
                let mode = &mut node.modes[j];
                let damping = drag + 65. * node.load;
                let force = k * (node.target - mode.offset) - rest * mode.offset;
                mode.velocity =
                    (mode.velocity + DT * force) / (1. + DT * damping + DT * DT * (rest + k));
                mode.offset += DT * mode.velocity;
                if mode.offset.length_squared() + 0.01 * mode.velocity.length_squared() < 1e-7 {
                    *mode = Spring::default();
                }
                let length = mode.offset.length();
                self.peak = self.peak.max(length);
                *pixel = (mode.offset.extend(length) * (127. / 0.65))
                    .round()
                    .to_array()
                    .map(|v| v as i8);
            }
            node.target = Vec3::ZERO;
            node.load = 0.;
            node.weight = 0.;
        }
    }
    /// Sample the response for a generated organ in the local frame.
    /// This is the CPU equivalent of the two filtered texture lookups,
    /// before the geometry applies its root constraint or bend limits.
    pub fn displacement(&self, point: Vec3, response: super::Flex) -> Vec3 {
        let p = (point - self.origin) / CELL;
        let edge = p.min(LIMIT.as_vec3() - Vec3::ONE - p).min_element();
        if !p.is_finite() || edge <= 0. {
            return Vec3::ZERO;
        }
        let fade = (edge / 2.5).min(1.);
        let base = p.floor().as_ivec3();
        let f = p - base.as_vec3();
        let mut offset = Vec3::ZERO;
        for z in 0..=1 {
            for y in 0..=1 {
                for x in 0..=1 {
                    let corner = IVec3::new(x, y, z);
                    let w = Vec3::ONE - (corner.as_vec3() - f).abs();
                    let modes = &self.nodes[index(base + corner)].modes;
                    offset +=
                        modes[0].offset.lerp(modes[1].offset, response.fast) * w.x * w.y * w.z;
                }
            }
        }
        offset * response.gain * fade * fade * (3. - 2. * fade)
    }
    pub fn apply(&mut self, source: Sample, shape: Shape) {
        if source.strength <= 0.
            || !source.strength.is_finite()
            || !source.velocity.is_finite()
            || !source.position.is_finite()
        {
            return;
        }
        let (a, b, radius, half, boxed) = match shape {
            Shape::Box { half } => (source.position, source.position, 0., half, true),
            Shape::Capsule { a, b, radius } => (
                source.position + a,
                source.position + b,
                radius,
                Vec3::ZERO,
                false,
            ),
        };
        if !a.is_finite()
            || !b.is_finite()
            || !half.is_finite()
            || !radius.is_finite()
            || radius < 0.
            || half.min_element() < 0.
        {
            return;
        }
        let velocity = source.velocity;
        let extent = if boxed { half } else { Vec3::splat(radius) } + Vec3::splat(0.27);
        let lo = ((a.min(b) - extent - self.origin) / CELL)
            .floor()
            .as_ivec3()
            .max(IVec3::ZERO);
        let hi = ((a.max(b) + extent - self.origin) / CELL)
            .ceil()
            .as_ivec3()
            .min(LIMIT);
        let axis = b - a;
        let along = axis / axis.length_squared().max(1e-6);
        let drag = velocity.clamp_length_max(5.) * 0.15;
        let strength = source.strength.min(4.).sqrt();
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let cell = IVec3::new(x, y, z);
                    let p = self.origin + cell.as_vec3() * CELL - a;
                    let (radial, gap) = if boxed {
                        let d = p.abs() - half;
                        let outside = d.max(Vec3::ZERO);
                        let dir = if outside != Vec3::ZERO {
                            outside * p.signum()
                        } else if d.x >= d.z {
                            Vec3::X * p.x.signum()
                        } else {
                            Vec3::Z * p.z.signum()
                        };
                        (dir, outside.length() + d.max_element().min(0.))
                    } else {
                        let r = p - axis * p.dot(along).clamp(0., 1.);
                        (r, r.length() - radius)
                    };
                    let t = (1. - gap.max(0.) / 0.26).max(0.);
                    let load = t * t * (3. - 2. * t);
                    let node = &mut self.nodes[index(cell)];
                    let amplitude = (0.45 + 0.17 * drag.length()) * load * strength;
                    if amplitude <= 0. {
                        continue;
                    }
                    let outward = radial
                        .try_normalize()
                        .unwrap_or_else(|| velocity.try_normalize().unwrap_or(Vec3::NEG_Z));
                    let direction = (outward + drag - Vec3::Y * 0.18).normalize_or_zero();
                    // Blend overlapping limbs continuously without doubling
                    // pressure when several capsules cover the same joint.
                    let weight = amplitude * amplitude;
                    node.weight += weight;
                    node.target = node.target.lerp(
                        direction * amplitude.min(0.65),
                        weight / node.weight.max(f32::MIN_POSITIVE),
                    );
                    node.load = node.load.max(load);
                }
            }
        }
    }
}
