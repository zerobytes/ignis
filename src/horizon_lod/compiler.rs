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
fn reduce(a: &Asset, n: &[Vec3], budget: usize, id: &str) -> Result<Candidate> {
    let g = &a.geometry;
    let indices = g.triangles.iter().flatten().copied().collect::<Vec<_>>();
    let adapter = meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&g.positions), 12, 0)
        .map_err(|e| invalid(e.to_string()))?;
    let mut error = 0.;
    let indices = meshopt::simplify_sloppy(&indices, &adapter, budget * 3, 1., Some(&mut error));
    if indices.is_empty() || indices.len() >= g.triangles.len() * 3 {
        return Ok(None);
    }
    let mut remap = BTreeMap::new();
    let mut positions = vec![];
    let mut normals = vec![];
    let mut rest = vec![];
    let mut triangles = vec![];
    for t in indices.chunks_exact(3) {
        let v = t
            .iter()
            .map(|&i| {
                *remap.entry(i).or_insert_with(|| {
                    let j = positions.len() as u32;
                    positions.push(g.positions[i as usize]);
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
        material_edge: None, material_coordinates: Some(rest),
    });
    Ok(Some((asset, normals, 0)))
}
fn sample(a: &Asset, rest: Vec3, footprint: f32) -> Sample {
    if let Some(p) = &a.material.procedural {
        return p.sample(p.recipe.coordinate(rest.to_array()), footprint);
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
    samples: Vec<Sample>,
    z: Vec<f32>,
    side: usize,
}
impl Raster {
    fn new(side: usize) -> Self {
        let mut empty = Sample::default();
        empty.response[2] = 0.;
        Self {
            samples: vec![empty; side * side],
            z: vec![f32::NEG_INFINITY; side * side],
            side,
        }
    }
    fn triangle(&mut self, a: &Asset, t: [u32; 3], capture: &Capture) {
        let Capture {
            center,
            right,
            up,
            forward,
            extent,
        } = *capture;
        let g = &a.geometry;
        let p = t.map(|i| Vec3::from(g.positions[i as usize]));
        let rest = t.map(|i| {
            Vec3::from(
                g.material_coordinates
                    .as_ref()
                    .map_or(g.positions[i as usize], |r| r[i as usize]),
            )
        });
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
        let fp = (extent[0].max(extent[1]) / self.side as f32)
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
                let mut s = sample(a, rest[0] * u + rest[1] * v + rest[2] * w, fp);
                s.response[2] *= a.material.surface.as_ref().map_or(1., |s| s.opacity);
                if s.response[2] < a.material.surface.as_ref().map_or(0.5, |s| s.cutoff) {
                    continue;
                }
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
            material_edge: None, material_coordinates: Some(coords),
        }),
        shading: Shading::Smooth,
        material,
        rig: None,
        clips: vec![],
    };
    Ok(Some((asset, normals, groups.len())))
}
