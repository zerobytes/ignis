//! The world wind sampled on a small grid around the camera, once a frame.
//!
//! Renderers publish the grid as a shared GPU resource (`render_wind`); any
//! shader that bends with the wind reads it instead of keeping its own copy
//! of the field. The grid is in the render frame: the simulation's local
//! coordinates, which on a planet are those of the current anchor.
use super::CompiledField;
use glam::{DQuat, DVec3, Vec3};
use rayon::prelude::*;
use std::sync::Arc;

/// Cells along X and Z.
pub const SIDE: u32 = 64;
/// Horizontal layers stacked along Y.
pub const LAYERS: u32 = 4;
/// Horizontal spacing; 64 cells cover 378 m, past the farthest grass.
pub const SPACING_METERS: f32 = 6.;
/// Vertical spacing of the layers, centred on the camera height.
pub const LAYER_METERS: f32 = 8.;
pub const SAMPLES: usize = (SIDE * SIDE * LAYERS) as usize;
/// Bytes of the velocity buffer: one `vec4<f32>` per sample.
pub const BYTES: usize = SAMPLES * 16;
/// Saturation of the grass bend `s²r / (1 + s²r / limit)` for horizontal
/// speed `s` and response `r`: no wind bends a blade further, in metres of
/// tip offset per metre of height. Shared with `surface_field.wgsl`.
pub const GRASS_BEND_LIMIT: f32 = 0.45;

/// What a frame needs to sample the world wind: the field, the world clock
/// and the map from render-frame positions to field coordinates.
#[derive(Clone)]
pub struct Source {
    pub field: Arc<CompiledField>,
    /// Seconds: simulation tick times the fixed step.
    pub time: f64,
    /// Field coordinates of the render frame's origin.
    pub origin: DVec3,
    /// Render-frame directions to field directions.
    pub rotation: DQuat,
}
impl Source {
    /// An ordinary scene: the render frame is the field frame.
    pub fn local(field: Arc<CompiledField>, time: f64) -> Self {
        Self {
            field,
            time,
            origin: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
        }
    }
    /// The grid's lower corner for a camera: snapped to whole cells, so a
    /// moving camera keeps sampling the same points.
    pub fn corner(camera: Vec3) -> Vec3 {
        let half = SIDE as f32 * 0.5;
        Vec3::new(
            ((camera.x / SPACING_METERS).floor() - half) * SPACING_METERS,
            ((camera.y / LAYER_METERS).floor() - (LAYERS as f32 * 0.5 - 0.5)) * LAYER_METERS,
            ((camera.z / SPACING_METERS).floor() - half) * SPACING_METERS,
        )
    }
    /// Fills `out` with render-frame velocities, X fastest, then Z, then
    /// layers, leaving out the emitters in `skip` (the shader evaluates them).
    /// Rows are sampled in parallel; the result is deterministic.
    pub fn sample(&self, corner: Vec3, out: &mut Vec<[f32; 4]>, skip: u32) {
        out.resize(SAMPLES, [0.; 4]);
        let snapshot = self.field.at_time(self.time);
        let inverse = self.rotation.inverse();
        let corner = corner.as_dvec3();
        out.par_chunks_mut(SIDE as usize)
            .enumerate()
            .for_each(|(row, values)| {
                let z = (row as u32 % SIDE) as f64 * f64::from(SPACING_METERS);
                let y = (row as u32 / SIDE) as f64 * f64::from(LAYER_METERS);
                for (x, value) in values.iter_mut().enumerate() {
                    let local = corner + DVec3::new(x as f64 * f64::from(SPACING_METERS), y, z);
                    let v = inverse
                        * snapshot.sample_except(self.origin + self.rotation * local, skip);
                    *value = [v.x as f32, v.y as f32, v.z as f32, 0.];
                }
            });
    }
    /// Field evaluations a frame costs, each `sample_work` terms long.
    /// The air over a small box (one character's hair): 3x3x3 samples of
    /// the field at this source's time, interpolated trilinearly. The
    /// field's shortest turbulence wavelength is metres, so a box this size
    /// keeps its detail for a few dozen field evaluations.
    pub fn lattice(&self, min: Vec3, max: Vec3) -> Lattice {
        let snapshot = self.field.at_time(self.time);
        let inverse = self.rotation.inverse();
        let size = (max - min).max(Vec3::splat(1e-3));
        let mut samples = [Vec3::ZERO; 27];
        for (i, out) in samples.iter_mut().enumerate() {
            let cell = Vec3::new((i % 3) as f32, (i / 3 % 3) as f32, (i / 9) as f32) * 0.5;
            let p = (min + size * cell).as_dvec3();
            *out = (inverse * snapshot.sample(self.origin + self.rotation * p)).as_vec3();
        }
        Lattice { min, size, samples }
    }
    /// Emitter rows for the shader around the render-frame `camera`, and
    /// the mask of emitters they cover.
    pub fn emitter_rows(&self, camera: Vec3) -> (Vec<super::emitters::ShaderRow>, u32) {
        let inverse = self.rotation.inverse();
        self.field.shader_emitters(
            self.time,
            self.origin + self.rotation * camera.as_dvec3(),
            |p| inverse * (p - self.origin),
            |d| inverse * d,
        )
    }
    pub fn work(&self) -> usize {
        SAMPLES * self.field.sample_work_at(self.time)
    }
}

/// The grid's fixed shape, for inspection.
/// Air velocity over a box, from `Source::lattice`.
pub struct Lattice {
    min: Vec3,
    size: Vec3,
    samples: [Vec3; 27],
}
impl Lattice {
    /// Air velocity (m/s, render frame) at `p`, clamped to the box.
    pub fn at(&self, p: Vec3) -> Vec3 {
        let f = (((p - self.min) / self.size).clamp(Vec3::ZERO, Vec3::ONE)) * 2.;
        let i = f.floor().min(Vec3::ONE);
        let t = f - i;
        let (x, y, z) = (i.x as usize, i.y as usize, i.z as usize);
        let s = |dx: usize, dy: usize, dz: usize| self.samples[(z + dz) * 9 + (y + dy) * 3 + x + dx];
        let lerp = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
        let plane = |dz| {
            lerp(
                lerp(s(0, 0, dz), s(1, 0, dz), t.x),
                lerp(s(0, 1, dz), s(1, 1, dz), t.x),
                t.y,
            )
        };
        lerp(plane(0), plane(1), t.z)
    }
}
pub fn describe(sample_work: usize) -> serde_json::Value {
    serde_json::json!({
        "cells": [SIDE, LAYERS, SIDE],
        "spacing_meters": [SPACING_METERS, LAYER_METERS, SPACING_METERS],
        "extent_meters": [SIDE as f32 * SPACING_METERS, LAYERS as f32 * LAYER_METERS, SIDE as f32 * SPACING_METERS],
        "samples": SAMPLES,
        "gpu_bytes": BYTES,
        "field_terms_per_sample": sample_work,
        "field_terms_per_frame": SAMPLES * sample_work,
        "frame": "render frame (simulation local; current anchor on a planet), centred on the camera",
        "clock": "simulation tick * FIXED_DT",
    })
}
