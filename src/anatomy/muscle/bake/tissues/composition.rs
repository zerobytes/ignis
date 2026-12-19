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
    // Hundredths keep the ownership label within the original cell stride.
    local: u8,
    pub arm: bool,
    pub region: Region,
    pub negative: bool,
}

impl Deposit {
    pub fn side(mut self, x: f32) -> Self {
        self.negative = x < 0.;
        self
    }
    pub const BONE: Self = Self {
        weight: 0.38,
        relief: 0.26,
        local: 100,
        arm: false,
        region: Region::Other,
        negative: false,
    };
}

// Conventional two-component density assumptions in kg/litre. The occupied
// grid inside the fascia is our proxy for fat-free volume.
const LEAN: f64 = 1.10;
const FAT: f64 = 0.9007;

impl Tissues {
    pub(super) fn deposit(&self, zone: &str, id: &str) -> Deposit {
        let base = self.gain(zone);
        let region = Region::new(zone, id);
        let arm = matches!(zone, "arm" | "forearm" | "hand") || id.starts_with("deltoid_");
        let Some(percent) = self.body_fat_percent else {
            return Deposit {
                weight: base,
                relief: 0.,
                local: 0,
                arm,
                region,
                negative: false,
            };
        };
        // Early depots still receive a larger share as the total decreases.
        // Their relative advantage tapers once other depots start filling.
        let early = 1. - 0.72 * smooth((percent - 10.) / 32.);
        let bias = match (self.distribution.unwrap_or_default(), zone) {
            (Distribution::Central, "abdomen") => 0.84,
            (Distribution::Central, "lumbar") => 0.42,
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
        // Blend two physical neighbourhoods at joints. On a thin limb
        // a trunk-sized filter sees mostly air, even in a deep groove.
        let (relief, local) = match zone {
            "thorax" if posterior => (0.94, 0),
            // Preserve the broad lower margin of the pectoral fan.
            "thorax" if id.starts_with("pec_") => (0.52, 88),
            "abdomen" | "lumbar" => (0.94, 16),
            "thorax" | "intercostal" => (0.88, 55),
            "pelvis" | "thigh" => (0.96, 34),
            "shoulder" | "arm" | "leg" => (0.85, 83),
            "forearm" => (0.86, 100),
            "neck" => (0.72, 100),
            _ => (0.18, 100),
        };
        Deposit {
            weight: base * (1. + early * bias),
            relief,
            local,
            arm,
            region,
            negative: false,
        }
    }

    pub(super) fn allocate(
        &self,
        percent: f32,
        TissueDomain { grid, contact }: TissueDomain<'_>,
        field: &mut [f32],
        deposits: Vec<Deposit>,
        mut superficial: Vec<f32>,
        measure: &mut impl FnMut(&str, &[f32]),
    ) -> Result<Value> {
        let lean = field.iter().filter(|&&d| d <= 0.).count();
        let fraction = percent as f64 / 100.;
        let total = (lean as f64 * LEAN / FAT * fraction / (1. - fraction)).round() as usize;
        let split = self.deep_fraction.unwrap_or(0.4);
        let deep = (total as f64 * split as f64).round() as usize;
        let mm = grid.pitch * 1800.;
        let mut weights: Vec<_> = deposits.iter().map(|g| g.weight).collect();
        let mut relief: Vec<_> = deposits.iter().map(|g| g.relief).collect();
        let mut local: Vec<_> = deposits
            .into_iter()
            .map(|g| f32::from(g.local) * 0.01)
            .collect();
        let radius = (30. / mm).round() as usize;

        grid.filter(&mut relief, radius, &contact.split, Boundary::Regional);
        grid.filter(&mut local, radius, &contact.split, Boundary::Regional);

        let fill = self.groove_fill.unwrap_or(1.) * smooth((percent - 5.) / 17.);
        if fill > 0. {
            // Centre the occupancy estimate near the advancing surface.
            // Otherwise the inverse step saturates on the air side of
            // the fascia and higher percentages restore the same grooves.
            let advance = percent * 0.46 / mm;
            let wide = smooth((percent - 10.) / 22.);
            let contour = |radius_mm: f32, curvature: f32| {
                let r = (radius_mm / mm).round().max(1.) as usize;
                let sigma = (2. * (r * (r + 1)) as f32 / 3.).sqrt();
                let mut occ: Vec<_> = field
                    .iter()
                    .map(|&d| (0.5 + advance - d).clamp(0., 1.))
                    .collect();
                grid.filter(
                    &mut occ,
                    r,
                    &contact.split,
                    Boundary::Occupancy {
                        fascia: field,
                        advance,
                    },
                );
                for (v, &d) in occ.iter_mut().zip(field.iter()) {
                    let p = v.clamp(0.001, 0.999);
                    let distance = advance + 0.61 * sigma * ((1. - p) / p).ln();
                    *v = (d - distance + curvature * sigma).clamp(-0.31 * sigma, 0.60 * sigma);
                }
                occ
            };
            let small = contour(18. + 9. * wide, 0.19);
            let large = contour(31. + 13. * wide, 0.17);
            for i in 0..field.len() {
                relief[i] *= fill
                    * (small[i] * local[i] + large[i] * (1. - local[i]))
                    * smooth((weights[i] * split + superficial[i] * (1. - split)) / 0.53);
            }
        } else {
            relief.fill(0.);
        }
        contact.attenuate(&mut weights);
        contact.attenuate(&mut superficial);
        contact.attenuate(&mut relief);

        // Rank each compartment on the remaining exterior. Recount after
        // contact so the outer layer can use any unspent deep allocation.
        let fascia = field.to_vec();
        let cap = 70. / mm;
        let mut scores = Vec::new();
        for (name, target, share, gain) in [
            ("deep_adipose", deep, split, weights),
            ("superficial_adipose", total, 1. - split, superficial),
        ] {
            let used = field.iter().filter(|&&d| d <= 0.).count() - lean;
            let count = target.saturating_sub(used);
            if count > 0 && share > 0. {
                scores.clear();
                for i in 0..field.len() {
                    if field[i] > 0. && fascia[i] < cap && gain[i] > 1e-5 {
                        scores.push((field[i] - share * relief[i]) / gain[i]);
                    }
                }
                if count > scores.len() {
                    return Err(invalid(
                        "Not enough regional capacity for the requested body fat percentage",
                    ));
                }
                let cut = *scores.select_nth_unstable_by(count - 1, f32::total_cmp).1;
                for i in 0..field.len() {
                    if gain[i] > 1e-5 {
                        let advance = (cut * gain[i] + share * relief[i]).max(0.);
                        field[i] = (field[i] - advance).max(fascia[i] - cap);
                    }
                }
            }
            contact.limit(field);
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
