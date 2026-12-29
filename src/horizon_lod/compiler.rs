use super::*;
type Candidate = Option<(Asset, Vec<[f32; 3]>, usize)>;
struct Capture {
    center: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    extent: [f32; 2],
}
fn bounds(g: &Geometry) -> (Vec3, Vec3) {
    g.positions.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
    )
}
fn source_normals(g: &Geometry) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; g.positions.len()];
    crate::mesh_normals::accumulate(&g.triangles, &g.positions, &mut n);
    n.into_iter()
        .map(|v| v.try_normalize().unwrap_or(Vec3::Y))
        .collect()
}
fn allowed(a: &Asset) -> bool {
    a.rig.is_none()
        && a.clips.is_empty()
        && a.shading == Shading::Smooth
        && !a.material.transparent()
        && a.material
            .surface
            .as_ref()
            .is_none_or(|s| s.glass.is_none() && s.coverage.is_none())
        && a.material.pattern.is_none()
        && a.material.secondary_pattern.is_none()
        && a.material.detail.is_none()
        && a.material.procedural.as_ref().is_none_or(|p| {
            !p.recipe.unique_instances && p.recipe.relief == materials::recipe::Relief::Bump
        })
}
pub fn compile(doc: &meshes::Document, skip: &std::collections::BTreeSet<String>) -> Result<Pack> {
    let mut out = Pack::default();
    for a in &doc.assets {
        if skip.contains(&a.id) || !allowed(a) || a.geometry.triangles.len() < 64 {
            continue;
        }
        let g = &a.geometry;
        let (lo, hi) = bounds(g);
        let span = (hi - lo).max_element();
        if span <= 0. {
            continue;
        }
        let labels = crate::mesh_proxy::sanitize::labels(g);
        let mut parts: BTreeMap<u32, Vec<[u32; 3]>> = BTreeMap::new();
        for t in &g.triangles {
            parts.entry(labels[t[0] as usize]).or_default().push(*t);
        }
        // This classification is geometric: many small disconnected surface patches.
        let patchy = parts.len() > 64
            && parts.values().all(|faces| {
                let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
                for i in faces.iter().flatten() {
                    let p = Vec3::from(g.positions[*i as usize]);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                (hi - lo).max_element() <= span * 0.2
            });
        let n = if patchy { vec![] } else { source_normals(g) };
        let mut levels = vec![];
        for (level, (fraction, px, budget)) in
            [(0.055, 360., 6500), (0.09, 180., 2600), (0.18, 80., 1000)]
                .into_iter()
                .enumerate()
        {
            let h = ring::digest::digest(&ring::digest::SHA256, a.id.as_bytes());
            let key = h.as_ref()[..12]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<String>();
            let id = format!("horizon_lod_{key}_{level}");
            let result = if patchy {
                cards(a, &parts, &n, lo, hi, span * fraction, &id)
            } else {
                reduce(
                    a,
                    &n,
                    budget
                        .min((g.triangles.len() as f32 * [0.1, 0.02, 0.005][level]) as usize)
                        .max(4),
                    &id,
                )
            }?;
            if let Some((asset, normals, clusters)) = result {
                eprintln!(
                    "Horizon {} level {}: {} -> {} triangles, {} clusters",
                    a.id,
                    level,
                    g.triangles.len(),
                    asset.geometry.triangles.len(),
                    clusters
                );
                levels.push(Level {
                    diameter_px: px,
                    asset,
                    normals: Arc::new(normals),
                    clusters,
                });
            }
        }
        if !levels.is_empty() {
            out.entries.push(Entry {
                source: a.id.clone(),
                hash: crate::distant::digest(a),
                triangles: g.triangles.len(),
                center: ((hi + lo) * 0.5).to_array(),
                radius: (hi - lo).length() * 0.5,
                levels,
            });
        }
    }
    out.validate(doc)?;
    Ok(out)
}
pub(crate) fn plant_geometry(a: &Asset, divisor: usize, id: &str) -> Result<Candidate> {
    let n = source_normals(&a.geometry);
    reduce_with_error(
        a,
        &n,
        (a.geometry.triangles.len() / divisor).max(4),
        id,
        Some(0.0008),
    )
}
fn reduce(a: &Asset, n: &[Vec3], budget: usize, id: &str) -> Result<Candidate> {
    reduce_with_error(a, n, budget, id, None)
}
fn reduce_with_error(
    a: &Asset,
    n: &[Vec3],
    budget: usize,
    id: &str,
    error_limit: Option<f32>,
) -> Result<Candidate> {
    let g = &a.geometry;
    let indices = g.triangles.iter().flatten().copied().collect::<Vec<_>>();
    let adapter = meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&g.positions), 12, 0)
        .map_err(|e| invalid(e.to_string()))?;
    let mut error = 0.;
    let indices = if let Some(limit) = error_limit {
        meshopt::simplify(
            &indices,
            &adapter,
            budget * 3,
            limit,
            meshopt::SimplifyOptions::Permissive,
            Some(&mut error),
        )
    } else {
        meshopt::simplify_sloppy(&indices, &adapter, budget * 3, 1., Some(&mut error))
    };
    if indices.is_empty() || indices.len() >= g.triangles.len() * 3 {
        return Ok(None);
    }
    let mut remap = BTreeMap::new();
    let mut positions = vec![];
    let mut normals = vec![];
    let mut rest = vec![];
    let mut edge = vec![];
    let mut triangles = vec![];
    for t in indices.chunks_exact(3) {
        let v = t
            .iter()
            .map(|&i| {
                *remap.entry(i).or_insert_with(|| {
                    let j = positions.len() as u32;
                    positions.push(g.positions[i as usize]);
                    if let Some(values) = &g.material_edge {
                        edge.push(values[i as usize]);
                    }
                    normals.push(n[i as usize].to_array());
                    rest.push(
                        g.material_coordinates
                            .as_ref()
                            .map_or(g.positions[i as usize], |r| r[i as usize]),
                    );
                    j
                })
            })
            .collect::<Vec<_>>();
        let p = v
            .iter()
            .map(|i| Vec3::from(positions[*i as usize]))
            .collect::<Vec<_>>();
        if (p[1] - p[0]).cross(p[2] - p[0]).length_squared() > 1e-20 {
            triangles.push([v[0], v[1], v[2]]);
        }
    }
    let mut asset = a.clone();
    asset.id = id.into();
    asset.geometry = Arc::new(Geometry {
        positions,
        triangles,
        material_edge: g.material_edge.as_ref().map(|_| edge),
        material_coordinates: Some(rest),
    });
    Ok(Some((asset, normals, 0)))
}
fn sample(a: &Asset, rest: Vec3, footprint: f32) -> Sample {
    if let Some(p) = &a.material.procedural {
        return p.sample_rest(rest.to_array(), footprint);
    }
    let r = a.material.reflectance;
    Sample {
        color_roughness: [1., 1., 1., r.map_or(0.8, |r| r.roughness.max(0.2))],
        response: [r.map_or(0., |r| r.metallic), 0.5, 1., 1.],
        emission: {
            let rgb = a.material.surface.as_ref().map_or([0.; 3], |s| s.emissive);
            [rgb[0], rgb[1], rgb[2], a.material.transmission]
        },
    }
}
struct Raster {
    tint: [f32; 3],
    normals: Vec<[f32; 3]>,
    samples: Vec<Sample>,
    z: Vec<f32>,
    side: usize,
}
impl Raster {
    fn new(side: usize) -> Self {
        let mut empty = Sample::default();
        empty.response[2] = 0.;
        Self {
            tint: [1.; 3],
            normals: vec![[0., 1., 0.]; side * side],
            samples: vec![empty; side * side],
            z: vec![f32::NEG_INFINITY; side * side],
            side,
        }
    }
    fn triangle(
        &mut self,
        a: &Asset,
        t: [u32; 3],
        adaptive: Option<&crate::materials::adaptive::Projection>,
        capture: &Capture,
    ) {
        let Capture {
            center,
            right,
            up,
            forward,
            extent,
        } = *capture;
        let g = &a.geometry;
        let p = t.map(|i| Vec3::from(g.positions[i as usize]));
        let coords = adaptive.map_or(a.material_positions(), |p| &p.rest);
        let rest = t.map(|i| Vec3::from(coords[i as usize]));
        let screen = p.map(|p| {
            let d = p - center;
            glam::Vec2::new(
                (d.dot(right) / extent[0] + 0.5) * self.side as f32,
                (0.5 - d.dot(up) / extent[1]) * self.side as f32,
            )
        });
        let e0 = screen[1] - screen[0];
        let e1 = screen[2] - screen[0];
        let det = e0.perp_dot(e1);
        if det.abs() < 1e-10 {
            return;
        }
        let lo = screen
            .into_iter()
            .fold(glam::Vec2::splat(f32::INFINITY), |x, y| x.min(y))
            .floor()
            .max(glam::Vec2::ZERO);
        let hi = screen
            .into_iter()
            .fold(glam::Vec2::splat(f32::NEG_INFINITY), |x, y| x.max(y))
            .ceil()
            .min(glam::Vec2::splat(self.side as f32));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero().to_array();
        let metric = a.material.procedural.as_ref().filter(|_| a.projects_mesh());
        let pixel_m = extent[0].max(extent[1]) / self.side as f32;
        let fp = pixel_m
            / a.material
                .procedural
                .as_ref()
                .map_or(1., |p| p.recipe.tile_size[0].min(p.recipe.tile_size[1]));
        for y in lo.y as usize..hi.y as usize {
            for x in lo.x as usize..hi.x as usize {
                let d = glam::Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - screen[0];
                let v = d.perp_dot(e1) / det;
                let w = e0.perp_dot(d) / det;
                let u = 1. - v - w;
                if u < -1e-5 || v < -1e-5 || w < -1e-5 {
                    continue;
                }
                let z = (p[0] * u + p[1] * v + p[2] * w - center).dot(forward);
                let at = y * self.side + x;
                if z <= self.z[at] {
                    continue;
                }
                let point = rest[0] * u + rest[1] * v + rest[2] * w;
                let mut s = if let (Some(material), Some(projection)) = (metric, adaptive) {
                    let corners =
                        t.map(|i| crate::materials::coating::unpack(projection.masks[i as usize]));
                    let [ma, mb, mc] = corners.map(|c| Vec3::from(c.0));
                    let [sa, sb, sc] = corners.map(|c| glam::Vec2::from(c.1));
                    material.sample_coated(
                        point.to_array(),
                        (projection.frame * Vec3::from(normal)).to_array(),
                        pixel_m,
                        (ma * u + mb * v + mc * w).to_array(),
                        (sa * u + sb * v + sc * w).to_array(),
                    )
                } else if let Some(material) = metric {
                    material.sample_triplanar(point.to_array(), normal, pixel_m)
                } else {
                    sample(a, point, fp)
                };
                let shade = a
                    .material
                    .foliage_shade
                    .map_or(1., |f| f.light((p[0] * u + p[1] * v + p[2] * w).to_array()));
                for (c, t) in s.color_roughness[..3].iter_mut().zip(self.tint) {
                    *c *= t * shade;
                }
                s.response[2] *= a.material.surface.as_ref().map_or(1., |s| s.opacity);
                if s.response[2] < a.material.surface.as_ref().map_or(0.5, |s| s.cutoff) {
                    continue;
                }
                self.normals[at] = normal;
                self.z[at] = z;
                self.samples[at] = s;
            }
        }
    }
}
fn cards(
    a: &Asset,
    parts: &BTreeMap<u32, Vec<[u32; 3]>>,
    _n: &[Vec3],
    lo: Vec3,
    hi: Vec3,
    cell: f32,
    id: &str,
) -> Result<Candidate> {
    let g = &a.geometry;
    let mut groups: BTreeMap<[i32; 3], Vec<[u32; 3]>> = BTreeMap::new();
    for faces in parts.values() {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for i in faces.iter().flatten() {
            let p = Vec3::from(g.positions[*i as usize]);
            min = min.min(p);
            max = max.max(p);
        }
        let key = (((min + max) * 0.5 - lo) / cell)
            .floor()
            .as_ivec3()
            .to_array();
        groups.entry(key).or_default().extend(faces);
    }
    let adaptive = crate::materials::adaptive::Projection::new(a);
    let count = groups.len() * 3;
    let tile = 20usize;
    let columns = (count as f32).sqrt().ceil() as usize;
    let resolution = (columns * tile).next_power_of_two().max(16);
    if resolution > 1024 {
        return Ok(None);
    }
    let mut empty = sample(a, (lo + hi) * 0.5, 0.);
    empty.response[2] = 0.;
    let mut atlas = vec![empty; resolution * resolution];
    let mut positions = vec![];
    let mut triangles = vec![];
    let mut coords = vec![];
    let mut normals = vec![];
    let crown = (hi + lo) * 0.5;
    for (group, faces) in groups.values().enumerate() {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for i in faces.iter().flatten() {
            let p = Vec3::from(g.positions[*i as usize]);
            min = min.min(p);
            max = max.max(p);
        }
        let center = (min + max) * 0.5;
        let seed = crate::surface_field::hash(group as u32 ^ 0x714f23a1);
        let rotation = glam::Quat::from_euler(
            glam::EulerRot::YXZ,
            (seed & 65535) as f32 / 65536. * std::f32::consts::TAU,
            ((seed >> 16) & 255) as f32 / 255. * 0.8 - 0.4,
            ((seed >> 24) & 255) as f32 / 255. * 0.8 - 0.4,
        );
        for (axis, (right, up, forward)) in [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::Z, Vec3::Y, -Vec3::X),
            (Vec3::X, Vec3::Z, -Vec3::Y),
        ]
        .into_iter()
        .enumerate()
        {
            let (right, up, forward) = (rotation * right, rotation * up, rotation * forward);
            let extent = [
                (max - min).dot(right.abs()).max(0.001) * 1.05,
                (max - min).dot(up.abs()).max(0.001) * 1.05,
            ];
            let mut raster = Raster::new(32);
            for t in faces {
                raster.triangle(
                    a,
                    *t,
                    adaptive.as_ref(),
                    &Capture {
                        center,
                        right,
                        up,
                        forward,
                        extent,
                    },
                );
            }
            let mut mean = Sample::default();
            let mut covered = 0f32;
            let mut rgb = [0.; 3];
            for s in &raster.samples {
                if s.response[2] > 0. {
                    covered += 1.;
                    for (c, v) in rgb.iter_mut().zip(s.color_roughness) {
                        *c += v;
                    }
                }
            }
            if covered == 0. {
                continue;
            }
            for (v, c) in mean.color_roughness.iter_mut().zip(rgb) {
                *v = c / covered;
            }
            mean.response[2] = 0.;
            let slot = group * 3 + axis;
            let ox = slot % columns * tile;
            let oy = slot / columns * tile;
            for y in 0..tile {
                for x in 0..tile {
                    let mut s = mean;
                    if (2..18).contains(&x) && (2..18).contains(&y) {
                        let rx = (x - 2) * 2;
                        let ry = (y - 2) * 2;
                        let four = [
                            raster.samples[ry * 32 + rx],
                            raster.samples[ry * 32 + rx + 1],
                            raster.samples[(ry + 1) * 32 + rx],
                            raster.samples[(ry + 1) * 32 + rx + 1],
                        ];
                        let alpha = four.iter().map(|s| s.response[2]).sum::<f32>();
                        if alpha > 0. {
                            let mut color = [0.; 4];
                            let mut response = [0.; 4];
                            let mut emission = [0.; 4];
                            for q in &four {
                                let w = q.response[2] / alpha;
                                for k in 0..4 {
                                    color[k] += q.color_roughness[k] * w;
                                    response[k] += q.response[k] * w;
                                    emission[k] += q.emission[k] * w;
                                }
                            }
                            response[2] = alpha / 4.;
                            s = Sample {
                                color_roughness: color,
                                response,
                                emission,
                            };
                        }
                    }
                    atlas[(oy + y) * resolution + ox + x] = s;
                }
            }
            let base = positions.len() as u32;
            for (u, v) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                let p = center + right * (u * extent[0]) + up * (v * extent[1]);
                positions.push(p.to_array());
                coords.push([
                    (ox as f32 + 2. + (u + 0.5) * 16.) / resolution as f32,
                    (oy as f32 + 2. + (0.5 - v) * 16.) / resolution as f32,
                    0.,
                ]);
                let radial = (p - crown).normalize_or_zero();
                let mut normal = (forward * 0.55 + radial * 0.45).normalize_or_zero();
                if normal == Vec3::ZERO {
                    normal = forward;
                }
                normals.push(normal.to_array());
            }
            triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        }
    }
    if triangles.is_empty() || triangles.len() >= g.triangles.len() {
        return Ok(None);
    }
    let mut size = resolution;
    let mut start = 0;
    while size > 1 {
        let next = size / 2;
        for y in 0..next {
            for x in 0..next {
                let at = start + y * 2 * size + x * 2;
                atlas.push(
                    atlas[at]
                        .mix(atlas[at + 1], 0.5)
                        .mix(atlas[at + size].mix(atlas[at + size + 1], 0.5), 0.5),
                );
            }
        }
        start += size * size;
        size = next;
    }
    let recipe = Recipe {
        plane: materials::Plane::Xy,
        ..Default::default()
    };
    let procedural = Procedural {
        version: 1,
        recipe,
        fixed: Some(Fixed {
            resolution: resolution as u16,
            samples: Arc::new(atlas),
        }),
    };
    let material = materials::Material {
        procedural: Some(Arc::new(procedural)),
        surface: Some(materials::Surface {
            mode: materials::BlendMode::Mask,
            cutoff: 0.3,
            ..Default::default()
        }),
        ..Default::default()
    };
    let asset = Asset {
        id: id.into(),
        geometry: Arc::new(Geometry {
            positions,
            triangles,
            material_edge: None,
            material_coordinates: Some(coords),
        }),
        shading: Shading::Smooth,
        material,
        rig: None,
        clips: vec![],
    };
    Ok(Some((asset, normals, groups.len())))
}

/// Botanical ownership supplies groups; no disconnected-component inference.
pub(crate) fn plant_cards(
    a: &Asset,
    groups: &BTreeMap<u32, Vec<[u32; 3]>>,
    id: &str,
) -> Result<Candidate> {
    let (lo, hi) = bounds(&a.geometry);
    // Whole organ groups stay intact; coarser spatial cells bound atlas memory.
    // The same atlas is shared by every instance of this generated plant.
    for fraction in [0.09, 0.13, 0.18, 0.26, 0.4, 0.7] {
        if let Some(candidate) = cards(
            a,
            groups,
            &[],
            lo,
            hi,
            (hi - lo).max_element().max(0.001) * fraction,
            id,
        )?
            && candidate
                .0
                .material
                .procedural
                .as_ref()
                .and_then(|p| p.fixed.as_ref())
                .is_some_and(|f| f.resolution <= 512)
            {
                return Ok(Some(candidate));
            }
    }
    Ok(None)
}

/// Native fixed-atlas views. Alpha, surface response, normal and depth all come
/// from source triangles. Eight-pixel atlas gutters are excluded from UV domains.
/// Frames per side of the hemi-octahedral plant image.
pub(crate) const IMPOSTOR_GRID: usize = 8;
/// Pixels per frame side at the finest mip. Frames are cropped to the
/// plant's silhouette, so all of them hold plant.
pub(crate) const IMPOSTOR_FRAME: usize = 256;
#[derive(Clone, Copy)]
pub(crate) struct PlantImageOptions {
    pub frame_pixels: usize,
    pub workers: usize,
}
impl Default for PlantImageOptions {
    fn default() -> Self {
        Self { frame_pixels: IMPOSTOR_FRAME, workers: usize::MAX }
    }
}

/// Direction toward the viewer of hemi-octahedral frame `(i, j)` of an `n`×`n`
/// grid, in the plant's frame (Y up). The grid's border is the horizon.
pub(crate) fn hemi_octahedral(i: usize, j: usize, n: usize) -> Vec3 {
    let u = i as f32 / (n - 1) as f32 * 2. - 1.;
    let v = j as f32 / (n - 1) as f32 * 2. - 1.;
    let (x, z) = ((u + v) * 0.5, (u - v) * 0.5);
    Vec3::new(x, 1. - x.abs() - z.abs(), z).normalize()
}

/// Image axes of a frame looking along `-forward`; the renderer uses the same.
pub(crate) fn frame_basis(forward: Vec3) -> (Vec3, Vec3) {
    let reference = if forward.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
    let right = reference.cross(forward).normalize();
    (right, forward.cross(right))
}

/// Full-sphere octahedral encoding of a unit vector into [0, 1]².
fn octahedral(n: Vec3) -> [f32; 2] {
    let p = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-12);
    let sign = |v: f32| if v >= 0. { 1. } else { -1. };
    let (x, z) = if p.y < 0. {
        ((1. - p.z.abs()) * sign(p.x), (1. - p.x.abs()) * sign(p.z))
    } else {
        (p.x, p.z)
    };
    [x * 0.5 + 0.5, z * 0.5 + 0.5]
}

#[derive(Clone, Copy, Default)]
struct Texel {
    color: Vec3,
    alpha: f32,
    normal: Vec3,
    depth: f32,
    transmission: f32,
}

/// One frame, supersampled 2×2: coverage is the covered fraction, the other
/// channels are means over covered samples. Empty texels take their nearest
/// covered neighbour's surface so filtering never pulls in a void.
/// The rectangle `[centre right, centre up, half width, half height]` that
/// the plant's vertices cover seen along `-forward`, padded by a texel.
fn frame_rect(doc: &meshes::Document, center: Vec3, radius: f32, forward: Vec3, side: usize) -> Result<[f32; 4]> {
    let (right, up) = frame_basis(forward);
    let (mut lo, mut hi) = (glam::Vec2::splat(f32::INFINITY), glam::Vec2::splat(f32::NEG_INFINITY));
    for instance in &doc.instances {
        for p in &doc.asset(&instance.asset)?.geometry.positions {
            let q = Vec3::from(*p) - center;
            let v = glam::Vec2::new(q.dot(right), q.dot(up));
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return Ok([0., 0., radius, radius]);
    }
    let pad = (hi - lo) / (side as f32 - 2.) + glam::Vec2::splat(radius * 1e-3);
    let (lo, hi) = (lo - pad, hi + pad);
    let (c, h) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
    Ok([c.x, c.y, h.x, h.y])
}

fn impostor_frame(
    doc: &meshes::Document,
    center: Vec3,
    rect: [f32; 4],
    forward: Vec3,
    side: usize,
) -> Result<Vec<Texel>> {
    let (right, up) = frame_basis(forward);
    let capture = Capture {
        center: center + right * rect[0] + up * rect[1],
        right,
        up,
        forward,
        extent: [2. * rect[2], 2. * rect[3]],
    };
    let mut raster = Raster::new(side * 2);
    for instance in &doc.instances {
        let a = doc.asset(&instance.asset)?;
        let adaptive = crate::materials::adaptive::Projection::new(a);
        raster.tint = instance.color;
        for t in &a.geometry.triangles {
            raster.triangle(a, *t, adaptive.as_ref(), &capture);
        }
    }
    let mut out = vec![Texel::default(); side * side];
    let mut known = vec![false; side * side];
    for y in 0..side {
        for x in 0..side {
            let mut t = Texel::default();
            let mut n = 0.;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = (y * 2 + dy) * side * 2 + x * 2 + dx;
                if !raster.z[at].is_finite() {
                    continue;
                }
                let s = &raster.samples[at];
                let mut normal = Vec3::from(raster.normals[at]);
                if normal.dot(forward) < 0. {
                    normal = -normal;
                }
                t.color += Vec3::new(s.color_roughness[0], s.color_roughness[1], s.color_roughness[2]);
                t.normal += normal;
                t.depth += raster.z[at];
                t.transmission += s.emission[3];
                n += 1.;
            }
            if n > 0. {
                t.color /= n;
                t.normal = t.normal.normalize_or(forward);
                t.depth /= n;
                t.transmission /= n;
                t.alpha = n / 4.;
                known[y * side + x] = true;
            }
            out[y * side + x] = t;
        }
    }
    for _ in 0..side / 2 {
        let prior = known.clone();
        let mut grew = false;
        for y in 0..side {
            for x in 0..side {
                let at = y * side + x;
                if prior[at] {
                    continue;
                }
                let near = [
                    x.checked_sub(1).map(|q| y * side + q),
                    (x + 1 < side).then_some(y * side + x + 1),
                    y.checked_sub(1).map(|q| q * side + x),
                    (y + 1 < side).then_some((y + 1) * side + x),
                ];
                if let Some(n) = near.into_iter().flatten().find(|n| prior[*n]) {
                    out[at] = Texel {
                        alpha: 0.,
                        ..out[n]
                    };
                    known[at] = true;
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    for (t, k) in out.iter_mut().zip(&known) {
        if !k {
            t.normal = forward;
        }
    }
    Ok(out)
}

/// Darkest an image texel gets when no frame sees it: the crown's own shade.
const CROWN_SHADE: f32 = 0.55;
/// How far behind a frame's nearest surface a point still counts as on it
/// (share of the plant's radius): a needle tuft's thickness.
const CROWN_SURFACE: f32 = 0.04;

/// Darken what lies inside the crown. A plant up close shows its depth
/// through gaps: the shoots seen there are shaded by the shoots around them.
/// An image keeps only the nearest surface and its albedo, so without this it
/// reads as a flat, pale block. Each texel's point is tested against every
/// other frame's depth: the share of views (sky weighted) that see it is its
/// light, as a crude ambient occlusion from the frames themselves.
fn crown_light(frames: &mut [Vec<Texel>], rects: &[[f32; 4]], n: usize, side: usize) {
    let views: Vec<(Vec3, Vec3, Vec3, [f32; 4], f32)> = (0..n * n)
        .map(|k| {
            let forward = hemi_octahedral(k % n, k / n, n);
            let (right, up) = frame_basis(forward);
            (forward, right, up, rects[k], 0.5 + forward.y.max(0.))
        })
        .collect();
    let radius = rects.iter().map(|r| r[2].max(r[3])).fold(0f32, f32::max);
    let slack = radius * CROWN_SURFACE;
    let total: f32 = views.iter().map(|v| v.4).sum();
    let read: &[Vec<Texel>] = frames;
    let light: Vec<Vec<f32>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..n * n)
            .map(|k| {
                let views = &views;
                scope.spawn(move || {
                    let (_, right, up, rect, _) = views[k];
                    let forward = views[k].0;
                    (0..side * side)
                        .map(|at| {
                            // Gutter texels carry a neighbour's surface: shade
                            // them alike so filtering pulls in no brighter rim.
                            let t = &read[k][at];
                            let (x, y) = ((at % side) as f32 + 0.5, (at / side) as f32 + 0.5);
                            let point = right * (rect[0] + (x / side as f32 - 0.5) * 2. * rect[2])
                                + up * (rect[1] + (0.5 - y / side as f32) * 2. * rect[3])
                                + forward * t.depth;
                            let mut seen = 0.;
                            for (j, &(f, r, u, q, w)) in views.iter().enumerate() {
                                let sx = ((point.dot(r) - q[0]) / (2. * q[2]) + 0.5) * side as f32;
                                let sy = (0.5 - (point.dot(u) - q[1]) / (2. * q[3])) * side as f32;
                                let open = if sx < 0. || sy < 0. || sx >= side as f32 || sy >= side as f32 {
                                    true
                                } else {
                                    let other = &read[j][sy as usize * side + sx as usize];
                                    other.alpha <= 0. || point.dot(f) >= other.depth - slack
                                };
                                if open {
                                    seen += w;
                                }
                            }
                            seen / total
                        })
                        .collect()
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_default()).collect()
    });
    for (frame, light) in frames.iter_mut().zip(light) {
        for (t, l) in frame.iter_mut().zip(light) {
            t.color *= CROWN_SHADE + (1. - CROWN_SHADE) * l;
        }
    }
}

/// Bake the plant as a hemi-octahedral impostor: `IMPOSTOR_GRID`² frames of
/// albedo/coverage and normal/depth/transmission, framed by the bounding
/// sphere. Each mip keeps the finest mip's covered share, so distant trees
/// neither thin out nor vanish.
pub(crate) fn plant_octahedral(
    doc: &meshes::Document,
    center: Vec3,
    radius: f32,
) -> Result<crate::botany::representations::Impostor> {
    plant_octahedral_with(doc, center, radius, PlantImageOptions::default())
}

pub(crate) fn plant_octahedral_with(
    doc: &meshes::Document, center: Vec3, radius: f32, options: PlantImageOptions,
) -> Result<crate::botany::representations::Impostor> {
    plant_frames(doc, center, radius, None, options)
}

pub(crate) fn canopy_atlas(
    doc: &meshes::Document, center: Vec3, radius: f32, rects: &[[f32;4]], options: PlantImageOptions,
) -> Result<Arc<Vec<u8>>> {
    let layer = plant_frames(doc, center, radius, Some(rects), options)?;
    Ok(Arc::new(layer.albedo.chunks_exact(4).zip(layer.surface.chunks_exact(4))
        .flat_map(|(a,s)| [a[3],s[2]]).collect()))
}

fn plant_frames(
    doc: &meshes::Document, center: Vec3, radius: f32, fixed: Option<&[[f32;4]]>,
    options: PlantImageOptions,
) -> Result<crate::botany::representations::Impostor> {
    if !radius.is_finite() || radius <= 0. || !center.is_finite() {
        return Err(invalid("Invalid botanical image bounds"));
    }
    let (n, f) = (IMPOSTOR_GRID, options.frame_pixels);
    if !matches!(f, 128 | 256) || options.workers == 0 {
        return Err(invalid("Botanical images require 128 or 256 pixels per view and at least one worker"));
    }
    let mips = (f.ilog2() - 2) as usize;
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()).min(n * n).min(options.workers);
    let frames = std::thread::scope(|scope| {
        let workers = (0..threads)
            .map(|w| {
                scope.spawn(move || {
                    (w..n * n)
                        .step_by(threads)
                        .map(|k| {
                            let forward = hemi_octahedral(k % n, k / n, n);
                            let rect = match fixed { Some(r) => r[k], None => frame_rect(doc, center, radius, forward, f)? };
                            impostor_frame(doc, center, rect, forward, f).map(|t| (k, t, rect))
                        })
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect::<Vec<_>>();
        let mut frames = vec![vec![]; n * n];
        let mut rects = vec![[0f32; 4]; n * n];
        for w in workers {
            for (k, t, rect) in w.join().map_err(|_| invalid("Impostor bake worker failed"))?? {
                frames[k] = t;
                rects[k] = rect;
            }
        }
        Ok::<_, crate::model::Error>((frames, rects))
    })?;
    let (mut frames, rects) = frames;
    if fixed.is_none() { crown_light(&mut frames, &rects, n, f); }
    let mut albedo = vec![];
    let mut surface = vec![];
    let mut level = frames;
    for mip in 0..mips {
        let side = f >> mip;
        if mip > 0 {
            for (k, frame) in level.iter_mut().enumerate() {
                let mut next = vec![Texel::default(); side * side];
                for y in 0..side {
                    for x in 0..side {
                        let c = [(0, 0), (1, 0), (0, 1), (1, 1)]
                            .map(|(dx, dy)| frame[(y * 2 + dy) * side * 2 + x * 2 + dx]);
                        let weight = c.iter().map(|t| t.alpha).sum::<f32>();
                        let w = |t: &Texel| if weight > 1e-6 { t.alpha / weight } else { 0.25 };
                        let mut t = Texel {
                            alpha: weight * 0.25,
                            ..Default::default()
                        };
                        for child in &c {
                            t.color += child.color * w(child);
                            t.normal += child.normal * w(child);
                            t.depth += child.depth * w(child);
                            t.transmission += child.transmission * w(child);
                        }
                        t.normal = t.normal.normalize_or(hemi_octahedral(k % n, k / n, n));
                        next[y * side + x] = t;
                    }
                }
                // Coverage-preserving alpha: the share of texels passing the
                // renderer's 0.5 test matches the finest mip's share.
                let covered = |texels: &[Texel], s: f32| {
                    texels.iter().filter(|t| t.alpha * s >= 0.5).count() as f32 / texels.len() as f32
                };
                let target = covered(frame, 1.);
                let (mut lo, mut hi) = (0.25f32, 8f32);
                for _ in 0..16 {
                    let mid = (lo * hi).sqrt();
                    if covered(&next, mid) < target {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let s = if (covered(&next, lo) - target).abs() <= (covered(&next, hi) - target).abs() {
                    lo
                } else {
                    hi
                };
                for t in &mut next {
                    t.alpha = (t.alpha * s).min(1.);
                }
                *frame = next;
            }
        }
        let atlas = n * side;
        let start = albedo.len();
        albedo.resize(start + atlas * atlas * 4, 0u8);
        surface.resize(start + atlas * atlas * 4, 0u8);
        let byte = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u8;
        let srgb = |v: f32| {
            let v = v.clamp(0., 1.);
            if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
        };
        for (k, frame) in level.iter().enumerate() {
            let (ox, oy) = (k % n * side, k / n * side);
            for y in 0..side {
                for x in 0..side {
                    let t = &frame[y * side + x];
                    let at = start + ((oy + y) * atlas + ox + x) * 4;
                    let e = octahedral(t.normal);
                    albedo[at..at + 4].copy_from_slice(&[
                        byte(srgb(t.color.x)),
                        byte(srgb(t.color.y)),
                        byte(srgb(t.color.z)),
                        byte(t.alpha),
                    ]);
                    surface[at..at + 4].copy_from_slice(&[
                        byte(e[0]),
                        byte(e[1]),
                        byte(t.depth / radius * 0.5 + 0.5),
                        byte(t.transmission),
                    ]);
                }
            }
        }
    }
    Ok(crate::botany::representations::Impostor {
        grid: n as u8,
        frame_px: f as u16,
        mips: mips as u8,
        albedo: Arc::new(albedo),
        surface: Arc::new(surface),
        snow: Arc::default(),
        rects,
    })
}

