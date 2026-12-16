//! Arc-length sampling and volume compensation along the fibre path.
use super::*;
use std::f32::consts::PI;

pub(super) const N: usize = 17;

#[derive(Clone, Copy, Default)]
pub(super) struct Ring {
    pub centre: Vec3,
    pub u: Vec3,
    pub v: Vec3,
}

pub(super) struct Shape {
    pub rings: [Ring; N],
    pub length: f32,
    pub volume: f32,
    pub peak_area: f32,
}

impl Bundle {
    pub(super) fn customize(&mut self, settings: &Settings, scale: f32) {
        let edit = settings.edits.get(&self.id).cloned().unwrap_or_default();
        let volume = settings.volume.unwrap_or(1.)
            * settings.build.mass()
            * settings.regions.get(self.zone).copied().unwrap_or(1.)
            * edit.volume.unwrap_or(1.);
        let aspect = edit.aspect.unwrap_or(1.);
        self.radii[0] *= (volume * aspect).sqrt();
        self.radii[1] *= (volume / aspect).sqrt();
        self.peak = edit.peak.unwrap_or(self.peak);
        self.tendons = edit.tendons.unwrap_or(self.tendons);
        for (i, shift) in [(0, edit.origin_m), (3, edit.insertion_m)] {
            if let Some(offset) = shift {
                self.path[i].p += Vec3::from(offset) / scale;
            }
        }
    }

    pub(super) fn sections(
        &self,
        sample: &Sample,
        rest: Option<&Shape>,
        edit: &Edit,
    ) -> Result<Shape> {
        let [a, mut b, mut c, d] = self.path.map(|p| p.posed(&sample.xf));
        let curl = (sample.pose.curl / 110.).clamp(0., 1.);
        let drive = (curl * self.drive + edit.contraction.unwrap_or(0.)).clamp(-1., 1.);
        if self.zone == "arm" && self.drive > 0. {
            // The shortening flexor displaces anteriorly. Its distal tendon
            // still lands at the rotated radial or ulnar insertion.
            let bulge =
                sample.xf[self.path[1].joint].transform_vector3(Vec3::NEG_Z) * drive * 0.013;
            b += bulge;
            c += bulge;
        }
        let curve = |t: f32| {
            let u = 1. - t;
            a * (u * u * u) + b * (3. * u * u * t) + c * (3. * u * t * t) + d * (t * t * t)
        };
        const SUB: usize = 64;
        let mut arc = [0.; SUB + 1];
        for i in 1..=SUB {
            arc[i] = arc[i - 1]
                + curve(i as f32 / SUB as f32).distance(curve((i - 1) as f32 / SUB as f32));
        }
        let length = arc[SUB];
        if !length.is_finite() || length < 0.005 || a.distance(d) < 0.003 {
            return Err(invalid(format!("Collapsed path for {}", self.id)));
        }
        let mut rings = [Ring::default(); N];
        for (i, ring) in rings.iter_mut().enumerate() {
            let dist = length * i as f32 / (N - 1) as f32;
            let k = arc.partition_point(|v| *v < dist).clamp(1, SUB);
            let t = ((k - 1) as f32 + (dist - arc[k - 1]) / (arc[k] - arc[k - 1]).max(1e-9))
                / SUB as f32;
            ring.centre = if i == N - 1 { d } else { curve(t) };
        }
        let axis = |i: usize| {
            (rings[(i + 1).min(N - 1)].centre - rings[i.saturating_sub(1)].centre)
                .try_normalize()
                .ok_or_else(|| invalid(format!("Folded path for {}", self.id)))
        };
        let mut prev = axis(0)?;
        let mut width = if let Some(bind) = rest {
            let start = bind.rings[0];
            let old = start.u.cross(start.v).normalize();
            Quat::from_rotation_arc(old, prev) * start.u.normalize()
        } else {
            self.across
                .reject_from_normalized(prev)
                .try_normalize()
                .unwrap_or_else(|| prev.any_orthonormal_vector())
        };
        let mut areas = [0.; N];
        let mut volume = 0.;
        let mut peak_area = 0f32;
        let centres = rings;
        let [start, end] = self.tendons;
        let peak = self.peak - 0.045 * drive;
        for i in 0..N {
            let tangent = (centres[(i + 1).min(N - 1)].centre
                - centres[i.saturating_sub(1)].centre)
                .try_normalize()
                .ok_or_else(|| invalid(format!("Folded path for {}", self.id)))?;
            if tangent.dot(prev) < -0.35 {
                return Err(invalid(format!("Excessive bend in {}", self.id)));
            }
            width = (Quat::from_rotation_arc(prev, tangent) * width).normalize();
            prev = tangent;
            let t = i as f32 / (N - 1) as f32;
            let x = if t < peak {
                (peak - t) / peak
            } else {
                (t - peak) / (1. - peak)
            };
            let exponent = match self.form {
                Form::Fusiform => 0.87,
                Form::Convergent => 0.54,
                Form::Parallel => 0.33,
                Form::Pennate => 0.62,
            };
            let taper = (1. - x * x).max(0.).powf(exponent + drive * 0.36);
            let tendon = (t / start).min((1. - t) / end).clamp(0., 1.);
            let profile = 0.14 + 0.86 * taper * (0.25 + 0.75 * tendon);
            let wide = match self.form {
                Form::Convergent => 0.88 * (1. - t) + profile * 0.68,
                Form::Pennate => profile * (1.13 - 0.30 * t),
                _ => profile,
            };
            let depth = profile * (1. + drive * 0.17 * taper);
            rings[i].u = width * (self.radii[0] * wide);
            rings[i].v = tangent.cross(width) * (self.radii[1] * depth);
            let area = PI * rings[i].u.cross(rings[i].v).length();
            areas[i] = area;
            peak_area = peak_area.max(area);
            if i > 0 {
                volume +=
                    0.5 * (area + areas[i - 1]) * rings[i].centre.distance(rings[i - 1].centre);
            }
        }
        if !volume.is_finite() || volume < 1e-10 {
            return Err(invalid(format!("Invalid volume for {}", self.id)));
        }
        // Integrate the sectional areas, then scale both axes together. Full
        // compensation preserves this integral exactly at authored samples.
        if let Some(bind) = rest {
            let ratio = (bind.volume / volume).powf(edit.elasticity.unwrap_or(1.));
            if !(0.16..=6.25).contains(&ratio) {
                return Err(invalid(format!("Excessive strain for {}", self.id)));
            }
            for r in &mut rings {
                r.u *= ratio.sqrt();
                r.v *= ratio.sqrt();
            }
            volume *= ratio;
            peak_area *= ratio;
        }
        Ok(Shape {
            rings,
            length,
            volume,
            peak_area,
        })
    }
}
