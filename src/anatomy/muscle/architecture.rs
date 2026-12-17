//! Width and thickness have different degrees of freedom in a broad sheet.
//! Width follows a skeletal footprint, thickness carries hypertrophy.
//! All dimensions here are in the anatomical frame, before rig batching.
use super::{
    Bundle, Recipe,
    sections::{Ring, Shape},
};

#[derive(Clone, Copy)]
pub(super) struct Sheet {
    // Width samples along the material axis, from origin to insertion.
    span: [f32; 5],
    frame: f32,
}

// Shape-preserving interpolation between five positive material samples.
fn sample(span: [f32; 5], t: f32) -> f32 {
    let s = t * 4.;
    let i = (s as usize).min(3);
    let u = s - i as f32;
    let slope = |k: usize| {
        if k == 0 {
            return span[1] - span[0];
        }
        if k == 4 {
            return span[4] - span[3];
        }
        let a = span[k] - span[k - 1];
        let b = span[k + 1] - span[k];
        if a * b > 0. { 2. * a * b / (a + b) } else { 0. }
    };
    let a = span[i];
    let b = span[i + 1];
    a + (b - a) * u * u * (3. - 2. * u) + u * (1. - u) * ((1. - u) * slope(i) - u * slope(i + 1))
}

impl Sheet {
    pub(super) fn width(self, t: f32) -> f32 {
        sample(self.span, t)
    }

    // Restrict lateral expansion where attachment length is finite. Width
    // responds even in a very light build, but the origin stays broad.
    pub(super) fn growth(self, volume: f32, aspect: f32) -> [f32; 2] {
        let breadth = volume.powf(0.16);
        let width = breadth * aspect.sqrt();
        let depth = volume / width;
        // At high loading a further increase in area needs more room than
        // the skeleton supplies. Report the realised section, including
        // this progressively reduced gain, rather than the nominal input.
        let excess = (depth - 1.).max(0.);
        [
            self.frame * width,
            (depth - excess) + excess / (1. + 0.24 * excess),
        ]
    }
}

impl Bundle {
    pub(super) fn footprint(&self, recipe: &Recipe) -> Option<Sheet> {
        let rib = recipe.shoulder_ratio / 0.224;
        let height = (0.77 - recipe.hip_ratio) / 0.25;
        let hip = recipe.pelvis_ratio / 0.108;
        let key = self.id.rsplit_once('_')?.0;
        let (span, frame) = match key {
            _ if self.interspace.is_some() => ([0.42, 0.98, 1., 0.98, 0.32], 1.),
            "frontalis" => ([0.55, 0.91, 1., 1., 0.82], recipe.head.width),
            "occipitalis" => ([0.73, 1., 1., 0.95, 0.68], recipe.head.width),
            "temporalis" => ([0.61, 1., 0.94, 0.62, 0.18], recipe.head.depth),
            "masseter" => ([0.88, 1., 1., 0.94, 0.73], recipe.head.depth),
            "orbicularis_oculi_superior" | "orbicularis_oculi_inferior" => {
                ([0.70, 1., 1., 1., 0.74], recipe.head.height)
            }
            "latissimus" => ([0.55, 0.70, 0.92, 0.64, 0.10], (rib * height).sqrt()),
            "trap_upper" => ([0.20, 0.77, 1., 0.82, 0.23], 1.),
            "trap_middle" => ([0.96, 1., 0.80, 0.52, 0.18], 1.),
            "trap_lower" => ([0.14, 0.49, 0.93, 1., 0.15], rib),
            "rhomboid_major" => ([0.50, 0.93, 1., 0.88, 0.38], 1.),
            "infraspinatus" | "subscapularis" | "supraspinatus" => {
                ([0.82, 1., 0.85, 0.56, 0.13], rib.sqrt())
            }
            "pec_clavicular" | "pec_costal" => ([0.75, 1., 0.80, 0.40, 0.11], 1.),
            "pec_sternal" => ([0.82, 1., 0.98, 0.54, 0.15], 1.),
            "rectus_abdominis" => ([0.30, 0.93, 1.04, 1.05, 0.99], rib.sqrt()),
            "rectus_sheath" => ([0.38, 0.99, 1., 1., 1.], 1.),
            "triceps_aponeurosis" => ([0.07, 0.75, 1., 0.64, 0.18], 1.),
            "thoracolumbar_fascia" => ([0.26, 0.75, 0.72, 0.38, 0.11], 1.),
            "transversus_abdominis" => ([0.69, 0.95, 1., 0.90, 0.57], height),
            "oblique_internal" => ([0.39, 0.97, 1., 0.71, 0.18], rib.sqrt()),
            "oblique_aponeurosis" => ([0.18, 0.78, 0.98, 0.78, 0.42], 1.),
            "oblique_iliac" => ([0.28, 0.68, 0.95, 1.05, 0.48], hip.sqrt()),
            "oblique_external_lower" => ([0.38, 0.69, 0.99, 1., 0.64], height.sqrt()),
            "oblique_costal_09" | "oblique_external_middle" => {
                ([0.45, 0.85, 1., 0.98, 0.78], height.sqrt())
            }
            "oblique_costal_07" | "oblique_external_upper" => {
                ([0.34, 0.82, 1., 0.98, 0.76], rib.sqrt())
            }
            "serratus_lower" | "serratus_costal_08" | "serratus_costal_09" => {
                ([0.26, 1., 0.87, 0.69, 0.22], rib.sqrt())
            }
            "longissimus" | "iliocostalis" => ([0.35, 0.95, 1., 0.81, 0.21], hip.sqrt()),
            "gluteus_maximus_superior" | "gluteus_maximus_middle" | "gluteus_maximus_inferior" => {
                ([0.49, 0.94, 1., 0.84, 0.25], hip.sqrt())
            }
            "iliacus" => ([0.78, 1.15, 1.15, 0.67, 0.18], hip.sqrt()),
            "gluteus_medius" => ([0.49, 0.84, 0.93, 0.58, 0.21], hip.sqrt()),
            _ => return None,
        };
        Some(Sheet { span, frame })
    }

    /// The paired sheets end on their own side of the vertebral or sternal
    /// seam. Use the support of the whole ellipse, including its obliquity.
    /// The current spine and pelvis articulate about X in body space.
    pub(super) fn medial_fit(&self, ring: &mut Ring) {
        if self.sheet.is_none() {
            return;
        }
        let room = ring.centre.x * self.side;
        let extent = ring.u.x.hypot(ring.v.x);
        // Leave room for the midline of the underlying rectus sheath.
        let limit = if matches!(self.form, super::Form::Segmented) {
            0.91
        } else {
            0.97
        };
        if room <= 0. || extent <= room * limit {
            return;
        }
        let available = room * limit;
        // Constrain the transverse component first. Leave thickness alone
        // when the long axis alone can absorb the change.
        // Continuous weighting avoids switching axes at 45 degrees.
        // Normalise once more so the combined support meets the limit.
        let ratio = available / extent;
        let weight = (ring.u.x / extent).powi(2).clamp(0., 1.);
        ring.u *= ratio.powf(weight);
        ring.v *= ratio.powf(1. - weight);
        let fit = available / ring.u.x.hypot(ring.v.x);
        ring.u *= fit;
        ring.v *= fit;
    }

    pub(super) fn fit_after_contact(&self, shape: &mut Shape) {
        if self.sheet.is_some() {
            for ring in &mut shape.rings {
                self.medial_fit(ring);
            }
            shape.measure();
        }
    }
}

/// Independent transverse radii for a belly and its flattened or cord-like
/// ends. The middle sample follows the editable peak in material space.
pub(super) struct Profile {
    width: [f32; 5],
    depth: [f32; 5],
}

impl Profile {
    pub(super) fn radii(&self, t: f32, peak: f32, taper: [f32; 2]) -> [f32; 2] {
        // Remap distance from the belly independently on each side.
        // This positive rational map fixes the peak and both attachments
        // and cannot fold or overshoot the profile between them.
        let (distance, rate, direction) = if t <= peak {
            ((peak - t) / peak, taper[0], -1.)
        } else {
            ((t - peak) / (1. - peak), taper[1], 1.)
        };
        let u = 0.5 + direction * 0.5 * distance * rate / (1. + distance * (rate - 1.));
        [sample(self.width, u), sample(self.depth, u)]
    }
}

impl Bundle {
    pub(super) fn leg_profile(&self) -> Option<Profile> {
        if !matches!(self.zone, "thigh" | "leg" | "foot") {
            return None;
        }
        let (width, depth) = match self.id.rsplit_once('_')?.0 {
            // Keep the central belly broad. Both vasti build towards the
            // knee, with the outer sweep ending above the medial drop.
            "rectus_femoris" => ([0.23, 0.86, 1., 0.70, 0.31], [0.17, 0.83, 1., 0.53, 0.085]),
            "vastus_intermedius" => ([0.33, 0.9, 1., 0.64, 0.33], [0.24, 0.71, 1., 0.48, 0.11]),
            "vastus_lateralis" => ([0.20, 0.68, 1., 0.30, 0.13], [0.16, 0.65, 1., 0.21, 0.12]),
            "vastus_medialis" => ([0.12, 0.50, 1., 0.69, 0.15], [0.09, 0.36, 1., 0.63, 0.12]),
            "sartorius" => ([0.53, 0.91, 1., 0.62, 0.27], [0.28, 0.81, 1., 0.55, 0.18]),
            "adductor_longus" => ([0.25, 0.72, 1., 0.81, 0.32], [0.19, 0.78, 1., 0.56, 0.15]),
            "adductor_magnus" => ([0.22, 0.76, 1., 0.68, 0.12], [0.27, 0.9, 1., 0.65, 0.18]),
            "biceps_femoris" => ([0.18, 0.79, 1., 0.66, 0.14], [0.13, 0.67, 1., 0.61, 0.18]),
            "semitendinosus" => ([0.26, 0.9, 1., 0.64, 0.14], [0.18, 0.82, 1., 0.60, 0.14]),
            "semimembranosus" => ([0.25, 0.7, 1., 0.86, 0.17], [0.11, 0.56, 1., 0.78, 0.15]),
            "patellar_ligament" => ([0.78, 1., 1., 0.78, 0.56], [0.37, 0.8, 1., 0.86, 0.33]),
            "gastrocnemius_medial" => ([0.24, 0.68, 1., 0.77, 0.29], [0.13, 0.65, 1., 0.63, 0.08]),
            "gastrocnemius_lateral" => ([0.26, 0.78, 1., 0.63, 0.32], [0.14, 0.71, 1., 0.54, 0.09]),
            "soleus" => ([0.33, 0.83, 1., 0.53, 0.12], [0.21, 0.77, 1., 0.46, 0.10]),
            "achilles" => ([0.94, 1., 0.72, 0.35, 0.28], [0.40, 0.73, 1., 0.88, 0.61]),
            "abductor_hallucis" | "abductor_digiti_minimi" | "flexor_digitorum_brevis" => {
                ([0.46, 0.89, 1., 0.65, 0.19], [0.35, 0.81, 1., 0.56, 0.18])
            }
            "toe_extensor_1" => ([0.87, 1., 0.94, 0.83, 0.42], [0.91, 1., 0.94, 0.74, 0.31]),
            // Split the shared cross section across the four lesser rays.
            key if key.starts_with("toe_extensor_") => {
                ([0.48, 0.81, 1., 0.78, 0.38], [0.55, 0.92, 1., 0.72, 0.30])
            }
            // The long tendons emerge at different heights above the ankle.
            "tibialis_anterior" => ([0.26, 0.88, 1., 0.23, 0.11], [0.22, 0.84, 1., 0.18, 0.09]),
            "tibialis_posterior" => ([0.23, 0.8, 1., 0.24, 0.12], [0.20, 0.77, 1., 0.19, 0.10]),
            "fibularis_longus" => ([0.25, 0.89, 1., 0.21, 0.11], [0.22, 0.81, 1., 0.16, 0.10]),
            "fibularis_brevis" => ([0.21, 0.78, 1., 0.23, 0.12], [0.17, 0.76, 1., 0.19, 0.10]),
            "extensor_hallucis" | "extensor_digitorum_longus" => {
                ([0.22, 0.77, 1., 0.22, 0.16], [0.27, 0.83, 1., 0.17, 0.12])
            }
            _ => return None,
        };
        Some(Profile { width, depth })
    }
}
