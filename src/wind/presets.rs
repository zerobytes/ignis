//! Named starting points for a world wind field. A preset only writes a
//! `Field`; every parameter stays editable afterwards.
use super::{Field, Gust, Turbulence, Vortex};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// No air moves.
    Calm,
    /// About 3 m/s with a slow gust and light turbulence.
    Breeze,
    /// About 12 m/s, two gust periods and strong turbulence.
    Gale,
    /// About 22 m/s, hard gusts and violent turbulence.
    Storm,
    /// A persistent vortex with an updraft at the origin, in a light breeze.
    Whirlwind,
}

impl Preset {
    pub const ALL: [Self; 5] = [
        Self::Calm,
        Self::Breeze,
        Self::Gale,
        Self::Storm,
        Self::Whirlwind,
    ];
    /// The field, with its mean flowing toward `heading_degrees`, measured
    /// from +X toward +Z on the ground plane.
    pub fn field(self, heading_degrees: f64) -> Field {
        let (sin, cos) = heading_degrees.to_radians().sin_cos();
        let along = |speed: f64| [speed * cos, 0., speed * sin];
        let gust = |speed: f64, period_seconds: f64, phase_radians: f64| Gust {
            amplitude: along(speed),
            period_seconds,
            phase_radians,
        };
        let turbulence = |seed, modes, rms_speed, min_wavelength, max_wavelength, mean: f64| {
            Some(Turbulence {
                seed,
                modes,
                rms_speed,
                min_wavelength,
                max_wavelength,
                advection: along(mean),
            })
        };
        match self {
            Self::Calm => Field::default(),
            Self::Breeze => Field {
                mean: along(3.),
                gusts: vec![gust(1., 7., 0.)],
                turbulence: turbulence(1, 8, 0.5, 4., 30., 3.),
                ..Default::default()
            },
            Self::Gale => Field {
                mean: along(12.),
                gusts: vec![gust(4., 5., 0.), gust(2., 13., 1.3)],
                turbulence: turbulence(2, 16, 2.5, 3., 60., 12.),
                ..Default::default()
            },
            Self::Storm => Field {
                mean: along(22.),
                gusts: vec![gust(8., 4., 0.), gust(4., 11., 2.1)],
                turbulence: turbulence(3, 24, 5., 2., 80., 22.),
                ..Default::default()
            },
            Self::Whirlwind => Field {
                mean: along(1.5),
                turbulence: turbulence(4, 8, 0.4, 3., 20., 1.5),
                vortices: vec![Vortex {
                    center: [0., 0., 0.],
                    axis: [0., 1., 0.],
                    velocity: [0.; 3],
                    radius: 6.,
                    half_height: 10.,
                    peak_swirl_speed: 8.,
                    updraft_speed: 2.,
                    start_seconds: 0.,
                    duration_seconds: None,
                    fade_seconds: 2.,
                }],
                ..Default::default()
            },
        }
    }
}
