//! Metric, tileable surface study for procedural tissue. Pigment and height
//! are independent channels. Bake to the common fixed material format.
use super::{Material, recipe::*};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f32::consts::TAU, sync::Arc};

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Dermis {
    /// Linear RGB of the study material.
    pub tint: [f32; 3],
    pub seed: u32,
    /// Apparent vessel diameter in millimetres.
    pub vein_width_mm: f32,
    /// Fraction of vessel pigmentation independent of relief.
    pub vein_color: f32,
    /// Maximum raised relief in millimetres, zero for flat veins.
    pub vein_height_mm: f32,
    pub pores: f32,
    pub freckles: f32,
}
impl Default for Dermis {
    fn default() -> Self {
        Self {
            tint: [0.18, 0.37, 0.39],
            seed: 31,
            vein_width_mm: 2.3,
            vein_color: 0.32,
            vein_height_mm: 0.36,
            pores: 0.5,
            freckles: 0.18,
        }
    }
}

impl Dermis {
    pub fn bake(&self) -> Result<Material> {
        if !self
            .tint
            .iter()
            .chain([&self.pores, &self.freckles, &self.vein_color])
            .all(|v| (0.0..=1.).contains(v))
            || !(0.4..=6.).contains(&self.vein_width_mm)
            || !(0.0..=2.).contains(&self.vein_height_mm)
        {
            return Err(invalid(
                "Dermis needs RGB and intensities in 0..1, vein diameter 0.4..6 mm and height 0..2 mm",
            ));
        }
        let sample = |colour: [f32; 3]| Sample {
            color_roughness: [colour[0], colour[1], colour[2], 0.54],
            response: [0., 0.14, 1., 1.],
            ..Default::default()
        };
        const PERIOD: f32 = 96.;
        let recipe = Recipe {
            mapping: Mapping::Triplanar,
            tile_size: [PERIOD * 0.001; 2],
            seed: self.seed,
            base: sample(self.tint),
            height_m: 0.0025,
            layers: vec![Layer {
                field: Field::Noise,
                frequency: [8, 8],
                octaves: 3,
                strength: 0.8,
                target: sample(self.tint.map(|x| x * 0.82)),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut procedural = Procedural::runtime(recipe).bake(256)?;
        let fixed = procedural.fixed.as_mut().unwrap();
        let data = Arc::make_mut(&mut fixed.samples);
        let n = fixed.resolution as usize;
        let phase = hash(self.seed) * TAU;
        for (i, texel) in data[..n * n].iter_mut().enumerate() {
            let u = ((i % n) as f32 + 0.5) / n as f32;
            let v = ((i / n) as f32 + 0.5) / n as f32;
            // A periodic trunk and two branches tapering away from it.
            let centre =
                0.47 + 0.074 * (TAU * v + phase).sin() + 0.018 * (3. * TAU * v - phase).sin();
            let vessel = |x: f32, width: f32| {
                let d = ((u - x + 0.5).rem_euclid(1.) - 0.5) * PERIOD;
                (-2.77 * (d / width).powi(2)).exp()
            };
            let mut vein = vessel(centre, self.vein_width_mm);
            for (offset, sign) in [(0.12, 1.), (0.54, -1.)] {
                let t = (v - offset).rem_euclid(1.) / 0.43;
                if t < 1. {
                    let x = centre + sign * t * (0.32 + 0.045 * (t * TAU + phase).sin());
                    let b = vessel(x, self.vein_width_mm * (0.68 - 0.45 * t));
                    vein = vein.max(b * (1. - t * t));
                }
            }
            let pore = dots(u, v, 108, self.seed, 0.73) * self.pores;
            let spot = dots(u, v, 24, self.seed ^ 31019, self.freckles);
            for (k, t) in [0.50, 0.24, 0.16].into_iter().enumerate() {
                texel.color_roughness[k] *=
                    (1. - vein * t * self.vein_color) * (1. - 0.46 * spot) * (1. - 0.24 * pore);
            }
            texel.response[1] += vein * self.vein_height_mm / 2.5 - 0.06 * pore;
        }
        let (mut offset, mut size) = (0, n);
        while size > 1 {
            let half = size / 2;
            let next = offset + size * size;
            for i in 0..half * half {
                let src = offset + 2 * (i % half + (i / half) * size);
                let row = |j: usize| data[j].mix(data[j + 1], 0.5);
                data[next + i] = row(src).mix(row(src + size), 0.5);
            }
            offset = next;
            size = half;
        }
        let material = Material {
            procedural: Some(Arc::new(procedural)),
            ..Default::default()
        };
        Ok(material)
    }
}

fn hash(x: u32) -> f32 {
    let x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    let x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    (x ^ (x >> 16)) as f32 / u32::MAX as f32
}

fn dots(u: f32, v: f32, n: u32, seed: u32, density: f32) -> f32 {
    let x = u * n as f32;
    let y = v * n as f32;
    let id = (x as u32 + y as u32 * n) ^ seed;
    if hash(id) >= density {
        return 0.;
    }
    let jitter = |k| 0.28 + 0.44 * hash(id ^ k);
    let r = 0.12 + 0.14 * hash(id ^ 13003);
    let d = ((x.fract() - jitter(271)).powi(2) + (y.fract() - jitter(419)).powi(2)).sqrt();
    ((r - d) * 2. / r).clamp(0., 1.)
}
