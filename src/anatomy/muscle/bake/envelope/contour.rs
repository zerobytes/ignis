//! Fascial tension bridges valleys between adjacent compartments. Profiles
//! in the bind frame give the broad contour while the sampled anatomy
//! supplies the local relief and its deformation controls.
use super::*;
use glam::{Vec2, Vec4, vec4};
use sections::smooth;

// Rows specify height, half breadth, half depth and lateral / sagittal
// offsets in thousandths of stature. Limit the tangents independently:
// a thin wrist or a short segment must not overshoot its neighbours.
type Row = [f32; 5];
fn profile(rows: &[Row], y: f32) -> Vec4 {
    let n = rows.len();
    let j = rows.partition_point(|r| r[0] < y).clamp(1, n - 1);
    let i = j - 1;
    let value = |k: usize| {
        let [_, a, b, c, d] = rows[k];
        vec4(a, b, c, d)
    };
    let slope = |k: usize| (value(k + 1) - value(k)) / (rows[k + 1][0] - rows[k][0]);
    let tangent = |k: usize| {
        if k == 0 || k + 1 == n {
            return Vec4::ZERO;
        }
        let a = slope(k - 1);
        let b = slope(k);
        (a.signum() + b.signum()) * 0.5 * a.abs().min(b.abs())
    };
    let span = rows[j][0] - rows[i][0];
    let t = ((y - rows[i][0]) / span).clamp(0., 1.);
    value(i).lerp(value(j), smooth(t))
        + span * t * (1. - t) * ((1. - t) * tangent(i) - t * tangent(j))
}
pub(super) fn union(a: f32, b: f32, r: f32) -> f32 {
    a.max(b) + (r - (a - b).abs()).max(0.).powi(2) / (4. * r)
}
pub(super) fn waist_level(hip: f32) -> f32 {
    hip + (0.666 - hip) * 0.66
}
fn bell(t: f32) -> f32 {
    (-t * t).exp()
}

struct Section {
    p: Vec4,
    joint: usize,
    round: f32,
}
impl Section {
    fn field(&self, x: f32, z: f32) -> f32 {
        let [a, b, u, v] = self.p.to_array();
        let i = ((x - u) / a).powi(2);
        let j = ((z - v) / b).powi(2);
        // Slightly flatter than an ellipse over broad muscle groups.
        let r = (i + j - self.round * i * j / (i + j + 0.0001)).sqrt();
        (1. - r) * a.min(b)
    }
}

// Front and rear zero crossings of the padded anatomy, in thousandths
// of stature. Unlike the raw ellipsoid field these depths are independent
// of the thinnest radius of the muscle supporting a given section.
struct Support(Vec<Vec2>);
impl Support {
    fn sample(grid: &Grid, hip: f32, calf: f32) -> Self {
        let mut surface = vec![Vec2::ZERO; NX * NY];
        for iy in 0..NY {
            let y = 1000. * (LO.y + iy as f32 * DX);
            if !(hip - 25. ..=855.).contains(&y) && !(0. ..=calf).contains(&y) {
                continue;
            }
            for ix in 0..NX {
                if (LO.x + ix as f32 * DX).abs() > 0.18 {
                    continue;
                }
                let depth = |k: usize| grid.field[index(ix, iy, k)];
                let crossing = |a: usize, b: usize| {
                    let t = depth(a) / (depth(a) - depth(b));
                    1000. * (LO.z + DX * (a as f32 + t * (b as f32 - a as f32)))
                };
                if let Some(first) = (1..NZ - 1).find(|&k| depth(k) > 0.) {
                    let last = (first..NZ - 1).rev().find(|&k| depth(k) > 0.).unwrap();
                    if depth(first - 1) <= 0. && depth(last + 1) <= 0. {
                        surface[iy * NX + ix] =
                            Vec2::new(-crossing(first, first - 1), crossing(last, last + 1));
                    }
                }
            }
        }
        Self(surface)
    }

    // Spread the local support with increasing fat thickness. Average
    // positions, not distance to a generic waist, preserving broad masses.
    fn filtered(&self, ix: usize, iy: usize, fat_mm: f32) -> Vec2 {
        let here = self.0[iy * NX + ix];
        if here == Vec2::ZERO {
            return here;
        }
        let radius = (1. + fat_mm / (DX * 1800.)).min(10.);
        let n = radius.ceil() as usize;
        let mut sum = Vec2::ZERO;
        let mut weight = 0.;
        for j in iy.saturating_sub(n)..=(iy + n).min(NY - 1) {
            for i in ix.saturating_sub(n)..=(ix + n).min(NX - 1) {
                let r2 = i.abs_diff(ix).pow(2) + j.abs_diff(iy).pow(2);
                let w = (1. - r2 as f32 / radius.powi(2)).max(0.);
                let p = self.0[j * NX + i];
                if p != Vec2::ZERO {
                    sum += p * w;
                    weight += w;
                }
            }
        }
        sum / weight
    }
}

impl Grid {
    // The adductors fill the proximal inner thigh even when individual
    // bellies are indistinct. Sample the padded medial wall across a strip
    // around the femur, then average along its length before contouring.
    fn medial_wall(&self, knee: f32, hip: f32) -> [[f32; 2]; NY] {
        let mut rows = [[0.; 2]; NY];
        let mid = NX / 2;
        let stride = 1000. * DX;
        let centre = (-LO.z / DX).round() as usize;
        for (iy, row) in rows.iter_mut().enumerate() {
            let y = LO.y * 1000. + iy as f32 * stride;
            if !(knee..hip).contains(&y) {
                continue;
            }
            for (side, x) in row.iter_mut().enumerate() {
                let mut samples = 0;
                for iz in centre - 8..=centre + 8 {
                    let depth = |i| self.field[index(i, iy, iz)];
                    let mut prev = depth(mid);
                    for k in 0..NX / 4 {
                        let d = depth(if side == 0 { mid + k } else { mid - k });
                        if d > 0. {
                            let t = if k == 0 { 0. } else { d / (d - prev) };
                            *x += (k as f32 - t) * stride;
                            samples += 1;
                            break;
                        }
                        prev = d;
                    }
                }
                *x = if samples == 0 {
                    180.
                } else {
                    *x / samples as f32
                };
            }
        }
        rows
    }

    pub(super) fn contour(
        &mut self,
        body: &Body,
        input: &Input,
        env: &Envelope,
        arms: &[arm::Mantle; 2],
        back: &[arm::Mantle; 2],
    ) -> shoulder::Axillae {
        let mut axillae = shoulder::Axillae::default();
        let recipe = &input.recipe;
        let settings = &input.settings;
        let h = recipe.hip_ratio * 1000.;
        let half = recipe.pelvis_ratio * 500.;
        let shoulder = recipe.shoulder_ratio * 500.;
        let knee = body.at(body.supports[0].lower).y * 1000.;
        let bulk = |zone: &str| settings.regional_volume(zone).sqrt() - 1.;
        let pad = |zone: &str| 1000. * env.thickness(zone);
        let neck = (bulk("neck") * 19. + pad("neck") * 0.55).clamp(-10., 32.);
        let hip = half + 37. + bulk("pelvis") * 19. + pad("pelvis");
        let waist = settings.wall_span(half, shoulder) + bulk("abdomen") * 8. + pad("abdomen");
        let chest = shoulder * 0.856 + bulk("thorax") * 21. + pad("thorax");
        let belt = waist_level(recipe.hip_ratio) * 1000.;
        // The distance from hip to waist varies with leg length. Fit the
        // transition to the actual interval and iliac spread, instead of
        // leaving a fixed shelf 51 units above every hip.
        let flank = |t: f32| {
            let breadth = hip + (waist - hip) * smooth(t);
            breadth + half * (recipe.iliac_flare - 1.) * 4. * t * (1. - t)
        };
        let abdomen = pad("abdomen") + bulk("abdomen") * 9.;
        let thorax = pad("thorax") + bulk("thorax") * 22.;
        let seat = pad("pelvis") + bulk("pelvis") * 13.;
        let trunk = [
            [h - 73., 12., 13., 0., 4.],
            [h - 61., 39., 33., 0., 4.],
            [h - 39., hip * 0.84, 55. + seat, 0., 6.],
            [h - 13., hip, 62. + seat, 0., 6.],
            [h + (belt - h) * 0.26, flank(0.26), 62. + seat, 0., 5.],
            [h + (belt - h) * 0.62, flank(0.62), 57. + abdomen, 0., -3.],
            [belt, waist, 55. + abdomen, 0., -5.],
            [686., waist + (chest - waist) * 0.52, 63. + thorax, 0., -1.],
            [739., chest, 73. + thorax, 0., 0.],
            [773., chest * 1.023, 74. + thorax, 0., 1.],
            [802., chest * 0.99, 65. + thorax, 0., 3.],
            [822., chest * 0.918, 51. + thorax, 0., 5.],
            [
                839.,
                chest * 0.64 + neck * 0.56,
                42. + 0.64 * thorax,
                0.,
                6.,
            ],
            [857., 39. + neck * 1.11, 39. + neck * 0.87, 0., 4.],
            [875., 33.5 + neck, 37. + neck * 0.75, 0., 2.],
            [896., 32. + neck * 0.86, 36. + neck * 0.60, 0., -1.],
            [921., 31. + neck * 0.34, 34. + neck * 0.38, 0., -6.],
        ];
        let thigh = pad("thigh") + bulk("thigh") * 22.;
        let calf = pad("leg") + bulk("leg") * 16.;
        let femur = h - knee;
        let tibia = knee - 45.;
        // X is measured from the hip-knee-ankle line. The posterior
        // calf peaks higher than the anterior crest of the shin.
        let leg = [
            [29., 17., 23., 0., 0.],
            [46., 17. + calf * 0.27, 21. + calf * 0.36, 0., 0.],
            [
                45. + tibia * 0.12,
                15.6 + calf * 0.34,
                21.4 + calf * 0.45,
                0.,
                2.,
            ],
            [
                45. + tibia * 0.32,
                19. + calf * 0.65,
                25. + calf * 0.74,
                0.,
                6.,
            ],
            [45. + tibia * 0.57, 28. + calf, 35. + calf, 0., 12.],
            [45. + tibia * 0.68, 29. + calf, 36. + calf, -1., 13.],
            [
                45. + tibia * 0.87,
                24. + calf * 0.8,
                30. + calf * 0.84,
                -1.,
                9.,
            ],
            [knee, 25. + calf * 0.56, 30. + calf * 0.65, 0., 2.],
            [
                knee + femur * 0.11,
                26. + thigh * 0.71,
                31. + thigh * 0.70,
                0.,
                3.,
            ],
            [knee + femur * 0.32, 31. + thigh, 41. + thigh, 3., 1.],
            [knee + femur * 0.57, 36. + thigh, 47. + thigh, 5., -1.],
            [knee + femur * 0.78, 39. + thigh, 50. + thigh, 4., -2.],
            [h - 12., 38. + thigh, 46. + thigh, 2., 2.],
            [h + 21., 28. + thigh, 34. + thigh, 0., 5.],
            [h + 45., 8., 14., 0., 7.],
        ];
        let deltoid = pad("shoulder") + bulk("shoulder") * 26.;
        let biceps = pad("arm") + bulk("arm") * 23.;
        let forearm = pad("forearm") + bulk("forearm") * 19.;
        let wrist = recipe.hand_scale;
        let arm = [
            [431., 21., 8., 10., -11.],
            [450., 25., 10., 8., -10.],
            [469., 24., 13., 5., -6.],
            [
                493.,
                17. * wrist + forearm * 0.15,
                13. * wrist + forearm * 0.23,
                0.,
                0.,
            ],
            [
                519.,
                17. + (wrist - 1.) * 12. + forearm * 0.52,
                15. + (wrist - 1.) * 9. + forearm * 0.68,
                0.,
                0.,
            ],
            [562., 21. + forearm, 21. + forearm, 0., -2.],
            [593., 24. + forearm, 25. + forearm, 0., -2.],
            [614., 23. + forearm, 24. + forearm, 0., -2.],
            [638., 21. + forearm * 0.65, 21. + forearm * 0.64, 0., 0.],
            [666., 21. + biceps * 0.78, 24. + biceps * 0.76, 0., 1.],
            [714., 23. + biceps, 33. + biceps, 0., 0.],
            [749., 25. + biceps, 34. + biceps, 0., 0.],
            [783., 32. + deltoid, 38. + deltoid, 1., 1.],
            [806., 34. + deltoid, 36. + deltoid, 0., 3.],
            [824., 29. + deltoid * 0.82, 28. + deltoid, -4., 3.],
            [831., 21. + deltoid * 0.72, 18. + deltoid * 0.68, -10., 4.],
            [836., 8., 9., -16., 4.],
            [839., 1., 1., -19., 4.],
        ];

        let detail = |zone| env.transmission(settings, zone);
        let softness = 1. - detail("thigh");
        let medial = (softness > 0.).then(|| self.medial_wall(knee, h));
        let calf_base = 45. + 0.38 * tibia;
        let support = Support::sample(self, h, calf_base + 10.);
        for iy in 0..NY {
            let y = 1000. * (LO.y + iy as f32 * DX);
            if !(4.0..924.).contains(&y) {
                continue;
            }
            let spine = if y < h {
                0
            } else if y < 658. {
                ((y - h) / (658. - h) * 5.).round() as usize
            } else if y < 837. {
                5 + ((y - 658.) / 179. * 12.).round() as usize
            } else {
                17 + ((y - 837.) / 75. * 7.).round() as usize
            };
            let torso = Section {
                p: profile(&trunk, y),
                joint: spine,
                round: 0.51,
            };
            let line = |a, b| {
                let start = body.at(a) * 1000.;
                let end = body.at(b) * 1000.;
                let d = start.lerp(end, ((start.y - y) / (start.y - end.y)).clamp(0., 1.));
                vec4(0., 0., d.x.abs(), d.z)
            };
            let l = &body.supports[0];
            let a = &body.arms[0];
            let lower = profile(&leg, y)
                + if y > knee {
                    line(l.upper, l.lower)
                } else {
                    line(l.lower, l.end)
                };
            let mut legs = [lower; 2];
            if let Some(rows) = &medial {
                let u = (y - knee) / femur;
                let follow = softness * smooth((u - 0.20) / 0.36) * smooth((1. - u) / 0.24);
                if follow > 0. {
                    for (p, leg) in legs.iter_mut().zip(&body.supports) {
                        let side = usize::from(body.at(leg.upper).x < 0.);
                        let mut inner = 0.;
                        let mut weight = 0.;
                        for (j, row) in rows
                            .iter()
                            .enumerate()
                            .take(iy + 11)
                            .skip(iy.saturating_sub(10))
                        {
                            let w = (11 - j.abs_diff(iy)) as f32;
                            inner += w * row[side];
                            weight += w;
                        }
                        // Increase medial coverage without displacing the
                        // lateral contour or crossing the inter-leg gap.
                        let shift = follow * 0.5 * (p.z - p.x - inner / weight).clamp(0., 14.);
                        p.x += shift;
                        p.z -= shift;
                    }
                }
            }
            // Match the posterior section to the padded Achilles and
            // calcaneus independently on each side. Move centre and
            // radius equally so the anterior shin stays in place.
            if y < calf_base {
                let follow = smooth((calf_base - y) / (0.18 * tibia)) * smooth((y - 15.) / 16.);
                for (p, leg) in legs.iter_mut().zip(&body.supports) {
                    let x = body.at(leg.end).x.signum() * p.z * 0.001;
                    let ix = (((x - LO.x) / DX).round() as usize).min(NX - 1);
                    let back = support.filtered(ix, iy, env.adipose_mm("leg")).y;
                    if back > 0. {
                        let shift = 0.5 * follow * (back - p.w - p.y).clamp(-12., 12.);
                        p.y += shift;
                        p.w += shift;
                    }
                }
            }
            let shoulder_lift = (deltoid - 6.).max(0.) * 0.67 * smooth((y - 730.) / 85.);
            let upper = profile(&arm, y - shoulder_lift)
                + if y > body.at(a.lower).y * 1000. {
                    line(a.upper, a.lower)
                } else {
                    line(a.lower, a.wrist)
                };
            axillae.section(iy, torso.p.x, upper.z - upper.x, back, body);
            // Hand and shoulder keep their own transition surfaces.
            let arm_fit = smooth((y - 495.) / 27.) * smooth((779. - y) / 54.);
            let leg_cap = (h + 45. - y).min(150.);
            let torso_cap = y - h + 73.;
            let arm_cap = 839. - y;
            let hand_t = (495. - y) / wrist;
            let spread = recipe.arm_clearance * 1000.;

            let gap = smooth((h - 58. - y) / 22.);
            let fat = |zone| env.adipose_mm(zone);
            let blend = |a: f32, b: f32, t: f32| a + (b - a) * smooth(t);
            // Blend across the actual joint spans. Keep the knee, wrist,
            // ankle and neck landmarks even when belly relief is subtle.
            let calf_detail = blend(1., detail("leg"), (y - 75.) / (0.32 * tibia));
            let knee_detail = blend(calf_detail, 1., (y - knee + 0.17 * tibia) / (0.17 * tibia));
            let leg_detail = blend(knee_detail, detail("thigh"), (y - knee) / (0.17 * femur));
            let hip_detail = blend(
                leg_detail,
                0.32 + 0.68 * detail("pelvis"),
                (y - h + 80.) / 68.,
            );
            let trunk_detail = |zone| {
                let mid = blend(hip_detail, detail(zone), (y - h - 10.) / 50.);
                let chest = blend(mid, detail("thorax"), (y - 661.) / 57.);
                blend(chest, 1., (y - 805.) / 38.)
            };
            let anterior = trunk_detail("abdomen");
            let posterior = trunk_detail("lumbar");
            let wrist_detail = blend(1., detail("forearm"), (y - 495.) / 55.);
            let arm_detail = blend(wrist_detail, detail("arm"), (y - 620.) / 44.);
            let arm_detail = blend(arm_detail, detail("shoulder"), (y - 745.) / 44.);
            let front = blend(
                blend(fat("pelvis"), fat("abdomen"), (y - h - 10.) / 50.),
                fat("thorax"),
                (y - 661.) / 57.,
            );
            let rear = blend(fat("pelvis"), fat("lumbar"), (y - h - 10.) / 50.);
            let along = smooth((y - h) / 38.) * smooth((834. - y) / 31.);
            let mut wall = [Vec2::ZERO; NX];
            if along > 0. {
                for (ix, p) in wall.iter_mut().enumerate() {
                    *p = support.filtered(ix, iy, front);
                    if front != rear {
                        p.y = support.filtered(ix, iy, rear).y;
                    }
                }
            }
            for iz in 0..NZ {
                let z = 1000. * (LO.z + iz as f32 * DX);
                let body_detail = blend(anterior, posterior, (z + 18.) / 36.);
                // Preserve the chin anteriorly. Follow the nape to the skull
                // instead of ending all neck support in one transverse plane.
                let jaw = smooth((-z - 20.) / 35.);
                let mix =
                    smooth((920. - jaw * (8. + 46. * recipe.skull_scale) - y) / (29. - jaw * 13.));
                if z.abs() > 155. {
                    continue;
                }
                for (ix, surface) in wall.iter().enumerate() {
                    let x = 1000. * (LO.x + ix as f32 * DX).abs();
                    if x > shoulder + spread + 166. {
                        continue;
                    }
                    let i = index(ix, iy, iz);
                    let old = self.field[i] * 1000.;
                    let mut d = -200.;
                    let mut owner = torso.joint;
                    let side = usize::from((ix < NX / 2) != (body.arms[0].side < 0.));
                    if torso_cap > -20. {
                        d = torso.field(x, z).min(torso_cap);
                    }
                    if leg_cap > -20. {
                        let l = &body.supports[side];
                        let shin = Section {
                            p: legs[side],
                            joint: if y > knee {
                                l.upper
                            } else if y > 45. {
                                l.lower
                            } else {
                                l.end
                            },
                            round: 0.22,
                        };
                        let f = shin.field(x, z).min(leg_cap);
                        if f > d {
                            owner = shin.joint
                        }
                        d = union(d, f, 19.);
                    }
                    let mut detail = body_detail;
                    let mut fitted = 0.;
                    let mut influence = mix;
                    if y < 80. {
                        // Longitudinal sections across the arch. Merge the
                        // instep with the ankle before introducing the toes.
                        let lateral = x - body.at(l.end).x.abs() * 1000.;
                        let u = smooth((16. - z) / 70.);
                        let width = 18. + 9. * u + 0.44 * pad("foot");
                        let top = 46. - 23. * u;
                        let arch = bell((z + 16.) / 21.) * smooth(-lateral / 17.) * 5.;
                        let half_height = (top - arch) * 0.5;
                        // Both sections already include the calcaneus. At
                        // the rear, continue the sole arc up to the tendon
                        // instead of adding the two padded volumes together.
                        let rear = smooth((z - 17.) / 15.);
                        let heel = (z - 17.).max(0.) / (25. + pad("foot"));
                        let dy = y - arch - half_height;
                        // The two halves share a vertical tangent at the
                        // widest point. The upper arc rises more gradually.
                        let radius = if dy > 0. {
                            half_height + 11. * rear
                        } else {
                            half_height
                        };
                        let foot = (1.
                            - (heel * heel + (lateral / width).powi(2) + (dy / radius).powi(2))
                                .sqrt())
                            * half_height;
                        let sole = foot.min(z + 71.);
                        let ankle = d.min(y - 20.);
                        let instep = union(ankle, sole, 17.);
                        let posterior = blend(sole, ankle, (dy - 3.) / 24.);
                        d = instep + rear * (posterior - instep);
                        influence *= smooth((y - 4.) / 13.);
                    }
                    if arm_cap + shoulder_lift > -15. && hand_t < 67. {
                        let a = &body.arms[side];
                        let limb = Section {
                            p: upper,
                            joint: if y > 638. {
                                a.upper
                            } else if y > 495. {
                                a.lower
                            } else {
                                a.wrist
                            },
                            round: 0.25,
                        };
                        let mut f = limb.field(x, z);
                        if arm_fit > 0.
                            && (x - upper.z).abs() < 110.
                            && (z - upper.w).abs() < 110.
                            && let Some(hull) = arms[side].field(iy, x * a.side, z)
                        {
                            // Bridge intermuscular valleys on the actual
                            // support plane. Keep local relief in thin tissue.
                            let groove = (hull - old).clamp(0., 5.) * arm_detail * 0.85;
                            f += arm_fit * (hull - groove - f);
                            fitted = arm_fit * smooth((f - d + 6.) / 12.);
                        }
                        if hand_t > -8. {
                            let root = body.at(a.wrist) * 1000.;
                            let palm = super::extremities::palm(
                                (x - root.x.abs()) / wrist,
                                hand_t,
                                (z - root.z) / wrist,
                            ) * wrist;
                            f += (palm - f) * smooth((hand_t + 8.) / 21.);
                        }
                        // Use relative support distances to follow the arm
                        // without imposing a vertical seam down the trunk.
                        detail = blend(body_detail, arm_detail, (f - d + 18.) / 36.);
                        let blend = smooth((67. - hand_t) / 14.);
                        if f > d {
                            owner = limb.joint
                        }
                        influence *=
                            1. - (1. - blend) * smooth((x - shoulder - spread - 35.) / 20.);
                        d = union(
                            d,
                            f.min(arm_cap + shoulder_lift),
                            4. + 24. * smooth((y - 719.) / 67.),
                        );
                    }
                    if hand_t >= 67. && x > shoulder + spread + 55. {
                        continue;
                    }
                    let relief = 0.66 + 0.30 * env.definition - 0.10 * env.smoothing;
                    // Let the tendon paths drive the lower shin as soon as
                    // the envelope clears the ankle and foot supports.
                    let shin = 0.08 + 0.92 * smooth((y - 65.) / (0.31 * tibia));
                    let neck_detail = 1. - 0.86 * smooth((y - 817.) / 39.);
                    let palm_detail = 1.
                        - 0.84
                            * smooth((hand_t + 3.) / 24.)
                            * smooth((x - shoulder - spread - 37.) / 23.);
                    let relief = relief * shin * neck_detail * palm_detail * detail;
                    // Interpolate towards the actual padded support. Limit
                    // recession in deep voids and keep the contour as a
                    // guard against isolated insertions, especially at joints.
                    let depth = if z < 0. { surface.x } else { surface.y };
                    let coverage = along
                        * smooth((torso.p.x - x) / 32.)
                        * smooth((depth - 25.) / 25.)
                        * smooth((z.abs() - 20.) / 22.);
                    let support = old + coverage * (depth - z.abs() - old);
                    let travel = (support - d).clamp(-10., 24. + 20. * coverage);
                    // Arm relief is already measured from its padded field.
                    let mut target = d + travel * relief * (1. - fitted);
                    // Carry the free edge of the latissimus around the ribs.
                    // Its lateral projection can exceed the thoracic profile
                    // even where the front/back depth samples fade to zero.
                    if (636.0..782.).contains(&y)
                        && x > shoulder * 0.42
                        && z > 0.
                        && let Some(wing) = back[side].field(iy, x * body.arms[side].side, z)
                    {
                        let follow = smooth((y - 636.) / 64.)
                            * (0.30 + 0.70 * posterior)
                            * smooth((782. - y) / 42.)
                            * smooth((x - shoulder * 0.42) / 35.)
                            * smooth(z / 32.);
                        target += follow * (union(target, wing, 14.) - target);
                    }
                    // Leave the inner arm free below the posterior fold.
                    if (571.0..735.).contains(&y) {
                        target = axillae.separate(iy, side, x, y, z, target);
                    }
                    if y < h - 58. && x < 12. {
                        target = target.min(x - 2.3 + (1. - gap) * 20.);
                    }
                    if (old < -3. || y < 45.) && target > -6. && influence > 0.5 {
                        self.joint[i] = owner as u8;
                    }
                    self.field[i] = (old + (target.clamp(-12., 18.) - old) * influence) * 0.001;
                }
            }
        }
        axillae
    }
}

// Small depressions and crests crossing several muscle groups. Move the
// finished surface rather than filling the intermuscular gaps a second time.
pub(super) fn landmarks(mesh: &mut Geometry, body: &Body, input: &Input) {
    let r = &input.recipe;
    let h = r.hip_ratio * 1000.;
    let waist = waist_level(r.hip_ratio) * 1000.;
    let half = r.shoulder_ratio * 500.;
    let s = r.scale_m * 0.001;
    for v in &mut mesh.positions {
        let x = v[0].abs() / s;
        let y = v[1] / s;
        let z = v[2] / s;
        if (y - 45.).abs() < 34. {
            let lateral = x - 1000. * body.at(body.supports[0].end).x.abs();
            let level = if lateral > 0. { 40. } else { 49. };
            let ankle =
                bell((y - level) / 10.) * bell((z - 11.) / 10.) * smooth((lateral.abs() - 7.) / 9.);
            v[0] += s * v[0].signum() * lateral.signum() * 2.2 * ankle;
        }
        if y < h - 98. || y > 862. || x > half * 1.12 {
            continue;
        }
        if z < -28. {
            let dimple = bell(x / 4.4) * bell((y - waist + 13.) / 6.4);
            v[2] += s * smooth((-z - 28.) / 28.) * 4.1 * dimple;
        } else if z > 25. {
            let mask = smooth((z - 25.) / 27.);
            let spine = bell(x / 8.) * bell((y - 701.) / 126.);
            let seat = bell((y - h + 14.) / 43.);
            let cleft = bell(x / 8.) * seat;

            v[2] += s * mask * (-12. * cleft - 4.1 * spine);
        }
    }
}
