//! Axial scaffold, rib arcs, pelvic girdle and cranial landmarks.
use super::*;

impl Recipe {
    /// Midline attachment shared by the anterior arches and pelvic tissue.
    pub(super) fn pubic_symphysis(&self) -> Vec3 {
        vec3(0., self.hip_ratio, 0.032) + vec3(0., -0.022, -0.072)
    }
}

impl Body {
    pub(super) fn axial(&mut self, r: &Recipe) -> (Joint, Joint) {
        let h = r.plan == Plan::Humanoid;
        let girth = r.bone_girth;
        let pelvis = vec3(0., r.hip_ratio, if h { 0.032 } else { 0.48 });
        let root = self.joint("sacrum", None, pelvis);
        self.shape.oval(
            root,
            pelvis,
            if h {
                vec3(0.033, 0.042, 0.019)
            } else {
                vec3(0.07, 0.05, 0.11)
            },
        );
        for s in [-1., 1.] {
            let x = s * r.pelvis_ratio * 0.5;
            let hip = pelvis
                + if h {
                    vec3(x, 0., -0.032)
                } else {
                    vec3(x, 0., 0.)
                };
            let blade = if h {
                vec3(x * 1.12 * r.iliac_flare, pelvis.y + 0.058, 0.016)
            } else {
                hip + vec3(0., 0.06, -0.08)
            };
            let width = x.abs();
            self.shape.sweep(
                root,
                &[
                    (hip, width * 0.28, width * 0.29),
                    (hip.lerp(blade, 0.52), width * 0.46, width * 0.51),
                    (blade, width * if h { 0.53 } else { 0.61 }, width * 0.51),
                    (
                        blade + Vec3::Y * width * 0.18,
                        width * if h { 0.49 } else { 0.58 },
                        width * 0.44,
                    ),
                    (blade + Vec3::Y * width * 0.26, width * 0.24, width * 0.28),
                ],
                Vec3::X,
                14,
            );
            self.shape.arch(
                root,
                [pelvis, pelvis + Vec3::X * x, blade, hip],
                width * 0.23,
                0.9,
            );
            let front = if h {
                r.pubic_symphysis()
            } else {
                pelvis + vec3(0., -0.065, 0.02)
            };
            self.shape.arch(
                root,
                [
                    hip,
                    hip - Vec3::Z * width,
                    front + Vec3::Y * width * 0.34,
                    front,
                ],
                width * 0.13,
                0.86,
            );
            self.shape.arch(
                root,
                [
                    hip,
                    hip - Vec3::Y * width,
                    front - Vec3::Y * width * 0.53,
                    front,
                ],
                width * 0.15,
                0.82,
            );
        }
        let lumbar: i32 = if h { 5 } else { 7 };
        let thoracic = if h { 12 } else { 13 };
        let mut prev = root;
        let mut chest = root;
        for i in 1..=lumbar + thoracic + 7 {
            let neck = i > lumbar + thoracic;
            let u = (i - lumbar) as f32 / thoracic as f32;
            let t = (i - lumbar - thoracic) as f32 / 7.;
            let p = match (h, neck) {
                (true, false) => {
                    let y = if i <= lumbar {
                        pelvis.y + (0.658 - pelvis.y) * i as f32 / lumbar as f32
                    } else {
                        0.658 + 0.179 * u
                    };
                    vec3(0., y, 0.032 + 0.019 * (u * 4.5 - 0.85).sin())
                }
                (true, true) => vec3(0., 0.837 + t * 0.075, 0.023 - 0.034 * t),
                (false, false) => vec3(
                    0.,
                    pelvis.y
                        + (0.994 - pelvis.y) * i as f32 / (lumbar + thoracic) as f32
                        + 0.042
                            * (std::f32::consts::PI * i as f32 / (lumbar + thoracic) as f32).sin(),
                    0.48 - 0.97 * i as f32 / (lumbar + thoracic) as f32,
                ),
                (false, true) => vec3(0., 0.994 + 0.23 * t, -0.49 - 0.28 * t),
            };
            let j = self.joint(format!("spine_{i:02}"), Some(prev), p);
            let w = if h {
                if neck { 0.008 } else { 0.012 }
            } else {
                0.03
            } * girth;
            self.shape.oval(
                j,
                p,
                if h {
                    vec3(w, w * 0.65, w)
                } else {
                    vec3(w, w, w * 0.89)
                },
            );
            let prior = self.at(prev);
            self.shape.sweep(
                j,
                &[
                    (prior.lerp(p, 0.08), w * 0.79, w * 0.73),
                    (prior.lerp(p, 0.38), w * 0.68, w * 0.66),
                    (prior.lerp(p, 0.77), w * 0.86, w * 0.74),
                    (p, w * 0.82, w * 0.79),
                ],
                Vec3::X,
                12,
            );
            let dorsal = if h { Vec3::Z } else { Vec3::Y };
            self.shape.shaft(
                j,
                p,
                p + dorsal * w * (if h { 2.2 } else { 1.65 + 1.4 * u.clamp(0., 1.) })
                    - (p - prior) * 0.48,
                w * 0.32,
                Vec3::ZERO,
            );
            self.shape.shaft(
                j,
                p - Vec3::X * w * 1.6,
                p + Vec3::X * w * 1.6,
                w * 0.28,
                Vec3::ZERO,
            );
            if i > lumbar && !neck && !h {
                let arch = (u * std::f32::consts::PI).sin();
                let width = r.shoulder_ratio * (0.30 + 0.18 * arch - 0.104 * u);
                for s in [-1., 1.] {
                    let lateral = Vec3::X * width * s;
                    let drop = Vec3::Z * 0.09;
                    let depth = 0.28 + 0.13 * arch;
                    let middle = p + lateral - dorsal * depth * 0.46 + drop * 0.58;
                    let end = vec3(0., 0.65 - 0.062 * arch, p.z + 0.032);
                    let tip = if u < 0.34 {
                        end + lateral * (0.82 - u * 2.1) + drop * 0.27
                    } else {
                        end
                    };
                    let rad = 0.009 * girth;
                    self.shape.arch(
                        j,
                        [
                            p,
                            p + lateral * 0.62 + dorsal * 0.013,
                            middle + dorsal * depth * 0.31,
                            middle,
                        ],
                        rad,
                        0.62,
                    );
                    self.shape.arch(
                        j,
                        [
                            middle,
                            middle - dorsal * depth * 0.34,
                            tip + lateral * 0.36 + drop * 0.6,
                            tip,
                        ],
                        rad,
                        0.64,
                    );
                }
            }
            if i == lumbar + thoracic {
                chest = j;
            }
            prev = j;
        }
        if h {
            for side in [1., -1.] {
                for n in 1..=12 {
                    let rib = self.rib(r, n, side);
                    let rad = 0.0036 * girth;
                    self.shape.arch(rib.joint, rib.back, rad, 0.62);
                    self.shape.arch(rib.joint, rib.front, rad, 0.64);
                    self.ribs[usize::from(side < 0.)].push(rib);
                }
            }
            self.shape.shaft(
                chest,
                vec3(0., 0.702, -0.071),
                vec3(0., 0.817, -0.062),
                0.009,
                vec3(0., 0., -0.005),
            );
        } else {
            self.shape.arch(
                chest,
                [
                    vec3(0., 0.61, -0.033),
                    vec3(0., 0.57, -0.16),
                    vec3(0., 0.56, -0.36),
                    vec3(0., 0.675, -0.49),
                ],
                0.016,
                0.81,
            );
        }
        self.skull(prev, r);
        (root, chest)
    }

    fn skull(&mut self, neck: Joint, r: &Recipe) {
        let human = r.plan == Plan::Humanoid;
        let base = self.at(neck);
        let head = self.joint("skull", Some(neck), base);
        let scale = r.skull_scale * if human { 1. } else { 1.82 };
        let p = |x, y, z| base + vec3(x, y, z) * scale;
        let first = self.shape.positions.len();
        self.shape.cranium(head, base, scale, human);
        let jaw = self.joint("mandible", Some(head), p(0., 0., -0.014));
        let reach = if human { 0.061 } else { 0.146 };
        let width = if human { 0.018 } else { 0.025 };
        self.shape.oval(
            jaw,
            p(0., -0.033, -reach + 0.005),
            vec3(0.011, 0.0085, 0.005) * scale,
        );
        for s in [-1., 1.] {
            // Thin zygomatic arch, rising ramus and a broad mandibular body.
            self.shape.arch(
                head,
                [
                    p(s * 0.030, 0.009, -0.037),
                    p(s * 0.046, 0.001, -0.041),
                    p(s * 0.046, 0.006, -0.015),
                    p(s * 0.032, 0.01, -0.007),
                ],
                0.0039 * scale,
                0.83,
            );
            let hinge = p(s * 0.034, 0.007, -0.013);
            let angle = p(s * 0.029, -0.026, -0.022);
            self.shape.sweep(
                jaw,
                &[
                    (hinge, 0.004 * scale, 0.005 * scale),
                    (hinge.lerp(angle, 0.4), 0.0034 * scale, 0.009 * scale),
                    (angle, 0.0042 * scale, 0.011 * scale),
                    (
                        angle + Vec3::NEG_Y * 0.003 * scale,
                        0.002 * scale,
                        0.005 * scale,
                    ),
                ],
                Vec3::X,
                12,
            );
            let mut arch = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.;
                let x = (1. - t * t) * 0.029;
                let y = -0.024 - 0.009 * t + 0.003 * (t * std::f32::consts::PI).sin();
                let z = -0.018 - (reach - 0.023) * (1. - (1. - t).powf(1.64));
                arch.push((p(s * x, y, z), scale * (0.007 + 0.002 * t), scale * 0.0046));
            }
            self.shape.sweep(jaw, &arch, Vec3::Y, 16);
            for i in 0..8 {
                let t = (i as f32 + 0.5) / 8.;
                let x = s * width * (1.5 * t).sin();
                let z = -reach + 0.002 + (reach - 0.027) * t * t;
                let tooth = vec3(
                    0.00195,
                    0.0038,
                    0.0022 + t * if human { 0.0018 } else { 0.004 },
                ) * scale;
                let fang = !human && i == 3;
                self.shape.oval(
                    head,
                    p(x, -0.017, z),
                    if fang {
                        tooth * vec3(1.5, 2.9, 1.3)
                    } else {
                        tooth
                    },
                );
                self.shape.oval(jaw, p(x * 0.96, -0.024, z + 0.0013), tooth);
            }
        }
        if human && r.head != Head::default() {
            let map = |p: Vec3| base + r.head.map((p - base) / scale) * scale;
            for v in &mut self.shape.positions[first..] {
                *v = map(Vec3::from(*v)).into();
            }
            self.pivots[jaw].p = map(self.at(jaw));
        }
    }
}
