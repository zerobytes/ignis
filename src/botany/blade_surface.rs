//! Organ-local relief for leaves and floral bracts, shared by authoring and bake.
use super::*;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Surface {
    /// Relative difference between the two halves; magnitude must remain below 1.
    pub asymmetry: f64,
    /// Signed edge lift in source metres, tapered to zero at base and tip.
    pub edge_curl: f64,
    pub edge_wave: f64,
    pub wave_count: u8,
    /// Raised longitudinal veins on each half, with a continuous central rib.
    pub veins: u8,
    pub vein_height: f64,
    pub vein_sweep: f64,
}
impl Surface {
    pub fn validate(&self) -> Result<()> {
        if !finite(&[
            self.asymmetry,
            self.edge_curl,
            self.edge_wave,
            self.vein_height,
            self.vein_sweep,
        ]) || self.asymmetry.abs() >= 1.
            || self.vein_height < 0.
            || self.veins > 32
            || self.wave_count > 32
            || !(0. ..=1.).contains(&self.vein_sweep)
        {
            return Err(invalid(
                "Invalid blade surface: finite relief, positive half widths, 0..32 veins/waves and sweep0..1 required",
            ));
        }
        Ok(())
    }
    pub fn half_width(&self, u: f64, v: f64) -> f64 {
        1. + self.asymmetry * v * (PI * u).sin()
    }
    pub fn relief(&self, u: f64, v: f64) -> f64 {
        let envelope = (PI * u).sin().max(0.);
        let edge = v.powi(4);
        let wave = (TAU * f64::from(self.wave_count) * u + v * 0.7).sin();
        let mut h = (self.edge_curl + self.edge_wave * wave) * edge * envelope;
        if self.veins > 0 && self.vein_height > 0. {
            let phase = TAU * f64::from(self.veins) * v.abs() * (1. - self.vein_sweep * u);
            let ribs = (0.5 + 0.5 * phase.cos()).powi(8);
            let central = (-v * v * 120.).exp();
            h += self.vein_height * (ribs * (1. - v * v) + central * 0.6) * envelope.sqrt();
        }
        h
    }
}
