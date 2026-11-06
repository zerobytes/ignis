//! Explicit finite-distance landscape presentation, independent of physical terrain.
use crate::model::{Light, Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Horizon {
    /// Euclidean camera-to-surface distance; geometry beyond this is not presented.
    pub distance_meters: f32,
    pub detail_start_meters: f32,
    /// By this distance all surface shading has become a flat silhouette color.
    pub detail_end_meters: f32,
    /// Positive fraction of surface/air contrast retained at the final distance.
    pub contrast_at_limit: f32,
    pub mountain_color: [f32; 3],
    pub sky_color: [f32; 3],
}
impl Horizon {
    pub fn validate(self) -> Result<()> {
        if !self.distance_meters.is_finite()
            || !(256. ..=27000.).contains(&self.distance_meters)
            || !self.detail_start_meters.is_finite()
            || !self.detail_end_meters.is_finite()
            || self.detail_start_meters < 0.
            || self.detail_end_meters <= self.detail_start_meters
            || self.detail_end_meters > self.distance_meters
            || !self.contrast_at_limit.is_finite()
            || self.contrast_at_limit <= 0.
            || self.contrast_at_limit > 1.
            || self
                .mountain_color
                .iter()
                .chain(&self.sky_color)
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err(invalid(
                "Finite horizon requires distance256..27000m, 0<=detail_start<detail_end<=distance, positive contrast<=1 and RGB0..1",
            ));
        }
        Ok(())
    }
    pub(crate) fn apply(self, light: &mut Light) {
        let air = light
            .atmosphere
            .as_mut()
            .expect("planet atmosphere validated");
        air.density = -self.contrast_at_limit.ln() / self.distance_meters;
        air.reduce_details = false;
        air.sun_strength = 0.;
        air.color = self.sky_color;
        air.layers = Some(crate::atmosphere::Layers {
            sky_color: self.sky_color,
            mountain_color: self.mountain_color,
            detail_start: self.detail_start_meters,
            detail_end: self.detail_end_meters,
            influence: 1.,
        });
    }
}
