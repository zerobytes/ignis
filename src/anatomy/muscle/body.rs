//! Paired humanoid compartments in normalized bind space. Each control is
//! carried by its own joint, including intermediate points on curved paths.
use super::*;
use Form::*;

struct Atlas<'a> {
    out: &'a mut Vec<Bundle>,
    suffix: &'static str,
    side: f32,
    zone: &'static str,
}

impl Atlas<'_> {
    #[allow(clippy::too_many_arguments)]
    fn slip(
        &mut self,
        id: &str,
        form: Form,
        path: [Anchor; 4],
        across: Vec3,
        radii: [f32; 2],
        peak: f32,
        tendons: [f32; 2],
    ) {
        self.add(id, form, path, across, radii, peak, tendons);
        self.out.last_mut().unwrap().auxiliary = true;
    }
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        id: &str,
        form: Form,
        path: [Anchor; 4],
        across: Vec3,
        radii: [f32; 2],
        peak: f32,
        tendons: [f32; 2],
    ) {
        self.out.push(Bundle {
            id: format!("{id}_{}", self.suffix),
            zone: self.zone,
            form,
            path,
            across,
            auxiliary: false,
            sheet: None,
            interspace: None,
            waist_bend: 0.,
            dorsal_reach: 0.,
            radii,
            peak,
            tendons,
            response: if matches!(form, Tendon) { 0. } else { 0.65 },
            flexor: false,
            side: self.side,
        });
    }
}

fn anchor(joint: Joint, p: Vec3) -> Anchor {
    Anchor { joint, p }
}

impl Body {
    pub(super) fn pose_body(&self, pose: Pose, side: Side, rotations: &mut Vec<(Joint, Quat)>) {
        let mut bend =
            |j, degrees: f32| rotations.push((j, Quat::from_rotation_x(degrees.to_radians())));
        for i in 1..=5 {
            bend(self.landmark(&format!("spine_{i:02}")), -pose.spine / 5.);
        }
        for i in 18..=24 {
            bend(self.landmark(&format!("spine_{i}")), -pose.nod / 7.);
        }
        bend(self.landmark("mandible"), -pose.jaw);
        for (leg, arm) in self.supports.iter().zip(&self.arms) {
            if !side.includes(arm.side) {
                continue;
            }
            bend(leg.upper, pose.hip);
            bend(leg.lower, -pose.knee);
            bend(leg.end, pose.ankle);
            let suffix = if arm.side > 0. { "left" } else { "right" };
            for i in 1..=5 {
                let hand = self.landmark(&format!("fore_{suffix}_digit_{i}_1"));
                let foot = self.landmark(&format!("hind_{suffix}_digit_{i}_1"));
                bend(foot + 1, pose.toes);
                bend(hand + 1, pose.grip * if i == 1 { 0.45 } else { 1. });
                bend(hand + 2, pose.grip * 0.82);
                if i != 1 {
                    bend(hand + 3, pose.grip * 0.42);
                }
            }
        }
    }

    pub(super) fn landmark(&self, name: &str) -> Joint {
        self.pivots
            .iter()
            .position(|j| j.name == name)
            .expect("humanoid landmark")
    }

    pub(super) fn extend_atlas(&self, all: &mut Vec<Bundle>, settings: &Settings, recipe: &Recipe) {
        let side = settings.side;
        for (leg, arm) in self.supports.iter().zip(&self.arms) {
            let s = arm.side;
            if !side.includes(s) {
                continue;
            }
            let mut atlas = Atlas {
                out: all,
                suffix: if s > 0. { "left" } else { "right" },
                side: s,
                zone: "abdomen",
            };
            self.core(&mut atlas, leg, arm, settings, recipe);
            self.intercostals(&mut atlas);
            self.limb_slips(&mut atlas, arm, leg);
            self.leg(&mut atlas, leg);
            self.hand(&mut atlas, arm, recipe.hand_scale);
            self.face(&mut atlas, recipe);
        }
    }

    fn intercostals(&self, a: &mut Atlas) {
        a.zone = "intercostal";
        for (i, pair) in self.ribs[usize::from(a.side < 0.)].windows(2).enumerate() {
            let space = [pair[0], pair[1]];
            let path = [0., 1. / 3., 2. / 3., 1.]
                .map(|t| anchor(pair[0].joint, ribs::interspace(space, t)));
            a.add(
                &format!("intercostal_{:02}", i + 1),
                Parallel,
                path,
                Vec3::Y,
                [0.0069, 0.0024],
                0.50,
                [0.045, 0.045],
            );
            a.out.last_mut().unwrap().interspace = Some(space);
        }
    }

    fn core(&self, a: &mut Atlas, leg: &Support, arm: &Arm, settings: &Settings, recipe: &Recipe) {
        let x = Vec3::X * a.side;
        let y = Vec3::Y;
        let z = Vec3::Z;
        let sac = self.pivots[leg.upper].parent.unwrap();
        let hip = self.at(leg.upper);
        let half = hip.x.abs();
        let rib = self.at(arm.upper).x.abs();
        let wide = settings.wall_span(half, rib);

        let iliac = half * recipe.iliac_flare;
        // As the crest extends past the wall, fan out the hip attachments
        // but keep the anterior edge of the iliac slip under the lower
        // external oblique. Otherwise the two paths diverge over the crest.
        let flare = ((iliac / wide - 0.84) / 0.20).clamp(0., 1.);
        // A narrow waist already bends the path inward. Limit the
        // additional sweep to keep the deep layers below the surface.
        let taper = settings.flank_taper.unwrap_or(0.8) * (1. - 0.72 * flare);
        let cage = &self.ribs[usize::from(a.side < 0.)];
        let lumbar = self.landmark("spine_03");
        let low = self.landmark("spine_06");
        let high = self.landmark("spine_10");
        let p = |j, w, h, d| anchor(j, x * w + y * h + z * d);
        let h = hip.y;
        let mid = h + (0.69 - h) * 0.45;
        let t = [0.075, 0.08];
        let rectus = wide * 0.34;
        let insertion = rib * 0.23;
        a.add(
            "rectus_abdominis",
            Segmented,
            [
                p(sac, 0.010, h - 0.018, -0.050),
                p(lumbar, rectus, mid - 0.024, -0.085),
                p(low, rectus, 0.665, -0.087),
                p(high, insertion, 0.710, -0.077),
            ],
            x,
            [0.023, 0.009],
            0.64,
            [0.051, 0.048],
        );
        // The sheath runs beneath both sides of each inscription and
        // reaches the linea alba. Keep the anterior bellies free to shorten.
        a.slip(
            "rectus_sheath",
            Tendon,
            [
                p(sac, 0.012, h - 0.025, -0.045),
                p(lumbar, rectus, mid - 0.02, -0.084),
                p(low, rectus, 0.666, -0.084),
                p(high, insertion, 0.712, -0.074),
            ],
            x,
            [rectus * 1.08, 0.0018],
            0.57,
            [0.12, 0.12],
        );
        a.add(
            "transversus_abdominis",
            Parallel,
            [
                p(lumbar, wide * 0.84, mid + 0.005, 0.027),
                p(low, wide * (1.21 - 0.21 * taper), 0.658, -0.039),
                p(lumbar, wide * 0.74, mid + 0.025, -0.060),
                p(lumbar, 0.014, mid, -0.049),
            ],
            y,
            [0.049, 0.006],
            0.56,
            [0.025, 0.06],
        );
        // The aponeurosis fans up from the pubis into the lateral
        // margin of the sheath. Its medial edge sits behind the rectus.
        let wall = |t: f32| h + (0.695 - h) * t;
        a.slip(
            "oblique_aponeurosis",
            Tendon,
            [
                p(sac, 0.016, h - 0.026, -0.045),
                p(
                    sac,
                    iliac * (1.12 - 0.14 * flare),
                    h + 0.021,
                    -0.060 + 0.006 * flare,
                ),
                p(lumbar, rectus * 1.92, wall(0.68), -0.072),
                p(high, insertion * 1.98, 0.709, -0.071),
            ],
            x + z * 0.35,
            [0.30 * wide, 0.0022],
            0.48,
            [0.12, 0.12],
        );

        // Follow individual ribs around the costal arch. The superior
        // slips travel a short distance from the anterior rib surface.
        // More lateral origins feed the longer fibres towards the ilium.
        // Each row specifies rib, rib station, height on the wall, width
        // and depth. Paths use the same rest landmarks as the rib cage.
        for (id, n, station, level, breadth, depth) in [
            ("oblique_external_upper", 6, 0.744, 0.93, 0.010, 0.0042),
            ("oblique_costal_07", 7, 0.711, 0.82, 0.012, 0.0048),
            ("oblique_external_middle", 8, 0.671, 0.69, 0.015, 0.0056),
            ("oblique_costal_09", 9, 0.615, 0.48, 0.018, 0.0062),
            (
                "oblique_external_lower",
                10,
                0.54,
                0.235 + 0.055 * flare,
                0.023 + 0.002 * flare,
                0.0082,
            ),
            (
                "oblique_iliac",
                11,
                0.48,
                0.265 - 0.035 * flare,
                0.019 + 0.004 * flare,
                0.0060,
            ),
        ] {
            let origin = cage[n - 1];
            let start = origin.at(station) + x * 0.003 - z * 0.004;
            let lower = (n - 6) as f32 / 5.;
            // Turn the thin tips into the aponeurosis, below its
            // anterior face. The iliac portion wraps farther around the
            // hip and sits behind the broad lower external fibres.
            let (edge, front, peak, tendon) = match n {
                11 => (
                    iliac * (1.05 - 0.32 * flare),
                    0.035 + 0.009 * flare,
                    0.66 - 0.10 * flare,
                    0.14,
                ),
                10 => (rectus * 1.41, 0.056, 0.70, 0.16),
                _ => (
                    rectus * 1.5,
                    0.071 - 0.011 * lower.powi(2),
                    0.50 + 0.16 * lower,
                    0.09,
                ),
            };
            let end = wall(level);
            // The long paths cross the waist before flaring out over the
            // iliac crest. Use the waist for the upper control and let
            // the lower control follow the actual spread of the pelvis.
            let (side, flank) = match n {
                11 => (wide * 1.08, iliac * (1.16 - 0.08 * flare) + wide * 0.40),
                10 => (wide * 1.03, iliac * (0.72 + 0.10 * flare) + wide * 0.50),
                9 => (start.x.abs() * 0.54 + wide * 0.51, wide * 0.89),
                _ => (start.x.abs() + wide * 0.015, wide * (0.80 + 0.24 * lower)),
            };
            a.add(
                id,
                Pennate,
                [
                    anchor(origin.joint, start),
                    p(
                        low,
                        side,
                        start.y - 0.010 - 0.015 * lower,
                        -0.073 + 0.044 * lower.powi(2),
                    ),
                    p(
                        lumbar,
                        flank,
                        end + 0.009 + 0.022 * lower,
                        -0.082 + 0.017 * lower.powi(2),
                    ),
                    p(if n >= 10 { sac } else { lumbar }, edge, end, -front),
                ],
                y - x * 0.65 - z * 0.4,
                [breadth, depth],
                peak,
                [0.045, tendon],
            );
            let slip = a.out.last_mut().unwrap();
            // Keep full section density on the silhouette over the crest.
            slip.auxiliary = matches!(n, 7 | 9);
            slip.waist_bend = wide
                * taper
                * match n {
                    11 => 0.205,
                    10 => 0.225,
                    9 => 0.11,
                    _ => 0.,
                };
        }
        a.slip(
            "oblique_internal",
            Convergent,
            [
                p(sac, iliac * 1.28, h + 0.038, 0.012),
                p(lumbar, wide * (1.04 - 0.12 * taper), mid, -0.021),
                p(low, wide * (0.73 - 0.11 * taper), 0.636, -0.047),
                p(high, rectus * 1.6, 0.697, -0.056),
            ],
            y + x * 0.5,
            [0.034, 0.007],
            0.45,
            t,
        );
        a.slip(
            "inguinal_band",
            Tendon,
            [
                p(sac, iliac * (1.38 - 0.1 * flare), h + 0.050, -0.030),
                p(sac, half * 1.15, h + 0.018, -0.053),
                p(sac, half * 0.6, h - 0.015, -0.058),
                p(sac, 0.009, h - 0.033, -0.041),
            ],
            y,
            [0.005, 0.002],
            0.46,
            t,
        );
        a.zone = "lumbar";
        a.slip(
            "thoracolumbar_fascia",
            Tendon,
            [
                p(sac, 0.014, h + 0.009, 0.061),
                p(lumbar, half * 0.27, mid - 0.018, 0.079),
                p(low, 0.015, 0.655, 0.084),
                p(high, 0.006, 0.717, 0.080),
            ],
            x,
            [half * 0.54, 0.003],
            0.39,
            [0.16, 0.30],
        );
        for (id, u) in [("longissimus", 0.), ("iliocostalis", 1.)] {
            a.add(
                id,
                Parallel,
                [
                    p(sac, 0.014 + 0.021 * u, h, 0.048),
                    p(lumbar, half * (0.30 + 0.43 * u), mid, 0.058 - 0.010 * u),
                    p(low, rib * (0.20 + 0.27 * u), 0.674, 0.064 - 0.009 * u),
                    p(high, 0.013 + 0.045 * u, 0.768 - 0.047 * u, 0.059),
                ],
                x,
                [0.013 - 0.002 * u, 0.012 - 0.003 * u],
                0.43,
                [0.14, 0.09],
            );
        }
        a.add(
            "quadratus_lumborum",
            Pennate,
            [
                p(sac, half * 1.2, h + 0.042, 0.026),
                p(lumbar, wide * (0.79 - 0.14 * taper), mid, 0.032),
                p(low, rib * (0.66 - 0.15 * taper), 0.647, 0.041),
                p(high, rib * 0.62, 0.683, 0.027),
            ],
            x,
            [0.017, 0.010],
            0.5,
            t,
        );
        a.zone = "pelvis";
        let thigh =
            |u, dx, dz| anchor(leg.upper, hip.lerp(self.at(leg.lower), u) + x * dx + z * dz);
        a.add(
            "psoas_major",
            Fusiform,
            [
                p(low, 0.014, 0.658, 0.006),
                p(lumbar, 0.023, mid, -0.018),
                p(sac, half * 0.88, h + 0.008, -0.039),
                thigh(0.14, 0., -0.008),
            ],
            x,
            [0.013, 0.014],
            0.56,
            [0.08, 0.16],
        );
        a.add(
            "iliacus",
            Convergent,
            [
                p(sac, half * 1.17, h + 0.055, 0.002),
                p(sac, half * 1.24, h + 0.037, -0.021),
                p(sac, half * 1.07, h, -0.032),
                thigh(0.15, 0.003, -0.008),
            ],
            x,
            [0.020, 0.011],
            0.36,
            t,
        );
        a.add(
            "gluteus_medius",
            Convergent,
            [
                p(
                    sac,
                    iliac * (1.10 + 0.32 * flare),
                    h + 0.056 + 0.006 * flare,
                    0.033 - 0.039 * flare,
                ),
                p(
                    sac,
                    iliac * (1.38 + 0.18 * flare),
                    h + 0.046 + 0.010 * flare,
                    0.032 - 0.029 * flare,
                ),
                thigh(0.01, 0.031, 0.015),
                thigh(0.14, 0.022, 0.001),
            ],
            z,
            [0.026, 0.016],
            0.41,
            t,
        );
        // Three independently driven fascicles run into the same mass.
        // The broad middle crosses the posterior hip; the flanking
        // portions lie deeper and rotate towards the lateral femur.
        for (id, u, reach, radii) in [
            ("gluteus_maximus_superior", 0., 0.066, [0.021, 0.013]),
            ("gluteus_maximus_middle", 0.5, 0.083, [0.033, 0.020]),
            ("gluteus_maximus_inferior", 1., 0.073, [0.019, 0.014]),
        ] {
            a.add(
                id,
                Pennate,
                [
                    p(sac, half * 0.19, h + 0.048 - 0.066 * u, 0.051),
                    p(sac, half * (0.72 - 0.36 * u), h + 0.042 - 0.075 * u, reach),
                    thigh(0.028 + 0.17 * u, half * (0.72 - 0.43 * u), reach - 0.008),
                    thigh(0.13 + 0.17 * u, 0.025 - 0.013 * u, 0.010),
                ],
                x + y,
                radii,
                0.52,
                [0.05, 0.14],
            );
        }
    }
}

impl Body {
    fn limb_slips(&self, a: &mut Atlas, arm: &Arm, leg: &Support) {
        let x = Vec3::X * a.side;
        let z = Vec3::Z;
        let e = self.at(arm.lower);
        let w = self.at(arm.wrist);
        let elbow = |dx, dz| anchor(arm.upper, e + x * dx + z * dz);
        let fore = |u, dx, dz| anchor(arm.lower, e.lerp(w, u) + x * dx + z * dz);
        let hand = |dx, dz| anchor(arm.wrist, w + x * dx + z * dz);
        a.zone = "arm";
        let posterior =
            |t, dx, dz| anchor(arm.upper, self.at(arm.upper).lerp(e, t) + x * dx + z * dz);
        a.slip(
            "triceps_aponeurosis",
            Tendon,
            [
                posterior(0.55, -0.005, 0.039),
                posterior(0.73, -0.003, 0.043),
                posterior(0.88, 0., 0.024),
                elbow(0., 0.017),
            ],
            x,
            [0.010, 0.0023],
            0.41,
            [0.10, 0.14],
        );
        a.zone = "forearm";
        a.slip(
            "palmaris_longus",
            Fusiform,
            [
                elbow(-0.015, -0.008),
                fore(0.18, -0.018, -0.032),
                fore(0.5, -0.006, -0.029),
                hand(-0.002, -0.014),
            ],
            x,
            [0.004, 0.0038],
            0.30,
            [0.06, 0.32],
        );
        a.slip(
            "extensor_pollicis",
            Pennate,
            [
                fore(0.3, -0.008, 0.016),
                fore(0.49, 0.002, 0.031),
                fore(0.73, 0.019, 0.019),
                hand(0.014, 0.008),
            ],
            x,
            [0.005, 0.004],
            0.45,
            [0.10, 0.32],
        );
        a.slip(
            "flexor_pollicis",
            Pennate,
            [
                fore(0.23, 0.012, -0.012),
                fore(0.42, 0.022, -0.017),
                fore(0.69, 0.014, -0.019),
                hand(0.008, -0.012),
            ],
            x,
            [0.006, 0.005],
            0.42,
            [0.10, 0.29],
        );
        let knee = self.at(leg.lower);
        let ankle = self.at(leg.end);
        let shin = |u, dx, dz| anchor(leg.lower, knee.lerp(ankle, u) + x * dx + z * dz);
        let thigh = |u, dx, dz| {
            anchor(
                leg.upper,
                self.at(leg.upper).lerp(knee, u) + x * dx + z * dz,
            )
        };
        a.zone = "thigh";
        a.slip(
            "patellar_ligament",
            Tendon,
            [
                thigh(0.963, 0., -0.022),
                shin(0., 0., -0.026),
                shin(0.036, 0., -0.024),
                shin(0.105, 0., -0.014),
            ],
            x,
            [0.011, 0.003],
            0.41,
            [0.14, 0.14],
        );
        a.slip(
            "biceps_femoris_short",
            Pennate,
            [
                thigh(0.43, 0.012, 0.008),
                thigh(0.61, 0.031, 0.017),
                thigh(0.77, 0.027, 0.021),
                shin(0.062, 0.016, 0.010),
            ],
            x,
            [0.011, 0.009],
            0.5,
            [0.10, 0.19],
        );
        a.zone = "leg";
        a.slip(
            "fibularis_brevis",
            Pennate,
            [
                shin(0.36, 0.017, 0.001),
                shin(0.56, 0.025, 0.007),
                shin(0.85, 0.016, 0.012),
                anchor(leg.end, ankle + x * 0.018 - z * 0.026 - Vec3::Y * 0.025),
            ],
            z,
            [0.007, 0.005],
            0.39,
            [0.08, 0.27],
        );
        a.slip(
            "extensor_hallucis",
            Fusiform,
            [
                shin(0.28, 0.014, -0.008),
                shin(0.53, 0.013, -0.026),
                shin(0.87, 0.006, -0.018),
                anchor(leg.end, ankle - x * 0.010 - z * 0.065 - Vec3::Y * 0.027),
            ],
            x,
            [0.0048, 0.005],
            0.35,
            [0.09, 0.32],
        );
    }

    fn leg(&self, a: &mut Atlas, leg: &Support) {
        a.zone = "thigh";
        let (f, k, h) = (leg.upper, leg.lower, leg.end);
        let hip = self.at(f);
        let knee = self.at(k);
        let ankle = self.at(h);
        let sac = self.pivots[f].parent.unwrap();
        let x = Vec3::X * a.side;
        let y = Vec3::Y;
        let z = Vec3::Z;
        let pelvis = |dx, dy, dz| anchor(sac, hip + x * dx + y * dy + z * dz);
        let thigh = |u, dx, dz| anchor(f, hip.lerp(knee, u) + x * dx + z * dz);
        let shin = |u, dx, dz| anchor(k, knee.lerp(ankle, u) + x * dx + z * dz);
        let foot = |dx, dy, dz| anchor(h, ankle + x * dx + y * dy + z * dz);
        let t = [0.09, 0.15];
        a.add(
            "rectus_femoris",
            Fusiform,
            [
                pelvis(0.021, 0.037, -0.023),
                thigh(0.29, 0.014, -0.049),
                thigh(0.71, 0.003, -0.050),
                shin(0.055, 0., -0.019),
            ],
            x,
            [0.020, 0.016],
            0.46,
            t,
        );
        a.add(
            "vastus_intermedius",
            Pennate,
            [
                thigh(0.17, 0.014, -0.012),
                thigh(0.42, 0.015, -0.036),
                thigh(0.69, 0.009, -0.034),
                shin(0.048, 0., -0.019),
            ],
            x,
            [0.024, 0.013],
            0.49,
            t,
        );
        for (id, d, peak) in [
            ("vastus_lateralis", 1., 0.43),
            ("vastus_medialis", -1., 0.745),
        ] {
            a.add(
                id,
                Pennate,
                [
                    thigh(0.09, 0.016 + d * 0.008, -0.007),
                    thigh(0.30, 0.013 + d * 0.038, -0.031),
                    thigh(0.8, d * 0.030, if d < 0. { -0.042 } else { -0.031 }),
                    shin(0.049, d * 0.006, -0.018),
                ],
                z,
                [0.018, 0.013],
                peak,
                [0.075, 0.12],
            );
        }
        a.add(
            "tensor_fasciae_latae",
            Fusiform,
            [
                pelvis(0.018, 0.048, -0.014),
                thigh(0.12, 0.048, -0.017),
                thigh(0.24, 0.042, -0.008),
                thigh(0.49, 0.036, 0.006),
            ],
            z,
            [0.013, 0.012],
            0.39,
            [0.07, 0.26],
        );
        a.add(
            "iliotibial_band",
            Tendon,
            [
                pelvis(0.026, 0.042, 0.002),
                thigh(0.24, 0.058, 0.004),
                thigh(0.74, 0.032, 0.006),
                shin(0.083, 0.016, 0.),
            ],
            z,
            [0.014, 0.003],
            0.39,
            [0.29, 0.31],
        );
        a.add(
            "sartorius",
            Parallel,
            [
                pelvis(0.024, 0.045, -0.016),
                thigh(0.19, 0.014, -0.086),
                thigh(0.66, -0.048, -0.077),
                shin(0.1, -0.012, -0.006),
            ],
            x,
            [0.008, 0.004],
            0.41,
            t,
        );
        for (id, u) in [("adductor_longus", 0.), ("adductor_magnus", 1.)] {
            a.add(
                id,
                Convergent,
                [
                    pelvis(-hip.x.abs() * 0.70, -0.024, -0.035 + u * 0.045),
                    thigh(0.25, -0.052, -0.019 + 0.052 * u),
                    thigh(0.43 + u * 0.22, -0.019, 0.003 + u * 0.016),
                    thigh(0.54 + u * 0.37, -0.008, 0.004),
                ],
                z,
                [0.019, 0.016],
                0.42,
                t,
            );
        }
        a.add(
            "gracilis",
            Parallel,
            [
                pelvis(-hip.x.abs() * 0.76, -0.03, -0.023),
                thigh(0.37, -0.044, -0.005),
                thigh(0.74, -0.032, 0.017),
                shin(0.074, -0.012, -0.003),
            ],
            z,
            [0.011, 0.007],
            0.41,
            [0.07, 0.23],
        );
        for (id, d, depth) in [
            ("biceps_femoris", 1.0f32, 0.051),
            ("semitendinosus", -0.2, 0.063),
            ("semimembranosus", -1., 0.046),
        ] {
            a.add(
                id,
                Fusiform,
                [
                    pelvis(-0.013, -0.023, 0.021),
                    thigh(0.29, d * 0.035 + 0.006, depth),
                    thigh(0.72, d * 0.028, depth * 0.77),
                    shin(0.066, d.signum() * 0.014, 0.008),
                ],
                x,
                [0.014, 0.016],
                0.41,
                [0.09, 0.22],
            );
        }
        a.zone = "leg";
        a.add(
            "popliteus",
            Pennate,
            [
                thigh(0.97, 0.012, 0.007),
                shin(0.018, 0.016, 0.022),
                shin(0.12, -0.011, 0.016),
                shin(0.18, -0.011, 0.006),
            ],
            y,
            [0.010, 0.006],
            0.53,
            t,
        );
        for (id, d, peak) in [
            ("gastrocnemius_medial", -1., 0.42),
            ("gastrocnemius_lateral", 1., 0.35),
        ] {
            a.add(
                id,
                Pennate,
                [
                    thigh(0.95, d * 0.011, 0.012),
                    shin(0.19, d * 0.021, 0.059),
                    shin(0.44, d * 0.018, 0.046),
                    shin(if d < 0. { 0.69 } else { 0.62 }, d * 0.003, 0.024),
                ],
                x,
                [if d < 0. { 0.015 } else { 0.013 }, 0.014],
                peak,
                [0.09, 0.24],
            );
        }
        a.add(
            "soleus",
            Pennate,
            [
                shin(0.10, 0.006, 0.009),
                shin(0.30, 0.007, 0.029),
                shin(0.55, 0., 0.022),
                shin(0.79, 0., 0.018),
            ],
            x,
            [0.023, 0.011],
            0.42,
            t,
        );
        a.add(
            "achilles",
            Tendon,
            [
                shin(0.51, 0., 0.036),
                shin(0.71, 0., 0.021),
                shin(0.92, 0., 0.015),
                foot(0., -0.027, 0.023),
            ],
            x,
            [0.008, 0.004],
            0.34,
            [0.32, 0.32],
        );
        for (id, dx, dz, tx, tz) in [
            ("tibialis_anterior", 0.011, -0.021, -0.013, -0.054),
            ("fibularis_longus", 0.023, 0.004, 0.014, -0.034),
            ("extensor_digitorum_longus", 0.021, -0.009, 0.008, -0.071),
            ("tibialis_posterior", -0.012, 0.012, -0.016, -0.034),
        ] {
            a.add(
                id,
                Fusiform,
                [
                    shin(0.065, dx * 0.65, 0.),
                    shin(0.26, dx * 1.26, dz * 1.49),
                    shin(0.81, dx * 0.80, dz * 0.68),
                    foot(tx, -0.024, tz),
                ],
                x,
                [0.0075, 0.009],
                0.285,
                [0.07, 0.32],
            );
        }
        a.zone = "foot";
        for (id, d) in [
            ("abductor_hallucis", -1.),
            ("flexor_digitorum_brevis", 0.),
            ("abductor_digiti_minimi", 1.),
        ] {
            a.add(
                id,
                Parallel,
                [
                    foot(d * 0.003, -0.031, 0.013),
                    foot(d * 0.019, -0.039, -0.009),
                    foot(d * 0.021, -0.031, -0.065),
                    foot(d * 0.016, -0.034, -0.089),
                ],
                x,
                [0.008, 0.006],
                0.5,
                t,
            );
        }
        for i in 1..=5 {
            let first = self.landmark(&format!("hind_{}_digit_{i}_1", a.suffix));
            let tip = first + if i == 1 { 2 } else { 3 };
            let dx = (i as f32 - 3.) * 0.009;
            a.add(
                &format!("toe_extensor_{i}"),
                Tendon,
                [
                    foot(dx * 0.32, -0.005, -0.012),
                    foot(dx, -0.01, -0.058),
                    anchor(first + 1, self.at(first + 1) + y * 0.006),
                    anchor(tip, self.at(tip) + y * 0.003),
                ],
                x,
                [0.0031, 0.0021],
                0.37,
                [0.08, 0.31],
            );
        }
    }
}

impl Body {
    fn hand(&self, a: &mut Atlas, arm: &Arm, scale: f32) {
        let begin = a.out.len();
        a.zone = "hand";
        let x = Vec3::X * a.side;
        let z = Vec3::Z;
        let h = arm.wrist;
        let w = self.at(h);
        let palm = |dx, dy, dz| anchor(h, w + (x * dx + Vec3::Y * dy + z * dz) * scale);
        for i in 1..=5 {
            let first = self.landmark(&format!("fore_{}_digit_{i}_1", a.suffix));
            let tip = first + if i == 1 { 2 } else { 3 };
            let dx = (i as f32 - 3.) * 0.0105 + 0.006;
            let base = self.at(first + 1);
            let (x, z) = (x * scale, z * scale);
            if i == 1 || i == 5 {
                let d = if i == 1 { -1. } else { 1. };
                a.add(
                    if i == 1 { "thenar" } else { "hypothenar" },
                    Pennate,
                    [
                        palm(d * 0.006, -0.007, -0.006),
                        palm(dx * 0.82, -0.021, -0.014),
                        anchor(first, base - z * 0.006 - x * d * 0.003),
                        anchor(first + 1, base - z * 0.006),
                    ],
                    x,
                    [0.009, 0.006],
                    0.42,
                    [0.09, 0.09],
                );
            }
            if i > 1 {
                a.add(
                    &format!("interosseous_{}", i - 1),
                    Pennate,
                    [
                        palm(dx * 0.58, -0.015, -0.006),
                        palm(dx - 0.004, -0.025, -0.011),
                        anchor(first, base + x * (-0.005) + Vec3::Y * (0.011 * scale)),
                        anchor(first + 1, base - x * 0.003),
                    ],
                    x,
                    [0.005, 0.005],
                    0.55,
                    [0.05, 0.14],
                );
            }
            for (name, d) in [("flexor", -1.), ("extensor", 1.)] {
                a.add(
                    &format!("finger_{name}_{i}"),
                    Tendon,
                    [
                        palm(dx * 0.45, -0.003, -0.004 + 0.010 * d),
                        anchor(first, base + Vec3::Y * (0.014 * scale) + z * 0.009 * d),
                        anchor(first + 1, self.at(first + 2) + z * 0.006 * d),
                        anchor(tip, self.at(tip) + z * 0.003 * d),
                    ],
                    x,
                    [0.0024, 0.0016],
                    0.37,
                    [0.22, 0.32],
                );
            }
        }
        for bundle in &mut a.out[begin..] {
            bundle.radii = bundle.radii.map(|radius| radius * scale);
        }
    }

    fn face(&self, a: &mut Atlas, recipe: &Recipe) {
        let scale = recipe.skull_scale;
        let x = Vec3::X * a.side;
        let y = Vec3::Y;
        let z = Vec3::Z;
        let skull = self.landmark("skull");
        let jaw = self.landmark("mandible");
        let pt = |j, dx, dy, dz| {
            anchor(
                j,
                self.at(skull) + recipe.head.map(x * dx + y * dy + z * dz) * scale,
            )
        };
        let p = |dx, dy, dz| pt(skull, dx, dy, dz);
        let q = |dx, dy, dz| pt(jaw, dx, dy, dz);
        let t = [0.06, 0.08];
        a.zone = "neck";
        let neck = self.landmark("spine_20");
        let chest = self.landmark("spine_17");
        a.add(
            "digastric",
            Fusiform,
            [
                p(0.027, -0.003, 0.006),
                p(0.022, -0.047, -0.008),
                q(0.011, -0.045, -0.039),
                q(0.006, -0.033, -0.055),
            ],
            x,
            [0.005, 0.004],
            0.63,
            t,
        );
        a.add(
            "sternohyoid",
            Parallel,
            [
                anchor(chest, vec3(a.side * 0.005, 0.811, -0.057)),
                anchor(neck, self.at(neck) + x * 0.006 - z * 0.045),
                p(0.006, -0.045, -0.033),
                q(0.006, -0.036, -0.033),
            ],
            x,
            [0.005, 0.004],
            0.55,
            t,
        );
        a.zone = "face";
        let mut muscle = |id: &str, form, path, axis, w, d| {
            a.add(id, form, path, axis, [w * scale, d * scale], 0.48, t)
        };
        muscle(
            "masseter",
            Pennate,
            [
                p(0.037, 0.005, -0.031),
                p(0.041, -0.005, -0.030),
                q(0.036, -0.021, -0.027),
                q(0.029, -0.028, -0.019),
            ],
            z,
            0.013,
            0.0048,
        );
        muscle(
            "temporalis",
            Convergent,
            [
                p(0.039, 0.064, 0.006),
                p(0.049, 0.048, 0.008),
                p(0.044, 0.016, -0.014),
                q(0.032, -0.007, -0.024),
            ],
            z,
            0.024,
            0.004,
        );
        muscle(
            "frontalis",
            Parallel,
            [
                p(0.012, 0.074, -0.034),
                p(0.014, 0.061, -0.050),
                p(0.016, 0.043, -0.053),
                p(0.017, 0.030, -0.052),
            ],
            x + z * 0.50,
            0.016,
            0.0026,
        );
        muscle(
            "zygomaticus",
            Parallel,
            [
                p(0.034, 0.006, -0.038),
                p(0.030, -0.002, -0.052),
                p(0.022, -0.01, -0.059),
                p(0.015, -0.019, -0.057),
            ],
            x + y,
            0.003,
            0.002,
        );
        muscle(
            "buccinator",
            Parallel,
            [
                p(0.034, -0.004, -0.022),
                p(0.033, -0.015, -0.040),
                q(0.026, -0.021, -0.053),
                q(0.014, -0.021, -0.056),
            ],
            y,
            0.009,
            0.003,
        );
        muscle(
            "mentalis",
            Pennate,
            [
                q(0.005, -0.024, -0.059),
                q(0.006, -0.029, -0.062),
                q(0.007, -0.035, -0.063),
                q(0.005, -0.040, -0.055),
            ],
            x,
            0.0055,
            0.003,
        );
        muscle(
            "occipitalis",
            Parallel,
            [
                p(0.019, 0.010, 0.041),
                p(0.021, 0.023, 0.048),
                p(0.020, 0.041, 0.054),
                p(0.018, 0.057, 0.051),
            ],
            x - z * 0.53,
            0.016,
            0.0024,
        );
        muscle(
            "levator_labii",
            Parallel,
            [
                p(0.015, 0.005, -0.057),
                p(0.012, -0.004, -0.063),
                p(0.010, -0.010, -0.065),
                p(0.010, -0.016, -0.064),
            ],
            x,
            0.0047,
            0.0023,
        );
        muscle(
            "nasalis",
            Convergent,
            [
                p(0.013, -0.009, -0.058),
                p(0.011, -0.005, -0.067),
                p(0.005, 0.002, -0.067),
                p(0.0007, 0.006, -0.064),
            ],
            y,
            0.0042,
            0.002,
        );
        muscle(
            "depressor_anguli",
            Convergent,
            [
                q(0.018, -0.033, -0.046),
                q(0.018, -0.029, -0.055),
                q(0.017, -0.023, -0.057),
                q(0.015, -0.020, -0.058),
            ],
            x,
            0.007,
            0.0024,
        );
        for (id, d) in [("superior", 1.), ("inferior", -1.)] {
            muscle(
                &format!("orbicularis_oculi_{id}"),
                Parallel,
                [
                    p(0.003, 0.018, -0.059),
                    p(0.009, 0.018 + 0.018 * d, -0.060),
                    p(0.026, 0.018 + 0.019 * d, -0.052),
                    p(0.034, 0.017, -0.036),
                ],
                y,
                0.0045,
                0.0018,
            );
            let lip = if d > 0. { skull } else { jaw };
            muscle(
                &format!("orbicularis_oris_{id}"),
                Parallel,
                [
                    pt(lip, 0., -0.020 + 0.003 * d, -0.065),
                    pt(lip, 0.006, -0.020 + 0.006 * d, -0.065),
                    pt(lip, 0.013, -0.020 + 0.003 * d, -0.061),
                    pt(lip, 0.017, -0.019, -0.055),
                ],
                y,
                0.0028,
                0.002,
            );
        }
    }
}
