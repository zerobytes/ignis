//! Continuous, data-only weather relationships. Inputs use physical units,
//! independently of the presentation budget and the renderer's frame clock.
use super::Precipitation;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub rain_mm_h: Option<[f32; 2]>,
    pub snow_mm_h: Option<[f32; 2]>,
    pub humidity: Option<[f32; 2]>,
    pub wind_m_s: Option<[f32; 2]>,
    pub air_c: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Conditions {
    pub rain_mm_h: f32,
    pub snow_mm_h: f32,
    pub humidity: f32,
    pub wind_m_s: f32,
    pub air_c: f32,
}

impl Conditions {
    pub(crate) fn sample(
        event: Option<(Precipitation, bool, f64)>,
        wind_m_s: f32,
        time: f64,
        ramp_s: f32,
    ) -> Self {
        let Some((event, enabled, air)) = event else {
            return Self {
                rain_mm_h: 0.,
                snow_mm_h: 0.,
                humidity: 0.,
                wind_m_s,
                air_c: 0.,
            };
        };
        let mut rate = if enabled {
            event.intensity_at(time)
        } else {
            0.
        };
        if rate > 0. && ramp_s > 0. {
            // A storm already in progress at scene start has no simulated lead-in.
            let elapsed = time - event.start_s;
            let remaining = event.duration_s - elapsed;
            let edge = if event.start_s > 0. {
                elapsed.min(remaining)
            } else {
                remaining
            };
            let t = (edge / f64::from(ramp_s).min(event.duration_s * 0.5)).clamp(0., 1.);
            rate *= t * t * (3. - 2. * t);
        }
        let snow = rate * event.solid(air);
        Self {
            rain_mm_h: (rate - snow) as f32,
            snow_mm_h: snow as f32,
            humidity: event.humidity as f32,
            wind_m_s,
            air_c: air as f32,
        }
    }
}

impl Rule {
    fn valid(self) -> bool {
        let valid = |pair: Option<[f32; 2]>, lo, hi| {
            pair.is_none_or(|[a, b]| (lo..=hi).contains(&a) && (lo..=hi).contains(&b) && a != b)
        };
        valid(self.rain_mm_h, 0., 1000.)
            && valid(self.snow_mm_h, 0., 1000.)
            && valid(self.humidity, 0., 1.)
            && valid(self.wind_m_s, 0., 10000.)
            && valid(self.air_c, -1000., 1000.)
    }
    // Missing inputs are neutral. Descending endpoints reverse the response.
    pub(crate) fn weight(self, c: Conditions) -> f32 {
        let ramp = |x: f32, pair: Option<[f32; 2]>| {
            pair.map_or(1., |[a, b]| {
                let t = ((x - a) / (b - a)).clamp(0., 1.);
                t * t * (3. - 2. * t)
            })
        };
        ramp(c.rain_mm_h, self.rain_mm_h)
            * ramp(c.snow_mm_h, self.snow_mm_h)
            * ramp(c.humidity, self.humidity)
            * ramp(c.wind_m_s, self.wind_m_s)
            * ramp(c.air_c, self.air_c)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Response {
    pub cover_scale_mm_h: f32,
    pub cover_rule: Option<Rule>,
    pub transition_s: f32,
    pub wet: Rule,
    pub storm: Rule,
    pub base_color: [f32; 3],
    pub wet_color: [f32; 3],
    pub base_opacity: f32,
    pub wet_opacity: f32,
    pub storm_fade_1km: f32,
}

impl Default for Response {
    fn default() -> Self {
        Self {
            cover_scale_mm_h: 24.,
            cover_rule: None,
            transition_s: 3.,
            wet: Rule {
                rain_mm_h: Some([1., 24.]),
                humidity: Some([0.70, 0.94]),
                ..Default::default()
            },
            storm: Rule {
                rain_mm_h: Some([24., 32.]),
                humidity: Some([0.85, 0.94]),
                wind_m_s: Some([12., 24.]),
                ..Default::default()
            },
            base_color: [0.48, 0.52, 0.58],
            // sRGB #664BC0, expressed as linear RGB.
            wet_color: [0.13286832, 0.0703601, 0.5271151],
            base_opacity: 0.8,
            wet_opacity: 0.87,
            storm_fade_1km: 0.60,
        }
    }
}
impl Response {
    pub(crate) fn valid(self) -> bool {
        (0.01..=1000.).contains(&self.cover_scale_mm_h)
            && (0.0..=3600.).contains(&self.transition_s)
            && self.cover_rule.is_none_or(Rule::valid)
            && self.wet.valid()
            && self.storm.valid()
            && (0.0..=0.999).contains(&self.storm_fade_1km)
            && self
                .base_color
                .into_iter()
                .chain(self.wet_color)
                .chain([self.base_opacity, self.wet_opacity])
                .all(|v| (0.0..=1.).contains(&v))
    }
}
