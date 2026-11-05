//! Subtractive edge chamfers with coherent metric width and seeded chips.
//! Positive distances are inside. Pair cuts preserve the original face interiors.
use super::*;
use crate::procedural_fields::{noise, random};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeWear {
    /// Deterministic edge selection and chip variation.
    pub seed: u64,
    /// Normal depth of the truncation plane, not distance along either face.
    pub width_meters: f64,
    pub irregularity: f64,
    pub period_meters: f64,
    /// Probability per eligible convex plane pair, in0..1.
    pub incidence: f64,
    /// Probability per interval of length2*chip_size_meters, in0..1.
    pub chip_frequency: f64,
    pub chip_size_meters: f64,
    pub chip_depth_meters: f64,
}
impl EdgeWear {
    pub fn active(&self) -> bool {
        self.incidence > 0.
            && (self.width_meters > 0. || (self.chip_frequency > 0. && self.chip_depth_meters > 0.))
    }
    pub fn maximum_cut(&self) -> f64 {
        self.width_meters * (1. + self.irregularity) + self.chip_depth_meters
    }
    pub fn validate(&self) -> Result<()> {
        if [self.width_meters, self.chip_depth_meters]
            .iter()
            .any(|v| !v.is_finite() || *v < 0.)
            || [self.irregularity, self.incidence, self.chip_frequency]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !self.period_meters.is_finite()
            || !(0.01..=10000.).contains(&self.period_meters)
            || !self.chip_size_meters.is_finite()
            || !(0.01..=1000.).contains(&self.chip_size_meters)
            || !self.maximum_cut().is_finite()
        {
            return Err(invalid(
                "Edge wear requires finite nonnegative metric cuts, irregularity/incidence/chip_frequency0..1, period0.01..10000m, chip_size0.01..1000m and finite combined cut depth",
            ));
        }
        Ok(())
    }
    /// Bounded normalized planes; callers own fixed stack/prepared storage.
    /// Continuous min over all eligible pairs avoids nearest-pair switching seams.
    pub(super) fn cut(&self, p: DVec3, seed: u64, planes: &[(DVec3, f64)], mut value: f64) -> f64 {
        if !self.active() {
            return value;
        }
        let max_cut = self.maximum_cut();
        for (i, &(a, da)) in planes.iter().enumerate() {
            let va = da - a.dot(p);
            // Other constraint is at least value: this pair cannot lower it.
            if va > max_cut * 2. + value.abs() * 3. {
                continue;
            }
            for (j, &(b, db)) in planes.iter().enumerate().skip(i + 1) {
                let dot = a.dot(b);
                if !(-0.95..=0.98).contains(&dot) {
                    continue;
                }
                let len = (2. + 2. * dot).sqrt();
                let distance = (va + db - b.dot(p)) / len;
                if distance - max_cut >= value {
                    continue;
                }
                let key = self.seed
                    ^ seed
                    ^ (i as u64).wrapping_mul(1009)
                    ^ (j as u64).wrapping_mul(0x85ebca6b);
                if self.incidence < 1. && random(key) >= self.incidence {
                    continue;
                }
                let direction = a.cross(b).normalize();
                let along = p.dot(direction);
                let width = self.width_meters
                    * (1.
                        + self.irregularity
                            * noise(DVec3::new(along / self.period_meters, 0., 0.), key ^ 71));
                let mut chip = 0f64;
                if self.chip_frequency > 0. && self.chip_depth_meters > 0. {
                    let size = self.chip_size_meters;
                    let cell = (along / (2. * size)).floor() as i64;
                    for offset in -1i64..=1 {
                        let index = cell.wrapping_add(offset);
                        let k = key ^ (index as u64).wrapping_mul(0x517cc1b727220a95);
                        if random(k ^ 97) >= self.chip_frequency {
                            continue;
                        }
                        let center = (index as f64 + 0.5 + 0.35 * (random(k) - 0.5)) * 2. * size;
                        let radius = size * (0.55 + 0.45 * random(k ^ 19));
                        let tent = (1. - (along - center).abs() / radius).max(0.);
                        chip =
                            chip.max(tent * self.chip_depth_meters * (0.4 + 0.6 * random(k ^ 23)));
                    }
                }
                value = value.min(distance - width - chip);
            }
        }
        value
    }
}
