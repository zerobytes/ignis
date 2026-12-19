//! Flexible contact in metres. The controller moves the player. A small moving
//! lattice stores the vegetation's deflection and velocity in the tangent frame.
use super::residency::Anchor;
use crate::{
    model::{Result, invalid},
    render::Vertex,
};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    pub grass: bool,
    pub branches: bool,
    pub solid_wood: bool,
    pub articulated: bool,
}

pub(crate) const SIDE: usize = 40;
pub(crate) const HEIGHT: usize = 24;
const COUNT: usize = SIDE * SIDE * HEIGHT;
const CELL: f32 = 0.1;
const START: Vec3 = Vec3::new(-2., -0.3, -2.);
const DT: f32 = crate::model::FIXED_DT;
fn index(p: IVec3) -> usize {
    (p.z as usize * HEIGHT + p.y as usize) * SIDE + p.x as usize
}
const LIMIT: IVec3 = IVec3::new(SIDE as i32, HEIGHT as i32, SIDE as i32);

#[derive(Clone)]
pub(crate) struct Frame {
    pub origin: [f32; 4],
    pub params: [f32; 4],
    pub pixels: Arc<Vec<[i8; 4]>>,
    pub walker: Arc<Vec<Vertex>>,
}
#[derive(Clone, Copy, Default)]
struct Node {
    offset: Vec3,
    velocity: Vec3,
    target: Vec3,
    load: f32,
}
#[derive(Clone, Copy)]
struct Part {
    a: Vec3,
    b: Vec3,
    r: f32,
    tint: Vec3,
}

pub(crate) struct State {
    pub settings: Settings,
    size: Vec3,
    direction: Vec3,
    phase: f32,
    stride: f32,
    parts: Vec<Part>,
    origin: Vec3,
    nodes: Vec<Node>,
    scratch: Vec<Node>,
    pixels: Arc<Vec<[i8; 4]>>,
    active: usize,
    peak: f32,
    pub wood_spans: usize,
    pub wood_hits: usize,
}

impl State {
    pub fn new(settings: Settings, size: [f32; 3], anchor: Anchor) -> Result<Option<Self>> {
        if !settings.grass && !settings.branches && !settings.solid_wood && !settings.articulated {
            return Ok(None);
        }
        let size = Vec3::from(size);
        if !(1.0..=2.0).contains(&size.y) || size.x.max(size.z) > 1.2 {
            return Err(invalid(
                "Plant contact supports a 1–2 m player up to 1.2 m wide and deep",
            ));
        }
        let mut s = Self {
            settings,
            size,
            direction: Vec3::NEG_Z,
            phase: 0.,
            stride: 0.,
            parts: vec![],
            origin: START,
            nodes: Vec::new(),
            scratch: Vec::new(),
            pixels: Arc::default(),
            active: 0,
            peak: 0.,
            wood_spans: 0,
            wood_hits: 0,
        };
        if settings.articulated {
            s.pose();
        }
        s.configure(settings, anchor);
        Ok(Some(s))
    }
    pub fn configure(&mut self, settings: Settings, anchor: Anchor) {
        let enabled = settings.grass || settings.branches;
        self.settings = settings;
        if !settings.solid_wood {
            self.wood_hits = 0;
            self.wood_spans = 0;
        }
        let was_enabled = !self.nodes.is_empty();
        if enabled != was_enabled {
            let count = if enabled { COUNT } else { 0 };
            self.nodes = vec![Node::default(); count];
            self.scratch = vec![Node::default(); count];
            self.pixels = Arc::new(vec![[0; 4]; count]);
            self.active = 0;
            self.peak = 0.;
            self.origin = START;
            if enabled {
                self.solve(Vec3::ZERO, anchor, anchor, &[]);
            }
        }
    }
    pub fn inspect(&self, meshes: &crate::meshes::Document) -> serde_json::Value {
        // Resolve placement only on inspection. A nearby root is a waypoint,
        // not evidence of a collision with a particular shoot.
        let flexible: std::collections::HashSet<_> = meshes
            .assets
            .iter()
            .filter(|a| {
                a.material
                    .plant_wind
                    .is_some_and(|w| w.limb > 0. || w.flutter > 0.)
            })
            .map(|a| a.id.as_str())
            .collect();
        let nearest = meshes
            .instances
            .iter()
            .filter(|i| flexible.contains(i.asset.as_str()))
            .min_by(|a, b| {
                Vec3::from(a.position)
                    .length_squared()
                    .total_cmp(&Vec3::from(b.position).length_squared())
            })
            .map(|i| serde_json::json!({"asset":i.asset,"position":i.position}));
        serde_json::json!({
            "active": !self.nodes.is_empty() || self.settings.solid_wood,
            "wood_spans": self.wood_spans,
            "wood_hits": self.wood_hits,
            "settings": self.settings,
            "capsules": self.parts.len(),
            "nearest_plant": nearest,
            "cell_meters": CELL,
            "loaded_cells": self.active,
            "max_deflection_meters": self.peak,
        })
    }
    pub fn frame(&self, color: Option<[f32; 3]>) -> Frame {
        let mut walker = Vec::new();
        if let Some(tint) = color {
            self.draw(&mut walker, tint);
        }
        Frame {
            origin: self.origin.extend(CELL).to_array(),
            params: [
                f32::from(self.settings.grass),
                f32::from(self.settings.branches),
                SIDE as f32,
                HEIGHT as f32,
            ],
            pixels: self.pixels.clone(),
            walker: Arc::new(walker),
        }
    }
    // Translate by whole cells only. Sub-cell motion stays in the origin,
    // avoiding accumulated interpolation blur while the player walks away.
    fn recenter(&mut self, old: Anchor, new: Anchor) {
        self.origin = old.point_in(new, self.origin.as_dvec3()).as_vec3();
        let shift = ((START - self.origin) / CELL).round().as_ivec3();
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
    pub fn step(&mut self, old: Anchor, new: Anchor) {
        let travel = -old.origin_in(new).as_vec3();
        let horizontal = travel * Vec3::new(1., 0., 1.);
        let distance = horizontal.length();
        if distance > 0.0001 {
            self.direction = horizontal / distance;
            self.phase = (self.phase + distance * std::f32::consts::TAU / (self.size.y * 1.05))
                % std::f32::consts::TAU;
        }
        self.stride += ((distance / (DT * 2.)).min(1.) - self.stride) * 0.3;
        let previous = std::mem::take(&mut self.parts);
        if self.settings.articulated {
            self.pose();
        }
        if !self.nodes.is_empty() {
            self.solve(travel, old, new, &previous);
        }
    }
    fn solve(&mut self, travel: Vec3, old: Anchor, new: Anchor, previous: &[Part]) {
        self.recenter(old, new);
        if self.settings.articulated {
            for i in 0..self.parts.len() {
                let part = self.parts[i];
                let last = previous.get(i).copied().unwrap_or(part);
                let move_by = travel + 0.5 * (part.a + part.b - last.a - last.b);
                self.load(part, move_by / DT, false);
            }
        } else {
            let center = Vec3::Y * self.size.y * 0.5;
            self.load(
                Part {
                    a: center,
                    b: center,
                    r: 0.,
                    tint: Vec3::ONE,
                },
                travel / DT,
                true,
            );
        }
        self.active = 0;
        self.peak = 0.;
        let pixels = Arc::make_mut(&mut self.pixels);
        for (node, pixel) in self.nodes.iter_mut().zip(pixels) {
            if node.load == 0. && node.offset == Vec3::ZERO && node.velocity == Vec3::ZERO {
                *pixel = [0; 4];
                continue;
            }
            // Implicit damped spring, unit mass. Contact adds a second, much
            // stiffer spring so a foot loads quickly but its trail relaxes.
            let k = 3600. * node.load;
            let damping = 12. + 65. * node.load;
            let force = k * (node.target - node.offset) - 70. * node.offset;
            node.velocity =
                (node.velocity + DT * force) / (1. + DT * damping + DT * DT * (70. + k));
            node.offset += DT * node.velocity;
            if node.load > 0. {
                self.active += 1;
            }
            node.target = Vec3::ZERO;
            node.load = 0.;
            if node.offset.length_squared() + 0.01 * node.velocity.length_squared() < 1e-7 {
                *node = Node::default();
            }
            let length = node.offset.length();
            self.peak = self.peak.max(length);
            *pixel = (node.offset.extend(length) * (127. / 0.65))
                .round()
                .to_array()
                .map(|v| v as i8);
        }
    }
    fn load(&mut self, part: Part, velocity: Vec3, boxed: bool) {
        let half = self.size * 0.5;
        let extent = if boxed { half } else { Vec3::splat(part.r) } + Vec3::splat(0.27);
        let lo = ((part.a.min(part.b) - extent - self.origin) / CELL)
            .floor()
            .as_ivec3()
            .max(IVec3::ZERO);
        let hi = ((part.a.max(part.b) + extent - self.origin) / CELL)
            .ceil()
            .as_ivec3()
            .min(LIMIT);
        let axis = part.b - part.a;
        let along = axis / axis.length_squared().max(1e-6);
        let drag = velocity.clamp_length_max(5.) * 0.15;
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let cell = IVec3::new(x, y, z);
                    let p = self.origin + cell.as_vec3() * CELL - part.a;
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
                        (r, r.length() - part.r)
                    };
                    let t = (1. - gap.max(0.) / 0.26).max(0.);
                    let load = t * t * (3. - 2. * t);
                    let node = &mut self.nodes[index(cell)];
                    if load <= node.load {
                        continue;
                    }
                    let outward = radial.try_normalize().unwrap_or(self.direction);
                    let direction = (outward + drag - Vec3::Y * 0.18).normalize_or_zero();
                    node.target = direction * (0.45 + 0.17 * drag.length()) * load;
                    node.load = load;
                }
            }
        }
    }
    // Both the visible mannequin and the contact solver use these segments.
    // Opposite feet travel half a period apart, driven by actual path length.
    fn pose(&mut self) {
        let scale = self.size.y / 1.8;
        let f = self.direction;
        let right = f.cross(Vec3::Y);
        let up = Vec3::Y;
        let gait = self.stride;
        let hip = up * (0.91 - 0.045 * self.phase.sin().abs() * gait);
        let shoulder = hip + up * 0.49 + f * (0.09 * gait);
        let coat = Vec3::ONE;
        let dark = Vec3::new(0.065, 0.18, 1.7);
        let mut add = |a: Vec3, b: Vec3, r: f32, tint: Vec3| {
            self.parts.push(Part {
                a: a * scale,
                b: b * scale,
                r: r * scale,
                tint,
            })
        };
        add(hip, hip + up * 0.16, 0.156, dark);
        add(hip + up * 0.19, shoulder - up * 0.09, 0.19, coat);
        add(shoulder + up * 0.17, shoulder + up * 0.25, 0.135, coat);
        add(
            shoulder + up * 0.20 + f * 0.082,
            shoulder + up * 0.215 + f * 0.082,
            0.079,
            dark,
        );
        for side in [-1., 1.] {
            let lateral = right * side;
            let swing = self.phase.sin() * side * gait;
            let lift = (self.phase.cos() * side).max(0.) * gait;
            let thigh = hip + lateral * 0.097;
            let ankle = up * (0.12 + lift * 0.16) + lateral * 0.105 + f * (0.34 * swing);
            let leg = ankle - thigh;
            let knee = (thigh + ankle) * 0.5
                + right.cross(leg).normalize_or_zero()
                    * (0.43_f32.powi(2) - 0.25 * leg.length_squared())
                        .max(0.)
                        .sqrt();
            add(thigh, knee, 0.091, dark);
            add(knee, ankle, 0.072, dark);
            add(
                ankle - up * 0.033,
                ankle + f * 0.14 - up * 0.033,
                0.078,
                dark * 0.48,
            );
            let arm = shoulder + lateral * 0.20;
            let elbow = arm - up * 0.27 - f * (swing * 0.18 + 0.045) + lateral * 0.054;
            let hand = elbow - up * (0.26 - 0.09 * swing.abs()) + f * (0.11 - 0.16 * swing);
            add(arm, elbow, 0.077, coat);
            add(elbow, hand, 0.062, coat);
            add(hand, hand - up * 0.05, 0.057, dark);
        }
    }
    fn draw(&self, out: &mut Vec<Vertex>, color: [f32; 3]) {
        for part in &self.parts {
            let axis = (part.b - part.a).normalize_or_zero();
            let tangent = axis.any_orthonormal_vector();
            let second = axis.cross(tangent);
            let tint = part.tint * Vec3::from(color);
            let vertex = |i: usize, j: usize| {
                let angle = i as f32 * std::f32::consts::TAU / 12.;
                let latitude =
                    (j as f32 - if j < 4 { 3. } else { 4. }) * std::f32::consts::FRAC_PI_6;
                let n = axis * latitude.sin()
                    + (tangent * angle.cos() + second * angle.sin()) * latitude.cos();
                let p = if j < 4 { part.a } else { part.b } + n * part.r;
                Vertex {
                    position: p.to_array(),
                    normal: n.to_array(),
                    rest_position: p.to_array(),
                    material: 0,
                    color: tint.to_array(),
                    material_projection_weights: [1. / 3.; 3],
                }
            };
            for i in 0..12 {
                for j in 0..7 {
                    let a = vertex(i, j);
                    let b = vertex(i + 1, j);
                    let c = vertex(i + 1, j + 1);
                    let d = vertex(i, j + 1);
                    if j > 0 {
                        out.extend([a, b, c]);
                    }
                    if j < 6 {
                        out.extend([a, c, d]);
                    }
                }
            }
        }
    }
}
