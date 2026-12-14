//! Hair strands: colour from melanin, grey strands, root-to-tip variation.
//! Strand geometry from `creature::groom` stores (along, strand random, 0) in
//! the material coordinates, which this material reads per pixel.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Hair {
    /// Brown-black pigment: 0 platinum .. 1 black.
    pub melanin: f32,
    /// Red-yellow pigment: 0 ash .. 1 copper red.
    pub pheomelanin: f32,
    /// Fraction of white strands.
    pub grey: f32,
    /// Strand-to-strand variation of pigment.
    pub variation: f32,
    /// Surface roughness of the cuticle (0.2 glossy .. 0.8 dry).
    pub roughness: f32,
    /// Linear RGB multiplier for dyed or fantasy hair.
    pub tint: [f32; 3],
    /// Sebum on the cuticle: darker, sharper and stronger shine.
    pub oiliness: f32,
    /// Damaged, dry cuticle: dull, broad shine, paler tips.
    pub dryness: f32,
    /// Dust and grime: greyer colour, little shine.
    pub dirt: f32,
    /// Water: much darker, glossy.
    pub wetness: f32,
}
impl Default for Hair {
    fn default() -> Self {
        Self {
            melanin: 0.6,
            pheomelanin: 0.3,
            grey: 0.,
            variation: 0.3,
            roughness: 0.35,
            tint: [1.; 3],
            oiliness: 0.2,
            dryness: 0.2,
            dirt: 0.,
            wetness: 0.,
        }
    }
}
impl Hair {
    pub fn validate(&self) -> Result<()> {
        if [
            self.melanin,
            self.pheomelanin,
            self.grey,
            self.variation,
            self.oiliness,
            self.dryness,
            self.dirt,
            self.wetness,
        ]
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !self.roughness.is_finite()
            || !(0.1..=1.).contains(&self.roughness)
            || self
                .tint
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
        {
            return Err(invalid(
                "Hair requires pigments, grey, variation and conditions 0..1, roughness 0.1..1, tint 0..2",
            ));
        }
        Ok(())
    }
    pub(crate) fn gpu(&self) -> [[[f32; 4]; 2]; 2] {
        [
            [
                [self.melanin, self.pheomelanin, self.grey, self.variation],
                [self.tint[0], self.tint[1], self.tint[2], self.roughness],
            ],
            [[self.oiliness, self.dryness, self.dirt, self.wetness], [0.; 4]],
        ]
    }
}
