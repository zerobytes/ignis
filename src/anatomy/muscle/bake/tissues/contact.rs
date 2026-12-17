//! Medial contact in posed, bilateral studies. Resolve the common plane
//! before allocating tissue, so a blocked cell never consumes the budget.
use super::*;
use sections::smooth;

pub(super) struct Contact {
    // Sparse near the inner leg and inguinal fold, in lattice units.
    samples: Vec<(usize, f32, f32)>,
}

impl Contact {
    pub fn new(grid: &Grid, body: &Body, sample: &Sample) -> Self {
        // Both thighs have the same hip flexion in this atlas. The plane
        // rotates with them. Keep the bony pubic arch on the pelvic side.
        let leg = &body.supports[0];
        let hip = body.at(leg.upper);
        let knee = body.at(leg.lower);
        let ankle = body.at(leg.end);
        let shin = sample.xf[leg.lower].inverse();
        let thigh = sample.xf[leg.upper].inverse();
        let [nx, ny, nz] = grid.dims;
        let mut samples = Vec::new();
        let pitch = grid.pitch;
        let half = hip.x.abs();
        for z in 0..nz {
            for y in 0..ny {
                let row = grid.origin + vec3(0., y as f32, z as f32) * pitch;
                let local = thigh.transform_point3(row);
                let lower = shin.transform_point3(row);
                // Union the two moving clearances at the knee. Keep the
                // upper end below the pubic arch even during hip flexion.
                let upper_gap = (hip.y - local.y - 0.064)
                    .min(local.y - knee.y + 0.05)
                    .min(0.14 - local.z.abs())
                    .min(hip.y - row.y - 0.061);
                let lower_gap = (knee.y + 0.05 - lower.y)
                    .min(lower.y - ankle.y + 0.05)
                    .min(0.14 - lower.z.abs());
                let gap = upper_gap.max(lower_gap);
                let front = smooth((-row.z - 0.031) / 0.03);
                if gap < -0.015 && (front == 0. || (hip.y - row.y).abs() > 0.085) {
                    continue;
                }
                for x in 0..nx {
                    let lateral = (row.x + x as f32 * pitch).abs();
                    if lateral > half * 1.65 {
                        continue;
                    }
                    let limit = (1.12 * pitch - lateral).min(gap);
                    // Follow the pelvic attachment from pubis to iliac crest.
                    let t = lateral / half;
                    let fold = row.y - hip.y + 0.041 - 0.048 * t - 0.005 * t * t;
                    let inguinal = front
                        * smooth(t / 0.38)
                        * smooth((1.65 - t) / 0.52)
                        * smooth(1. - fold.abs() / 0.026);
                    let medial = smooth((gap + 0.015) / 0.038) * smooth(1. - lateral / 0.031);
                    let gain = if limit >= 0. {
                        0.
                    } else {
                        1. - (0.31 * inguinal).max(0.60 * medial)
                    };
                    if gain < 1. || limit > -2. * pitch {
                        samples.push((x + nx * (y + ny * z), limit / pitch, gain));
                    }
                }
            }
        }
        Self { samples }
    }
    pub fn limit(&self, d: &mut [f32]) {
        for &(i, bound, _) in &self.samples {
            d[i] = d[i].max(bound);
        }
    }
    pub fn attenuate(&self, values: &mut [f32]) {
        for &(i, _, gain) in &self.samples {
            values[i] *= gain;
        }
    }
}
