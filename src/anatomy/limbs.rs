//! Paired limbs and independent appendages. Each chain starts at its own
//! anatomical pivot, including an additional girdle for the wings.
use super::*;

impl Recipe {
    /// Depression at the shoulder socket in body units. The sternum and
    /// cervical spine stay fixed. The entire free arm follows the socket.
    pub(super) fn shoulder_drop(&self) -> f32 {
        0.014 * self.shoulder_slope
    }

    /// Distal end of the scapular spine, shared by the clavicle and
    /// deltoid. Keep the roof above the humeral head as girth varies.
    pub(super) fn acromion(&self, shoulder: Vec3) -> Vec3 {
        let roof = 0.016 + self.shoulder_slope * (0.017 * self.bone_girth - 0.016);
        shoulder + vec3(-shoulder.x * 0.05 * self.shoulder_slope, roof, 0.)
    }

    pub(super) fn clavicle(&self, shoulder: Vec3) -> [Vec3; 4] {
        [
            vec3(0., 0.816, -0.059),
            vec3(shoulder.x * 0.47, 0.812, -0.069),
            vec3(shoulder.x * 0.78, 0.842 - 1.8 * self.shoulder_drop(), 0.),
            shoulder.lerp(self.acromion(shoulder), self.shoulder_slope),
        ]
    }
}

impl Body {
    pub(super) fn limbs(&mut self, r: &Recipe, root: Joint, chest: Joint, side: &str, s: f32) {
        let h = r.plan == Plan::Humanoid;
        let g = r.bone_girth;
        let phase = if s > 0. { 0. } else { 0.5 };
        let hip = vec3(
            s * r.pelvis_ratio * 0.5,
            r.hip_ratio,
            if h { 0. } else { 0.48 },
        );
        let ankle = vec3(
            hip.x * if h { 0.86 } else { 1. },
            if h { 0.045 } else { 0.23 },
            if h { 0.012 } else { 0.6 },
        );
        let knee = hip.lerp(ankle, r.thigh_share) - Vec3::Z * if h { 0.032 } else { 0.204 };
        let upper = self.joint(format!("femur_{side}"), Some(root), hip);
        let lower = self.joint(format!("shin_{side}"), Some(upper), knee);
        let end = self.joint(format!("ankle_{side}"), Some(lower), ankle);
        self.supports.push(Support {
            upper,
            lower,
            end,
            bend: -1.,
            phase,
        });
        let w = g * if h { 0.0106 } else { 0.023 };
        self.shape.oval(upper, hip, Vec3::splat(w * 1.43));
        let neck = hip + vec3(s * 1.57, -1.5, 0.) * w;
        self.shape.shaft(upper, hip, neck, w, Vec3::ZERO);
        self.shape
            .shaft(upper, neck, knee, w, vec3(s, 0., -0.72) * w);
        if h {
            // Keep the bony width of the knee independent of muscle gain.
            // The two condyles travel with the thigh, the plateau and
            // patella with the lower leg in the current hinge abstraction.
            for side in [-1., 1.] {
                self.shape.oval(
                    upper,
                    knee + vec3(side * 0.94, 0.49, 0.16) * w,
                    vec3(1.02, 1.12, 1.37) * w,
                );
            }
            self.shape.oval(
                lower,
                knee + vec3(0., -0.86, 0.07) * w,
                vec3(1.90, 0.68, 1.25) * w,
            );
            // Tibial tuberosity beneath the distal patellar ligament.
            self.shape.oval(
                lower,
                knee.lerp(ankle, 0.135) - Vec3::Z * w * 0.92,
                vec3(0.55, 0.93, 0.47) * w,
            );
            self.shape
                .oval(lower, knee - Vec3::Z * w * 1.78, vec3(0.98, 1.07, 0.57) * w);
        } else {
            self.shape
                .oval(lower, knee - Vec3::Z * w * 1.3, vec3(0.92, 1.14, 0.53) * w);
        }
        self.shape
            .shaft(lower, knee, ankle, w * 0.93, Vec3::NEG_Z * w * 0.46);
        self.shape.shaft(
            lower,
            knee + vec3(s, -1., 0.) * w,
            ankle + Vec3::X * s * w,
            w * 0.38,
            Vec3::X * s * w * 0.3,
        );
        self.digits(end, side, s, h, false, g);

        let x = s * r.shoulder_ratio * 0.5;
        let shoulder = if h {
            vec3(x, 0.815 - r.shoulder_drop(), -0.009)
        } else {
            vec3(x, 0.735, -0.558)
        };
        let scapula = self.joint(format!("scapula_{side}"), Some(chest), self.at(chest));
        let blade = if h {
            vec3(x * 0.54, 0.741 - r.shoulder_drop(), 0.061)
        } else {
            vec3(x * 0.69, 1.012, -0.325)
        };
        let thickness = if h { 0.006 } else { 0.016 };
        self.shape.sweep(
            scapula,
            &[
                (blade, thickness, thickness * 0.4),
                (
                    blade.lerp(shoulder, 0.36) + if h { Vec3::Z * 0.023 } else { Vec3::ZERO },
                    thickness * 3.7,
                    thickness * 0.58,
                ),
                (
                    blade.lerp(shoulder, 0.72) + if h { Vec3::Z * 0.028 } else { Vec3::ZERO },
                    thickness * 4.6,
                    thickness * 0.68,
                ),
                (shoulder, thickness * 1.38, thickness),
            ],
            if h { Vec3::X } else { Vec3::Z },
            12,
        );
        if h {
            self.shape
                .arch(scapula, r.clavicle(shoulder), 0.0053 * g, 1.);
        }
        let elbow = if let Some(p) = r.proportions {
            shoulder
                + Proportions::segment(
                    s,
                    p.upper_arm_ratio,
                    p.upper_arm_out_deg,
                    p.upper_arm_forward_deg,
                )
        } else if h {
            shoulder + vec3(s * (0.049 + r.arm_clearance), -0.177, 0.024)
        } else {
            vec3(x, 0.498, -0.387)
        };
        let wrist = if let Some(p) = r.proportions {
            elbow
                + Proportions::segment(s, p.forearm_ratio, p.forearm_out_deg, p.forearm_forward_deg)
        } else if h {
            elbow + vec3(s * 0.045, -0.143, -0.047)
        } else {
            vec3(x, 0.135, -0.504)
        };
        let upper = self.joint(format!("humerus_{side}"), Some(scapula), shoulder);
        let lower = self.joint(format!("forearm_{side}"), Some(upper), elbow);
        let end = self.joint(format!("wrist_{side}"), Some(lower), wrist);
        self.shape.oval(upper, shoulder, Vec3::splat(w * 1.47));
        self.shape
            .shaft(upper, shoulder, elbow, w * 0.82, Vec3::X * s * w * 0.56);
        for d in [-1., 1.] {
            let off = vec3(s * 0.54, 0., 0.38) * d * w;
            if h {
                // Broader radial articular surface, narrower ulnar head.
                // Both shafts turn into the transverse plane of the carpus.
                let radial = d > 0.;
                let unit = 0.001 * g;
                let end = wrist
                    + vec3(
                        s * if radial { 6.1 } else { -8.1 },
                        if radial { 0. } else { 1.8 },
                        0.,
                    ) * unit;
                let profile = [
                    (0.015, 3.6, 3.6),
                    (0.05, 6.4, 6.8),
                    (0.12, 5.5, 5.9),
                    (0.29, 3.9, 4.1),
                    (0.55, 3.4, 3.5),
                    (0.75, 3.6, 3.5),
                    (0.86, 4.7, 3.6),
                    (0.94, 6.8, 4.6),
                    (0.98, 7.5, 4.8),
                    (1., 6.4, 3.6),
                ];
                let rings = profile.map(|(t, r, u)| {
                    let centre = (elbow + off).lerp(end, t) + off * (2.6 * t * (1. - t));
                    let radius = if radial { r } else { u };
                    (
                        centre,
                        radius * unit,
                        radius * unit * if radial { 0.84 } else { 1.03 },
                    )
                });
                self.shape.sweep(lower, &rings, Vec3::X, 12);
            } else {
                self.shape
                    .shaft(lower, elbow + off, wrist + off, w * 0.44, off * 0.65);
            }
        }
        if h {
            self.arms.push(Arm {
                blade: scapula,
                upper,
                lower,
                wrist: end,
                side: s,
                phase,
            });
        } else {
            self.supports.push(Support {
                upper,
                lower,
                end,
                bend: 1.,
                phase: (phase + 0.25) % 1.,
            });
        }
        let vertices = self.shape.positions.len();
        let joints = self.pivots.len();
        let spans = self.digits.len();
        if h {
            self.hand_bones(end, side, s, g);
        } else {
            self.digits(end, side, s, false, true, g);
        }
        // Scale the complete articulated hand in the same bind frame.
        if h && r.hand_scale != 1. {
            let map = |p: Vec3| wrist + (p - wrist) * r.hand_scale;
            for v in &mut self.shape.positions[vertices..] {
                *v = map((*v).into()).into();
            }
            for pivot in &mut self.pivots[joints..] {
                pivot.p = map(pivot.p);
            }
            for span in &mut self.digits[spans..] {
                span.end = map(span.end);
            }
        }
    }

    fn digits(&mut self, base: Joint, side: &str, s: f32, h: bool, front: bool, g: f32) {
        let a = self.at(base);
        let name = if front { "fore" } else { "hind" };
        let w = if h { 0.0031 } else { 0.0085 } * g;
        let palm = if h {
            vec3(a.x, 0.021, 0.017)
        } else {
            vec3(a.x, 0.036, a.z - 0.047)
        };
        if !h {
            self.shape.shaft(base, a, palm, w * 1.69, Vec3::ZERO);
        }
        self.shape.oval(
            base,
            palm,
            if h {
                vec3(0.016, 0.019, 0.025)
            } else {
                vec3(0.037, 0.025, 0.038)
            },
        );
        if h && !front {
            // The talus supports the distal shin above the heel.
            self.shape
                .oval(base, a - Vec3::Y * 0.006, vec3(0.012, 0.010, 0.012));
            // Group the midfoot under the dorsum, moving with the ankle.
            self.shape.oval(
                base,
                palm + vec3(0., 0.002, -0.023),
                vec3(0.016, 0.006, 0.014),
            );
        }
        let count = if h { 5 } else { 4 };
        for f in 0..count {
            let spread = f as f32 - (count - 1) as f32 * 0.5;
            let lateral = spread * s;
            let thumb = h && f == 0;
            let knuckle = palm
                + vec3(
                    lateral * if h { 0.0105 } else { 0.022 },
                    if h { -0.011 } else { -0.017 },
                    if h { -0.068 } else { -0.055 } + spread.abs() * 0.004,
                );
            let mut prev = base;
            let mut start = palm + Vec3::X * lateral * w * 1.9;
            let length = if h { 0.035 - 0.003 * f as f32 } else { 0.058 };
            let mut end = knuckle;
            for i in 0..if thumb { 3 } else { 4 } {
                let j = self.joint(
                    format!("{name}_{side}_digit_{}_{}", f + 1, i + 1),
                    Some(prev),
                    start,
                );
                if h && !front && i > 0 {
                    // A long-bone flare overwhelms the shaft of a short
                    // phalanx. Round the joint surfaces over its own span.
                    let r = w * if thumb { 1.03 } else { 0.91 - 0.065 * i as f32 };
                    let sections = [
                        (0., 0.64),
                        (0.10, 1.08),
                        (0.22, 1.),
                        (0.46, 0.78),
                        (0.67, 0.79),
                        (0.83, 0.99),
                        (0.93, 0.95),
                        (1., 0.6),
                    ]
                    .map(|(t, size)| (start.lerp(end, t), r * size, r * size * 0.82));
                    self.shape.sweep(j, &sections, Vec3::X, 10);
                } else {
                    // Higher on the hallux side. Leave the ball and
                    // the toe articulation at their original heights.
                    let bow = if h && !front {
                        Vec3::Y * (0.012 - 0.0012 * f as f32)
                    } else {
                        Vec3::ZERO
                    };
                    self.shape
                        .shaft(j, start, end, w * if i == 0 { 1. } else { 0.77 }, bow);
                }
                if h && i > 0 {
                    self.digits.push(Phalanx {
                        base,
                        joint: j,
                        finger: f,
                        segment: i,
                        end,
                    });
                }
                prev = j;
                start = end;
                let fraction = if thumb {
                    [0.56, 0.44, 0., 0.][i]
                } else {
                    [0.46, 0.31, 0.23, 0.][i]
                };
                let direction = vec3(lateral * 0.07, -0.11, -1.);
                end = start + direction.normalize() * length * fraction;
            }
        }
    }

    pub(super) fn tail(&mut self, r: &Recipe, root: Joint, t: Tail) {
        let length = t.length_m / r.scale_m;
        let mut a = self.at(root);
        let mut parent = root;
        let n = t.segments as usize;
        for i in 0..n {
            let u = (i as f32 + 0.5) / n as f32;
            let angle = t.curl_degrees.to_radians() * u;
            let pitch = if r.plan == Plan::Humanoid {
                -0.64
            } else {
                -0.38
            } + 0.54 * u * u;
            let dir = vec3(
                angle.sin() * pitch.cos(),
                pitch.sin(),
                angle.cos() * pitch.cos(),
            );
            let b = a + dir * (length / n as f32);
            let j = self.joint(format!("caudal_{i:02}"), Some(parent), a);
            let radius = (length / n as f32 * 0.43).min(if r.plan == Plan::Humanoid {
                0.015
            } else {
                0.034
            });
            self.shape
                .shaft(j, a, b, radius * (1. - 0.82 * u) * r.bone_girth, Vec3::ZERO);
            a = b;
            parent = j;
        }
    }

    pub(super) fn wing(&mut self, r: &Recipe, chest: Joint, w: Wings, side: &str, s: f32) {
        let h = r.plan == Plan::Humanoid;
        let span = w.span_m / (2. * r.scale_m);
        let a = self.at(chest);
        let root = a + if h {
            vec3(s * 0.058, -0.041, 0.049)
        } else {
            vec3(s * 0.135, 0.059, 0.136)
        };
        let reach = span - root.x.abs();
        let elbow = root + vec3(s * 0.26, 0.174, 0.185) * reach;
        let wrist = root + vec3(s * 0.47, 0.467, 0.089) * reach;
        let g = reach.sqrt() * 0.012 * r.bone_girth;
        let girdle = self.joint(format!("wing_girdle_{side}"), Some(chest), a);
        self.shape.shaft(girdle, a, root, g, Vec3::ZERO);
        self.shape.shaft(
            girdle,
            a.lerp(self.at(chest - 4), 0.92),
            root,
            g * 0.69,
            Vec3::ZERO,
        );
        let upper = self.joint(format!("wing_arm_{side}"), Some(girdle), root);
        self.shape.shaft(upper, root, elbow, g, Vec3::Y * g * 2.);
        let lower = self.joint(format!("wing_forearm_{side}"), Some(upper), elbow);
        for sign in [-1., 1.] {
            self.shape
                .shaft(lower, elbow, wrist, g * 0.56, Vec3::Z * sign * g * 1.58);
        }
        let hand = self.joint(format!("wing_wrist_{side}"), Some(lower), wrist);
        self.shape.oval(hand, wrist, Vec3::splat(g * 1.26));
        for f in 0..w.rays {
            let t = f as f32 / (w.rays - 1) as f32;
            let tip = root
                + vec3(
                    s * (1. - 0.74 * t.powf(1.6)),
                    0.54 - 0.69 * t,
                    0.32 + 0.37 * t,
                ) * reach;
            let mut prev = hand;
            let mut p = wrist;
            for k in 1..=3 {
                let u = k as f32 / 3.;
                let q = wrist.lerp(tip, u) + vec3(s * 0.21, 0.25, -0.13) * (reach * u * (1. - u));
                let ray = self.joint(format!("wing_{side}_ray_{f}_{k}"), Some(prev), p);
                self.shape
                    .shaft(ray, p, q, g * (0.49 - 0.102 * k as f32), Vec3::ZERO);
                p = q;
                prev = ray;
            }
        }
    }
}
