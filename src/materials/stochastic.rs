//! Source-rest stochastic tiling. Three smoothly weighted transformed samples
//! share one placement for every PBR channel; the source tile remains reusable.
use super::recipe::{Procedural, Sample};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const SCENE_VERSION: u32 = 132;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub seed: u32,
    pub blend_power: f32,
    pub rotate: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            seed: 72139,
            blend_power: 4.,
            rotate: true,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !self.blend_power.is_finite() || !(2. ..=8.).contains(&self.blend_power) {
            return Err(invalid("Stochastic tile blend power must be finite in2..8"));
        }
        Ok(())
    }
    fn hash(&self, cell: [i32; 2], salt: u32) -> f32 {
        let mut h = (cell[0] as u32).wrapping_mul(1597334677)
            ^ (cell[1] as u32).wrapping_mul(3812015801)
            ^ self.seed.wrapping_add(salt);
        h = (h ^ (h >> 16)).wrapping_mul(2246822519);
        h = (h ^ (h >> 13)).wrapping_mul(3266489917);
        h ^= h >> 16;
        (h & 16777215) as f32 / 16777215.
    }
    pub(super) fn sample(&self, p: &Procedural, uv: [f32; 2], footprint: f32) -> Sample {
        let skew = [uv[0] - uv[1] * 0.57735026, uv[1] * 1.1547005];
        let cell = skew.map(|v| v.floor() as i32);
        let f = std::array::from_fn::<_, 2, _>(|i| skew[i] - skew[i].floor());
        let (offsets, weights) = if f[0] + f[1] <= 1. {
            ([[0, 0], [1, 0], [0, 1]], [1. - f[0] - f[1], f[0], f[1]])
        } else {
            (
                [[1, 1], [0, 1], [1, 0]],
                [f[0] + f[1] - 1., 1. - f[0], 1. - f[1]],
            )
        };
        let mut out = Sample::zeroed_value();
        let mut total = 0.;
        for i in 0..3 {
            let c = std::array::from_fn(|j| cell[j].wrapping_add(offsets[i][j]));
            let center = [c[0] as f32 + 0.5 * c[1] as f32, c[1] as f32 * 0.8660254];
            let delta = [uv[0] - center[0], uv[1] - center[1]];
            let turn = if self.rotate {
                (self.hash(c, 31) * 4.).floor() as u32 % 4
            } else {
                0
            };
            let q = match turn {
                1 => [-delta[1], delta[0]],
                2 => [-delta[0], -delta[1]],
                3 => [delta[1], -delta[0]],
                _ => delta,
            };
            let sample = p.sample_tile(
                [q[0] + self.hash(c, 11), q[1] + self.hash(c, 23)],
                footprint,
            );
            // Height-aware blend keeps raised shoots legible through overlap.
            // All channels use this same weight; no unrelated normal/color masks.
            let weight = weights[i].max(0.).powf(self.blend_power)
                * (0.25 + sample.response[1] * sample.response[1]);
            out.add_scaled(sample, weight);
            total += weight;
        }
        out.scale(1. / total.max(1e-20))
    }
}
