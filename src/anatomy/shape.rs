//! Bone sculpture in bind space. Sections are elliptical and follow a
//! transported frame so curved ribs and tapering shafts keep their roll.
use super::Joint;
use glam::{Quat, Vec3};

/// Shared centreline for a bone arch and its soft-tissue attachments.
pub(super) fn arch_point([a, b, c, d]: [Vec3; 4], t: f32) -> Vec3 {
    let mid = b.lerp(c, t);
    a.lerp(b, t).lerp(mid, t).lerp(mid.lerp(c.lerp(d, t), t), t)
}

#[derive(Default)]
pub(super) struct Sculpture {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Each closed sweep has independent inside/outside parity, even at joints.
    pub shells: Vec<std::ops::Range<usize>>,
    pub owners: Vec<Joint>,
}

impl Sculpture {
    fn vertex(&mut self, p: Vec3, owner: Joint) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(p.into());
        self.owners.push(owner);
        index
    }

    pub fn sweep(&mut self, bone: Joint, sections: &[(Vec3, f32, f32)], across: Vec3, sides: u32) {
        let begin = self.triangles.len();
        let last = sections.len() - 1;
        let first = self.positions.len() as u32;
        let mut tangent = (sections[1].0 - sections[0].0).normalize();
        let mut u = across
            .reject_from_normalized(tangent)
            .try_normalize()
            .unwrap_or_else(|| tangent.any_orthonormal_vector());
        for (i, &(p, w, d)) in sections.iter().enumerate() {
            let next =
                (sections[(i + 1).min(last)].0 - sections[i.saturating_sub(1)].0).normalize();
            u = Quat::from_rotation_arc(tangent, next) * u;
            tangent = next;
            let v = tangent.cross(u);
            for k in 0..sides {
                let (s, c) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
                let b = self.vertex(p + u * (c * w) + v * (s * d), bone);
                if i != 0 {
                    let n = first + i as u32 * sides + (k + 1) % sides;
                    self.triangles
                        .extend([[b - sides, n - sides, b], [b, n - sides, n]]);
                }
            }
        }
        let a = self.vertex(sections[0].0, bone);
        let b = self.vertex(sections[last].0, bone);
        let end = first + last as u32 * sides;
        for i in 0..sides {
            let k = (i + 1) % sides;
            self.triangles
                .extend([[a, first + k, first + i], [b, end + i, end + k]]);
        }
        self.shells.push(begin..self.triangles.len());
    }

    pub fn oval(&mut self, bone: Joint, p: Vec3, r: Vec3) {
        let mut rings = Vec::new();
        for i in -5..=5 {
            let (s, c) = (i as f32 * 0.30).sin_cos();
            rings.push((p + Vec3::Y * (s * r.y), r.x * c, r.z * c));
        }
        self.sweep(bone, &rings, Vec3::X, 16);
    }

    /// Narrow diaphysis, unequal flared ends and a gently bowed axis.
    pub fn shaft(&mut self, bone: Joint, a: Vec3, b: Vec3, r: f32, bow: Vec3) {
        let profile = [
            (0.015, 0.77),
            (0.046, 1.48),
            (0.092, 1.42),
            (0.17, 1.03),
            (0.32, 0.82),
            (0.53, 0.74),
            (0.73, 0.79),
            (0.88, 1.14),
            (0.95, 1.61),
            (0.987, 1.14),
        ];
        let sections = profile.map(|(t, w)| {
            (
                a.lerp(b, t) + bow * (4. * t * (1. - t)),
                r * w,
                r * w * 0.84,
            )
        });
        let dir = (b - a).normalize();
        let across = if dir.x.abs() > 0.94 { Vec3::Y } else { Vec3::X };
        self.sweep(bone, &sections, across, 10);
    }

    pub fn arch(&mut self, bone: Joint, curve: [Vec3; 4], r: f32, flat: f32) {
        let mut sections = Vec::new();
        for k in 0..=14 {
            let t = k as f32 / 14.;
            let p = arch_point(curve, t);
            let width = r * (1. + 0.28 * (2. * t - 1.).powi(4));
            sections.push((p, width, width * flat));
        }
        self.sweep(bone, &sections, Vec3::Y, 8);
    }
}

impl Sculpture {
    /// Cross sections run from the dental arch to the crown. Carve the
    /// orbits and nasal opening into the anterior half, preserving a single
    /// continuous shell from the brow to the malar eminence.
    pub fn cranium(&mut self, joint: Joint, origin: Vec3, scale: f32, human: bool) {
        // height, half width, anterior and posterior depth
        let profile: [(f32, f32, f32, f32); 16] = [
            (-0.016, 0.016, 0.059, -0.032),
            (-0.013, 0.021, 0.061, -0.017),
            (-0.005, 0.023, 0.060, 0.016),
            (0.001, 0.031, 0.058, 0.038),
            (0.006, 0.039, 0.057, 0.046),
            (0.012, 0.040, 0.056, 0.049),
            (0.023, 0.038, 0.056, 0.052),
            (0.031, 0.040, 0.058, 0.055),
            (0.037, 0.042, 0.056, 0.057),
            (0.048, 0.044, 0.054, 0.059),
            (0.057, 0.044, 0.050, 0.058),
            (0.067, 0.041, 0.044, 0.054),
            (0.076, 0.035, 0.035, 0.046),
            (0.083, 0.025, 0.023, 0.034),
            (0.087, 0.013, 0.010, 0.020),
            (0.088, 0.003, -0.002, 0.008),
        ];
        let mut sections = Vec::new();
        // Non-uniform cubic Hermite interpolation keeps the tangent
        // continuous across the more tightly spaced crown and jaw rings.
        let size = |i: usize| {
            let (_, w, f, b) = profile[i];
            glam::vec3(w, f, b)
        };
        let tangent = |i: usize| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(profile.len() - 1);
            (size(hi) - size(lo)) / (profile[hi].0 - profile[lo].0)
        };
        for i in 0..profile.len() - 1 {
            let y = profile[i].0;
            let dy = profile[i + 1].0 - y;
            let steps = (dy / 0.0013).ceil() as usize;
            for j in 0..steps {
                let t = j as f32 / steps as f32;
                let v = size(i).lerp(size(i + 1), t * t * (3. - 2. * t))
                    + (tangent(i) * (1. - t) - tangent(i + 1) * t) * (dy * t * (1. - t));
                sections.push((y + dy * t, v.x, v.y, v.z));
            }
        }
        sections.push(profile[profile.len() - 1]);
        let sides = 112;
        let start = self.positions.len();
        // First build a cylindrical parameter grid to share the same topology
        // as the shafts. Deformation only changes the coordinates of each ring.
        let rings: Vec<_> = sections
            .iter()
            .map(|&(y, w, _, _)| (origin + Vec3::Y * y * scale, w * scale, w * scale))
            .collect();
        self.sweep(joint, &rings, Vec3::X, sides);
        for (i, &(y, w, front, back)) in sections.iter().enumerate() {
            let centre = (back - front) * 0.5;
            for k in 0..sides {
                let (sin, cos) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
                let x = w * cos;
                let u = x.abs();
                let mut z = centre - sin * (back + front) * 0.5;
                if sin > 0. {
                    let eye = ((u - 0.018) / 0.0127).powi(2)
                        + ((y - 0.018 - 0.13 * (u - 0.018)) / 0.0114).powi(2);
                    let nasal = (u / (0.0056 - 0.0016 * (y / 0.011).clamp(-1., 1.))).powi(2)
                        + (y / 0.010).powi(2);
                    let orbit =
                        0.021 / (1. + eye.powi(4)) - 0.003 * (-(eye - 1.38).powi(2) * 3.).exp();
                    let cheek = -0.008
                        * (-((u - 0.030) / 0.009).powi(2) - ((y - 0.005) / 0.008).powi(2)).exp();
                    let nose = 0.016 / (1. + nasal.powi(3))
                        - 0.009 * (-(u / 0.005).powi(2) - ((y - 0.013) / 0.015).powi(2)).exp();
                    z += sin * (orbit + cheek + if human { nose } else { 0. });
                    if !human {
                        let reach = ((0.03 - y) / 0.042).clamp(0., 1.);
                        z -= 0.087 * reach.powf(1.3) * sin.powf(0.53);
                    }
                }
                let height = if human {
                    y
                } else {
                    y.min(0.024) + (y - 0.024).max(0.) * 0.55
                };
                self.positions[start + i * sides as usize + k as usize] =
                    (origin + glam::vec3(x, height, z) * scale).into();
            }
        }
        let cap = start + sections.len() * sides as usize;
        self.positions[cap] =
            (origin + glam::vec3(0., -0.016, if human { -0.046 } else { -0.083 }) * scale).into();
        self.positions[cap + 1] =
            (origin + glam::vec3(0., if human { 0.088 } else { 0.0592 }, 0.005) * scale).into();
    }
}
