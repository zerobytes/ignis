//! Cached world-space directional ambient visibility from opaque static meshes.
//! Approximate voxel transport, not GI or exact triangle ray tracing.
use crate::render::RenderFrame;
use glam::Vec3;
use std::sync::Arc;

pub(crate) struct Field {
    pub views: [wgpu::TextureView; 2],
    pub sampler: wgpu::Sampler,
    pub params: wgpu::Buffer,
    key: Vec<(Arc<crate::meshes::Geometry>, [u32; 16])>,
    resolution: usize,
    strength: f32,
    pub stats: serde_json::Value,
}
pub fn requested() -> bool {
    std::env::var("IGNIS_WORLD_AMBIENT").is_ok_and(|v| v == "1")
}
pub fn texture_layout(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}
pub fn sampler_layout() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 15,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
pub fn params_layout() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 16,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
// RGB9E5: three directional visibilities in one hardware-filtered32-bit texel.
fn packed(v: [f32; 3]) -> u32 {
    let q = v.map(|x| (x.clamp(0., 1.) * 256.).round() as u32);
    (16 << 27) | (q[2] << 18) | (q[1] << 9) | q[0]
}
fn volume(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    n: usize,
    pixels: &[u32],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: n as u32,
        height: n as u32,
        depth_or_array_layers: n as u32,
    };
    let image = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("world ambient directional visibility"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgb9e5Ufloat,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &image,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(pixels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(n as u32 * 4),
            rows_per_image: Some(n as u32),
        },
        size,
    );
    image.create_view(&Default::default())
}
fn index(p: [usize; 3], n: usize) -> usize {
    p[0] + n * (p[1] + n * p[2])
}
fn triangle_box(p: [Vec3; 3], center: Vec3, half: f32) -> bool {
    let p = p.map(|v| v - center);
    let edges = [p[1] - p[0], p[2] - p[1], p[0] - p[2]];
    let plane = edges[0].cross(edges[1]);
    if p[0].dot(plane).abs() > half * plane.abs().element_sum() {
        return false;
    }
    for e in edges {
        for a in [Vec3::X, Vec3::Y, Vec3::Z] {
            let axis = e.cross(a);
            let d = p.map(|v| v.dot(axis));
            let r = half * axis.abs().element_sum();
            if d.into_iter().fold(f32::INFINITY, f32::min) > r
                || d.into_iter().fold(f32::NEG_INFINITY, f32::max) < -r
            {
                return false;
            }
        }
    }
    true
}
impl Field {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let white = [packed([1.; 3])];
        Self {
            views: std::array::from_fn(|_| volume(device, queue, 1, &white)),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("world ambient trilinear"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("world ambient region"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            key: vec![],
            resolution: 0,
            strength: 0.,
            stats: serde_json::json!({"active":false,"requested":requested(),"texture_bytes":8}),
        }
    }
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &RenderFrame,
        supported_adapter: bool,
    ) -> bool {
        if !requested() {
            return false;
        }
        let strength = std::env::var("IGNIS_WORLD_AMBIENT_STRENGTH")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.9)
            .clamp(0., 1.);
        let supported = supported_adapter
            && frame.planet_air.is_none()
            && !frame.meshes.canonical_planet
            && frame.meshes.planet_grass.is_none()
            && frame.boxes.is_empty()
            && frame.meshes.dynamic_material_assets.is_empty()
            && frame.meshes.drawn_avatars.is_empty()
            && frame.meshes.draws.iter().all(|d| {
                d.eligible && {
                    let m = &frame.meshes.source.assets[d.asset].material;
                    m.transmission == 0.
                        && m.surface.as_ref().is_none_or(|s| {
                            s.mode == crate::materials::BlendMode::Opaque && s.coverage.is_none()
                        })
                }
            });
        if !requested() || !supported || strength == 0. || frame.meshes.draws.is_empty() {
            queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&[0f32; 8]));
            let changed = self.resolution != 0;
            if changed {
                let white = [packed([1.; 3])];
                self.views = std::array::from_fn(|_| volume(device, queue, 1, &white));
                self.resolution = 0;
            }
            self.strength = 0.;
            self.key.clear();
            self.stats = serde_json::json!({"requested":requested(),"active":false,"texture_bytes":8,"reason":"Disabled, zero strength, or unsupported non-static/alpha/primitive/planet geometry"});
            return changed;
        }
        let n = std::env::var("IGNIS_WORLD_AMBIENT_RESOLUTION")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(128)
            .clamp(32, 192)
            .min(device.limits().max_texture_dimension_3d as usize);
        let same = self.resolution == n
            && self.strength == strength
            && self.key.len() == frame.meshes.draws.len()
            && self.key.iter().zip(&frame.meshes.draws).all(|((g, m), d)| {
                Arc::ptr_eq(g, &frame.meshes.source.assets[d.asset].geometry)
                    && *m == d.world.to_cols_array().map(f32::to_bits)
            });
        if same {
            return false;
        }
        let start = std::time::Instant::now();
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let mut flat_lo = lo;
        let mut flat_hi = hi;
        for d in &frame.meshes.draws {
            let g = &frame.meshes.source.assets[d.asset].geometry;
            let mut a = Vec3::splat(f32::INFINITY);
            let mut b = Vec3::splat(f32::NEG_INFINITY);
            for p in &g.positions {
                let p = d.world.transform_point3(Vec3::from(*p));
                a = a.min(p);
                b = b.max(p);
            }
            flat_lo = flat_lo.min(a);
            flat_hi = flat_hi.max(b);
            if (b - a).min_element() > 0.0001 {
                lo = lo.min(a);
                hi = hi.max(b);
            }
        }
        if !lo.is_finite() {
            lo = flat_lo;
            hi = flat_hi;
        }
        if !lo.is_finite() || !hi.is_finite() {
            return false;
        }
        // Flat receivers contribute occupancy but do not expand a bounded object
        // field into an enormous ground-plane domain.
        let side = ((hi - lo).max_element() + 2.).max(2.);
        let origin = (lo + hi) * 0.5 - Vec3::splat(side * 0.5);
        let cell = side / n as f32;
        let mut density = vec![[0f32; 3]; n * n * n];
        let mut triangles = 0u64;
        for d in &frame.meshes.draws {
            let g = &frame.meshes.source.assets[d.asset].geometry;
            for tri in &g.triangles {
                let p = tri.map(|i| {
                    d.world
                        .transform_point3(Vec3::from(g.positions[i as usize]))
                });
                let a = p[0].min(p[1]).min(p[2]);
                let b = p[0].max(p[1]).max(p[2]);
                if (b - origin).min_element() < 0.
                    || (a - (origin + Vec3::splat(side))).max_element() > 0.
                {
                    continue;
                }
                let first = ((a - origin) / cell)
                    .floor()
                    .max(Vec3::ZERO)
                    .min(Vec3::splat((n - 1) as f32))
                    .to_array()
                    .map(|v| v as usize);
                let last = ((b - origin) / cell)
                    .floor()
                    .max(Vec3::ZERO)
                    .min(Vec3::splat((n - 1) as f32))
                    .to_array()
                    .map(|v| v as usize);
                let area = (p[1] - p[0]).cross(p[2] - p[0]).abs() * 0.5 / (cell * cell);
                if !area.is_finite() || area.max_element() == 0. {
                    continue;
                }
                if first == last {
                    let i = index(first, n);
                    for axis in 0..3 {
                        density[i][axis] = (density[i][axis] + area[axis]).min(32.);
                    }
                    triangles += 1;
                    continue;
                }
                let mut cells = Vec::new();
                for z in first[2]..=last[2] {
                    for y in first[1]..=last[1] {
                        for x in first[0]..=last[0] {
                            let q = [x, y, z];
                            let center = origin
                                + (Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5))
                                    * cell;
                            if first == last || triangle_box(p, center, cell * 0.50001) {
                                cells.push(index(q, n));
                            }
                        }
                    }
                }
                let area = area / cells.len().max(1) as f32;
                for i in cells {
                    for axis in 0..3 {
                        density[i][axis] = (density[i][axis] + area[axis]).min(32.);
                    }
                }
                triangles += 1;
            }
        }
        let mut hemispheres = vec![[0f32; 6]; n * n * n];
        let mut tau = vec![0f32; n * n * n];
        let mut weights = [0f32; 6];
        for dz in -1i32..=1 {
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let dir = [dx, dy, dz];
                    let unit = Vec3::new(dx as f32, dy as f32, dz as f32).normalize();
                    let w = [
                        unit.x.max(0.),
                        unit.y.max(0.),
                        unit.z.max(0.),
                        (-unit.x).max(0.),
                        (-unit.y).max(0.),
                        (-unit.z).max(0.),
                    ];
                    for a in 0..6 {
                        weights[a] += w[a];
                    }
                    let order = |i: usize, d: i32| if d > 0 { n - 1 - i } else { i };
                    for iz in 0..n {
                        let z = order(iz, dz);
                        for iy in 0..n {
                            let y = order(iy, dy);
                            for ix in 0..n {
                                let x = order(ix, dx);
                                let p = [x, y, z];
                                let q = [x as i32 + dx, y as i32 + dy, z as i32 + dz];
                                let i = index(p, n);
                                let incoming = if q.iter().all(|v| *v >= 0 && *v < n as i32) {
                                    tau[index(q.map(|v| v as usize), n)]
                                } else {
                                    0.
                                };
                                let opacity = (0..3)
                                    .map(|a| density[i][a] * dir[a].unsigned_abs() as f32)
                                    .sum::<f32>();
                                tau[i] = (incoming + opacity).min(40.);
                                let visibility = (-2. * incoming).exp();
                                for a in 0..6 {
                                    hemispheres[i][a] += visibility * w[a];
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut bytes = vec![0u32; n * n * n];
        for (bank, view) in self.views.iter_mut().enumerate() {
            for (i, h) in hemispheres.iter().enumerate() {
                bytes[i] = packed(std::array::from_fn(|a| {
                    h[bank * 3 + a] / weights[bank * 3 + a]
                }));
            }
            *view = volume(device, queue, n, &bytes);
        }
        let max = origin + Vec3::splat(side);
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::cast_slice(&[
                origin.x, origin.y, origin.z, cell, max.x, max.y, max.z, strength,
            ]),
        );
        self.key = frame
            .meshes
            .draws
            .iter()
            .map(|d| {
                (
                    frame.meshes.source.assets[d.asset].geometry.clone(),
                    d.world.to_cols_array().map(f32::to_bits),
                )
            })
            .collect();
        self.resolution = n;
        self.strength = strength;
        self.stats = serde_json::json!({"requested":true,"active":true,"resolution":n,"cell_metres":cell,"bounds":[origin.to_array(),max.to_array()],"texture_bytes":n*n*n*8,"build_ms":start.elapsed().as_secs_f64()*1000.,"triangles":triangles,"directions":26,"strength":strength,"format":"two RGB9E5 directional volumes","method":"Approximate static world-space ambient visibility; diffuse ambient only; no GI, reflections or dynamic occluders"});
        true
    }
}
