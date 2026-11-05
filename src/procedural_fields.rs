//! Coordinate fields shared by terrain, density and authoring pipelines.
use crate::model::{Result, invalid};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub fn random(mut x: u64) -> f64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
pub fn noise(p: DVec3, seed: u64) -> f64 {
    let floor = p.floor();
    let t = p - floor;
    let t = t * t * (DVec3::splat(3.) - 2. * t);
    let c = floor.to_array().map(|v| v as i64 as u64);
    let mut out = 0.;
    for z in 0..2u64 {
        for y in 0..2u64 {
            for x in 0..2u64 {
                let v =
                    2. * random(
                        seed ^ c[0].wrapping_add(x).wrapping_mul(0x517cc1b727220a95)
                            ^ c[1].wrapping_add(y).rotate_left(23)
                            ^ c[2].wrapping_add(z).rotate_left(43),
                    ) - 1.;
                out += v
                    * (if x == 0 { 1. - t.x } else { t.x })
                    * (if y == 0 { 1. - t.y } else { t.y })
                    * (if z == 0 { 1. - t.z } else { t.z });
            }
        }
    }
    out
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DomainWarp {
    pub seed: u64,
    pub amplitude_meters: f64,
    pub period_meters: f64,
    pub octaves: u8,
    pub persistence: f64,
    /// Directional amplitudes; [1,0,1] preserves horizontal heightfield domains.
    pub axes: [f64; 3],
}
impl DomainWarp {
    pub fn validate(&self) -> Result<()> {
        if !self.amplitude_meters.is_finite()
            || !(0. ..=100000.).contains(&self.amplitude_meters)
            || !self.period_meters.is_finite()
            || !(0.01..=1e9).contains(&self.period_meters)
            || !(1..=6).contains(&self.octaves)
            || !self.persistence.is_finite()
            || !(0. ..=1.).contains(&self.persistence)
            || self.axes.iter().any(|v| !v.is_finite() || v.abs() > 1.)
        {
            return Err(invalid(
                "Warp requires finite amplitude0..100000m, period0.01..1e9m, octaves1..6, persistence0..1 and axes -1..1",
            ));
        }
        Ok(())
    }
    pub fn apply(&self, p: DVec3) -> DVec3 {
        if self.amplitude_meters == 0. || self.axes == [0.; 3] {
            return p;
        }
        let mut delta = DVec3::ZERO;
        let mut frequency = 1. / self.period_meters;
        let mut amplitude = 1.;
        let mut norm = 0.;
        for octave in 0..self.octaves {
            for axis in 0..3 {
                delta[axis] += amplitude
                    * noise(
                        p * frequency,
                        self.seed
                            ^ (axis as u64).wrapping_mul(0x85ebca6b)
                            ^ (octave as u64).wrapping_mul(0xc2b2ae35),
                    );
            }
            norm += amplitude;
            amplitude *= self.persistence;
            frequency *= 2.;
        }
        p + delta * (self.amplitude_meters / norm) * DVec3::from_array(self.axes)
    }
}
