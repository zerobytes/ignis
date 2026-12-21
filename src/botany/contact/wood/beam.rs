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

#[derive(Default, Clone)]
struct Mode {
    wind: Vec3,
    // Additional rotations in tree space, one per section of a loaded axis.
    bends: Vec<Vec3>,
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
    unloaded: Vec<Frame>,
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

        let frames = &mut self.frames[base..];
        if wind {
            tree.wind_pose(modes, frames);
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
        let force = body.strength * PUSH_NEWTONS * tree.profile.wood_flex / scale.powi(2);
        let mut active = false;
        for (axis, mode) in tree.axes.iter().zip(modes.iter_mut()) {
            if mode.bends.is_empty() {
                continue;
            }
            let omega = (axis.compliance * axis.mass).max(1e-6).sqrt().recip() / scale;
            let rate = (omega * (0.5 + tree.profile.recovery)).clamp(4., 18.);
            let release = 1. - (-rate * crate::model::FIXED_DT).exp();
            for bend in &mut mode.bends {
                *bend *= 1. - release;
            }
            if mode.bends.iter().any(|b| b.length_squared() > 1e-12) {
                active = true;
            } else {
                mode.bends.clear();
            }
        }
        let mut publish = false;
        if active || (force > 0. && !nearby.is_empty()) {
            self.unloaded.clear();
            self.unloaded.extend_from_slice(frames);
            let rest = &self.unloaded;
            if active {
                tree.apply_bends(modes, rest, frames);
                // A returning branch can approach even when its unloaded
                // counterpart is outside the broad phase.
                let center = q.conjugate() * (body.center - origin) / scale;
                let bound = (body.half.length() + body.margin.max(0.2)) / scale;
                nearby.clear();
                for (i, s) in tree.spans.iter().enumerate() {
                    let a = frames[s.joint].point(s.a);
                    let b = frames[s.joint + 1].point(s.b);
                    if center.distance_squared((a + b) * 0.5)
                        < (bound + s.radius + 0.5 * s.length).powi(2)
                    {
                        nearby.push(i as u32);
                    }
                }
            }
            // Contacts act on the current deformed shaft. Refit only the
            // chain of supports after each correction. Reversing traversal
            // prevents a fixed preference for the first or last section.
            let mut touched = Vec::new();
            if force > 0. {
                for pass in 0..4 {
                    let mut changed = false;
                    for k in 0..nearby.len() {
                        let i = nearby[if pass % 2 == 0 {
                            k
                        } else {
                            nearby.len() - 1 - k
                        }] as usize;
                        let s = &tree.spans[i];
                        let world = |p: Vec3| origin + q * (p * scale);
                        let a = world(frames[s.joint].point(s.a));
                        let b = world(frames[s.joint + 1].point(s.b));
                        let (t, push) = body.load(a, b, s.radius * scale);
                        if push == Vec3::ZERO {
                            continue;
                        }
                        let point = q.conjugate() * (a.lerp(b, t) - origin) / scale;
                        let contact = SpanContact {
                            index: i,
                            t,
                            point,
                            push: q.conjugate() * push / scale,
                        };
                        if tree.project(modes, frames, contact, force) {
                            changed = true;
                            touched.push((i, t));
                            tree.refit(s.axis, modes, rest, frames);
                        }
                    }
                    if !changed {
                        break;
                    }
                    // Refresh only candidate chains between iterations.
                    if pass < 3 {
                        let mut last = None;
                        for &i in nearby.iter() {
                            let id = tree.spans[i as usize].axis;
                            if last != Some(id) {
                                tree.refit(id, modes, rest, frames);
                                last = Some(id);
                            }
                        }
                    }
                }
                if !touched.is_empty() {
                    tree.apply_bends(modes, rest, frames);
                }
            }
            touched.sort_unstable_by_key(|v| v.0);
            touched.dedup_by_key(|v| v.0);
            self.loaded += touched.len();
            for (i, t) in touched {
                let s = &tree.spans[i];
                let at = |f: &[Frame]| f[s.joint].point(s.a).lerp(f[s.joint + 1].point(s.b), t);
                self.contact_peak = self.contact_peak.max(scale * at(rest).distance(at(frames)));
            }
            let curved = modes.iter().filter(|m| !m.bends.is_empty()).count();
            self.curved += curved;
            if active || curved > 0 {
                publish = true;
                // Include branches carried into the controller by a parent.
                nearby.clear();
                let center = q.conjugate() * (body.center - origin) / scale;
                let bound = (body.half.length() + body.margin.max(0.2)) / scale;
                for (i, s) in tree.spans.iter().enumerate() {
                    let a = frames[s.joint].point(s.a);
                    let b = frames[s.joint + 1].point(s.b);
                    self.peak = self
                        .peak
                        .max(scale * b.distance(rest[s.joint + 1].point(s.b)));
                    if center.distance_squared((a + b) * 0.5)
                        < (bound + s.radius + 0.5 * s.length).powi(2)
                    {
                        nearby.push(i as u32);
                    }
                }
            }
        }
        // Keep the absolute pose for colliders. Only contact relative to
        // the wind-loaded pose may change the renderer's continuous sway.
        if publish {
            let joints = Arc::make_mut(&mut self.palette.joints);
            self.palette
                .addresses
                .insert(instance.id.clone(), joints.len() as u32 + 1);
            joints.extend(frames.iter().zip(&self.unloaded).map(|(f, rest)| {
                if f.rotation == rest.rotation && f.translation == rest.translation {
                    return [Quat::IDENTITY.to_array(), [0., 0., 0., blend]];
                }
                let rotation = (f.rotation * rest.rotation.conjugate()).normalize();
                let translation = f.translation - rotation * rest.translation;
                [rotation.to_array(), translation.extend(blend).to_array()]
            }));
        }
        Some(base)
    }
}

impl Tree {
    fn wind_pose(&self, modes: &[Mode], frames: &mut [Frame]) {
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

/// Contact on a deformed section, with position and displacement in tree space.
struct SpanContact {
    index: usize,
    t: f32,
    point: Vec3,
    push: Vec3,
}

impl Tree {
    // Linearized normal displacement per unit force is the sum of
    // |lever x normal|² ds/EI over all supporting sections. Solve for
    // the missing displacement only, preserving other contacts' bends.
    fn project(
        &self,
        modes: &mut [Mode],
        frames: &[Frame],
        SpanContact {
            index,
            t,
            point,
            push,
        }: SpanContact,
        force: f32,
    ) -> bool {
        let normal = push.normalize_or_zero();
        let mut compliance = 0.;
        for pass in 0..2 {
            let mut id = self.spans[index].axis;
            let mut end = index;
            let mut fraction = t;
            let load = if pass == 0 {
                0.
            } else {
                0.85 * push.length() / compliance
            };
            loop {
                let axis = &self.axes[id];
                for k in axis.spans.start..=end {
                    let s = &self.spans[k];
                    let u = if k == end { fraction } else { 1. };
                    let a = frames[s.joint].point(s.a);
                    let b = frames[s.joint + 1].point(s.b);
                    let arm = point - a.lerp(b, 0.5 * u);
                    let tangent = (b - a).normalize_or_zero();
                    let torque = arm.cross(normal);
                    let gradient = torque - tangent * torque.dot(tangent);
                    let weight = u * s.length * s.inverse_ei;
                    if pass == 0 {
                        compliance += gradient.length_squared() * weight;
                    } else {
                        let mode = &mut modes[id];
                        mode.bends.resize(axis.spans.len(), Vec3::ZERO);
                        let bend = &mut mode.bends[k - axis.spans.start];
                        let response = gradient * weight;
                        // Bound total curvature even with many overlapping
                        // capsules. A weak emitter cannot fold stiff wood.
                        let limit = (1.5 * s.length / axis.length).min(force * response.length());
                        let next = *bend + response * load.min(force);
                        if next.length_squared() > bend.length_squared() {
                            *bend = next.clamp_length_max(limit.max(bend.length()));
                        } else {
                            *bend = next;
                        }
                    }
                }
                let Some(parent) = axis.parent else {
                    break;
                };
                let support = &self.axes[parent];
                let x = axis.insertion * support.spans.len() as f32;
                let slot = (x as usize).min(support.spans.len() - 1);
                fraction = x - slot as f32;
                end = support.spans.start + slot;
                id = parent;
            }
            if compliance * force < 1e-6 {
                return false;
            }
        }
        true
    }

    fn refit(&self, id: usize, modes: &[Mode], rest: &[Frame], frames: &mut [Frame]) {
        if let Some(parent) = self.axes[id].parent {
            self.refit(parent, modes, rest, frames);
        }
        self.bend_axis(id, modes, rest, frames);
    }
    fn apply_bends(&self, modes: &[Mode], rest: &[Frame], frames: &mut [Frame]) {
        for id in 0..self.axes.len() {
            self.bend_axis(id, modes, rest, frames);
        }
    }
    fn bend_axis(&self, id: usize, modes: &[Mode], rest: &[Frame], frames: &mut [Frame]) {
        let axis = &self.axes[id];
        let bends = &modes[id].bends;
        let start = self.spans[axis.spans.start].joint;
        let graft = axis.parent.map_or(rest[start], |parent| {
            let support = &self.axes[parent];
            let x = axis.insertion * support.spans.len() as f32;
            let slot = (x as usize).min(support.spans.len() - 1);
            let j = self.spans[support.spans.start + slot].joint;
            frames[j].mix(frames[j + 1], x - slot as f32)
        });
        if bends.is_empty()
            && graft.rotation == rest[start].rotation
            && graft.translation == rest[start].translation
        {
            return;
        }
        frames[start] = graft;
        let mut point = graft.point(axis.base);
        let mut delta = graft.rotation * rest[start].rotation.conjugate();
        for (k, s) in self.spans[axis.spans.clone()].iter().enumerate() {
            let j = s.joint;
            let edge = rest[j + 1].point(s.b) - rest[j].point(s.a);
            let half = Quat::from_scaled_axis(bends.get(k).copied().unwrap_or_default() * 0.5);
            point += half * (delta * edge);
            delta = (half * half * delta).normalize();
            let rotation = delta * rest[j + 1].rotation;
            frames[j + 1] = Frame {
                rotation,
                translation: point - rotation * s.b,
            };
        }
    }
}
