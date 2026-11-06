//! Offline experimental local-shape dictionaries. No renderer state or species rules.
use anyhow::{Result, bail, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec3};

const MAGIC: &[u8; 8] = b"HZMICR02";
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Occurrence {
    pub rows: [[f32; 4]; 3],
    pub normal_rows: [[f32; 4]; 3],
    pub center_error: [f32; 4],
    pub radius_stretch: [f32; 4],
    pub ids: [u32; 4],
}
#[derive(Clone)]
pub struct Level {
    pub indices: Vec<u16>,
    /// Conservative local-space two-sided surface-distance upper bound.
    pub error: f32,
}
#[derive(Clone)]
pub struct Template {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub levels: Vec<Level>,
}
pub struct Pack {
    pub source: [u8; 32],
    pub source_triangles: u32,
    pub templates: Vec<Template>,
    pub occurrences: Vec<Occurrence>,
}
pub fn geometry_hash(g: &crate::meshes::Geometry) -> [u8; 32] {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(b"Horizon local geometry 2");
    for n in [g.positions.len(), g.triangles.len()] {
        hash.update(&(n as u64).to_le_bytes());
    }
    if cfg!(target_endian = "little") {
        hash.update(bytemuck::cast_slice(&g.positions));
        hash.update(bytemuck::cast_slice(&g.triangles));
    } else {
        for p in g.positions.iter().flatten() {
            hash.update(&p.to_le_bytes());
        }
        for i in g.triangles.iter().flatten() {
            hash.update(&i.to_le_bytes());
        }
    }
    hash.finish().as_ref().try_into().unwrap()
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.0.len(), "Truncated microgeometry pack");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn f32(&mut self) -> Result<f32> {
        let f = f32::from_le_bytes(self.take(4)?.try_into()?);
        ensure!(f.is_finite(), "Nonfinite microgeometry value");
        Ok(f)
    }
    fn positions(&mut self, n: usize) -> Result<Vec<[f32; 3]>> {
        ensure!(n <= self.0.len() / 12, "Invalid position count");
        (0..n)
            .map(|_| Ok([self.f32()?, self.f32()?, self.f32()?]))
            .collect()
    }
    fn indices(&mut self, n: usize, vertices: usize) -> Result<Vec<u16>> {
        ensure!(
            n > 0 && n.is_multiple_of(3) && n <= self.0.len() / 2,
            "Invalid index count"
        );
        (0..n)
            .map(|_| {
                let i = u16::from_le_bytes(self.take(2)?.try_into()?);
                ensure!(
                    (i as usize) < vertices,
                    "Microgeometry index outside template"
                );
                Ok(i)
            })
            .collect()
    }
}
fn transform(rows: &[[f32; 4]; 3], p: Vec3) -> Vec3 {
    Vec3::from_array(rows.map(|r| Vec3::new(r[0], r[1], r[2]).dot(p) + r[3]))
}
fn segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let e = b - a;
    let t = ((p - a).dot(e) / e.length_squared().max(1e-30)).clamp(0., 1.);
    p.distance(a + t * e)
}
fn triangle_distance(p: Vec3, t: [Vec3; 3]) -> f32 {
    let [a, b, c] = t;
    let n = (b - a).cross(c - a);
    let nn = n.length_squared();
    if nn > 1e-25 {
        let q = p - n * ((p - a).dot(n) / nn);
        if (b - a).cross(q - a).dot(n) >= 0.
            && (c - b).cross(q - b).dot(n) >= 0.
            && (a - c).cross(q - c).dot(n) >= 0.
        {
            return (p - a).dot(n).abs() / nn.sqrt();
        }
    }
    segment(p, a, b).min(segment(p, b, c)).min(segment(p, c, a))
}
fn directed_bound(from: &[[Vec3; 3]], to: &[[Vec3; 3]]) -> f32 {
    fn bound(t: [Vec3; 3], to: &[[Vec3; 3]], depth: u8) -> f32 {
        let [a, b, c] = t;
        if depth == 0 {
            let p = (a + b + c) / 3.;
            let r = a.distance(p).max(b.distance(p)).max(c.distance(p));
            return to
                .iter()
                .map(|t| triangle_distance(p, *t))
                .fold(f32::INFINITY, f32::min)
                + r;
        }
        let ab = (a + b) * 0.5;
        let bc = (b + c) * 0.5;
        let ca = (c + a) * 0.5;
        [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
            .map(|t| bound(t, to, depth - 1))
            .into_iter()
            .fold(0., f32::max)
    }
    from.iter().map(|t| bound(*t, to, 2)).fold(0., f32::max)
}
fn surface_bound(p: &[[f32; 3]], a: &[u16], b: &[u16]) -> f32 {
    let triangles = |indices: &[u16]| {
        indices
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]].map(|i| Vec3::from(p[i as usize])))
            .collect::<Vec<_>>()
    };
    let a = triangles(a);
    let b = triangles(b);
    // Margin covers numerical roundoff; the subdivision radius is a Lipschitz bound,
    // rather than treating vertex/centroid samples alone as a surface certificate.
    (directed_bound(&a, &b).max(directed_bound(&b, &a)) + 1e-5) * 1.0001
}
impl Pack {
    /// Consume the first offline census format and compile reusable topology LODs.
    pub fn compile(seed: &[u8], geometry: &crate::meshes::Geometry) -> Result<Self> {
        geometry.validate()?;
        ensure!(
            geometry.material_coordinates.is_none(),
            "Explicit material domains need a separate dictionary channel"
        );
        let mut r = Reader(seed);
        ensure!(
            r.take(8)? == b"HZMICRO1" && r.u32()? == 1,
            "Expected HZMICRO1 seed"
        );
        let nt = r.u32()? as usize;
        let no = r.u32()? as usize;
        let block = r.u32()? as usize;
        let _vertices = r.u32()?;
        r.u32()?;
        ensure!(
            nt > 0
                && nt <= seed.len() / 16
                && no == geometry.triangles.len().div_ceil(block.max(1))
                && block > 0,
            "Seed/source block mismatch"
        );
        let mut templates = Vec::with_capacity(nt);
        for _ in 0..nt {
            let nv = r.u32()? as usize;
            let ni = r.u32()? as usize;
            r.u32()?;
            r.u32()?;
            ensure!(
                (3..=65536).contains(&nv),
                "Template requires addressable u16 vertices"
            );
            let positions = r.positions(nv)?;
            let indices = r.indices(ni, nv)?;
            let mut normals = vec![Vec3::ZERO; nv];
            let triangles: Vec<_> = indices
                .chunks_exact(3)
                .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
                .collect();
            crate::mesh_normals::accumulate(&triangles, &positions, &mut normals);
            let mut levels = vec![Level {
                indices: indices.clone(),
                error: 0.,
            }];
            let adapter = meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&positions), 12, 0)?;
            let wide: Vec<u32> = indices.iter().map(|&i| i as u32).collect();
            for divisor in [2, 4, 8] {
                let target = (indices.len() / 3 / divisor).max(4) * 3;
                let candidate = meshopt::simplify(
                    &wide,
                    &adapter,
                    target,
                    1.,
                    meshopt::SimplifyOptions::Permissive,
                    None,
                );
                if candidate.is_empty() || candidate.len() >= levels.last().unwrap().indices.len() {
                    continue;
                }
                let reduced: Vec<u16> = candidate.into_iter().map(|i| i as u16).collect();
                let error = surface_bound(&positions, &indices, &reduced);
                levels.push(Level {
                    indices: reduced,
                    error,
                });
            }
            templates.push(Template {
                positions,
                normals: normals.into_iter().map(|n| n.to_array()).collect(),
                levels,
            });
        }
        let mut occurrences = Vec::with_capacity(no);
        for bi in 0..no {
            let mut rows = [[0.; 4]; 3];
            for v in rows.iter_mut().flatten() {
                *v = r.f32()?;
            }
            let id = r.u32()?;
            r.u32()?;
            r.u32()?;
            r.u32()?;
            let t = templates
                .get(id as usize)
                .ok_or_else(|| anyhow::anyhow!("Invalid template ID"))?;
            let tris =
                &geometry.triangles[bi * block..((bi + 1) * block).min(geometry.triangles.len())];
            let mut ids = Vec::new();
            let mut local = std::collections::BTreeMap::new();
            let mut indices = Vec::new();
            for &v in tris.iter().flatten() {
                let next = ids.len() as u16;
                let i = *local.entry(v).or_insert_with(|| {
                    ids.push(v);
                    next
                });
                indices.push(i);
            }
            ensure!(
                ids.len() == t.positions.len() && indices == t.levels[0].indices,
                "Seed/source topology mismatch"
            );
            let linear = Mat3::from_cols_array(&[
                rows[0][0], rows[1][0], rows[2][0], rows[0][1], rows[1][1], rows[2][1], rows[0][2],
                rows[1][2], rows[2][2],
            ]);
            ensure!(
                linear.determinant().is_finite() && linear.determinant() > 1e-20,
                "Singular or reflected block transform"
            );
            // Columns of inverse(A) are rows of inverse-transpose(A).
            let normal = linear.inverse().to_cols_array_2d();
            let normal_rows = normal.map(|r| [r[0], r[1], r[2], 0.]);
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            let mut error = 0f32;
            for (&source, &p) in ids.iter().zip(&t.positions) {
                let q = Vec3::from(geometry.positions[source as usize]);
                let reconstructed = transform(&rows, p.into());
                lo = lo.min(q).min(reconstructed);
                hi = hi.max(q).max(reconstructed);
                error = error.max(q.distance(reconstructed));
            }
            let center = (lo + hi) * 0.5;
            let radius = (hi - lo).length() * 0.5;
            let stretch = linear
                .to_cols_array()
                .iter()
                .map(|v| v * v)
                .sum::<f32>()
                .sqrt();
            occurrences.push(Occurrence {
                rows,
                normal_rows,
                center_error: [center.x, center.y, center.z, error + 1e-6],
                radius_stretch: [radius, stretch, 0., 0.],
                ids: [id, 0, 0, 0],
            });
        }
        ensure!(r.0.is_empty(), "Unexpected seed trailing bytes");
        Ok(Self {
            source: geometry_hash(geometry),
            source_triangles: geometry.triangles.len().try_into()?,
            templates,
            occurrences,
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&self.source);
        for n in [
            self.source_triangles,
            self.templates.len() as u32,
            self.occurrences.len() as u32,
        ] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        for t in &self.templates {
            for n in [t.positions.len() as u32, t.levels.len() as u32] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            for v in t
                .positions
                .iter()
                .flatten()
                .chain(t.normals.iter().flatten())
            {
                b.extend_from_slice(&v.to_le_bytes());
            }
            for l in &t.levels {
                b.extend_from_slice(&(l.indices.len() as u32).to_le_bytes());
                b.extend_from_slice(&l.error.to_le_bytes());
                for i in &l.indices {
                    b.extend_from_slice(&i.to_le_bytes());
                }
            }
        }
        // Explicit scalar LE representation, independent of host endianness.
        for o in &self.occurrences {
            for v in o
                .rows
                .iter()
                .flatten()
                .chain(o.normal_rows.iter().flatten())
                .chain(o.center_error.iter())
                .chain(o.radius_stretch.iter())
            {
                b.extend_from_slice(&v.to_le_bytes());
            }
            for i in o.ids {
                b.extend_from_slice(&i.to_le_bytes());
            }
        }
        b
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        ensure!(r.take(8)? == MAGIC, "Invalid microgeometry format");
        let source = r.take(32)?.try_into()?;
        let source_triangles = r.u32()?;
        let nt = r.u32()? as usize;
        let no = r.u32()? as usize;
        ensure!(
            nt > 0 && nt <= bytes.len() / 8 && no > 0 && no <= bytes.len() / 144,
            "Invalid dictionary counts"
        );
        let mut templates = Vec::with_capacity(nt);
        for _ in 0..nt {
            let nv = r.u32()? as usize;
            let nl = r.u32()? as usize;
            ensure!(
                (3..=65536).contains(&nv) && (1..=4).contains(&nl),
                "Invalid template dimensions"
            );
            let positions = r.positions(nv)?;
            let normals = r.positions(nv)?;
            let mut levels = Vec::new();
            let mut previous = usize::MAX;
            for j in 0..nl {
                let n = r.u32()? as usize;
                let error = r.f32()?;
                ensure!(
                    n < previous && error >= 0. && (j != 0 || error == 0.),
                    "Invalid microgeometry level"
                );
                previous = n;
                levels.push(Level {
                    indices: r.indices(n, nv)?,
                    error,
                });
            }
            templates.push(Template {
                positions,
                normals,
                levels,
            });
        }
        let mut occurrences = Vec::with_capacity(no);
        let mut triangles = 0u64;
        for _ in 0..no {
            let mut o = Occurrence::zeroed();
            for v in o
                .rows
                .iter_mut()
                .flatten()
                .chain(o.normal_rows.iter_mut().flatten())
                .chain(o.center_error.iter_mut())
                .chain(o.radius_stretch.iter_mut())
            {
                *v = r.f32()?;
            }
            for i in &mut o.ids {
                *i = r.u32()?;
            }
            let Some(t) = templates.get(o.ids[0] as usize) else {
                bail!("Invalid occurrence template")
            };
            ensure!(
                o.center_error[3] >= 0. && o.radius_stretch[0] > 0. && o.radius_stretch[1] > 0.,
                "Invalid occurrence bounds"
            );
            triangles += t.levels[0].indices.len() as u64 / 3;
            occurrences.push(o);
        }
        ensure!(
            r.0.is_empty() && triangles == source_triangles as u64,
            "Incomplete dictionary source"
        );
        Ok(Self {
            source,
            source_triangles,
            templates,
            occurrences,
        })
    }
}
