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
            sheet: None,
            interspace: None,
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
        let cage = &self.ribs[usize::from(a.side < 0.)];
        let lumbar = self.landmark("spine_03");
        let low = self.landmark("spine_06");
        let high = self.landmark("spine_10");
        let p = |j, w, h, d| anchor(j, x * w + y * h + z * d);
        let h = hip.y;
        let mid = h + (0.69 - h) * 0.45;
        let t = [0.075, 0.08];
        a.add(
            "rectus_abdominis",
            Segmented,
            [
                p(sac, 0.010, h - 0.022, -0.044),
                p(lumbar, 0.022, mid - 0.02, -0.074),
                p(low, 0.023, 0.664, -0.083),
                p(high, 0.024, 0.72, -0.074),
            ],
            x,
            [0.020, 0.011],
            0.62,
            t,
        );
        a.add(
            "transversus_abdominis",
            Parallel,
            [
                p(lumbar, wide * 0.77, mid + 0.013, 0.025),
                p(low, wide * 1.09, 0.658, -0.039),
                p(lumbar, wide * 0.64, mid + 0.025, -0.062),
                p(lumbar, 0.016, mid, -0.048),
            ],
            y,
            [0.043, 0.005],
            0.56,
            [0.025, 0.06],
        );
        for (id, u) in [
            ("oblique_external_lower", 0.),
            ("oblique_external_middle", 0.5),
            ("oblique_external_upper", 1.),
        ] {
            let origin = cage[9 - (u * 4.) as usize];
            let start = origin.at(0.59 + 0.125 * u) + x * 0.003 - z * 0.003;
            a.add(
                id,
                Pennate,
                [
                    anchor(origin.joint, start),
                    anchor(low, start + vec3(a.side * 0.001, -0.024, -0.017)),
                    p(
                        lumbar,
                        wide * (1.04 - 0.36 * u),
                        mid - 0.025,
                        -0.037 - 0.028 * u,
                    ),
                    p(
                        sac,
                        iliac * (1.22 - 0.56 * u),
                        h + 0.043 - 0.048 * u,
                        -0.005 - 0.053 * u,
                    ),
                ],
                x + z * 0.8,
                [0.014, 0.005],
                0.47,
                t,
            );
        }
        a.add(
            "oblique_internal",
            Convergent,
            [
                p(sac, iliac * 1.4, h + 0.044, 0.006),
                p(lumbar, wide * 0.91, mid, -0.032),
                p(low, wide * 0.7, 0.637, -0.066),
                p(high, 0.039, 0.695, -0.058),
            ],
            x,
            [0.019, 0.006],
            0.45,
            t,
        );
        a.zone = "lumbar";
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
                p(lumbar, wide * 0.79, mid, 0.032),
                p(low, rib * 0.66, 0.647, 0.041),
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
                p(sac, half * 1.22, h + 0.061, 0.002),
                p(sac, half * 1.32, h + 0.048, -0.025),
                p(sac, half * 1.1, h, -0.032),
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
                p(sac, iliac * 1.10, h + 0.062, 0.033),
                p(sac, iliac * 1.48, h + 0.058, 0.032),
                thigh(0.01, 0.034, 0.015),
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
                thigh(0.29, 0.014, -0.053),
                thigh(0.71, 0.002, -0.047),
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
            ("vastus_medialis", -1., 0.66),
        ] {
            a.add(
                id,
                Pennate,
                [
                    thigh(0.09, 0.016 + d * 0.008, -0.007),
                    thigh(0.30, 0.012 + d * 0.036, -0.027),
                    thigh(0.78, d * 0.024, -0.025),
                    shin(0.049, d * 0.006, -0.018),
                ],
                z,
                [0.021, 0.015],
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
                thigh(0.18, 0.009, -0.056),
                thigh(0.54, -0.041, -0.036),
                shin(0.1, -0.012, -0.006),
            ],
            x,
            [0.009, 0.006],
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
            ("gastrocnemius_medial", -1., 0.33),
            ("gastrocnemius_lateral", 1., 0.29),
        ] {
            a.add(
                id,
                Pennate,
                [
                    thigh(0.95, d * 0.011, 0.012),
                    shin(0.19, d * 0.023, 0.052),
                    shin(0.49, d * 0.015, 0.041),
                    shin(0.72, d * 0.003, 0.019),
                ],
                x,
                [0.015, 0.016],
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
            [0.028, 0.013],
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
            [0.006, 0.004],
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
                    shin(0.31, dx * 1.31, dz * 1.22),
                    shin(1.02, dx, dz * 0.66),
                    foot(tx, -0.024, tz),
                ],
                x,
                [0.010, 0.012],
                0.35,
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
