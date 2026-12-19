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
    // Direct contacts retain the application point in the wind-only pose.
    contact: Option<Contact>,
}
#[derive(Clone, Copy)]
struct Contact {
    span: usize,
    t: f32,
    before: Vec3,
    target: Vec3,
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
    wind: Vec3,
    side: Vec3,
    correction: f32,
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
    offsets: Vec<f32>,
    pub contact_peak: f32,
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
        self.offsets.clear();
        self.contact_peak = 0.;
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
    pub(super) fn displaced(&self, j: usize, scale: f32) -> bool {
        self.offsets[j].min(self.offsets[j + 1]) * scale > 0.035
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
        let first = state.modes.is_empty();
        state.seen = true;
        state.modes.resize(tree.axes.len(), Mode::default());
        let modes = &mut state.modes;
        let drag = crate::botany::wind::drag(air);
        let mut wind = false;
        for (axis, mode) in tree.axes.iter().zip(modes.iter_mut()) {
            mode.load = Load::default();
            let omega = (axis.compliance * axis.mass).max(1e-6).sqrt().recip() / scale;
            let fast = ((omega / std::f32::consts::TAU - 0.25) / 0.55).clamp(0., 1.);
            if first {
                mode.wind = drag;
            } else {
                crate::botany::wind::follow(&mut mode.wind, drag, crate::model::FIXED_DT, fast);
            }
            wind |= mode.wind.length_squared() > 1e-8;
        }
        self.frames.resize(base + tree.joints, Frame::default());
        self.offsets.resize(base + tree.joints, 0.);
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
                let mode = &mut modes[s.axis];
                let (t, push) = body.load(a, b, s.radius * scale, q * mode.side);
                if push == Vec3::ZERO {
                    continue;
                }
                let at = s.start + t * s.length;
                let target = q.conjugate() * push;
                let distance = (target.length() + mode.correction).clamp(0., capacity);
                let force =
                    target.normalize_or_zero() * (distance * flex / (compliance * scale * scale));
                mode.load.include(Load {
                    at,
                    force,
                    contact: Some(Contact {
                        span: i as usize,
                        t,
                        before: frames[s.joint]
                            .point(s.a)
                            .lerp(frames[s.joint + 1].point(s.b), t),
                        target,
                    }),
                });
                self.loaded += 1;
            }
            // Transfer the reaction to each supporting branch at the graft.
            for (i, axis) in tree.axes.iter().enumerate().rev() {
                if let Some(parent) = axis.parent {
                    let force = modes[i].load.force;
                    modes[parent].load.include(Load {
                        at: tree.axes[parent].length * axis.insertion,
                        force,
                        contact: None,
                    });
                }
            }
        }
        let mut pressed = false;
        for (mode, axis) in modes.iter_mut().zip(&tree.axes) {
            if let Some(c) = mode.load.contact {
                mode.side = c.target.normalize_or_zero();
            } else {
                mode.side = Vec3::ZERO;
                mode.correction = 0.;
            }
            if mode.load.force != Vec3::ZERO {
                mode.at = mode.load.at;
            }
            let omega = (axis.compliance * axis.mass).max(1e-6).sqrt().recip() / scale;
            mode.pressure.advance(
                mode.load.force,
                (omega * (0.5 + tree.profile.recovery)).clamp(
                    if mode.load.force == Vec3::ZERO {
                        7.
                    } else {
                        32.
                    },
                    90.,
                ),
            );
            if mode.pressure.value != Vec3::ZERO {
                self.curved += 1;
                pressed = true;
            }
        }
        if pressed {
            // Keep the unloaded positions to measure actual clearance,
            // including motion inherited from the supporting branches.
            let before = frames.to_vec();
            tree.pose(modes, frames, true);
            for s in &tree.spans {
                let j = s.joint;
                let d = before[j + 1].point(s.b).distance(frames[j + 1].point(s.b));
                self.offsets[base + j + 1] = d;
                self.peak = self.peak.max(scale * d);
            }
            for mode in modes.iter_mut() {
                if let Some(c) = mode.load.contact {
                    let s = &tree.spans[c.span];
                    let after = frames[s.joint]
                        .point(s.a)
                        .lerp(frames[s.joint + 1].point(s.b), c.t);
                    let moved = (after - c.before) * scale;
                    self.contact_peak = self.contact_peak.max(moved.length());
                    // Linear compliance overestimates travel at large angles.
                    // Close the remaining gap over subsequent physics ticks,
                    // without exceeding the emitter force or winding up.
                    let error = c.target.length() - moved.dot(mode.side);
                    mode.correction =
                        (mode.correction + 0.18 * error).clamp(0., 2. * c.target.length());
                }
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
            let pressure = mode.wind.length();
            let high = ((pressure - 60.) / 410.).clamp(0., 1.);
            let exposure = if axis.parent.is_none() {
                1. + 1.2 * high * high * (3. - 2. * high)
            } else {
                1.
            };
            let distributed = mode.wind * (0.21 * area * exposure / axis.length.max(1e-5));
            // A taper may end at nearly zero radius. Limit the curvature
            // from air per metre of shaft so that vanishing pressure cannot
            // hold a hair-thin tip at the maximum angle. Body forces retain
            // the actual section compliance.
            let wind_curvature = pressure / axis.length.max(1e-5);
            let mut angle = 0.0f32;
            for s in &self.spans[axis.spans.clone()] {
                let d = s.b - s.a;
                let tangent = rotation * d.normalize_or_zero();
                let mid = s.start + 0.5 * s.length;
                let arm = (axis.length - mid).max(0.);
                // Integral of lever arm over the load beyond this section.
                let mut moment = distributed * (0.5 * arm * arm);
                let curvature = moment.length() * s.inverse_ei;
                if curvature > wind_curvature {
                    moment *= wind_curvature / curvature;
                }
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
                // Moments are in the tree frame. Use the inherited tangent
                // and stop at alignment, even at a fork on a leaning trunk.
                let mut room = (limit - angle).max(0.);
                if tangent.dot(moment) > 0. {
                    room = room.min(tangent.cross(moment).length() / moment.length().max(1e-15));
                }
                let theta = room * (raw / (room + raw + 1e-12));
                angle += theta;
                let half = Quat::from_scaled_axis(turn * (0.5 * theta / raw.max(1e-15)));
                let middle = half * rotation;
                point += middle * d;
                rotation = (half * middle).normalize();
                frames[s.joint + 1] = Frame {
                    rotation,
                    translation: point - rotation * s.b,
                };
            }
        }
    }
}
