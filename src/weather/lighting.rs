//! Weather changes the light incident on a scene. The palette is independent
//! of relative humidity and all values here are linear RGB.
use super::{Conditions, RainDepth, Response, Snowflakes};
use crate::model::{Light, Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

type Color = [f32; 3];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub air: Color,
    pub sky: Color,
    pub sunlight: Color,
    pub glow: Color,
    pub rain: Color,
    pub snow: Color,
}

impl Palette {
    fn from_light(light: &Light) -> Self {
        let air = light.atmosphere.unwrap_or_default();
        Self {
            air: air.color,
            sky: air.layers.map_or(air.color, |layer| layer.sky_color),
            sunlight: light.direct_color,
            glow: air.sun_color,
            rain: [0.65, 0.83, 1.],
            snow: [1.; 3],
        }
    }
}

/// Missing cover follows the scheduled precipitation. An explicit zero
/// preserves the clear palette even in rain. No wind-speed to cloud mapping.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Lighting {
    pub cloud_cover: Option<f32>,
    pub cloud_opacity: Option<f32>,
    pub cloud_color: Option<Color>,
    pub response: Response,
    pub rain_depth: RainDepth,
    pub snowflakes: Snowflakes,
    pub sunlight_gain: f32,
    pub extra_fade_1km: Option<f32>,
    pub colors: Option<Palette>,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            cloud_cover: None,
            cloud_opacity: None,
            cloud_color: None,
            response: Default::default(),
            rain_depth: Default::default(),
            snowflakes: Default::default(),
            sunlight_gain: 1.,
            extra_fade_1km: None,
            colors: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct LightingReading {
    pub settings: Lighting,
    pub source: Palette,
    pub effective: Palette,
    pub cloud_cover: f32,
    pub conditions: Conditions,
    pub wet_weight: f32,
    pub storm_weight: f32,
    pub cloud_opacity: f32,
    pub cloud_color: Color,
    pub extra_fade_1km: f32,
    pub direct_intensity: f32,
    pub density_per_km: Option<f32>,
}

impl Lighting {
    pub fn validate(&self) -> Result<()> {
        let unit = |v: f32| (0. ..=1.).contains(&v);
        let rgb = |c: Color| c.into_iter().all(unit);
        if !self.response.valid() {
            return Err(invalid(
                "Invalid weather response. Use distinct ramp endpoints in the input domain and colours and opacity in 0..1",
            ));
        }
        self.rain_depth.validate()?;
        self.snowflakes.validate()?;
        if !self.cloud_cover.is_none_or(unit)
            || !self.cloud_opacity.is_none_or(unit)
            || !unit(self.sunlight_gain)
            || !self
                .extra_fade_1km
                .is_none_or(|v| (0. ..=0.999).contains(&v))
            || !self.cloud_color.is_none_or(rgb)
            || self.colors.is_some_and(|c| {
                ![c.air, c.sky, c.sunlight, c.glow, c.rain, c.snow]
                    .into_iter()
                    .all(rgb)
            })
        {
            return Err(invalid(
                "Weather colours and light controls require 0..1, extra fade 0..0.999",
            ));
        }
        Ok(())
    }

    pub(crate) fn apply(self, light: &mut Light, conditions: Conditions) -> LightingReading {
        let source = Palette::from_light(light);
        let mut colors = self.colors.unwrap_or(source);
        // A visual estimate, independent of the number of particles rendered.
        let response = self.response;
        let wet_weight = response.wet.weight(conditions);
        let storm_weight = response.storm.weight(conditions);
        let cover = self.cloud_cover.unwrap_or_else(|| {
            response.cover_rule.map_or_else(
                || {
                    (-(-(conditions.rain_mm_h + conditions.snow_mm_h) / response.cover_scale_mm_h)
                        .exp_m1())
                    .clamp(0., 1.)
                },
                |rule| rule.weight(conditions),
            )
        });
        let cloud_color = self.cloud_color.unwrap_or_else(|| {
            Vec3::from(response.base_color)
                .lerp(response.wet_color.into(), wet_weight)
                .to_array()
        });
        let cloud_opacity = self.cloud_opacity.unwrap_or(
            response.base_opacity + (response.wet_opacity - response.base_opacity) * wet_weight,
        );
        let extra_fade_1km = self
            .extra_fade_1km
            .unwrap_or(response.storm_fade_1km * storm_weight);
        let obscured = cover * cloud_opacity;
        let transmission = 1. - obscured;
        if obscured > 0. {
            // Low sunlight leaking through a broken deck can still warm the air.
            // A fully opaque deck takes the developer's diffuse colour.
            let elevation = (-Vec3::from(light.direction).normalize_or_zero().y).clamp(0., 1.);
            let daylight =
                (light.direct_intensity * self.sunlight_gain * elevation * 10.).clamp(0., 1.);
            let warmth = (1. - elevation).powi(2) * transmission * daylight;
            let cloud = Vec3::from(cloud_color);
            let lit_cloud = cloud.lerp(colors.glow.into(), warmth);
            colors.air = Vec3::from(colors.air).lerp(lit_cloud, obscured).to_array();
            colors.sky = Vec3::from(colors.sky).lerp(cloud, obscured).to_array();
        }
        light.direct_color = colors.sunlight;
        light.direct_intensity *= self.sunlight_gain * transmission;
        if let Some(air) = light.atmosphere.as_mut() {
            air.color = colors.air;
            air.sun_color = colors.glow;
            if let Some(layer) = air.layers.as_mut() {
                layer.sky_color = colors.sky;
            }
            // Extra extinction can only shorten the visible range. Preserve
            // the minimum density required by the resident terrain.
            air.density = (air.density - (-extra_fade_1km).ln_1p() / 1000.).min(1.);
        }
        LightingReading {
            settings: self,
            source,
            effective: colors,
            cloud_cover: cover,
            conditions,
            wet_weight,
            storm_weight,
            cloud_opacity,
            cloud_color,
            extra_fade_1km,
            direct_intensity: light.direct_intensity,
            density_per_km: light.atmosphere.map(|a| a.density * 1000.),
        }
    }
}
