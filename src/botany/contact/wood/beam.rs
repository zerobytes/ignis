//! Integrate a clamped, tapered rod in its own rest frame. A section sees
//! the moment of the forces outboard of it. Downstream of a point force the
//! extra curvature is zero, but the tangent and displacement persist.
use super::{Body, PUSH_NEWTONS, Tree};
use crate::meshes;
use glam::{Quat, Vec3};
use std::{collections::HashMap, ops::Range, sync::Arc};

pub(super) struct Axis {
    pub parent: Option<usize>,
    pub insertion: f32,
    pub base: Vec3,
    pub spans: Range<usize>,
    pub length: f32,
    pub mass: f32,
    pub compliance: f32,
}

#[derive(Default, Clone, Copy)]
struct Load {
    at: f32,
    force: Vec3,
}
impl Load {
    // A single hand covers several samples. Do not multiply its force by
    // tessellation density or by the number of shoots touching the hand.
    fn include(&mut self, other: Self) {
        if other.force.length_squared() > self.force.length_squared() {
            *self = other;
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Spring {
    value: Vec3,
    velocity: Vec3,
}
impl Spring {
    fn advance(&mut self, target: Vec3, omega: f32) {
        // Exact step for a critically damped mode under a constant load.
        let dt = crate::model::FIXED_DT;
        let delta = self.value - target;
        let slope = self.velocity + omega * delta;
        let decay = (-omega * dt).exp();
        self.value = target + (delta + dt * slope) * decay;
        self.velocity = (self.velocity - dt * omega * slope) * decay;
        if self.value.length_squared() + 0.01 * self.velocity.length_squared() < 1e-15 {
            *self = Self::default();
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Mode {
    wind: Spring,
    pressure: Spring,
    load: Load,
    at: f32,
}
#[derive(Default)]
struct Placement {
    modes: Vec<Mode>,
    seen: bool,
}

#[derive(Clone, Copy, Default)]
struct Frame {
    rotation: Quat,
    translation: Vec3,
}
impl Frame {
    fn point(self, p: Vec3) -> Vec3 {
        self.rotation * p + self.translation
    }
    fn mix(self, b: Self, t: f32) -> Self {
        Self {
            rotation: self.rotation.lerp(b.rotation, t),
            translation: self.translation.lerp(b.translation, t),
        }
    }
}

pub const ROW: usize = 512;
pub const ROWS: usize = 512;
#[derive(Default, Clone)]
pub struct Palette {
    // Each joint occupies two RGBA32F texels. Zero address means unbound.
    pub(crate) joints: Arc<Vec<[[f32; 4]; 2]>>,
    pub(crate) addresses: HashMap<String, u32>,
}
#[derive(Default)]
pub struct Motion {
    placements: HashMap<String, Placement>,
    pub palette: Palette,
    frames: Vec<Frame>,
    pub yielding: usize,
    pub loaded: usize,
    pub peak: f32,
    pub wind_peak: f32,
    pub curved: usize,
}
impl Motion {
    pub(super) fn begin(&mut self) {
        self.yielding = 0;
        self.loaded = 0;
        self.peak = 0.;
        self.wind_peak = 0.;
        self.curved = 0;
        Arc::make_mut(&mut self.palette.joints).clear();
        self.palette.addresses.clear();
        self.frames.clear();
        for p in self.placements.values_mut() {
            p.seen = false;
        }
    }
    pub(super) fn end(&mut self) {
        self.placements.retain(|_, p| p.seen);
        let joints = Arc::make_mut(&mut self.palette.joints);
        joints.resize(joints.len().next_multiple_of(ROW), [[0.; 4]; 2]);
    }
    pub(super) fn fits(&self, count: usize) -> bool {
        self.frames.len() + count <= ROW * ROWS
    }
    pub(super) fn at(&self, index: usize, p: Vec3) -> Vec3 {
        self.frames[index].point(p)
    }
    pub(super) fn solve(
        &mut self,
        tree: &Tree,
        instance: &meshes::Instance,
        body: &Body,
        air: Vec3,
        blend: f32,
        nearby: &mut Vec<u32>,
    ) -> Option<usize> {
        let scale = instance.scale;
        let origin = Vec3::from(instance.position);
        let q = Quat::from_array(instance.rotation).normalize();
        let base = self.frames.len();
        let state = self.placements.entry(instance.id.clone()).or_default();
        state.seen = true;
        state.modes.resize(tree.axes.len(), Mode::default());
        let modes = &mut state.modes;
        // Porous foliage exposes less area as it aligns with the flow.
        let speed = air.length();
        let drag = air * (speed / (1. + speed * speed / 1200.));
        let mut wind = false;
        for (axis, mode) in tree.axes.iter().zip(modes.iter_mut()) {
            mode.load = Load::default();
            let omega = (axis.compliance * axis.mass).max(1e-6).sqrt().recip() / scale;
            mode.wind.advance(drag, omega.clamp(1.5, 24.));
            wind |= mode.wind.value.length_squared() > 1e-8;
        }
        self.frames.resize(base + tree.joints, Frame::default());
        let frames = &mut self.frames[base..];
        if wind {
            tree.pose(modes, frames, false);
            // Wind moves the contact point too. The rest BVH cannot reject
            // an axis swept into the body by a gust.
            nearby.clear();
            let center = q.conjugate() * (body.center - origin) / scale;
            let bound = (body.half.length() + body.margin.max(0.15)) / scale;
            for (i, s) in tree.spans.iter().enumerate() {
                let a = frames[s.joint].point(s.a);
                let b = frames[s.joint + 1].point(s.b);
                self.wind_peak = self.wind_peak.max(scale * b.distance(s.b));
                let d = (center - (a + b) * 0.5).length_squared();
                if d < (bound + s.radius + 0.5 * s.length).powi(2) {
                    nearby.push(i as u32);
                }
            }
        }
        let flex = tree.profile.wood_flex;
        if body.strength * flex > 0. {
            for &i in nearby.iter() {
                let s = &tree.spans[i as usize];
                let a = origin + q * (frames[s.joint].point(s.a) * scale);
                let b = origin + q * (frames[s.joint + 1].point(s.b) * scale);
                let compliance = s.compliance * flex / scale;
                let capacity = body.strength * PUSH_NEWTONS * compliance;
                if capacity < 1e-5 {
                    continue;
                }
                let (t, push) = body.load(a, b, s.radius * scale, capacity);
                if push == Vec3::ZERO {
                    continue;
                }
                let at = s.start + t * s.length;
                // The direction is measured on the wind-bent shaft. Only
                // transverse force creates a bending moment.
                let local = q.conjugate() * push;
                let force = frames[s.joint].rotation.conjugate()
                    * local
                    * (flex / (compliance * scale * scale));
                modes[s.axis].load.include(Load { at, force });
                self.loaded += 1;
            }
            // Transfer the reaction to each supporting branch at the graft.
            for (i, axis) in tree.axes.iter().enumerate().rev() {
                if let Some(parent) = axis.parent {
                    let force = modes[i].load.force;
                    modes[parent].load.include(Load {
                        at: tree.axes[parent].length * axis.insertion,
                        force,
                    });
                }
            }
        }
        let mut pressed = false;
        for (mode, axis) in modes.iter_mut().zip(&tree.axes) {
            if mode.load.force != Vec3::ZERO {
                mode.at = mode.load.at;
            }
            let omega = (axis.compliance * axis.mass).max(1e-6).sqrt().recip() / scale;
            mode.pressure.advance(
                mode.load.force,
                (omega * (0.5 + tree.profile.recovery)).clamp(7., 90.),
            );
            if mode.pressure.value != Vec3::ZERO {
                self.curved += 1;
                pressed = true;
            }
        }
        if pressed {
            let tip = |f: &[Frame], axis: &Axis| {
                let span = &tree.spans[axis.spans.end - 1];
                f[span.joint + 1].point(span.b)
            };
            let before: Vec<_> = tree.axes.iter().map(|a| tip(frames, a)).collect();
            tree.pose(modes, frames, true);
            for (axis, old) in tree.axes.iter().zip(before) {
                self.peak = self.peak.max(scale * old.distance(tip(frames, axis)));
            }
        }
        let joints = Arc::make_mut(&mut self.palette.joints);
        self.palette
            .addresses
            .insert(instance.id.clone(), base as u32 + 1);
        joints.extend(frames.iter().map(|f| {
            [
                f.rotation.to_array(),
                f.translation.extend(blend).to_array(),
            ]
        }));
        Some(base)
    }
}

impl Tree {
    fn pose(&self, modes: &[Mode], frames: &mut [Frame], contact: bool) {
        for (axis, mode) in self.axes.iter().zip(modes) {
            let graft = axis.parent.map_or_else(Frame::default, |p| {
                let parent = &self.axes[p];
                let u = axis.insertion * parent.spans.len() as f32;
                let i = (u as usize).min(parent.spans.len() - 1);
                let j = self.spans[parent.spans.start + i].joint;
                frames[j].mix(frames[j + 1], u - i as f32)
            });
            let mut point = graft.point(axis.base);
            let mut rotation = graft.rotation;
            frames[self.spans[axis.spans.start].joint] = graft;
            // A trunk sees the projected crown. A branch sees the narrower
            // band of foliage along its own length. F = rho Cd A v|v| / 2.
            let area = if axis.parent.is_none() {
                std::f32::consts::FRAC_PI_2 * self.width * axis.length
            } else {
                0.35 * axis.length * axis.length
            };
            let high = ((mode.wind.value.length() - 60.) / 410.).clamp(0., 1.);
            let exposure = if axis.parent.is_none() {
                1. + 1.2 * high * high * (3. - 2. * high)
            } else {
                1.
            };
            let distributed = mode.wind.value * (0.21 * area * exposure / axis.length.max(1e-5));
            let mut angle = 0.0f32;
            for s in &self.spans[axis.spans.clone()] {
                let d = s.b - s.a;
                let tangent = d.normalize_or_zero();
                let mid = s.start + 0.5 * s.length;
                let arm = (axis.length - mid).max(0.);
                // Integral of lever arm over the load beyond this section.
                let mut moment = distributed * (0.5 * arm * arm);
                if contact && s.start < mode.at {
                    let remaining = mode.at - s.start;
                    let loaded = remaining.min(s.length);
                    moment +=
                        mode.pressure.value * ((remaining - 0.5 * loaded) * loaded / s.length);
                }
                let turn = tangent.cross(moment) * (s.length * s.inverse_ei);
                // Smooth finite-rotation limit. Integrating the tangent at the
                // midpoint preserves each segment's length even at large angles.
                let raw = turn.length();
                let limit = if axis.parent.is_none() { 1.08 } else { 1.4 };
                let room = (limit - angle).max(0.);
                let theta = room * (raw / (room + raw + 1e-12));
                angle += theta;
                let half = Quat::from_scaled_axis(turn * (0.5 * theta / raw.max(1e-15)));
                let middle = rotation * half;
                point += middle * d;
                rotation = (middle * half).normalize();
                frames[s.joint + 1] = Frame {
                    rotation,
                    translation: point - rotation * s.b,
                };
            }
        }
    }
}
