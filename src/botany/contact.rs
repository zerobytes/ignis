//! Reduced response generated from botanical organs. The same prescription
//! supplies groundcover templates, tree materials and solid axis selection.
use super::{Recipe, bake::Pose};
use crate::{
    materials::PlantWind,
    model::{Result, invalid},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
pub mod field;
pub mod wood;
pub const RECIPE_VERSION: u16 = 36;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Response {
    /// Zero keeps this tissue still. One uses its natural compliance.
    pub wood_flex: f32,
    pub foliage_flex: f32,
    /// Bias between slower and faster elastic modes. Half preserves the natural mix.
    pub recovery: f32,
    pub solid_wood: bool,
    /// Minimum local cross-section radius after instance scale, in metres.
    pub blocking_radius_m: f32,
}
impl Default for Response {
    fn default() -> Self {
        Self {
            wood_flex: 1.,
            foliage_flex: 1.,
            recovery: 0.5,
            solid_wood: true,
            blocking_radius_m: 0.,
        }
    }
}
impl Response {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(self) -> Result<()> {
        if ![self.wood_flex, self.foliage_flex]
            .iter()
            .all(|v| (0.0..=2.0).contains(v))
            || !(0.0..=1.0).contains(&self.recovery)
            || !self.blocking_radius_m.is_finite()
            || self.blocking_radius_m < 0.
        {
            return Err(invalid(
                "Botanical contact requires flex 0..2, recovery 0..1 and a non-negative blocking radius",
            ));
        }
        Ok(())
    }
    fn flex(self, leaf: bool, compliance: f32, speed: f32) -> Flex {
        let factor = if leaf {
            self.foliage_flex
        } else {
            self.wood_flex
        };
        Flex {
            gain: (factor * compliance).clamp(0., 1.),
            fast: (speed + 2. * (self.recovery - 0.5)).clamp(0., 1.),
        }
    }
    /// Wood and attached leaves share the limb's bending mode, already
    /// derived from its length, radius, developmental stiffness and modulus.
    pub fn crown(self, limb: PlantWind, leaf: bool) -> Flex {
        let speed = limb.limb_hz / (limb.limb_hz + 1.);
        let compliance = if leaf { 0.94 } else { 0.84 - 0.32 * speed };
        self.flex(leaf, compliance, speed)
    }
    /// Groundcover retains separate source organ identities. Approximate the
    /// blade as a cantilever, k=3 EI/L³ with a rectangular section, and use
    /// sqrt(k/m) for the return rate. Scales are relative to a flexible blade.
    pub fn blade(self, recipe: &Recipe, pose: &Pose) -> Flex {
        let organ = &recipe.source.organs[pose.source];
        let length = pose.length.max(1e-5);
        let depth = 2. * pose.radius;
        let (inertia, area) = if pose.width > 0. {
            (pose.width * depth.powi(3) / 12., pose.width * depth)
        } else {
            (
                std::f64::consts::PI * pose.radius.powi(4) / 4.,
                std::f64::consts::PI * pose.radius.powi(2),
            )
        };
        let k = 3. * organ.young * pose.stiffness * inertia / length.powi(3);
        let rate = (k / (organ.density * area * length).max(1e-15)).sqrt();
        self.flex(
            pose.width > 0.,
            (1. / (1. + (k / 0.01).sqrt())) as f32,
            (rate / (rate + 0.1)) as f32,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flex {
    pub gain: f32,
    pub fast: f32,
}
impl Flex {
    pub fn validate(self) -> Result<()> {
        if !(0.0..=1.).contains(&self.gain) || !(0.0..=1.).contains(&self.fast) {
            return Err(invalid("Contact gain and mode weight must be within 0..1"));
        }
        Ok(())
    }
    /// Two UNORM8 values held exactly in the free wind2.w float. The GPU
    /// material stride and the layouts of existing plant packages stay fixed.
    pub(crate) fn packed(self) -> f32 {
        (self.gain * 255.).round() + 256. * (self.fast * 255.).round()
    }
}
