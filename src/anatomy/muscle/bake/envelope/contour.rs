//! Fascial tension bridges valleys between adjacent compartments. Profiles
//! in the bind frame give the broad contour while the sampled anatomy
//! supplies the local relief and its deformation controls.
use super::*;
use glam::{Vec4, vec4};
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

impl Grid {
    pub(super) fn contour(&mut self, body: &Body, input: &Input, env: &Envelope) {
        let recipe = &input.recipe;
        let settings = &input.settings;
        let h = recipe.hip_ratio * 1000.;
        let half = recipe.pelvis_ratio * 500.;
        let shoulder = recipe.shoulder_ratio * 500.;
        let knee = body.at(body.supports[0].lower).y * 1000.;
        let volume = settings.build.mass() * settings.volume.unwrap_or(1.);
        let bulk =
            |zone: &str| (volume * settings.regions.get(zone).copied().unwrap_or(1.)).sqrt() - 1.;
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
            let shoulder_lift = (deltoid - 6.).max(0.) * 0.67 * smooth((y - 730.) / 85.);
            let upper = profile(&arm, y - shoulder_lift)
                + if y > body.at(a.lower).y * 1000. {
                    line(a.upper, a.lower)
                } else {
                    line(a.lower, a.wrist)
                };
            let leg_cap = (h + 45. - y).min(150.);
            let torso_cap = y - h + 73.;
            let arm_cap = 839. - y;
            let hand_t = (495. - y) / wrist;
            let spread = recipe.arm_clearance * 1000.;

            let gap = smooth((h - 58. - y) / 22.);
            let relief = (0.63 - 0.30 * env.smoothing) * (1. - 0.32 * (env.fat_mm / 22.));
            for iz in 0..NZ {
                let z = 1000. * (LO.z + iz as f32 * DX);
                // Preserve the chin anteriorly. Follow the nape to the skull
                // instead of ending all neck support in one transverse plane.
                let jaw = smooth((-z - 20.) / 35.);
                let mix =
                    smooth((920. - jaw * (8. + 46. * recipe.skull_scale) - y) / (29. - jaw * 13.));
                if z.abs() > 155. {
                    continue;
                }
                for ix in 0..NX {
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
                            p: lower,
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
                        let foot = (1.
                            - ((lateral / width).powi(2)
                                + ((y - arch - half_height) / half_height).powi(2))
                            .sqrt())
                            * half_height;
                        let sole = foot.min(z + 71.).min(37. - z);
                        d = union(d.min(y - 20.), sole, 17.);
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
                        if hand_t > -8. {
                            let root = body.at(a.wrist) * 1000.;
                            let palm = super::extremities::palm(
                                (x - root.x.abs()) / wrist,
                                hand_t,
                                (z - root.z) / wrist,
                            ) * wrist;
                            f += (palm - f) * smooth((hand_t + 8.) / 21.);
                        }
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
                    // Retain a bounded fraction of the measured support.
                    // Saturation keeps isolated attachment tips from breaking
                    // the long contour or punching holes through thin regions.
                    let detail = old.clamp(-6., 8.);
                    let shin = 0.08 + 0.92 * smooth((y - 89.) / 95.);
                    let neck_detail = 1. - 0.86 * smooth((y - 817.) / 39.);
                    let palm_detail = 1.
                        - 0.84
                            * smooth((hand_t + 3.) / 24.)
                            * smooth((x - shoulder - spread - 37.) / 23.);
                    let relief = relief * shin * neck_detail * palm_detail;
                    let mut target = d * (1. - relief) + detail * relief;
                    // Maintain a channel below the axilla even for heavy builds.
                    if (571.0..735.).contains(&y) {
                        let seam = (torso.p.x + upper.z - upper.x) * 0.5;
                        let open = smooth((735. - y) / 21.) * smooth((y - 571.) / 31.);
                        target = target.min((x - seam).abs() - 2.65 + (1. - open) * 19.);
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
    }
}

// Small depressions and crests crossing several muscle groups. Move the
// finished surface rather than filling the intermuscular gaps a second time.
pub(super) fn landmarks(mesh: &mut Geometry, body: &Body, input: &Input, env: &Envelope) {
    let r = &input.recipe;
    let h = r.hip_ratio * 1000.;
    let waist = waist_level(r.hip_ratio) * 1000.;
    let half = r.shoulder_ratio * 500.;
    let definition = (0.12 + 2.05 * env.definition) / (1. + env.thickness("abdomen") * 60.);
    let mass = (input.settings.build.mass() * input.settings.volume.unwrap_or(1.)).sqrt();
    let pec_lift = (mass
        * input
            .settings
            .regions
            .get("thorax")
            .copied()
            .unwrap_or(1.)
            .sqrt()
        - 1.)
        .max(0.);
    let s = r.scale_m * 0.001;
    let knee = body.at(body.supports[0].lower) * 1000.;
    let hip = body.at(body.supports[0].upper) * 1000.;
    let elbow = body.at(body.arms[0].lower) * 1000.;
    let shoulder = body.at(body.arms[0].upper) * 1000.;
    let (kx, ky) = (knee.x.abs(), knee.y);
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
        if (y - ky).abs() < 68. && z < -27. {
            let patella = bell((x - kx) / 14.) * bell((y - ky) / 18.);
            let medial = bell((x - kx + 14.) / 14.) * bell((y - ky - 32.) / 20.);
            v[2] -= s * smooth((-z - 27.) / 18.) * (5.2 * patella + 3.3 * medial);
        }
        // Follow the limb centre lines as the hips and arm span change.
        if (ky..h).contains(&y) && x < half + 18. && z < -15. {
            let t = (y - ky) / (h - ky);
            let dx = x - knee.lerp(hip, t).x.abs();
            let sweep = bell((dx - 17. * t) / 14.) * bell((t - 0.50) / 0.29);
            let outer = bell((dx - 32.) / 15.) * bell((t - 0.42) / 0.28);
            let mask = smooth((-z - 15.) / 24.) * smooth((h - y) / 40.) * smooth((y - ky) / 35.);
            v[2] -= s * definition * mask * (4.3 * sweep + 3.2 * outer);
        }
        if y > elbow.y && y < shoulder.y + 35. && x > half * 0.75 {
            let t = ((y - elbow.y) / (shoulder.y - elbow.y)).clamp(0., 1.);
            let centre = elbow.lerp(shoulder, t);
            let dx = x - centre.x.abs();
            let dz = z - centre.z;
            let mask = smooth((x - half * 0.75) / 26.)
                * smooth((y - elbow.y) / 28.)
                * smooth((shoulder.y + 35. - y) / 36.);
            let belly = bell((dx + 3.) / 21.) * bell((t - 0.42) / 0.25);
            let cap = bell((dx - 15.) / 28.) * bell((t - 0.88) / 0.20);
            v[2] -= s * definition * mask * smooth((-dz - 10.) / 18.) * (6.3 * belly + 4.8 * cap);
            v[0] += s
                * definition
                * mask
                * v[0].signum()
                * smooth((dx - 10.) / 19.)
                * (3.6 * bell((t - 0.42) / 0.23) + 4.7 * bell((t - 0.9) / 0.19));
        }
        if y < h - 98. || y > 862. || x > half * 1.12 {
            continue;
        }
        let width = x / half;
        if z < -28. {
            let mask = smooth((-z - 28.) / 28.) * smooth((1.05 - width) / 0.33);
            // Linea alba, umbilicus and the lower borders of the pectorals.
            let midline = bell(x / 5.5) * bell((y - 692.) / 99.);
            let dimple = bell(x / 4.4) * bell((y - waist + 13.) / 6.4);
            let arc = 718. + 55. * (width - 0.36).powi(2);
            let lower = bell((y - arc) / 7.) * bell((width - 0.45) / 0.43);
            let pec = bell((y - 753.) / 34.) * bell((width - 0.43) / 0.40);
            let sternum = bell(x / 9.) * bell((y - 765.) / 44.);
            let clavicle =
                bell((y - 817. + 5. * (width * 4.).sin()) / 5.) * bell((width - 0.40) / 0.42);
            let ab = bell((x - 20.) / 19.)
                * (bell((y - 684.) / 16.) + bell((y - 649.) / 16.) + bell((y - 613.) / 16.));
            let groin = bell((y - h + 2. - x * 0.69) / 7.) * bell((x - 48.) / 21.);
            v[2] += s
                * mask
                * (definition
                    * (1.7 * midline + 3.2 * lower + 3.1 * sternum
                        - (4.3 + 8. * pec_lift) * pec
                        - 2.1 * clavicle
                        - 3.6 * env.definition * ab
                        + 2.2 * groin)
                    + 4.1 * dimple);
        } else if z > 25. {
            let mask = smooth((z - 25.) / 27.);
            let spine = bell(x / 8.) * bell((y - 701.) / 126.);
            let seat = bell((y - h + 14.) / 43.);
            let cleft = bell(x / 8.) * seat;
            let cheek = bell((x - r.pelvis_ratio * 365.) / 33.) * seat;
            v[2] += s * mask * (8.2 * cheek - 12. * cleft - 4.1 * spine);
        }
    }
}
