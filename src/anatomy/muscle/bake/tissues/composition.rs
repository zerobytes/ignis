//! Allocate one mass budget across the posed fascial surface. The density
//! conversion and the artistic distribution curves are separate decisions.
use super::*;
use sections::smooth;

#[derive(Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Distribution {
    #[default]
    Balanced,
    Central,
    Gluteofemoral,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Deposit {
    pub weight: f32,
    relief: f32,
}

impl Deposit {
    pub const BONE: Self = Self {
        weight: 0.38,
        relief: 0.18,
    };
}

// Conventional two-component density assumptions in kg/litre. The occupied
// grid inside the fascia is our proxy for fat-free volume.
const LEAN: f64 = 1.10;
const FAT: f64 = 0.9007;

impl Tissues {
    pub(super) fn deposit(&self, zone: &str, id: &str) -> Deposit {
        let base = self.gain(zone);
        let Some(percent) = self.body_fat_percent else {
            return Deposit {
                weight: base,
                relief: 0.,
            };
        };
        // Early depots still receive a larger share as the total decreases.
        // Their relative advantage tapers once other depots start filling.
        let early = 1. - 0.72 * smooth((percent - 10.) / 32.);
        let bias = match (self.distribution.unwrap_or_default(), zone) {
            (Distribution::Central, "abdomen") => 1.25,
            (Distribution::Central, "lumbar") => 0.65,
            (Distribution::Central, "pelvis" | "thigh") => -0.27,
            (Distribution::Gluteofemoral, "pelvis") => 0.92,
            (Distribution::Gluteofemoral, "thigh") => 0.77,
            (Distribution::Gluteofemoral, "abdomen" | "lumbar") => -0.29,
            _ => 0.,
        };
        let posterior = id.starts_with("trap_")
            || id.starts_with("rhomboid_")
            || id.starts_with("latissimus_")
            || id.starts_with("infraspinatus_")
            || id.starts_with("teres_");
        let relief = match zone {
            "thorax" if posterior => 1.,
            "abdomen" | "lumbar" => 1.,
            "thorax" | "intercostal" => 0.91,
            "pelvis" | "thigh" => 0.85,
            "shoulder" | "arm" | "leg" => 0.68,
            "forearm" | "neck" => 0.36,
            _ => 0.12,
        };
        Deposit {
            weight: base * (1. + early * bias),
            relief,
        }
    }

    pub(super) fn allocate(
        &self,
        percent: f32,
        grid: &Grid,
        field: &mut [f32],
        deposits: Vec<Deposit>,
        measure: &mut impl FnMut(&str, &[f32]),
    ) -> Result<Value> {
        let lean = field.iter().filter(|&&d| d <= 0.).count();
        let fraction = percent as f64 / 100.;
        let total = (lean as f64 * LEAN / FAT * fraction / (1. - fraction)).round() as usize;
        let split = self.deep_fraction.unwrap_or(0.4);
        let deep = (total as f64 * split as f64).round() as usize;
        let mm = grid.pitch * 1800.;
        let mut weights: Vec<_> = deposits.iter().map(|g| g.weight).collect();
        let mut relief: Vec<_> = deposits.into_iter().map(|g| g.relief).collect();
        let radius = (31. / mm).round() as usize;
        for _ in 0..2 {
            grid.filter(&mut weights, radius);
            grid.filter(&mut relief, radius);
        }

        // Estimate a broad local contour from occupied volume. Averaging
        // the raw distance would see buried muscle surfaces as extra valleys.
        // Two box convolutions approximate a Gaussian. Invert its smoothed
        // step response with a logistic near the surface.
        let fill = self.groove_fill.unwrap_or(1.) * smooth((percent - 5.) / 16.);
        if fill > 0. {
            let broadening = smooth((percent - 19.) / 15.);
            let r = ((26. + (14. + 9. * broadening) * fill) / mm).round() as usize;
            let sigma = (2. * (r * (r + 1)) as f32 / 3.).sqrt();
            let mut occupancy: Vec<_> = field.iter().map(|&d| (0.5 - d).clamp(0., 1.)).collect();
            grid.filter(&mut occupancy, r);
            grid.filter(&mut occupancy, r);
            for (((a, &d), occ), &weight) in relief
                .iter_mut()
                .zip(field.iter())
                .zip(occupancy)
                .zip(&weights)
            {
                let p = occ.clamp(0.001, 0.999);
                let broad = 0.61 * sigma * ((1. - p) / p).ln();
                // Allow for the average curvature of the trunk. Limit the
                // credit near open spaces and fade it on low-gain landmarks.
                // On local peaks a thinner deposit keeps the outer contour
                // from reproducing every muscle ridge. Only the adipose
                // offset can decrease, the fascial support remains intact.
                let recess = (d - broad + 0.19 * sigma)
                    .clamp(-(0.19 + 0.13 * broadening) * sigma, 0.64 * sigma);
                *a *= fill * recess * smooth(weight / 0.70);
            }
        } else {
            relief.fill(0.);
        }

        // Every exterior cell has an arrival threshold. Order statistics
        // preserve the budget even when groove filling or the profile changes.
        // Keep the same ordering for both compartments to ensure nesting.
        let cap = 70. / mm;
        let mut scores = Vec::new();
        for ((&d, &w), &credit) in field.iter().zip(&weights).zip(&relief) {
            if d > 0. && d < cap && w > 1e-5 {
                scores.push((d - credit) / w);
            }
        }
        if total > scores.len() {
            return Err(invalid(
                "Not enough regional capacity for the requested body fat percentage",
            ));
        }
        let mut previous = None;
        for (name, target) in [("deep_adipose", deep), ("superficial_adipose", total)] {
            if target > 0 {
                let cut = *scores.select_nth_unstable_by(target - 1, f32::total_cmp).1;
                for ((d, &w), &credit) in field.iter_mut().zip(&weights).zip(&relief) {
                    if w > 1e-5 {
                        let offset = |threshold: f32| (threshold * w + credit).clamp(0., cap);
                        *d -= offset(cut) - previous.map_or(0., offset);
                    }
                }
                previous = Some(cut);
            }
            measure(name, field);
            if matches!(self.layer, Layer::DeepAdipose) {
                break;
            }
        }
        let added = field.iter().filter(|&&d| d <= 0.).count() - lean;
        let lipid = added as f64 * FAT;
        Ok(
            json!({"target_percent":percent,"included_percent":100.*lipid/(lean as f64*LEAN+lipid),
            "distribution":self.distribution.unwrap_or_default(),"deep_fraction":split,
            "groove_fill":self.groove_fill.unwrap_or(1.),"model":"two_component_grid"}),
        )
    }
}
