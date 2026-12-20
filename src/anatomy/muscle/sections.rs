//! Arc-length sampling and volume compensation along the fibre path.
use super::*;
use std::f32::consts::PI;

pub(super) const INSCRIPTIONS: [f32; 3] = [0.495, 0.651, 0.813];
pub(super) const N: usize = 17;

#[derive(Clone, Copy, Default)]
pub(super) struct Ring {
    pub centre: Vec3,
    pub u: Vec3,
    pub v: Vec3,
}

#[derive(Clone)]
pub(super) struct Shape {
    pub rings: [Ring; N],
    path_length: f32,
    pub length: f32,
    pub belly: usize,
    pub volume: f32,
    pub peak_area: f32,
}

impl Bundle {
    // Concentrate the same ring budget at the ankle turn. Use the
    // same material coordinate for shape, contact and fibre colour.
    pub(super) fn station(&self, i: usize) -> f32 {
        let t = i as f32 / (N - 1) as f32;
        if !self.route.is_empty() {
            // Spend more stations around the small distal joints.
            t + 0.55 * t * (1. - t)
        } else if self.ankle_guide.is_some() {
            t + 0.68 * t * (1. - t)
        } else {
            t
        }
    }

    pub(super) fn resolved_edit(&self, settings: &Settings) -> Edit {
        let mut edit = settings.edits.get(&self.id).cloned().unwrap_or_default();
        if matches!(self.form, Form::Segmented) {
            // Offsets live in material coordinates, so the same mismatch
            // follows the contracting spans. Explicit side edits win.
            let s = self.side * settings.rectus_asymmetry.unwrap_or(0.6);
            let [a, b, c] = INSCRIPTIONS;
            edit.intersections
                .get_or_insert([a + 0.010 * s, b - 0.016 * s, c + 0.012 * s]);
            edit.bellies.get_or_insert([
                0.84 - 0.026 * s,
                1. + 0.064 * s,
                1. - 0.047 * s,
                0.88 + 0.031 * s,
            ]);
        }
        edit
    }

    pub(super) fn customize(&mut self, settings: &Settings, recipe: &Recipe) {
        let edit = settings.edits.get(&self.id).cloned().unwrap_or_default();
        // Hand size sets the tendon cross section. Muscle development acts
        // on the belly, while explicit per-tendon volume edits still apply.
        let mass = if self.route.is_empty() {
            settings.regional_volume(self.zone)
        } else {
            1.
        };
        let volume = mass * edit.volume.unwrap_or(1.);
        // The authored pectoral fan bows well forward of the ribs.
        // With little muscle, reduce that bow along with the thickness
        // so a thin sheet cannot remain suspended ahead of the chest.
        // Only move interior guides, preserving both joint attachments.
        let recess = if self.id.starts_with("pec_sternal_") {
            [0.030, 0.027]
        } else if self.id.starts_with("pec_costal_") {
            [0.026, 0.020]
        } else if self.id.starts_with("pec_clavicular_") {
            [0.024, 0.016]
        } else {
            [0., 0.]
        };
        if volume < 1. {
            for (guide, distance) in self.path[1..3].iter_mut().zip(recess) {
                guide.p.z += distance * (1. - volume);
            }
        }
        self.development = Settings::development(volume);
        let aspect = edit.aspect.unwrap_or(1.);
        let scale = recipe.scale_m;
        self.sheet = self.footprint(recipe);
        let gain = self.sheet.map_or_else(
            || [(volume * aspect).sqrt(), (volume / aspect).sqrt()],
            |sheet| sheet.growth(volume, aspect),
        );
        if self.id.starts_with("latissimus_") {
            // Only the free lateral edge spreads with hypertrophy.
            // Splitting the extension between centre and radius preserves
            // the medial edge and keeps both attachments in place.
            self.dorsal_reach =
                recipe.shoulder_ratio * 0.076 * (volume.sqrt() - 1.).clamp(-0.45, 1.45);
        }
        self.radii[0] *= gain[0];
        self.radii[1] *= gain[1];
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
        let [a, b, c, d] = self.path.map(|p| p.posed(&sample.xf));
        let arm = sample.xf[self.path[2].joint];
        let supported_tip = arm.transform_point3(self.path[3].p);
        let inward = arm.transform_vector3(Vec3::X) * (self.side * self.waist_bend);
        let ankle = self
            .ankle_guide
            .map(|pair| pair.map(|guide| guide.posed(&sample.xf)));
        // A clamped quadratic B-spline rounds each turn around a digital
        // pulley while preserving the exact origin and insertion.
        let mut route = Vec::new();
        if !self.route.is_empty() {
            route.extend([a, a]);
            route.extend(self.route.iter().map(|g| g.posed(&sample.xf)));
            route.extend([d, d]);
        }
        let lead = self.wrist.map(|run| arm.transform_vector3(run.lead));
        let curve = |t: f32| {
            if !route.is_empty() {
                let coord = t * (route.len() - 2) as f32;
                let i = (coord as usize).min(route.len() - 3);
                let t = coord - i as f32;
                let k = route[i + 1];
                let start = route[i].lerp(k, 0.5);
                let end = k.lerp(route[i + 2], 0.5);
                return start.lerp(k, t).lerp(k.lerp(end, t), t);
            }
            if let Some([guide, exit]) = ankle {
                // Join a cubic on the shin to a second cubic turning onto
                // the foot. Match derivatives in the original parameter,
                // then sample the entire route by arc length below.
                const JOIN: f32 = 0.8;
                let turn = c.lerp(guide, JOIN);
                if t >= JOIN {
                    let q = (t - JOIN) / (1. - JOIN);
                    let u = 1. - q;
                    return turn * (u * u * u)
                        + guide * (3. * u * u * q)
                        + exit * (3. * u * q * q)
                        + d * (q * q * q);
                }
                let q = t / JOIN;
                let u = 1. - q;
                return a * (u * u * u)
                    + b * (3. * u * u * q)
                    + c * (3. * u * q * q)
                    + turn * (q * q * q);
            }
            if let Some(pair) = self.interspace {
                // Thoracic joints currently move as a unit. Keep the two
                // authored offsets exact at their respective attachments.
                let xf = sample.xf[pair[0].joint];
                let at = |s| xf.transform_point3(ribs::interspace(pair, s));
                return at(t) + (a - at(0.)) * (1. - t).powi(3) + (d - at(1.)) * t.powi(3);
            }
            // Keep the supported proximal path in the upper-arm frame.
            // Only the free part follows the distal bone around the elbow.
            let tip = if self.flexor {
                supported_tip.lerp(d, smooth((t - 0.25) / 0.75))
            } else {
                d
            };
            let u = 1. - t;
            let centre =
                a * (u * u * u) + b * (3. * u * u * t) + c * (3. * u * t * t) + tip * (t * t * t);
            if let Some(lead) = lead {
                // Join the curved belly to the forearm tangent with zero
                // blend slope at each end. Preserve the posed attachment.
                return centre.lerp(d + lead * (1. - t), smooth((t - 0.29) / 0.63));
            }
            // The long slips cross the narrow waist, then turn outward
            // again over the ilium. Apply before arc sampling so contact,
            // tension and the cutaway share the same fibre lengths.
            // Normalized t²(1-t)⁵ peaks at 2/7 and leaves both
            // attachment positions and tangents unchanged.
            let sweep = (t * 3.5).powi(2) * (u * 1.4).powi(5);
            centre - inward * sweep
        };
        const SUB: usize = 64;
        let mut arc = [0.; SUB + 1];
        for i in 1..=SUB {
            arc[i] = arc[i - 1]
                + curve(i as f32 / SUB as f32).distance(curve((i - 1) as f32 / SUB as f32));
        }
        let path_length = arc[SUB];
        if !path_length.is_finite() || path_length < 0.005 || a.distance(d) < 0.003 {
            return Err(invalid(format!("Collapsed path for {}", self.id)));
        }
        let [start, end] = self.tendons;
        // Material coordinates travel with the tissue. Put the length change
        // in the belly, preserving absolute tendon runs until severe strain.
        let supported = if self.flexor { start.max(0.25) } else { start };
        let span = 1. - end - supported;
        let reference = rest.map_or(path_length, |shape| shape.path_length);
        // smoothstep's maximum derivative is 1.5. This cap keeps the
        // material-to-distance map strictly increasing even at large bends.
        // Guided tendons glide through their stations, keeping the calibre
        // of each cross section fixed even when the visible run changes.
        let base = if route.is_empty() {
            reference.min(path_length / (1. - 0.5 * span))
        } else {
            path_length
        };
        let drive = if rest.is_some() {
            let strain = (reference - path_length) / reference;
            (strain * 6. * self.response + edit.contraction.unwrap_or(0.)).clamp(-1., 1.)
        } else {
            0.
        };
        let mut rings = [Ring::default(); N];
        let mut free = [0.; N];
        let peak = self.peak;
        let profile = self.leg_profile();
        let mut rates = edit.taper.unwrap_or([1.; 2]);
        if self.id.starts_with("vastus_lateralis_") {
            // Gather the distal fullness towards the peak under tension.
            // The remap fixes both endpoints. The volume solve below
            // redistributes the displaced area over the free belly.
            rates[1] *= 1. + (0.12 + 0.38 * self.development) * drive.max(0.);
        }
        let segmented = matches!(self.form, Form::Segmented);
        let [lo, mid, hi] = edit.intersections.unwrap_or(INSCRIPTIONS);
        let borders = [0., lo, mid, hi, 1.];
        let bellies = edit.bellies.unwrap_or([0.84, 1., 1., 0.88]);
        for (i, ring) in rings.iter_mut().enumerate() {
            // Reserve a full four intervals per belly. Moving a tendon also
            // moves the adjoining masses in the same material coordinate.
            let s = if segmented {
                let k = (i / 4).min(3);
                // Keep the tendinous margin of the long infraumbilical
                // span narrow instead of stretching it with the belly.
                let shoulder = if k == 0 { 0.88 } else { 0.78 };
                let u = [0., 0.22, 0.5, shoulder, 1.][i - k * 4];
                borders[k] + u * (borders[k + 1] - borders[k])
            } else {
                self.station(i)
            };
            let q = ((s - supported) / span).clamp(0., 1.);
            let dist = base * s + (path_length - base) * smooth(q);
            let k = arc.partition_point(|v| *v < dist).clamp(1, SUB);
            let t = ((k - 1) as f32 + (dist - arc[k - 1]) / (arc[k] - arc[k - 1]).max(1e-9))
                / SUB as f32;
            // The belly takes up volume over a broad region. Its width
            // distribution is independent of the centreline curvature.
            free[i] = smooth(q / 0.34) * smooth((1. - q) / 0.34);
            ring.centre = if i == N - 1 { d } else { curve(t) };
            if self.flexor {
                // A smooth bow in posed arc distance avoids a sharp corner
                // where compressed material stations crowd together.
                let u = (dist / path_length).clamp(0., 1.);
                let bow = (4. * u * (1. - u)).powi(3);
                if i > 0 && i < N - 1 {
                    ring.centre +=
                        arm.transform_vector3(Vec3::NEG_Z) * (0.005 * drive.max(0.) * bow);
                }
            }
        }
        let axis = |i: usize| {
            (rings[(i + 1).min(N - 1)].centre - rings[i.saturating_sub(1)].centre)
                .try_normalize()
                .ok_or_else(|| invalid(format!("Folded path for {}", self.id)))
        };
        let mut prev = axis(0)?;
        let mut width = if let Some(bind) = rest {
            let start = bind.rings[0];
            let origin = sample.xf[self.path[0].joint];
            let old = origin.transform_vector3(start.u.cross(start.v)).normalize();
            Quat::from_rotation_arc(old, prev) * origin.transform_vector3(start.u).normalize()
        } else {
            self.across
                .reject_from_normalized(prev)
                .try_normalize()
                .unwrap_or_else(|| prev.any_orthonormal_vector())
        };
        let mut areas = [0.; N];
        let mut volume = 0.;
        let mut adjustable = 0.;
        let centres = rings;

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
            let t = self.station(i);
            let x = if t < peak {
                (peak - t) / peak
            } else {
                (t - peak) / (1. - peak)
            };
            let exponent = match self.form {
                Form::Fusiform => 0.87,
                Form::Convergent => 0.54,
                Form::Parallel | Form::Segmented => 0.33,
                Form::Tendon => 0.19,
                Form::Pennate => 0.62,
            };
            let taper = (1. - x * x).max(0.).powf(exponent);
            let tendon = (t / start).min((1. - t) / end).clamp(0., 1.);
            let spindle = 0.14 + 0.86 * taper * (0.25 + 0.75 * tendon);
            let wide = match self.form {
                Form::Convergent => 0.88 * (1. - t) + spindle * 0.68,
                Form::Pennate => spindle * (1.13 - 0.30 * t),
                _ => spindle,
            };
            let mut wide = self.sheet.map_or(wide, |sheet| sheet.width(t));
            let mut depth = spindle;
            if let Some(shape) = &profile {
                [wide, depth] = shape.radii(t, peak, rates);
                // At modest mass, spread the free belly across its neighbours.
                // Reciprocal scaling keeps the section area and tendon ends.
                if matches!(self.zone, "thigh" | "leg") && !matches!(self.form, Form::Tendon) {
                    let spread = 1. + 0.13 * (1. - self.development) * free[i];
                    wide *= spread;
                    depth /= spread;
                }
            }
            depth *= 1. + drive * 0.20 * free[i] * taper;
            if self.flexor {
                // Narrow the contractile end before the radial/ulnar
                // attachment. Keep material stations and both anchors fixed.
                let junction = 1. - end;
                let blend = smooth((t - (junction - 0.12)) / (0.12 + end.min(0.12)));
                let tendon = 0.14 + 0.08 * (1. - t);
                wide += (tendon - wide) * blend;
                depth += (tendon - depth) * blend;
                free[i] *= 1. - blend;
            }
            if let Some(run) = self.wrist {
                let mix = WristRun::blend(t, end);
                wide += (run.calibre[0] / self.radii[0] - wide) * mix;
                depth += (run.calibre[1] / self.radii[1] - depth) * mix;
                free[i] *= 1. - mix;
            }
            if !route.is_empty() {
                wide = 0.76 + 0.24 * taper;
                depth = wide;
                if self.id.starts_with("palmaris_longus_insertion_") {
                    // A fine tendon opens into a flat aponeurotic fan.
                    let fan = smooth((t - 0.12) / 0.82);
                    wide = (1. + 5.4 * fan) * (1. - 0.23 * smooth((t - 0.85) / 0.15));
                    depth = 0.76 - 0.42 * fan;
                }
            }
            if segmented {
                let k = (i / 4).min(3);
                let station = i - 4 * k;
                // Retain a posterior bridge across each tendon. Tilt the
                // upper borders down towards the ribs on the lateral edge.
                let junction = i != 0 && i != N - 1 && station == 0;
                wide *= [0.69, 0.89, 1., 0.89, 0.69][station];
                let crest = [0.25, 0.67, 1., 0.67, 0.25][station];
                depth *= if junction { crest } else { crest * bellies[k] };
                if junction {
                    rings[i].centre -= tangent.cross(width) * self.side * self.radii[1] * 0.26;
                }
            }
            let tilt = if segmented {
                -0.43 * smooth((t - 0.26) / 0.64)
            } else {
                0.
            };
            rings[i].u = (width + tangent * tilt) * (self.radii[0] * wide);
            rings[i].v = tangent.cross(width) * (self.radii[1] * depth);
            if self.dorsal_reach != 0. {
                let fan = smooth((t - 0.30) / 0.33) * smooth((1. - t) / 0.28);
                let extension = width * (self.dorsal_reach * fan * 0.5);
                rings[i].u += extension;
                rings[i].centre += extension;
            }
            if self.id.starts_with("latissimus_") {
                // Turn the free edge around the rib cage instead of leaving
                // a flat blade suspended behind the flank. Keep both ends
                // fixed and rotate the entire section to preserve its area.
                let wrap = smooth(t / 0.36) * smooth((1. - t) / 0.32);
                let turn = Quat::from_axis_angle(tangent, self.side * 0.45 * wrap);
                let ring = &mut rings[i];
                let u = turn * ring.u;
                ring.centre += (u - ring.u) * 0.42;
                ring.u = u;
                ring.v = turn * ring.v;
            }
            self.medial_fit(&mut rings[i]);
            let area = PI * rings[i].u.cross(rings[i].v).length();
            areas[i] = area;
            if i > 0 {
                let ds = rings[i].centre.distance(rings[i - 1].centre);
                volume += 0.5 * (area + areas[i - 1]) * ds;
                adjustable += 0.5 * (area * free[i] + areas[i - 1] * free[i - 1]) * ds;
            }
        }
        if !volume.is_finite() || volume < 1e-10 || adjustable <= 0. {
            return Err(invalid(format!("Invalid volume for {}", self.id)));
        }
        // Area changes have zero weight on the tendon runs. Solve the
        // trapezoidal integral for the free sections, then measure the mesh
        // stations again. Never permit a section to collapse or invert.
        if let Some(bind) = rest.filter(|_| route.is_empty()) {
            let target = volume * (bind.volume / volume).powf(edit.elasticity.unwrap_or(1.));
            let correction = (target - volume) / adjustable;
            if !(-0.94..=5.25).contains(&correction) {
                return Err(invalid(format!("Excessive strain for {}", self.id)));
            }
            for (ring, weight) in rings.iter_mut().zip(free) {
                let factor = (1. + correction * weight).sqrt();
                ring.u *= factor;
                ring.v *= factor;
                self.medial_fit(ring);
            }
        }
        let mut result = Shape {
            rings,
            path_length,
            length: 0.,
            volume: 0.,
            peak_area: 0.,
            belly: 0,
        };
        result.measure();
        Ok(result)
    }
}

impl Shape {
    pub(super) fn measure(&mut self) {
        self.length = 0.;
        self.volume = 0.;
        self.peak_area = 0.;
        let mut previous = 0.;
        for (i, ring) in self.rings.iter().enumerate() {
            let area = PI * ring.u.cross(ring.v).length();
            if area > self.peak_area {
                self.peak_area = area;
                self.belly = i;
            }
            if i > 0 {
                let ds = ring.centre.distance(self.rings[i - 1].centre);
                self.length += ds;
                self.volume += 0.5 * (area + previous) * ds;
            }
            previous = area;
        }
    }
}

pub(super) fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
