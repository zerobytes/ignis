//! The matching fragment evaluator lives in scene.wgsl.
use super::noise;
use crate::{
    materials::recipe::Sample,
    model::{Result, invalid},
};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Veins,
    Rings,
    Strata,
    Grain,
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Volume {
    pub pattern: Pattern,
    pub axis: [i16; 3],
    pub period_mm: u16,
    pub seed: u16,
    pub warp: u8,
    pub width: u8,
    pub strength: u8,
    /// Linear RGB, roughness, height and AO in percent.
    pub color: [u8; 3],
    pub roughness: u8,
    pub height: u8,
    pub ao: u8,
    /// Optional surface modulation in dirt, wear, stretch, layer A, layer B order.
    pub mask: Option<u8>,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            pattern: Pattern::Veins,
            axis: [1, 2, 0],
            period_mm: 750,
            seed: 41,
            warp: 80,
            width: 18,
            strength: 90,
            color: [85, 78, 62],
            roughness: 31,
            height: 60,
            ao: 100,
            mask: None,
        }
    }
}
impl Volume {
    pub(super) fn validate(self) -> Result<()> {
        if self.axis == [0; 3]
            || self.period_mm == 0
            || self.width == 0
            || self.roughness < 20
            || self.mask.is_some_and(|m| m > 4)
            || [
                self.width,
                self.strength,
                self.roughness,
                self.height,
                self.ao,
            ]
            .into_iter()
            .chain(self.color)
            .any(|v| v > 100)
        {
            return Err(invalid("Invalid volume axis, period, mask or percentage"));
        }
        Ok(())
    }
    pub(crate) fn words(self) -> [[f32; 4]; 4] {
        let [x, y, z] = Vec3::from(self.axis.map(f32::from)).normalize().to_array();
        let [r, g, b] = self.color.map(|x| x as f32 * 0.01);
        [
            [
                (self.pattern as u8 + 1) as f32,
                self.period_mm as f32 * 0.001,
                self.warp as f32 * 0.01,
                self.seed as f32,
            ],
            [x, y, z, self.strength as f32 * 0.01],
            [r, g, b, self.roughness as f32 * 0.01],
            [
                self.height as f32 * 0.01,
                self.ao as f32 * 0.01,
                self.width as f32 * 0.005,
                self.mask.map_or(0., |i| (i + 1) as f32),
            ],
        ]
    }
    pub(crate) fn apply(
        self,
        base: Sample,
        p: [f32; 3],
        fp: f32,
        m: [f32; 3],
        s: [f32; 2],
    ) -> Sample {
        let [
            [_, period, warp, seed],
            [x, y, z, strength],
            color_roughness,
            [height, ao, width, _],
        ] = self.words();
        let q = Vec3::from(p) / period;
        let axis = Vec3::new(x, y, z);
        let along = q.dot(axis);
        let n = noise(q * 0.43, seed as u32) - 0.5;
        let fine = noise(q * 1.7, seed as u32 + 13) - 0.5;
        let phase = if self.pattern == Pattern::Rings {
            (q - axis * along).length()
        } else {
            along
        } + warp * (n + fine * 0.26);
        let d = (phase - phase.floor() - 0.5).abs();
        let blur = (fp / period).clamp(0., 1.);
        let edge = 0.015 + blur * 0.5;
        let t = ((d - width + edge) / (2. * edge)).clamp(0., 1.);
        let (v, mean) = match self.pattern {
            Pattern::Grain => (fine + 0.5, 0.5),
            Pattern::Strata => (0.5 + 0.5 * (phase * std::f32::consts::TAU).cos(), 0.5),
            _ => (1. - t * t * (3. - 2. * t), width * 2.),
        };
        let mask = self
            .mask
            .map_or(1., |i| [m[0], m[1], m[2], s[0], s[1]][i as usize]);
        let weight = strength * mask * (v + (mean - v) * blur);
        let mut target = base;
        target.color_roughness = color_roughness;
        target.response[1] = height;
        target.response[3] = ao;
        base.mix(target, weight)
    }
}
