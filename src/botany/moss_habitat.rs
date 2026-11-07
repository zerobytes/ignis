//! Authored long-term habitat, independent of the current rendering light.
use super::*;

pub const SCENE_VERSION: u32 = 137;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Habitat {
    /// Blend between the legacy spatial noise and environmental favourability.
    pub strength: f64,
    pub humidity: f64,
    pub rainfall: f64,
    pub sun_exposure: f64,
    /// Direction TOWARDS the representative long-term sun, in source-local space.
    pub sun_direction: [f64; 3],
    pub up: [f64; 3],
    /// Height of the authored ground plane along `up`, in source-local metres.
    pub ground_height_m: f64,
    pub base_moisture: f64,
    pub base_falloff_m: f64,
    pub wind_exposure: f64,
    pub retention: f64,
    pub retention_scale_m: f64,
    pub shade_preference: f64,
    pub moisture_requirement: f64,
    pub ambient_light: f64,
    pub minimum_light: f64,
    pub self_shading: bool,
    /// Fraction of direct light/rain intercepted by a foliage hit.
    pub foliage_opacity: f64,
}
impl Default for Habitat {
    fn default() -> Self {
        Self {
            strength: 0.8,
            humidity: 0.55,
            rainfall: 0.65,
            sun_exposure: 0.8,
            sun_direction: [0.7, 0.7, 0.2],
            up: [0., 1., 0.],
            ground_height_m: 0.,
            base_moisture: 0.85,
            base_falloff_m: 2.,
            wind_exposure: 0.2,
            retention: 0.7,
            retention_scale_m: 0.2,
            shade_preference: 0.8,
            moisture_requirement: 0.55,
            ambient_light: 0.25,
            minimum_light: 0.35,
            self_shading: true,
            foliage_opacity: 0.75,
        }
    }
}
impl Habitat {
    pub fn validate(&self) -> Result<()> {
        if [
            self.strength,
            self.humidity,
            self.rainfall,
            self.sun_exposure,
            self.base_moisture,
            self.wind_exposure,
            self.retention,
            self.shade_preference,
            self.moisture_requirement,
            self.ambient_light,
            self.minimum_light,
            self.foliage_opacity,
        ]
        .iter()
        .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !self.ground_height_m.is_finite()
            || [self.base_falloff_m, self.retention_scale_m]
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=10000.).contains(v))
            || [self.up, self.sun_direction].iter().any(|v| {
                let v = DVec3::from_array(*v);
                !v.is_finite() || !v.length_squared().is_finite() || v.length_squared() < 1e-12
            })
        {
            return Err(invalid(
                "Moss habitat requires finite unit controls, nonzero up/sun vectors, finite ground height and positive metric falloff/retention scales",
            ));
        }
        Ok(())
    }
    pub(crate) fn score(
        &self,
        p: DVec3,
        n: DVec3,
        concavity: f64,
        sun_visibility: f64,
        sky_visibility: f64,
        noise: f64,
    ) -> f64 {
        if self.strength == 0. {
            return noise;
        }
        let up = DVec3::from_array(self.up).normalize();
        let sun = DVec3::from_array(self.sun_direction).normalize();
        let top = n.dot(up).max(0.);
        let solar = self.sun_exposure * n.dot(sun).max(0.) * sun_visibility;
        let height = p.dot(up) - self.ground_height_m;
        let base = self.base_moisture * (-height.max(0.) / self.base_falloff_m).exp();
        let retained = self.retention * concavity.clamp(0., 1.);
        let water = (self.humidity * 0.4
            + self.rainfall * sky_visibility * (0.2 + 0.8 * top) * 0.35
            + base * 0.6
            + retained * 0.35
            - solar * 0.35
            - self.wind_exposure * (1. - retained) * 0.2)
            .clamp(0., 1.);
        // A relative authoring response, not a calibrated ecological growth law.
        let wet = (water / (0.05 + self.moisture_requirement * 0.95)).clamp(0., 1.);
        let light =
            self.ambient_light + (1. - self.ambient_light) * (sky_visibility * 0.4 + solar * 0.6);
        let photosynthesis = light / (light + self.minimum_light.max(0.001));
        // The authored ground plane suppresses buried surfaces smoothly over the
        // retention scale. Coverage remains an explicit none-to-full art control.
        let soil = (1. + height / self.retention_scale_m).clamp(0., 1.);
        let suitability = wet * (1. - self.shade_preference * solar * 0.8) * photosynthesis * soil;
        // A tiny seeded tie-break preserves meaningful area selection even when
        // an authored habitat is uniformly unsuitable. Coverage is an art control.
        let environmental = suitability * (1. - 1e-6) + noise * 1e-6;
        noise + (environmental - noise) * self.strength
    }
}
