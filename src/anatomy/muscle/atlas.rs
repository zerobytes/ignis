//! Authored upper-body attachment atlas. Coordinates are dimensionless,
//! mirrored about X, expressed relative to the live skeletal landmarks.
use super::*;
use Form::*;

impl Body {
    /// Fit the completed rest atlas, including auxiliary forearm slips.
    /// Keep the longitudinal stations, tendon routes and both attachments
    /// fixed. A shoulder guide on the scapula stays in the scapular frame.
    pub(super) fn fit_arm_bellies(&self, bundles: &mut [Bundle], settings: &Settings) {
        if settings.belly_reach.is_empty() {
            return;
        }
        for arm in &self.arms {
            let shoulder = self.at(arm.upper);
            let elbow = self.at(arm.lower);
            let upper = (elbow - shoulder).normalize();
            let lower = (self.at(arm.wrist) - elbow).normalize();
            for b in bundles.iter_mut().filter(|b| b.side == arm.side) {
                let Some(&reach) = settings.belly_reach.get(b.zone) else {
                    continue;
                };
                if reach == 1. || (b.zone == "shoulder" && !b.id.starts_with("deltoid_")) {
                    continue;
                }
                for guide in &mut b.path[1..3] {
                    let (root, axis) = if guide.joint == arm.upper {
                        (shoulder, upper)
                    } else if guide.joint == arm.lower {
                        (elbow, lower)
                    } else {
                        continue;
                    };
                    let delta = guide.p - root;
                    guide.p += (delta - axis * delta.dot(axis)) * (reach - 1.);
                }
            }
        }
    }

    pub(super) fn atlas(&self, side: Side, recipe: &Recipe, full_body: bool) -> Vec<Bundle> {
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
            let slope = recipe.shoulder_slope;
            let drop = recipe.shoulder_drop();
            let acromion = recipe.acromion(h);
            let pelvis = self.at(self.supports[0].upper);
            let lumbar = self.landmark("spine_03");
            let low = self.landmark("spine_06");
            let point = |joint, p| Anchor { joint, p };
            let a = |t, x, z| point(arm, h.lerp(e, t) + out * x + f * z);
            let b = |t, x, z| point(fore, e.lerp(w, t) + out * x + f * z);
            let wrist = point(hand, w); // resolved by seat_wrist before branching
            let scap = |x, v, z| point(blade, h + out * x + y * v + f * z);
            let trunk = |x, v, z| point(chest, vec3(x * recipe.trunk_span() * 0.5 * s, v, z));
            let mut add = |id: &str, zone, form, path, across, radii, peak, tendons, response| {
                all.push(Bundle {
                    id: format!("{id}_{suffix}"),
                    zone,
                    form,
                    path,
                    across,
                    auxiliary: matches!(id, "serratus_costal_08" | "serratus_costal_09"),
                    sheet: None,
                    interspace: None,
                    ankle_guide: None,
                    route: vec![],
                    wrist: None,
                    waist_bend: 0.,
                    dorsal_reach: 0.,
                    development: 0.,
                    radii,
                    peak,
                    tendons,
                    response,
                    flexor: matches!(id, "biceps_long" | "biceps_short" | "brachialis"),
                    side: s,
                });
            };
            // Three broad overlapping sheets from clavicle, sternum and ribs.
            // The fan has a common prominence over the sternal head. The
            // costal fibres turn upwards behind it towards the humerus.
            for (id, origin, crest, outer, radii, insertion) in [
                (
                    "pec_clavicular",
                    point(blade, vec3(s * 0.013, 0.807, -0.064)),
                    (0.807, -0.095),
                    (0.787, -0.068),
                    [0.016, 0.009],
                    0.27,
                ),
                (
                    "pec_sternal",
                    trunk(0.049, 0.763, -0.075),
                    (0.752, -0.106),
                    (0.756, -0.087),
                    [0.048, 0.015],
                    0.237,
                ),
                (
                    "pec_costal",
                    trunk(0.072, 0.721, -0.073),
                    (0.708, -0.099),
                    (0.726, -0.074),
                    [0.014, 0.010],
                    0.21,
                ),
            ] {
                add(
                    id,
                    "thorax",
                    Convergent,
                    [
                        origin,
                        trunk(0.32, crest.0, crest.1),
                        trunk(0.76, outer.0, outer.1),
                        a(insertion, -0.007, 0.018),
                    ],
                    y,
                    radii,
                    0.41,
                    [0.043, 0.13],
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
            // Interlocking slips leave the anterolateral rib cage for
            // the medial scapular border. Their origins follow rib flare.
            let ribs = &self.ribs[usize::from(s < 0.)];
            for (id, n, t) in [
                ("serratus_upper", 5, 0.63),
                ("serratus_middle", 6, 0.66),
                ("serratus_lower", 7, 0.741),
                ("serratus_costal_08", 8, 0.728),
                ("serratus_costal_09", 9, 0.703),
            ] {
                if n > 7 && !full_body {
                    continue;
                }
                let rib = ribs[n - 1];
                let end = 0.778 - 0.012 * (n - 5) as f32;
                // Wrap the lower digitations around the outside of the
                // ribs before turning back to the scapula.
                let wrap = if n >= 7 { 1. } else { 0. };
                add(
                    id,
                    "thorax",
                    Parallel,
                    [
                        point(
                            rib.joint,
                            rib.at(t) + out * (0.002 + wrap * 0.003) + f * (0.002 + wrap * 0.006),
                        ),
                        point(
                            rib.joint,
                            rib.at(0.53)
                                + out * (0.012 - 0.007 * wrap)
                                + f * (0.006 + 0.029 * wrap)
                                - y * (0.022 * wrap),
                        ),
                        point(
                            rib.joint,
                            rib.at(0.39) + out * 0.011 + Vec3::Z * 0.012 - y * (0.022 * wrap),
                        ),
                        point(blade, vec3(s * breadth * 0.54, end, 0.061)),
                    ],
                    y,
                    [0.0088, 0.0042 + wrap * 0.0003],
                    0.43,
                    [0.05 - 0.028 * wrap, 0.07],
                    0.,
                );
            }
            // The neck columns bridge the mastoid and the base of the skull
            // to the clavicle, thoracic spine and moving shoulder girdle.
            let head = |x, v, z| {
                point(
                    skull,
                    self.at(skull)
                        + recipe.head.map(out * x + y * v + Vec3::Z * z) * recipe.skull_scale,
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
                    trunk(0.235, 0.865 - 0.35 * drop, 0.011),
                    trunk(0.33, 0.838 - drop, 0.032),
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
            // Keep the upper fibres close to the cervical column before
            // fanning out towards the lowered scapular spine. The middle
            // sheet follows the blade laterally but retains its spinal root.
            add(
                "trap_upper",
                "thorax",
                Pennate,
                [
                    head(0.009, 0.008, 0.034),
                    trunk(0.148 - 0.030 * slope, 0.851 - 1.35 * drop, 0.069 - drop),
                    trunk(0.52 - 0.090 * slope, 0.838 - 2.10 * drop, 0.066 - drop),
                    point(
                        blade,
                        (h - out * 0.009 + y * 0.010 - f * 0.029)
                            .lerp(acromion - out * 0.007 - f * 0.020, slope),
                    ),
                ],
                out,
                [0.027 - 0.012 * slope, 0.011],
                0.40,
                [0.06, 0.05],
                0.,
            );
            add(
                "trap_middle",
                "thorax",
                Convergent,
                [
                    trunk(0.018, 0.788, 0.087),
                    trunk(0.22, 0.798 - 0.28 * drop, 0.091),
                    trunk(0.58, 0.814 - 0.90 * drop, 0.077),
                    scap(-0.013, -0.006, -0.039),
                ],
                y,
                [0.042 - 0.010 * slope, 0.008],
                0.45,
                [0.04, 0.05],
                0.,
            );
            add(
                "trap_lower",
                "thorax",
                Pennate,
                [
                    point(low, vec3(s * 0.004, 0.659, 0.064)),
                    trunk(0.105, 0.713, 0.099),
                    trunk(0.19, 0.749 - 0.40 * drop, 0.103),
                    scap(-breadth * 0.39, -0.016, -0.077),
                ],
                out,
                [0.035, 0.009],
                0.56,
                [0.13, 0.08],
                0.,
            );
            add(
                "latissimus",
                "thorax",
                Convergent,
                [
                    point(
                        lumbar,
                        vec3(s * pelvis.x.abs() * 0.52, pelvis.y + 0.042, 0.056),
                    ),
                    point(low, vec3(s * breadth * 0.37, 0.640, 0.067)),
                    trunk(0.69, 0.763, 0.085),
                    a(0.215, -0.012, 0.001),
                ],
                out,
                [0.044, 0.012],
                0.43,
                [0.20, 0.115],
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
                let v = v - drop;
                add(
                    id,
                    "shoulder",
                    Convergent,
                    [
                        point(blade, vec3(s * breadth * 0.39, v, z)),
                        point(
                            blade,
                            vec3(
                                s * breadth * 0.65,
                                v + 0.006,
                                z + if id == "infraspinatus" { 0.015 } else { 0. },
                            ),
                        ),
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
                    point(blade, (h - out * 0.005 + y * 0.016).lerp(acromion, slope)),
                    a(-0.04 - 0.03 * slope, 0.029, 0.004),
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
                    a(0.58, 0.006, 0.010),
                    a(0.82, 0., 0.014),
                    b(0.07, -0.004, 0.009),
                ],
                out,
                [0.0155, 0.0095],
                0.54,
                [0.06, 0.18],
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
                        // Converge above the elbow, leaving the distal tendon
                        // between the pronator and the brachioradialis.
                        a(0.66, x * 0.82, 0.041),
                        b(0.11, 0.004, 0.008),
                    ],
                    out,
                    [0.012, 0.015],
                    0.53,
                    [0.16, 0.23],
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
                let (depth, peak, run) = if t > 0.3 {
                    (0.016, 0.52, 0.21)
                } else if t > 0. {
                    (0.028, 0.39, 0.29)
                } else {
                    (0.033, 0.49, 0.26)
                };
                add(
                    id,
                    "arm",
                    Pennate,
                    [
                        origin,
                        a(0.44 + t * 0.4, x * 1.33, -depth),
                        a(0.71 + t * 0.23, x * 1.18, -depth),
                        b(0., x * 0.47, -0.016),
                    ],
                    out,
                    [0.014, 0.012],
                    peak,
                    [0.07, run],
                    0.6,
                );
            }
            add(
                "anconeus",
                "forearm",
                Convergent,
                [
                    a(0.972, 0.012, -0.003),
                    b(0.035, 0.015, -0.012),
                    b(0.15, 0.009, -0.016),
                    b(0.24, -0.004, -0.009),
                ],
                out,
                [0.007, 0.004],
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
                    a(0.77, 0.012, 0.003),
                    b(0.115, 0.035, 0.016),
                    b(0.44, 0.020, 0.024),
                    wrist,
                ],
                f,
                [0.011, 0.010],
                0.36,
                [0.115, 0.405],
                0.52,
            );
            add(
                "pronator",
                "forearm",
                Parallel,
                [
                    a(0.97, -0.012, 0.003),
                    b(0.15, -0.018, 0.029),
                    b(0.31, 0.008, 0.029),
                    b(0.47, 0.009, 0.002),
                ],
                out,
                [0.0085, 0.007],
                0.45,
                [0.08, 0.11],
                0.15,
            );
            // Cross the proximal flexors from the medial epicondyle.
            // The dorsal extensors follow a flatter arc round the radius.
            // Stagger the musculotendinous junctions. The radial group
            // narrows earlier than the ulnar flexor along the medial edge.
            for (id, x, z, peak, radius, distal) in [
                ("flexor_radial", 0.006, 0.022, 0.30, 0.008, 0.42),
                ("flexor_digits", -0.006, 0.018, 0.39, 0.010, 0.34),
                ("flexor_ulnar", -0.019, 0.009, 0.36, 0.009, 0.29),
                ("extensor_radial", 0.020, -0.009, 0.26, 0.009, 0.43),
                ("extensor_digits", 0.003, -0.021, 0.35, 0.011, 0.37),
                ("extensor_ulnar", -0.014, -0.016, 0.33, 0.008, 0.33),
            ] {
                let start = if z > 0. { -0.014 } else { 0.014 };
                add(
                    id,
                    "forearm",
                    Fusiform,
                    [
                        a(0.989, start, z * 0.24),
                        b(0.11, x * 1.45 + start * 0.36, z * 1.48),
                        b(0.51, x, z * 1.08),
                        wrist,
                    ],
                    out,
                    [radius, radius * 0.95],
                    peak,
                    [0.105, distal],
                    0.12,
                );
            }
        }
        if !full_body {
            for arm in &self.arms {
                self.seat_wrist(&mut all, arm, recipe);
            }
        }
        all
    }
}

impl Body {
    /// Extra attachment landmarks for the upper-body study. Preserve the
    /// original skeletal recipe and its pivot order.
    pub(super) fn refine_girdle(&mut self, recipe: &Recipe) {
        for &Arm {
            blade,
            upper,
            lower,
            side,
            ..
        } in &self.arms
        {
            let h = self.at(upper);
            let e = self.at(lower);
            let x = Vec3::X * side;
            let y = Vec3::Y;
            let z = Vec3::Z;
            let unit = 0.001 * recipe.bone_girth;
            let r = |a, b, c| vec3(a, b, c) * unit;
            // Scapular spine, acromion and curved anterior coracoid.
            let spine = h - x * h.x.abs() * 0.58 + z * 0.075 - y * 0.021;
            let socket = h - x * unit * 13.;
            self.shape.arch(
                blade,
                [
                    spine,
                    h - x * 0.034 + z * 0.069,
                    h + z * 0.029 + y * (0.022 - 0.009 * recipe.shoulder_slope),
                    recipe.acromion(h),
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
            }
            self.shape
                .oval(lower, e + z * unit * 10. - x * unit * 4., r(6., 9., 6.5));
            self.shape
                .oval(lower, e - y * unit * 8. + x * unit * 8., r(6., 4., 6.));
        }
    }
}
