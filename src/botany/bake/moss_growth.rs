//! Source-space surface colonies; authored detail, not camera-dependent scatter.
use super::*;
use crate::materials::moss::{Moss, Tufts};

struct Random(u64);
impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        (z >> 11) as f64 / ((1u64 << 53) as f64)
    }
}
struct Anchor {
    point: DVec3,
    rest: DVec3,
    normal: DVec3,
    organ: usize,
    u: f64,
    key: String,
}
struct Writer<'a> {
    b: &'a mut Builder,
    rest: &'a mut Vec<[f32; 3]>,
    poses: &'a [Pose],
    recipe: &'a Recipe,
    anchor: Anchor,
    serial: usize,
}
impl Writer<'_> {
    fn vertex(&mut self, point: DVec3) -> Result<u32> {
        let key = format!("{}/{}", self.anchor.key, self.serial);
        self.serial += 1;
        let id = self.b.vertex(
            self.anchor.organ,
            &self.poses[self.anchor.organ],
            self.anchor.u,
            point,
            key,
            self.recipe,
        )?;
        self.rest.push(
            (self.anchor.rest + point - self.anchor.point)
                .as_vec3()
                .to_array(),
        );
        Ok(id)
    }
    fn face(&mut self, a: u32, b: u32, c: u32) -> Result<()> {
        self.b.face(a, b, c, self.anchor.organ)
    }
    fn leaf(
        &mut self,
        base: DVec3,
        direction: DVec3,
        across: DVec3,
        length: f64,
        width: f64,
    ) -> Result<()> {
        let up = direction.cross(across).normalize();
        let middle = base + direction * length * 0.44;
        let points = [
            base,
            middle + across * width * 0.5,
            base + direction * length + up * length * 0.12,
            middle - across * width * 0.5,
            middle + up * width * 0.18,
            middle - up * width * 0.07,
        ];
        let mut ids = [0; 6];
        for (i, p) in points.into_iter().enumerate() {
            ids[i] = self.vertex(p)?;
        }
        for j in 0..4 {
            self.face(ids[4], ids[(j + 1) % 4], ids[j])?;
            self.face(ids[5], ids[j], ids[(j + 1) % 4])?;
        }
        Ok(())
    }
    fn colony(&mut self, cfg: &Tufts, rng: &mut Random) -> Result<()> {
        let n = self.anchor.normal;
        let x = normal(n, if n.y.abs() < 0.8 { DVec3::Y } else { DVec3::X });
        let z = n.cross(x);
        let down = normal(n, -DVec3::Y);
        let phase = rng.next() * TAU;
        let cushion = cfg.height_m * (0.65 + 0.7 * rng.next());
        let body_height = cushion * cfg.cushion_fraction;
        let radius_at = |angle: f64| {
            cfg.spread_m
                * (1. + 0.10 * (3. * angle + phase).sin() + 0.06 * (5. * angle - phase).sin())
        };
        if body_height > 0. {
            let top = self.vertex(self.anchor.point + n * body_height)?;
            let mut rings = Vec::<[u32; 24]>::new();
            for ring in 1..=4 {
                let phi = ring as f64 * PI / 8.;
                let mut ids = [0; 24];
                for (j, id) in ids.iter_mut().enumerate() {
                    let angle = j as f64 * TAU / 24.;
                    let radial = x * angle.cos() + z * angle.sin();
                    *id = self.vertex(
                        self.anchor.point
                            + radial * radius_at(angle) * phi.sin()
                            + n * body_height * phi.cos(),
                    )?;
                }
                rings.push(ids);
            }
            for j in 0..24 {
                self.face(top, rings[0][j], rings[0][(j + 1) % 24])?;
            }
            for pair in rings.windows(2) {
                for j in 0..24 {
                    let k = (j + 1) % 24;
                    self.face(pair[0][j], pair[1][j], pair[1][k])?;
                    self.face(pair[0][j], pair[1][k], pair[0][k])?;
                }
            }
            let bottom = self.vertex(self.anchor.point - n * 0.0001)?;
            for j in 0..24 {
                self.face(bottom, rings[3][(j + 1) % 24], rings[3][j])?;
            }
        }
        let shoots = if cfg.cushion_fraction == 1. {
            0
        } else {
            cfg.shoots
        };
        for shoot in 0..shoots {
            let radius = rng.next().sqrt();
            let angle = phase + f64::from(shoot) * 2.399963229728653 + rng.next() * 0.4;
            let radial = x * angle.cos() + z * angle.sin();
            let extent = if body_height > 0. {
                radius_at(angle)
            } else {
                cfg.spread_m
            };
            let rise = body_height * (1. - radius * radius).sqrt();
            let root = self.anchor.point + radial * extent * radius + n * rise;
            let shoot_normal = if body_height > 0. {
                (radial * radius / extent + n * rise / (body_height * body_height)).normalize()
            } else {
                n
            };
            let h = cushion
                * (1. - cfg.cushion_fraction)
                * (1. - radius * radius * 0.55)
                * (0.8 + rng.next() * 0.35);
            let bend = down * cfg.pendant + radial * (0.12 + 0.2 * rng.next());
            let point = |t: f64| root + shoot_normal * h * t + bend * h * t * t;
            let tangent = |t: f64| (shoot_normal + bend * 2. * t).normalize();
            let mut rings = Vec::<[u32; 3]>::new();
            for ring in 0..4 {
                let t = ring as f64 / 3.;
                let axis = tangent(t);
                let a = normal(axis, x);
                let b = axis.cross(a);
                let mut ids = [0; 3];
                for (j, id) in ids.iter_mut().enumerate() {
                    let v = j as f64 * TAU / 3.;
                    *id = self.vertex(
                        point(t)
                            + (a * v.cos() + b * v.sin())
                                * cfg.leaf_width_m
                                * 0.13
                                * (1. - t * 0.7),
                    )?;
                }
                rings.push(ids);
            }
            for pair in rings.windows(2) {
                for j in 0..3 {
                    let k = (j + 1) % 3;
                    self.face(pair[0][j], pair[0][k], pair[1][k])?;
                    self.face(pair[0][j], pair[1][k], pair[1][j])?;
                }
            }
            self.face(rings[0][2], rings[0][1], rings[0][0])?;
            self.face(rings[3][0], rings[3][1], rings[3][2])?;
            let leaf_phase = rng.next() * TAU;
            for level in 0..cfg.leaf_pairs {
                let t = if cfg.cushion_fraction > 0. && cfg.leaf_pairs > 1 {
                    0.15 + 0.8 * f64::from(level) / f64::from(cfg.leaf_pairs - 1)
                        + 0.025 * (rng.next() - 0.5)
                } else {
                    0.18 + 0.78 * (f64::from(level) + 0.3 * rng.next()) / f64::from(cfg.leaf_pairs)
                };
                let axis = tangent(t);
                let a = normal(axis, x);
                let b = axis.cross(a);
                for side in 0..2 {
                    let angle = leaf_phase
                        + f64::from(level) * 2.399963229728653
                        + side as f64 * PI
                        + rng.next() * 0.3;
                    let outward = a * angle.cos() + b * angle.sin();
                    let direction = (outward + axis * (0.45 + 0.35 * rng.next())).normalize();
                    let across = axis.cross(direction).normalize();
                    let size = cfg.leaf_length_m
                        * (0.45 + 0.65 * (PI * t).sin())
                        * (0.8 + 0.4 * rng.next());
                    self.leaf(
                        point(t),
                        direction,
                        across,
                        size,
                        cfg.leaf_width_m * (0.7 + 0.6 * rng.next()),
                    )?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn grow(
    b: &mut Builder,
    rest: &mut Vec<[f32; 3]>,
    poses: &[Pose],
    recipe: &Recipe,
    moss: &Moss,
    skin: Option<&super::super::wood_bundle::Skin>,
    other: (usize, usize),
) -> Result<()> {
    let Some(cfg) = &moss.tufts else {
        return Ok(());
    };
    if moss.coverage == 0. {
        return Ok(());
    }
    let shoots = if cfg.cushion_fraction == 1. {
        0
    } else {
        cfg.shoots
    };
    let vertices_per = (12usize + usize::from(cfg.leaf_pairs) * 12)
        .checked_mul(usize::from(shoots))
        .ok_or_else(|| invalid("Moss tuft budget overflow"))?;
    let triangles_per = (20usize + usize::from(cfg.leaf_pairs) * 16)
        .checked_mul(usize::from(shoots))
        .ok_or_else(|| invalid("Moss tuft budget overflow"))?;
    let vertices_per = vertices_per + if cfg.cushion_fraction > 0. { 98 } else { 0 };
    let triangles_per = triangles_per + if cfg.cushion_fraction > 0. { 192 } else { 0 };
    let original_faces = b.triangles.len();
    let mut candidates = 0usize;
    let mut identities = BTreeMap::new();
    for face in 0..original_faces {
        let mut ids = b.triangles[face];
        ids.sort_by(|a, c| {
            b.vertices[*a as usize]
                .key
                .cmp(&b.vertices[*c as usize].key)
        });
        let p = ids.map(|id| DVec3::from_array(rest[id as usize].map(f64::from)));
        if let Some(region) = cfg.region {
            let center = DVec3::new(region[0], region[1], region[2]);
            let lo = p[0].min(p[1]).min(p[2]);
            let hi = p[0].max(p[1]).max(p[2]);
            if (center - center.clamp(lo, hi)).length_squared() > region[3] * region[3] {
                continue;
            }
        }
        let area = (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
        let expected = area * cfg.density_per_m2;
        if !expected.is_finite() || expected > MAX_TRIANGLES as f64 {
            return Err(invalid(
                "Moss surface scatter exceeds candidate budget; reduce density or detail region",
            ));
        }
        let names = ids.map(|id| b.vertices[id as usize].key.clone());
        let mut hash = 14695981039346656037u64;
        for name in &names {
            for byte in name.bytes().chain(std::iter::once(255)) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(1099511628211);
            }
        }
        if let Some(prior) = identities.insert(hash, names.clone()) {
            if prior != names {
                return Err(invalid("Moss attachment identity collision"));
            }
            continue;
        }
        let seed = hash ^ u64::from(moss.seed);
        let mut round = Random(seed ^ 0xd1b54a32d192ed03);
        let count = expected.floor() as usize + usize::from(round.next() < expected.fract());
        candidates = candidates
            .checked_add(count)
            .ok_or_else(|| invalid("Moss scatter budget overflow"))?;
        if candidates > MAX_TRIANGLES {
            return Err(invalid("Moss surface scatter exceeds candidate budget"));
        }
        for site in 0..count {
            let mut rng = Random(seed ^ (site as u64).wrapping_mul(0x9e3779b97f4a7c15));
            let a = rng.next().sqrt();
            let bary = [1. - a, a * (1. - rng.next()), 0.];
            let bary = [bary[0], bary[1], 1. - bary[0] - bary[1]];
            let at = p[0] * bary[0] + p[1] * bary[1] + p[2] * bary[2];
            if cfg
                .region
                .is_some_and(|r| at.distance_squared(DVec3::new(r[0], r[1], r[2])) > r[3] * r[3])
            {
                continue;
            }
            if rng.next() > f64::from(moss.sample(at.as_vec3(), 0.).mask).powi(3) {
                continue;
            }
            if b.positions.len() + other.0 + vertices_per > MAX_VERTICES
                || b.triangles.len() + other.1 + triangles_per > MAX_TRIANGLES
            {
                return Err(invalid(
                    "Moss tufts exceed combined botanical mesh budget; reduce density/detail region or simplify the source",
                ));
            }
            if at.abs().max_element() * f64::from(f32::EPSILON) > cfg.leaf_width_m * 0.02 {
                return Err(invalid(
                    "Moss leaf dimensions are below source-coordinate precision",
                ));
            }
            let dominant = (0..3).max_by(|&a, &c| bary[a].total_cmp(&bary[c])).unwrap();
            let binding = b.vertices[ids[dominant] as usize].clone();
            let q = ids.map(|id| DVec3::from_array(b.positions[id as usize].map(f64::from)));
            let point = q[0] * bary[0] + q[1] * bary[1] + q[2] * bary[2];
            let n = skin.filter(|s| s.axes[binding.organ]).map_or_else(
                || (q[1] - q[0]).cross(q[2] - q[0]).normalize_or_zero(),
                |s| s.normal_at(at),
            );
            // Original winding, not sorted attachment order, defines fallback outward.
            let n = if skin.is_some_and(|s| s.axes[binding.organ]) {
                n
            } else {
                let t = b.triangles[face]
                    .map(|i| DVec3::from_array(b.positions[i as usize].map(f64::from)));
                (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()
            };
            if n.length_squared() < 0.9 {
                continue;
            }
            let anchor = Anchor {
                point,
                rest: at,
                normal: n,
                organ: binding.organ,
                u: binding.u,
                key: format!(
                    "moss/{hash:016x}/{site}/layout-{}-{}-{}",
                    cfg.shoots,
                    cfg.leaf_pairs,
                    if cfg.cushion_fraction == 0. {
                        0
                    } else if cfg.cushion_fraction == 1. {
                        2
                    } else {
                        1
                    }
                ),
            };
            Writer {
                b,
                rest,
                poses,
                recipe,
                anchor,
                serial: 0,
            }
            .colony(cfg, &mut rng)?;
        }
    }
    Ok(())
}
