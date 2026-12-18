//! Contact in posed, bilateral studies. Resolve adjoining surfaces
//! before allocating tissue, so a blocked cell never consumes the budget.
use super::*;
use sections::smooth;

// Positive distance in cell units, above the contour interpolator's
// minimum crossing fraction. This is only active at actual contact.
const CONTACT_EPSILON: f32 = 0.03;

pub(super) struct Contact {
    // Cell index, lower distance bound (cells), relative adipose gain.
    samples: Vec<(usize, f32, f32)>,
    // Rows where left and right leg have independent free surfaces.
    pub split: Vec<bool>,
    medial: Vec<usize>,
}

impl Contact {
    pub fn new(
        grid: &Grid,
        body: &Body,
        sample: &Sample,
        pelvis: Option<&pelvic::Frame>,
        field: &mut [f32],
    ) -> Self {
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
        let mut split = vec![false; ny * nz];
        let mut medial = Vec::new();
        let pitch = grid.pitch;
        let half = hip.x.abs();
        for z in 0..nz {
            for y in 0..ny {
                let row = grid.origin + vec3(0., y as f32, z as f32) * pitch;
                let local = thigh.transform_point3(row);
                let lower = shin.transform_point3(row);
                // A horizontal stop below the arch alone allows the two
                // raised thighs to fuse in front of it. Continue the moving
                // partition anteriorly, clear of the lower abdomen. Both
                // limits are relative to the hips in body units.
                let below = hip.y - row.y;
                let anterior = (hip.z - row.z - 0.092).min(below - 0.025);
                let arch = (below - 0.061).max(anterior);
                let upper_gap = (hip.y - local.y - 0.064)
                    .min(local.y - knee.y + 0.05)
                    .min(0.14 - local.z.abs())
                    .min(arch);
                let lower_gap = (knee.y + 0.05 - lower.y)
                    .min(lower.y - ankle.y + 0.05)
                    .min(0.14 - lower.z.abs());
                let gap = upper_gap.max(lower_gap);
                let front = smooth((-row.z - 0.031) / 0.03);
                let pelvic_row = pelvis.filter(|p| p.contains_row(row));
                if pelvic_row.is_none()
                    && gap < -0.015
                    && (front == 0. || (hip.y - row.y).abs() > 0.085)
                {
                    continue;
                }
                for x in 0..nx {
                    let lateral = (row.x + x as f32 * pitch).abs();
                    if lateral > half * 1.65 && pelvic_row.is_none() {
                        continue;
                    }
                    // Reserve only the midline sample. The positive sign
                    // separates the cells, the magnitude controls contact
                    // within each cell. Keep wider pre-existing gaps.
                    let limit = (CONTACT_EPSILON * pitch - lateral).min(gap) / pitch;
                    // Follow the pelvic attachment from pubis to iliac crest.
                    let t = lateral / half;
                    let fold = row.y - hip.y + 0.041 - 0.048 * t - 0.005 * t * t;
                    let inguinal = front
                        * smooth(t / 0.38)
                        * smooth((1.65 - t) / 0.52)
                        * smooth(1. - fold.abs() / 0.026);
                    let gain = if limit >= 0. {
                        0.
                    } else {
                        1. - 0.31 * inguinal
                    };
                    let i = x + nx * (y + ny * z);
                    let composed = pelvic_row.and_then(|frame| {
                        frame.compose(
                            row + Vec3::X * (x as f32 * pitch),
                            pitch,
                            field[i].max(limit),
                            limit,
                            gain,
                        )
                    });
                    let (d, bound, factor) = composed.unwrap_or((field[i], limit, gain));
                    // The optional central structure owns its own surface
                    // and clearance. Never move either to the leg plane.
                    if x == grid.mid && gap > 0. && bound == limit {
                        split[y + ny * z] = true;
                        medial.push(i);
                    }
                    if composed.is_some() || gain < 1. || limit > -2. {
                        field[i] = d;
                        samples.push((i, bound, factor));
                    }
                }
            }
        }
        Self {
            samples,
            split,
            medial,
        }
    }
    /// Find competing fronts from the actual posed surfaces. A groove
    /// between two muscles of the arm may fill. Air between arm and trunk
    /// must stay connected below the insertions of pec and latissimus.
    pub fn arms(
        &mut self,
        grid: &Grid,
        body: &Body,
        sample: &Sample,
        support: &[f32],
        deposits: &[Deposit],
    ) {
        let [nx, ny, _] = grid.dims;
        let pitch = grid.pitch;
        let mut share: Vec<_> = deposits
            .iter()
            .map(|d| if d.arm { 1. } else { 0. })
            .collect();
        // Smooth the ownership boundary, not the geometry. Near a plane
        // the two box passes have a triangular response across the divide.
        let r = (0.013 / pitch).ceil() as usize;
        grid.filter(&mut share, r, &self.split, Boundary::Regional);
        let axes: Vec<_> = body
            .arms
            .iter()
            .map(|a| {
                let xf = sample.xf[a.upper];
                let shoulder = xf.transform_point3(body.at(a.upper));
                let along = xf.transform_point3(body.at(a.lower)) - shoulder;
                (shoulder, along.normalize(), along.length())
            })
            .collect();
        for (i, fraction) in share.into_iter().enumerate() {
            let d = support[i];
            if d * pitch < -0.012 || d * pitch > 0.070 || !(0.001..0.999).contains(&fraction) {
                continue;
            }
            let p = grid.origin
                + vec3(
                    (i % nx) as f32,
                    (i / nx % ny) as f32,
                    (i / (nx * ny)) as f32,
                ) * pitch;
            let &(root, axis, length) = axes
                .iter()
                .min_by(|a, b| p.distance_squared(a.0).total_cmp(&p.distance_squared(b.0)))
                .expect("bilateral arm study");
            // Fade in along the nearer arm. The far humerus points
            // across the torso in some poses and must not open this fold.
            let free = (p - root).dot(axis) - length * 0.49;
            if free < -0.028 {
                continue;
            }
            let distance = (r as f32 + 0.5) * (1. - (2. * fraction.min(1. - fraction)).sqrt());
            let limit = (1.18 - distance).min(free / pitch).min(d);
            // Ease into contact instead of accumulating a flat wall of
            // material on the last free voxel. Never cut posed muscle.
            let fade = smooth((free + 0.028) / 0.028);
            let gain = if limit >= 0. {
                0.
            } else {
                1. - fade * smooth(1. - (distance - 1.18).max(0.) * pitch / 0.015)
            };
            self.samples.push((i, limit, gain));
        }
    }

    pub fn limit(&self, d: &mut [f32]) {
        for &(i, bound, _) in &self.samples {
            d[i] = d[i].max(bound);
        }
        // A reserved sample carries no fat. Reconstruct its distance
        // from the advancing fronts so it doesn't retain the original
        // (pre-deposition) distance as the legs approach each other.
        for &i in &self.medial {
            d[i] = d[i].min((1. + d[i - 1].min(d[i + 1])).max(CONTACT_EPSILON));
        }
    }
    pub fn attenuate(&self, values: &mut [f32]) {
        for &(i, _, gain) in &self.samples {
            values[i] *= gain;
        }
    }
}
