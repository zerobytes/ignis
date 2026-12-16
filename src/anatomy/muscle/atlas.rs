//! Authored upper-body attachment atlas. Coordinates are dimensionless,
//! mirrored about X, expressed relative to the live skeletal landmarks.
use super::*;
use Form::*;

impl Body {
    pub(super) fn atlas(&self, side: Side, skull_scale: f32) -> Vec<Bundle> {
        let mut all = vec![];
        let skull = self
            .pivots
            .iter()
            .position(|j| j.name == "skull")
            .expect("humanoid body includes a skull");
        for &Arm {
            upper: arm,
            lower: fore,
            blade,
            wrist: hand,
            side: s,
            ..
        } in &self.arms
        {
            if !side.includes(s) {
                continue;
            }
            let suffix = if s > 0. { "left" } else { "right" };
            let chest = self.pivots[blade].parent.unwrap();
            let h = self.at(arm);
            let e = self.at(fore);
            let w = self.at(hand);
            let out = Vec3::X * s;
            let f = Vec3::NEG_Z;
            let y = Vec3::Y;
            let breadth = h.x.abs();
            let point = |joint, p| Anchor { joint, p };
            let a = |t, x, z| point(arm, h.lerp(e, t) + out * x + f * z);
            let b = |t, x, z| point(fore, e.lerp(w, t) + out * x + f * z);
            let wrist = |x, z| point(hand, w + out * x + f * z);
            let scap = |x, v, z| point(blade, h + out * x + y * v + f * z);
            let trunk = |x, v, z| point(chest, vec3(x * breadth * s, v, z));
            let mut add = |id: &str, zone, form, path, across, radii, peak, tendons, response| {
                all.push(Bundle {
                    id: format!("{id}_{suffix}"),
                    zone,
                    form,
                    path,
                    across,
                    radii,
                    peak,
                    tendons,
                    response,
                    flexor: matches!(id, "biceps_long" | "biceps_short" | "brachialis"),
                    side: s,
                });
            };
            // Three broad overlapping sheets from clavicle, sternum and ribs.
            for (id, level, offset) in [
                ("pec_clavicular", 0.8, 0.00),
                ("pec_sternal", 0.766, 0.014),
                ("pec_costal", 0.733, 0.024),
            ] {
                let origin = if offset == 0. {
                    point(blade, vec3(s * 0.016, level, -0.063))
                } else {
                    trunk(0.045, level, -0.072)
                };
                add(
                    id,
                    "thorax",
                    Convergent,
                    [
                        origin,
                        trunk(0.37, level - 0.006, -0.086),
                        trunk(0.78, level - 0.005, -0.076),
                        a(0.19 + offset * 2., -0.003, 0.012),
                    ],
                    y,
                    [if offset == 0. { 0.019 } else { 0.021 }, 0.010],
                    0.38,
                    [0.035, 0.105],
                    0.15,
                );
            }
            add(
                "pec_minor",
                "thorax",
                Convergent,
                [
                    trunk(0.47, 0.709, -0.054),
                    trunk(0.55, 0.748, -0.067),
                    trunk(0.69, 0.79, -0.058),
                    scap(-0.018, -0.001, 0.019),
                ],
                out,
                [0.016, 0.006],
                0.35,
                [0.05, 0.08],
                0.,
            );
            for (id, v) in [
                ("serratus_upper", 0.744),
                ("serratus_middle", 0.724),
                ("serratus_lower", 0.704),
            ] {
                add(
                    id,
                    "thorax",
                    Parallel,
                    [
                        trunk(0.69, v, -0.043),
                        trunk(0.94, v - 0.017, -0.014),
                        trunk(0.94, v + 0.003, 0.057),
                        trunk(0.60, v + 0.024, 0.061),
                    ],
                    y,
                    [0.011, 0.0058],
                    0.5,
                    [0.04, 0.04],
                    0.,
                );
            }
            // The neck columns bridge the mastoid and the base of the skull
            // to the clavicle, thoracic spine and moving shoulder girdle.
            let head = |x, v, z| {
                point(
                    skull,
                    self.at(skull) + (out * x + y * v + Vec3::Z * z) * skull_scale,
                )
            };
            add(
                "sternocleidomastoid",
                "thorax",
                Parallel,
                [
                    point(blade, vec3(s * 0.012, 0.815, -0.059)),
                    trunk(0.27, 0.842, -0.038),
                    trunk(0.32, 0.873, -0.008),
                    head(0.033, -0.002, 0.006),
                ],
                out,
                [0.009, 0.006],
                0.51,
                [0.11, 0.07],
                0.,
            );
            add(
                "splenius_capitis",
                "thorax",
                Pennate,
                [
                    trunk(0.07, 0.786, 0.059),
                    trunk(0.105, 0.849, 0.032),
                    trunk(0.19, 0.878, 0.012),
                    head(0.024, 0., 0.022),
                ],
                out,
                [0.015, 0.013],
                0.68,
                [0.09, 0.05],
                0.,
            );
            add(
                "levator_scapulae",
                "thorax",
                Parallel,
                [
                    trunk(0.115, 0.897, 0.001),
                    trunk(0.235, 0.865, 0.011),
                    trunk(0.33, 0.838, 0.032),
                    scap(-breadth * 0.51, -0.018, -0.062),
                ],
                out,
                [0.012, 0.009],
                0.46,
                [0.06, 0.06],
                0.,
            );
            add(
                "rhomboid_major",
                "thorax",
                Parallel,
                [
                    trunk(0.045, 0.784, 0.056),
                    trunk(0.17, 0.781, 0.068),
                    trunk(0.36, 0.764, 0.072),
                    scap(-breadth * 0.43, -0.062, -0.069),
                ],
                y,
                [0.028, 0.009],
                0.56,
                [0.06, 0.09],
                0.,
            );
            add(
                "trap_upper",
                "thorax",
                Pennate,
                [
                    head(0.009, 0.008, 0.034),
                    trunk(0.065, 0.842, 0.041),
                    trunk(0.48, 0.831, 0.054),
                    scap(-0.008, 0.014, -0.005),
                ],
                y,
                [0.014, 0.010],
                0.40,
                [0.06, 0.05],
                0.,
            );
            add(
                "trap_middle",
                "thorax",
                Convergent,
                [
                    trunk(0.03, 0.804, 0.058),
                    trunk(0.18, 0.809, 0.079),
                    trunk(0.58, 0.813, 0.073),
                    scap(-0.012, 0.004, -0.024),
                ],
                y,
                [0.027, 0.009],
                0.45,
                [0.04, 0.05],
                0.,
            );
            add(
                "trap_lower",
                "thorax",
                Pennate,
                [
                    trunk(0.025, 0.672, 0.038),
                    trunk(0.15, 0.734, 0.084),
                    trunk(0.27, 0.782, 0.096),
                    scap(-breadth * 0.38, -0.015, -0.073),
                ],
                out,
                [0.026, 0.009],
                0.56,
                [0.13, 0.08],
                0.,
            );
            add(
                "latissimus",
                "thorax",
                Convergent,
                [
                    trunk(0.16, 0.609, 0.041),
                    trunk(0.44, 0.676, 0.065),
                    trunk(0.98, 0.718, 0.079),
                    a(0.2, -0.009, 0.001),
                ],
                out,
                [0.034, 0.012],
                0.43,
                [0.12, 0.13],
                0.,
            );
            // Cuff and deltoid share a moving scapula and insert on the humerus.
            for (id, v, z, t) in [
                ("supraspinatus", 0.815, 0.052, 0.01),
                ("infraspinatus", 0.774, 0.079, 0.07),
                ("teres_minor", 0.751, 0.071, 0.13),
                ("subscapularis", 0.771, 0.036, 0.08),
            ] {
                let back = if id == "subscapularis" { 0.012 } else { -0.012 };
                add(
                    id,
                    "shoulder",
                    Convergent,
                    [
                        point(blade, vec3(s * breadth * 0.45, v, z)),
                        point(blade, vec3(s * breadth * 0.67, v + 0.008, z)),
                        scap(-0.014, v - h.y + 0.005, back * 3.2),
                        a(t, 0.006, back),
                    ],
                    y,
                    [if id == "infraspinatus" { 0.020 } else { 0.013 }, 0.008],
                    0.37,
                    [0.05, 0.14],
                    0.,
                );
            }
            add(
                "teres_major",
                "shoulder",
                Parallel,
                [
                    scap(-breadth * 0.44, -0.072, -0.069),
                    scap(-0.018, -0.063, -0.079),
                    a(0.26, -0.021, -0.027),
                    a(0.21, -0.01, 0.001),
                ],
                y,
                [0.014, 0.009],
                0.49,
                [0.05, 0.17],
                0.,
            );
            add(
                "deltoid_anterior",
                "shoulder",
                Pennate,
                [
                    scap(-0.032, 0.008, 0.034),
                    a(0.01, 0.017, 0.045),
                    a(0.20, 0.020, 0.032),
                    a(0.5, 0.017, 0.006),
                ],
                out,
                [0.018, 0.015],
                0.40,
                [0.04, 0.10],
                0.2,
            );
            add(
                "deltoid_middle",
                "shoulder",
                Pennate,
                [
                    scap(-0.005, 0.016, 0.),
                    a(-0.04, 0.029, 0.004),
                    a(0.25, 0.028, 0.001),
                    a(0.52, 0.015, 0.),
                ],
                f,
                [0.024, 0.014],
                0.44,
                [0.04, 0.09],
                0.2,
            );
            add(
                "deltoid_posterior",
                "shoulder",
                Pennate,
                [
                    scap(-0.037, -0.012, -0.062),
                    scap(0.013, 0.015, -0.050),
                    a(0.21, 0.025, -0.037),
                    a(0.52, 0.016, -0.006),
                ],
                out,
                [0.020, 0.015],
                0.44,
                [0.05, 0.11],
                0.1,
            );
            // Separated heads with a common radial insertion and olecranon.
            add(
                "brachialis",
                "arm",
                Pennate,
                [
                    a(0.35, 0.006, 0.008),
                    a(0.58, 0.008, 0.012),
                    a(0.84, 0., 0.018),
                    b(0.07, -0.004, 0.009),
                ],
                out,
                [0.019, 0.011],
                0.59,
                [0.06, 0.10],
                0.79,
            );
            for (id, x) in [("biceps_long", 0.009), ("biceps_short", -0.009)] {
                let start = if x > 0. {
                    scap(-0.003, 0.010, 0.009)
                } else {
                    scap(-0.019, -0.004, 0.017)
                };
                add(
                    id,
                    "arm",
                    Fusiform,
                    [
                        start,
                        a(0.34, x, 0.031),
                        a(0.68, x, 0.041),
                        b(0.11, 0.004, 0.012),
                    ],
                    out,
                    [0.012, 0.015],
                    0.55,
                    [0.16, 0.14],
                    1.,
                );
            }
            for (id, x, t) in [
                ("triceps_long", -0.012, 0.),
                ("triceps_lateral", 0.013, 0.19),
                ("triceps_medial", 0., 0.39),
            ] {
                let origin = if t == 0. {
                    scap(-0.016, -0.015, -0.016)
                } else {
                    a(t, x * 0.7, -0.007)
                };
                let depth = if t > 0.3 { 0.013 } else { 0.023 };
                add(
                    id,
                    "arm",
                    Pennate,
                    [
                        origin,
                        a(0.47, x, -depth),
                        a(0.73, x, -depth * 1.18),
                        b(0., x * 0.32, -0.013),
                    ],
                    out,
                    [0.014, 0.014],
                    0.48,
                    [0.07, 0.17],
                    0.6,
                );
            }
            add(
                "anconeus",
                "forearm",
                Convergent,
                [
                    a(0.972, 0.012, -0.003),
                    b(0.01, 0.017, -0.017),
                    b(0.16, 0.011, -0.021),
                    b(0.24, -0.004, -0.009),
                ],
                out,
                [0.009, 0.006],
                0.44,
                [0.04, 0.09],
                0.2,
            );
            // Forearm compartments. Distal tendons follow the hand roll.
            add(
                "brachioradialis",
                "forearm",
                Fusiform,
                [
                    a(0.77, 0.011, 0.006),
                    b(0.11, 0.026, 0.021),
                    b(0.47, 0.022, 0.019),
                    wrist(0.011, 0.002),
                ],
                f,
                [0.012, 0.011],
                0.39,
                [0.06, 0.24],
                0.52,
            );
            add(
                "pronator",
                "forearm",
                Parallel,
                [
                    a(0.97, -0.012, 0.003),
                    b(0.19, -0.009, 0.023),
                    b(0.27, 0.01, 0.018),
                    b(0.47, 0.009, 0.002),
                ],
                out,
                [0.0085, 0.007],
                0.45,
                [0.08, 0.11],
                0.15,
            );
            for (id, x, z) in [
                ("flexor_radial", 0.008, 0.018),
                ("flexor_digits", -0.004, 0.019),
                ("flexor_ulnar", -0.017, 0.007),
                ("extensor_radial", 0.013, -0.012),
                ("extensor_digits", 0., -0.019),
                ("extensor_ulnar", -0.013, -0.012),
            ] {
                let start = if z > 0. { -0.011 } else { 0.012 };
                add(
                    id,
                    "forearm",
                    Fusiform,
                    [
                        a(0.967, start, z * 0.22),
                        b(0.12, x * 1.6, z * 1.5),
                        b(0.44, x, z),
                        wrist(x * 0.69, z * 0.49),
                    ],
                    out,
                    [0.0096, 0.010],
                    0.37,
                    [0.07, 0.285],
                    0.12,
                );
            }
        }
        all
    }
}

impl Body {
    /// Extra attachment landmarks for the upper-body study. Preserve the
    /// original skeletal recipe and its pivot order.
    pub(super) fn refine_girdle(&mut self, girth: f32) {
        for &Arm {
            blade,
            upper,
            lower,
            wrist,
            side,
            ..
        } in &self.arms
        {
            let h = self.at(upper);
            let e = self.at(lower);
            let w = self.at(wrist);
            let x = Vec3::X * side;
            let y = Vec3::Y;
            let z = Vec3::Z;
            let unit = 0.001 * girth;
            let r = |a, b, c| vec3(a, b, c) * unit;
            // Scapular spine, acromion and curved anterior coracoid.
            let spine = h - x * h.x.abs() * 0.58 + z * 0.075 - y * 0.021;
            let socket = h - x * unit * 13.;
            self.shape.arch(
                blade,
                [
                    spine,
                    h - x * 0.034 + z * 0.069,
                    h + z * 0.029 + y * 0.022,
                    h + y * 0.016,
                ],
                unit * 5.3,
                1.36,
            );
            self.shape.oval(blade, socket, r(4., 13., 11.));
            self.shape.arch(
                blade,
                [
                    socket,
                    socket + y * 0.016,
                    socket - z * 0.019 + y * 0.014,
                    socket - z * 0.017 - x * 0.006,
                ],
                unit * 3.6,
                0.88,
            );
            self.shape
                .oval(upper, h + x * unit * 10. - y * unit * 7., r(7., 10., 8.));
            // Distal humeral condyles, olecranon and radial head.
            for sign in [-1., 1.] {
                self.shape.oval(
                    upper,
                    e + x * (sign * unit * 9.) + y * unit * 4.,
                    r(8., 9., 10.),
                );
                self.shape.oval(
                    lower,
                    w + x * (sign * unit * 7.) + y * unit * 4.,
                    r(5.3, 6., 6.5),
                );
            }
            self.shape
                .oval(lower, e + z * unit * 10. - x * unit * 4., r(6., 9., 6.5));
            self.shape
                .oval(lower, e - y * unit * 8. + x * unit * 8., r(6., 4., 6.));
            // Distinct carpal landmarks carried by wrist roll.
            for j in 0..4 {
                self.shape.oval(
                    wrist,
                    w + x * unit * (j as f32 - 1.5) * 6. - y * unit * 5.,
                    r(3.9, 4., 6.),
                );
            }
        }
    }
}
