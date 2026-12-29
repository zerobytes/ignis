//! Surface adapter. Pose the player and supply its actual motion to botany.
use super::residency::Anchor;
use crate::{
    botany::contact::field::{CELL, Field, HEIGHT, SIDE},
    contact_force::{Sample, Shape},
};
use crate::{
    model::{Result, invalid},
    render::Vertex,
};
use glam::Vec3;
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

const DT: f32 = crate::model::FIXED_DT;
#[derive(Clone)]
pub(crate) struct Frame {
    pub origin: [f32; 4],
    pub params: [f32; 4],
    pub boundary: [[f32; 4]; 32],
    pub bends: crate::botany::contact::wood::Palette,
    pub pixels: Arc<Vec<[i8; 4]>>,
    pub walker: Arc<Vec<Vertex>>,
    pub walker_visible: bool,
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
    field: Option<Field>,
    pub wood: crate::botany::contact::wood::Motion,
    pub wood_spans: usize,
    pub wood_hits: usize,
}

impl State {
    pub fn new(settings: Settings, size: [f32; 3]) -> Result<Option<Self>> {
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
            field: None,
            wood: Default::default(),
            wood_spans: 0,
            wood_hits: 0,
        };
        if settings.articulated {
            s.pose();
        }
        s.configure(settings);
        Ok(Some(s))
    }
    pub fn configure(&mut self, settings: Settings) {
        let enabled = settings.grass || settings.branches;
        self.settings = settings;
        if !settings.branches {
            self.wood = Default::default();
        }
        if !settings.solid_wood {
            self.wood_hits = 0;
            self.wood_spans = 0;
        }
        if !enabled {
            self.field = None;
        }
    }
    pub fn inspect(&self, meshes: &crate::meshes::Document, collides: bool) -> serde_json::Value {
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
            "active": self.field.is_some() || self.wood_spans>0 || self.wood.peak>0. ||
                (collides && (self.settings.grass || self.settings.branches)),
            "wood_spans": self.wood_spans,
            "yielding_spans": self.wood.yielding,
            "loaded_spans": self.wood.loaded,
            "wood_deflection_meters": self.wood.peak,
            "contact_deflection_meters": self.wood.contact_peak,
            "wind_deflection_meters": self.wood.wind_peak,
            "bending_axes": self.wood.curved,
            "posed_trees":self.wood.palette.addresses.len(),
            "wood_hits": self.wood_hits,
            "settings": self.settings,
            "capsules": self.parts.len(),
            "nearest_plant": nearest,
            "cell_meters": CELL,
            "loaded_cells": self.field.as_ref().map_or(0,|f|f.active),
            "max_deflection_meters": self.field.as_ref().map_or(0.,|f|f.peak),
        })
    }
    pub fn contact_shapes(&self) -> Vec<Shape> {
        let half = self.size * 0.5;
        if !self.settings.articulated {
            return vec![Shape::Box { half }];
        }
        let center = Vec3::Y * half.y;
        self.parts
            .iter()
            .map(|p| Shape::Capsule {
                a: p.a - center,
                b: p.b - center,
                radius: p.r,
            })
            .collect()
    }
    pub fn frame(&self, color: Option<[f32; 3]>, walker_visible: bool, collides: bool) -> Frame {
        let mut walker = Vec::new();
        if let Some(tint) = color {
            self.draw(&mut walker, tint);
        }
        let mut boundary = [[0.; 4]; 32];
        if collides {
            if self.settings.articulated {
                for (part, pair) in self.parts.iter().zip(boundary.chunks_exact_mut(2)) {
                    pair[0] = part.a.extend(part.r).to_array();
                    pair[1] = part.b.extend(0.).to_array();
                }
            } else {
                boundary[0] = (self.size * 0.5).extend(-1.).to_array();
            }
        }
        let receiving = self.field.is_some() || collides;
        Frame {
            boundary,
            bends: self.wood.palette.clone(),
            origin: self
                .field
                .as_ref()
                .map_or(Vec3::ZERO, |f| f.origin)
                .extend(if self.field.is_some() { CELL } else { 0. })
                .to_array(),
            params: [
                f32::from(receiving && self.settings.grass),
                f32::from((receiving || self.wood.peak > 0.) && self.settings.branches),
                SIDE as f32,
                HEIGHT as f32,
            ],
            pixels: self
                .field
                .as_ref()
                .map(|f| f.pixels.clone())
                .unwrap_or_default(),
            walker: Arc::new(walker),
            walker_visible,
        }
    }
    pub fn step(&mut self, old: Anchor, new: Anchor, source: Option<Sample>) {
        let travel = -old.origin_in(new).as_vec3();
        let horizontal = travel * Vec3::new(1., 0., 1.);
        let distance = horizontal.length();
        if distance > 0.0005 {
            self.direction = horizontal / distance;
            self.phase = (self.phase + distance * std::f32::consts::TAU / (self.size.y * 1.05))
                % std::f32::consts::TAU;
        }
        self.stride += ((distance / (DT * 2.)).min(1.) - self.stride) * 0.3;
        let previous = std::mem::take(&mut self.parts);
        if self.settings.articulated {
            self.pose();
        }
        if !(self.settings.grass || self.settings.branches) {
            return;
        }
        let rotation = old.rotation_to(new).as_quat();
        if let Some(field) = &mut self.field {
            field.recenter(rotation, -travel);
        }
        if let Some(source) = source {
            let field = self.field.get_or_insert_with(Field::default);
            if self.settings.articulated {
                for (i, part) in self.parts.iter().enumerate() {
                    let last = previous.get(i).unwrap_or(part);
                    let velocity = source.velocity + 0.5 * (part.a + part.b - last.a - last.b) / DT;
                    let center = Vec3::Y * self.size.y * 0.5;
                    field.apply(
                        Sample { velocity, ..source },
                        Shape::Capsule {
                            a: part.a - center,
                            b: part.b - center,
                            radius: part.r,
                        },
                    );
                }
            } else {
                field.apply(
                    source,
                    Shape::Box {
                        half: self.size * 0.5,
                    },
                );
            }
        }
        if let Some(field) = &mut self.field {
            field.integrate();
            if source.is_none() && field.peak == 0. {
                self.field = None;
            }
        }
    }
    // Both the visible mannequin and the contact solver use these segments.
    // Opposite feet travel half a period apart, driven by actual path length.
    pub(crate) fn helm(&mut self, rotation: glam::Quat) {
        self.stride = 0.;
        self.direction = Vec3::NEG_Z;
        self.parts.clear();
        self.pose();
        for (first, side) in [(7, -1.), (13, 1.)] {
            let elbow = Vec3::new(0.27 * side, 1.13, -0.13);
            let hand = Vec3::new(0.17 * side, 1.14, -0.43);
            self.parts[first].b = elbow;
            self.parts[first + 1].a = elbow;
            self.parts[first + 1].b = hand;
            self.parts[first + 2].a = hand;
            self.parts[first + 2].b = hand - Vec3::Y * 0.05;
        }
        for part in &mut self.parts {
            part.a = rotation * part.a;
            part.b = rotation * part.b;
        }
        self.direction = rotation * Vec3::NEG_Z;
    }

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
