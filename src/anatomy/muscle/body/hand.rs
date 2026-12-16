//! Intrinsic bellies and extrinsic tendon runs in the same bind frame as
//! the carpus. Positive local X is radial and positive depth is palmar.
use super::*;

impl Body {
    pub(super) fn hand(&self, a: &mut Atlas, arm: &Arm, scale: f32) {
        let begin = a.out.len();
        a.zone = "hand";
        let w = self.at(arm.wrist);
        let mid = self.landmark(&format!("midcarpal_{}", a.suffix));
        let rays: [Joint; 5] =
            std::array::from_fn(|i| self.landmark(&format!("fore_{}_digit_{}_1", a.suffix, i + 1)));
        let [thumb, index, middle, _, little] = rays;
        let x = Vec3::X * a.side;
        let unit = 0.001 * scale;
        let delta = |r, y, z| (x * r - Vec3::Y * y - Vec3::Z * z) * unit;
        let palm = |r, y, z| anchor(mid, w + delta(r, y, z));
        let shaft = |j, t, r, z| anchor(j, self.at(j).lerp(self.at(j + 1), t) + delta(r, 0., z));
        let head = |j, r, z| anchor(j + 1, self.at(j + 1) + delta(r, 0., z));
        // Short muscles around the first and fifth rays. Move the insertion
        // with the proximal phalanx or shaft, never with the end of a finger.
        for (id, origin, belly, distal, end, width, depth) in [
            (
                "thenar",
                palm(9., 7., 7.),
                palm(15., 14., 14.),
                shaft(thumb, 0.68, 1.5, 4.3),
                head(thumb, 2., 1.8),
                5.1,
                3.1,
            ),
            (
                "flexor_pollicis_brevis",
                palm(6., 12., 9.),
                palm(10., 21., 15.),
                shaft(thumb, 0.78, -4., 4.),
                head(thumb, -1., 3.),
                4.4,
                3.1,
            ),
            (
                "opponens_pollicis",
                palm(8., 10., 7.),
                palm(14., 17., 10.),
                shaft(thumb, 0.51, 2., 1.5),
                shaft(thumb, 0.91, 2., 1.),
                4.1,
                3.4,
            ),
            (
                "adductor_pollicis_oblique",
                palm(3., 16., 6.),
                palm(6., 26., 13.),
                shaft(thumb, 0.78, -7., 1.),
                head(thumb, -3., 1.),
                5.1,
                3.2,
            ),
            (
                "adductor_pollicis_transverse",
                shaft(middle, 0.84, 0., 3.),
                shaft(index, 0.74, -3., 7.),
                shaft(thumb, 0.93, -6., 0.),
                head(thumb, -3., 0.),
                4.5,
                2.9,
            ),
            (
                "hypothenar",
                palm(-10., 6., 9.),
                palm(-17., 17., 12.),
                shaft(little, 0.79, -6., 4.),
                head(little, -3., 2.),
                4.9,
                4.1,
            ),
            (
                "flexor_digiti_minimi_brevis",
                palm(-6., 12., 10.),
                palm(-8., 24., 17.),
                shaft(little, 0.87, 1., 6.),
                head(little, 0., 3.),
                3.6,
                3.2,
            ),
            (
                "opponens_digiti_minimi",
                palm(-5., 12., 8.),
                palm(-10., 20., 11.),
                shaft(little, 0.65, -2., 2.),
                shaft(little, 0.93, -2., 0.),
                3.9,
                3.1,
            ),
        ] {
            let across = if id.starts_with("adductor") {
                Vec3::Y
            } else {
                x
            };
            a.slip(
                id,
                Pennate,
                [origin, belly, distal, end],
                across,
                [width, depth],
                if end.joint == thumb + 1 { 0.39 } else { 0.46 },
                [0.08, if end.joint == thumb + 1 { 0.22 } else { 0.13 }],
            );
        }
        for (i, pair) in rays.windows(2).enumerate() {
            let (r, u) = (pair[0], pair[1]);
            let (j, d) = if i < 2 { (u, 1.) } else { (r, -1.) };
            let web = |t| anchor(u, shaft(r, t, 0., -1.).p.lerp(shaft(u, t, 0., -1.).p, 0.53));
            let mut path = [
                web(0.02),
                web(0.32),
                shaft(j, 0.79, d * 6., -2.),
                head(j, d * 3., -1.),
            ];
            if i == 0 {
                path[1] = shaft(thumb, 0.66, -1., -4.);
                path[2] = shaft(index, 0.65, 8., -1.);
            }
            a.slip(
                &format!("interosseous_{}", i + 1),
                Pennate,
                path,
                x,
                if i == 0 { [5.6, 4.8] } else { [3.7, 3.1] },
                0.57,
                [0.06, 0.15],
            );
        }
        for (i, j) in rays.into_iter().enumerate().skip(1) {
            if j != middle {
                let d = if j == index { -1. } else { 1. };
                a.slip(
                    &format!("palmar_interosseous_{}", i + 1),
                    Pennate,
                    [
                        shaft(j, 0.08, 1.7 * d, 1.),
                        shaft(j, 0.36, 4. * d, 3.),
                        shaft(j, 0.78, 4. * d, 3.),
                        head(j, 3. * d, 0.),
                    ],
                    x,
                    [2.5, 2.3],
                    0.56,
                    [0.08, 0.17],
                );
            }
            a.slip(
                &format!("lumbrical_{i}"),
                Fusiform,
                [
                    shaft(j, 0.32, 0., 6.),
                    shaft(j, 0.59, 2.6, 8.),
                    shaft(j, 0.92, 4., 5.),
                    shaft(j + 1, 0.23, 2.45, -0.7),
                ],
                x,
                [1.9, 1.8],
                0.43,
                [0.07, 0.23],
            );
        }

        let origin = |a: &Atlas, stem: &str| {
            let id = format!("{stem}_{}", a.suffix);
            a.out[..begin]
                .iter()
                .find(|b| b.id == id)
                .expect("extrinsic hand muscle")
                .path[3]
        };
        // The other wrist runs insert on the carpus or the metacarpal
        // bases. Continue the palmaris as the proximal palmar fascia.
        for (stem, via, end, r) in [
            (
                "flexor_radial",
                palm(9., 8., 9.),
                shaft(index, 0.07, 0., 2.),
                1.35,
            ),
            ("flexor_ulnar", palm(-11., 4., 8.), palm(-10., 8., 9.), 1.38),
            (
                "extensor_radial",
                palm(9., 8., -5.),
                shaft(index, 0.06, 0., -2.),
                1.12,
            ),
            (
                "extensor_ulnar",
                palm(-11., 8., -4.),
                shaft(little, 0.12, -1., -2.),
                1.08,
            ),
            (
                "palmaris_longus",
                palm(0., 14., 12.5),
                palm(2., 34., 13.),
                1.,
            ),
        ] {
            let start = origin(a, stem);
            a.add(
                &format!("{stem}_insertion"),
                Tendon,
                [start, via, via, end],
                x,
                [r, 0.85],
                0.5,
                [0.1, 0.1],
            );
            a.out.last_mut().unwrap().route = vec![via];
        }
        for (f, j) in rays.into_iter().enumerate() {
            let digit = f + 1;
            let last = if f == 0 { 2 } else { 3 };
            let girth = [1.13, 1., 1.03, 0.95, 0.84][f];
            let run =
                |a: &mut Atlas, name: &str, flex: bool, stop: usize, branch: f32, width: f32| {
                    let sign = if flex { 1. } else { -1. };
                    let stem = if flex { "flexor" } else { "extensor" };
                    let group = if f == 0 { "pollicis" } else { "digits" };
                    let origin = origin(a, &format!("{stem}_{group}"));
                    // Stay close to the carpal arch before the rays diverge.
                    // The long thumb extensor crosses the radial extensors on
                    // the dorsal side before wrapping onto the first ray.
                    let mut guides = match (f, flex) {
                        (0, false) => vec![palm(8., 6., -6.), palm(15., 12., 1.)],
                        (0, true) => vec![palm(6.5, 9., 10.)],
                        (_, true) => vec![palm((2.5 - f as f32) * 2.25, 9., 10.)],
                        (_, false) => vec![palm((2.5 - f as f32) * 3.7, 9., -4.6)],
                    };
                    let offset = |i: usize, part: f32| {
                        let joint = j + i;
                        let start = self.at(joint);
                        let end = if i == last {
                            self.digits.iter().find(|d| d.joint == joint).unwrap().end
                        } else {
                            self.at(joint + 1)
                        };
                        let along = (end - start).normalize();
                        let normal = Vec3::NEG_Z.reject_from_normalized(along).normalize();
                        let lateral = x
                            .reject_from_normalized(along)
                            .reject_from_normalized(normal)
                            .normalize();
                        let split = if i == 0 {
                            0.
                        } else {
                            branch * ((i as f32 - 1. + part) * 1.6).clamp(0., 1.)
                        };
                        let height = if flex {
                            [6., 4.8, 3.9, 3.3]
                        } else {
                            [5., 4.4, 3.6, 3.]
                        };
                        let dz = height[i] * (1. - 0.35 * split.abs());
                        let dx = split * if i == last { 1.2 } else { 2.7 };
                        anchor(
                            joint,
                            start.lerp(end, part)
                                + (normal * dz * sign + lateral * dx) * unit * girth,
                        )
                    };
                    // Leave space on the concave side of each hinge.
                    // Two guides right at the crease cross at full flexion.
                    // Dorsal bands instead track the convex joint surface.
                    for k in 0..stop {
                        if flex {
                            guides.push(offset(k, 0.39));
                            guides.push(offset(k, if k == 0 { 0.78 } else { 0.63 }));
                        } else {
                            guides.push(offset(k, 0.49));
                            guides.push(offset(k, 0.94));
                            guides.push(offset(k + 1, 0.06));
                        }
                    }
                    // Sink the terminal fibres into the near cortex rather
                    // than ending in free space parallel to the phalanx.
                    let t = if stop == last { 0.31 } else { 0.45 };
                    let mut end = offset(stop, t);
                    let start = self.at(end.joint);
                    let far = self
                        .digits
                        .iter()
                        .find(|d| d.joint == end.joint)
                        .unwrap()
                        .end;
                    let axis = start.lerp(far, t);
                    let inset = if stop == last { 1.12 } else { 1.62 };
                    end.p = axis + (end.p - axis).normalize() * inset * unit * girth;
                    let path = [origin, guides[0], guides[guides.len() - 1], end];
                    a.add(
                        &format!("{name}_{digit}"),
                        Tendon,
                        path,
                        x,
                        [width * girth, width * 0.66 * girth],
                        0.4,
                        [0.11, 0.14],
                    );
                    a.out.last_mut().unwrap().route = guides;
                };
            run(a, "finger_flexor", true, last, 0., 1.12);
            if f == 0 {
                run(a, "finger_extensor", false, last, 0., 1.05);
            } else {
                // Superficial flexor splits around the deep tendon. The
                // extensor hood has a central slip and paired lateral bands.
                run(a, "finger_fds_radial", true, 2, 1., 0.76);
                run(a, "finger_fds_ulnar", true, 2, -1., 0.76);
                run(a, "extensor_central", false, 2, 0., 1.13);
                run(a, "finger_extensor", false, 3, 1., 0.72);
                run(a, "extensor_ulnar", false, 3, -1., 0.72);
            }
        }
        for bundle in &mut a.out[begin..] {
            bundle.radii = bundle.radii.map(|r| r * unit);
        }
    }
}
