//! Rain response belongs to the receiving material. A dry material is never
//! rewritten, including when several instances share its GPU representation.
use super::Material;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Receiver {
    Off,
    Soil,
    Bark,
    Leaf,
    Grass,
    Stone,
}
impl Material {
    pub fn rain_receiver(&self) -> Receiver {
        self.rain.unwrap_or_else(|| {
            // Previously prepared plant packages carry their generator's crown
            // and thin-sheet transmission, even when no new metadata is present.
            if self.foliage_shade.is_some() || self.plant_wind.is_some() {
                if self.transmission > 0. {
                    Receiver::Leaf
                } else {
                    Receiver::Bark
                }
            } else if self
                .procedural
                .as_ref()
                .is_some_and(|p| p.recipe.rock.is_some() || p.recipe.marble.is_some())
            {
                Receiver::Stone
            } else {
                Receiver::Off
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub capacity_mm: f32,
    pub dry_seconds: f32,
    pub darkening: f32,
    pub roughness: f32,
    pub sheen: f32,
    pub capture: f32,
}
impl Response {
    pub const CAPACITY: std::ops::RangeInclusive<f32> = 0.001..=50.;
    pub const DRY: std::ops::RangeInclusive<f32> = 1. ..=86400.;
    pub(crate) fn valid(self) -> bool {
        Self::CAPACITY.contains(&self.capacity_mm)
            && Self::DRY.contains(&self.dry_seconds)
            && [self.darkening, self.roughness, self.sheen, self.capture]
                .into_iter()
                .all(|x| (0. ..=1.).contains(&x))
    }
    /// Surface film expressed in mm. Excess leaves the receiver.
    pub(crate) fn advance(self, film: &mut f32, rain_mm: f32, drying_s: f32) -> f32 {
        let value = (*film + rain_mm * self.capture
            - drying_s * self.capacity_mm / self.dry_seconds)
            .max(0.);
        *film = value.min(self.capacity_mm);
        value - *film
    }
    pub(crate) fn fraction(self, film: f32) -> f32 {
        (film / self.capacity_mm).clamp(0., 1.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Profiles {
    pub soil: Response,
    pub bark: Response,
    pub leaf: Response,
    pub grass: Response,
    pub stone: Response,
}
impl Profiles {
    pub fn entries(self) -> [Response; 5] {
        [self.soil, self.bark, self.leaf, self.grass, self.stone]
    }
}
impl Default for Profiles {
    fn default() -> Self {
        let profile = |capacity_mm, dry_seconds, darkening, roughness, sheen, capture| Response {
            capacity_mm,
            dry_seconds,
            darkening,
            roughness,
            sheen,
            capture,
        };
        Self {
            soil: profile(0.52, 1150., 0.45, 0.86, 0.07, 1.),
            bark: profile(0.35, 850., 0.48, 0.47, 0.06, 0.42),
            leaf: profile(0.08, 140., 0.25, 0.42, 0.33, 0.82),
            grass: profile(0.14, 250., 0.32, 0.55, 0.20, 0.7),
            stone: profile(0.19, 460., 0.38, 0.26, 0.28, 0.94),
        }
    }
}
