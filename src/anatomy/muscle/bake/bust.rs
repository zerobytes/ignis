//! Common chest dimensions for posed tissue and rigged envelope studies.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Bust {
    /// Forward projection from the chest wall, at a reference stature of 1.8 m.
    #[schemars(range(min = 10., max = 105.))]
    pub(super) projection_mm: f32,
    /// Width of each footprint, relative to half of the thorax.
    #[schemars(range(min = 0.65, max = 1.15))]
    pub(super) breadth: f32,
    /// Inferior shift of the fullest section, at a reference stature of 1.8 m.
    #[schemars(range(min = 0., max = 45.))]
    pub(super) drop_mm: f32,
}

impl Bust {
    pub(super) fn validate(&self) -> Result<()> {
        if !(10.0..=105.).contains(&self.projection_mm)
            || !(0.65..=1.15).contains(&self.breadth)
            || !(0.0..=45.).contains(&self.drop_mm)
        {
            return Err(invalid(
                "Bust requires projection 10..105 mm, breadth 0.65..1.15 and drop 0..45 mm",
            ));
        }
        Ok(())
    }
}
