//! Hand landmarks in thousandths of stature, ordered radial, distal, palmar.
//! All offsets, including the tips, are scaled together in limbs::forelimb.
use super::*;

impl Body {
    pub(super) fn hand_bones(&mut self, wrist: Joint, side: &str, s: f32, g: f32) {
        let origin = self.at(wrist);
        let p = |x: f32, y: f32, z: f32| origin + vec3(s * x, -y, -z) * 0.001;
        let mid = self.joint(format!("midcarpal_{side}"), Some(wrist), p(1., 8., 3.));
        // The two rows articulate as units. Each wedge has its own proximal
        // and distal face, depth, offset and orientation across the arch.
        for (j, a, b, r, d, flare) in [
            (wrist, p(6., -1., 1.), p(11., 10., 5.), 4.7, 5.4, 0.8), // scaphoid
            (wrist, p(0., -2., 1.), p(0., 8., 2.), 4.9, 5.6, 0.76),  // lunate
            (wrist, p(-6., 0., 2.), p(-9., 9., 4.), 4.3, 4.9, 0.88), // triquetrum
            (wrist, p(-9., 3., 8.), p(-10., 9., 9.), 2.8, 3., 0.84), // pisiform
            (mid, p(11., 8., 5.), p(14., 16., 7.), 4., 4.8, 1.14),   // trapezium
            (mid, p(7., 9., 3.), p(8., 17., 3.), 3.4, 4.6, 1.12),    // trapezoid
            (mid, p(3., 5., 1.), p(3., 18., 3.), 4.1, 5.5, 1.07),    // capitate
            (mid, p(-5., 7., 3.), p(-6., 16., 5.), 5.3, 5.4, 1.22),  // hamate
        ] {
            let rings = [
                (0., 0.43),
                (0.12, 0.83),
                (0.39, 1.),
                (0.76, flare),
                (0.94, flare * 0.83),
                (1., 0.52),
            ]
            .map(|(t, k)| {
                (
                    a.lerp(b, t),
                    r * k * 0.001 * g.sqrt(),
                    d * k * 0.001 * g.sqrt(),
                )
            });
            self.shape.sweep(j, &rings, Vec3::X, 12);
        }
        self.shape
            .oval(mid, p(-7., 12., 10.), vec3(0.002, 0.003, 0.0028));
        let bases = [
            p(13., 14., 8.),
            p(10., 16., 4.),
            p(4., 17., 3.),
            p(-2., 16., 4.),
            p(-8., 14., 6.),
        ];
        let heads = [
            p(30., 31., 16.),
            p(19., 52., 9.),
            p(8., 55., 7.),
            p(-3., 53., 8.),
            p(-13., 48., 10.),
        ];
        for f in 0..5 {
            let mut prev = mid;
            let mut a = bases[f];
            let last = if f == 0 { 2 } else { 3 };
            let size = [1.16, 1., 1.04, 0.96, 0.86][f] * g.sqrt();
            for i in 0..=last {
                let b = if i == 0 {
                    heads[f]
                } else if f == 0 {
                    if i == 1 {
                        p(36., 47., 22.)
                    } else {
                        p(41., 60., 26.)
                    }
                } else {
                    let length = [0., 44., 48., 45., 35.][f] * 0.001;
                    let proportion = if f == 4 {
                        [0., 0.5, 0.26, 0.24]
                    } else {
                        [0., 0.49, 0.29, 0.22]
                    };
                    let curl = [0., 0.055, 0.15, 0.25][i] * (0.78 + 0.12 * f as f32);
                    let ray = vec3(s * [0., 0.085, 0., -0.055, -0.14][f], -1., -curl);
                    a + ray.normalize() * length * proportion[i]
                };
                let j = self.joint(
                    format!("fore_{side}_digit_{}_{}", f + 1, i + 1),
                    Some(prev),
                    a,
                );
                let tip = i == last;
                let radius = 0.001 * size * if tip { 2.65 } else { [3.88, 3.45, 2.95][i] };
                let axis = (b - a).normalize();
                let bow = Vec3::Z * radius * if i == 0 { 0.5 } else { 0.19 };
                // Convex heads extend around the pivot so the joint remains
                // seated in flexion. Distal phalanges have a flattened tuft.
                let profile = if tip {
                    [
                        (-0.25f32, 0.52),
                        (0., 1.07),
                        (0.11, 1.04),
                        (0.28, 0.74),
                        (0.51, 0.62),
                        (0.74, 0.91),
                        (0.89, 0.93),
                        (0.97, 0.66),
                        (1., 0.32),
                    ]
                } else {
                    [
                        (-0.38, 0.53),
                        (0., 1.06),
                        (0.1, 0.95),
                        (0.29, 0.70),
                        (0.58, 0.63),
                        (0.81, 0.79),
                        (0.95, 1.08),
                        (1., 1.04),
                        (1.68, 0.42),
                    ]
                };
                let rings = profile.map(|(t, k)| {
                    let u: f32 = t.clamp(0., 1.);
                    let centre =
                        a.lerp(b, u) + axis * ((t - u) * radius) + bow * (4. * u * (1. - u));
                    (
                        centre,
                        radius * k,
                        radius * k * if tip { 0.84 - 0.35 * u } else { 0.91 },
                    )
                });
                self.shape.sweep(j, &rings, Vec3::X, 12);
                if i > 0 {
                    self.digits.push(Phalanx {
                        base: wrist,
                        joint: j,
                        finger: f,
                        segment: i,
                        end: b,
                    });
                }
                prev = j;
                a = b;
            }
        }
    }
}
