//! Local material patches in metres. Dimensions are authoring defaults.
use super::*;

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Region {
    Thigh,
    Gluteal,
    Breast,
    Submental,
    Ear,
}

impl Region {
    pub fn sample(self) -> Result<(Solid, f64)> {
        // Half extents, maximum depth, edge stiffness and density.
        let (width, height, depth, k, density) = match self {
            Self::Thigh => (0.045, 0.075, 0.022, 170., 930.),
            Self::Gluteal => (0.065, 0.060, 0.042, 200., 930.),
            Self::Breast => (0.059, 0.055, 0.065, 135., 950.),
            Self::Submental => (0.037, 0.025, 0.016, 85., 930.),
            Self::Ear => (0.016, 0.031, 0.0035, 680., 1100.),
        };
        let ear = matches!(self, Self::Ear);
        let mut d = Domain {
            probe: if ear { 64 } else { 62 },
            ..Default::default()
        };
        for layer in 0..3 {
            for row in 0..5 {
                for col in 0..5 {
                    let i = d.points.len();
                    let u = col as f64 * 0.5 - 1.;
                    let v = row as f64 * 0.5 - 1.;
                    let t = layer as f64 * 0.5;
                    let p = if ear {
                        // Curved plate attached along its medial margin.
                        if col == 0 {
                            d.fixed.insert(i);
                        }
                        V::new(
                            width * u * (1. - 0.25 * v * v),
                            height * v,
                            0.006 * (u * u + v * v) - depth * t,
                        )
                    } else {
                        if layer == 0 {
                            d.fixed.insert(i);
                        }
                        // Deep support, reinforced fascia and superficial fat.
                        if layer == 1 {
                            d.fascia.insert(i);
                        }
                        V::new(
                            width * u,
                            height * v,
                            -depth * t * (1. - 0.38 * (u * u + v * v)),
                        )
                    };
                    d.points.push(p);
                    if layer < 2 && row < 4 && col < 4 {
                        d.prism([i, i + 1, i + 6], 25);
                        d.prism([i, i + 5, i + 6], 25);
                    }
                }
            }
        }
        Ok((Solid::new(d, density)?, k))
    }
}
