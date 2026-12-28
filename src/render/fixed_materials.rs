//! Renderer-owned PBR images. Editable recipes and their float32 CPU samples
//! remain authoritative; no procedural field is evaluated to upload a fixed tile.
use crate::materials::{Material, recipe::Fixed};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) type Slots = BTreeMap<usize, [f32; 4]>;

pub(crate) struct Gpu {
    pub views: [wgpu::TextureView; 3],
    pub sampler: wgpu::Sampler,
    sources: Vec<Fixed>,
    pub slots: Slots,
    pub bytes: u64,
    pub uploads: u64,
    pub enabled: bool,
}
fn bucket(size: u16) -> usize {
    if size <= 64 {
        0
    } else if size <= 256 {
        1
    } else {
        2
    }
}
fn image(device: &wgpu::Device, size: u32, layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cached fixed PBR tiles"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers.max(1),
        },
        mip_level_count: size.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
fn view(image: &wgpu::Texture) -> wgpu::TextureView {
    image.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}
impl Gpu {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            views: std::array::from_fn(|_| view(&image(device, 1, 1))),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("periodic PBR linear mip filtering"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            sources: vec![],
            slots: Slots::new(),
            bytes: 24,
            uploads: 0,
            enabled: !std::env::var("IGNIS_FIXED_TEXTURES").is_ok_and(|v| v == "0"),
        }
    }
    /// Called on material changes only. Age/domain/tint changes sharing the same
    /// fixed payload do not repack or upload image data.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        materials: &[Material],
    ) -> bool {
        if !self.enabled {
            return false;
        }
        let mut seen = std::collections::BTreeSet::new();
        let sources: Vec<_> = materials
            .iter()
            .flat_map(Material::programs)
            .filter_map(|program| program.fixed.as_ref())
            .filter(|f| seen.insert(Arc::as_ptr(&f.samples) as usize))
            .cloned()
            .collect();
        if sources.len() == self.sources.len()
            && sources.iter().zip(&self.sources).all(|(a, b)| {
                a.resolution == b.resolution
                    && (Arc::ptr_eq(&a.samples, &b.samples)
                        || bytemuck::cast_slice::<_, u8>(&a.samples)
                            == bytemuck::cast_slice::<_, u8>(&b.samples))
            })
        {
            // Loading/regenerating an identical immutable tile may give it a
            // new CPU Arc. Rekey references without replacing GPU images.
            self.slots = sources
                .iter()
                .zip(&self.sources)
                .filter_map(|(new, old)| {
                    self.slots
                        .get(&(Arc::as_ptr(&old.samples) as usize))
                        .map(|slot| (Arc::as_ptr(&new.samples) as usize, *slot))
                })
                .collect();
            self.sources = sources;
            return false;
        }
        let mut sizes = [1u32; 3];
        let mut counts = [0u32; 3];
        self.slots.clear();
        let limit = device.limits().max_texture_array_layers;
        // Device-layer overflow keeps the existing float32 storage path. Never
        // omit a material or silently reduce its authored image resolution.
        for f in &sources {
            let b = bucket(f.resolution);
            let constant = f
                .samples
                .iter()
                .all(|s| s.emission == f.samples[0].emission);
            let channels = if constant { 2 } else { 3 };
            if counts[b] + channels <= limit {
                sizes[b] = sizes[b].max(u32::from(f.resolution));
                self.slots.insert(
                    Arc::as_ptr(&f.samples) as usize,
                    [b as f32, counts[b] as f32, 0., u8::from(constant) as f32],
                );
                counts[b] += channels;
            }
        }
        let images: [_; 3] = std::array::from_fn(|b| image(device, sizes[b], counts[b]));
        self.bytes = 0;
        for b in 0..3 {
            let n = sizes[b] as u64;
            self.bytes += ((4 * n * n - 1) / 3) * 8 * u64::from(counts[b].max(1));
        }
        for f in &sources {
            let Some(slot) = self.slots.get_mut(&(Arc::as_ptr(&f.samples) as usize)) else {
                continue;
            };
            let b = slot[0] as usize;
            slot[2] = f32::from(f.resolution) / sizes[b] as f32;
            let mut size = sizes[b];
            let mut native = u32::from(f.resolution);
            let mut offset = 0usize;
            for level in 0..=sizes[b].ilog2() {
                for channel in 0..if slot[3] > 0.5 { 2 } else { 3 } {
                    let mut pixels = Vec::<u16>::with_capacity((size * size * 4) as usize);
                    for y in 0..size {
                        for x in 0..size {
                            let s =
                                f.samples[offset + ((y % native) * native + x % native) as usize];
                            let values = match channel {
                                0 => s.color_roughness,
                                1 => s.response,
                                _ => s.emission,
                            };
                            pixels.extend(values.map(|v| half::f16::from_f32(v).to_bits()));
                        }
                    }
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &images[b],
                            mip_level: level,
                            origin: wgpu::Origin3d {
                                x: 0,
                                y: 0,
                                z: slot[1] as u32 + channel,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytemuck::cast_slice(&pixels),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(size * 8),
                            rows_per_image: Some(size),
                        },
                        wgpu::Extent3d {
                            width: size,
                            height: size,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                if native > 1 {
                    offset += (native * native) as usize;
                    native /= 2;
                }
                size = (size / 2).max(1);
            }
        }
        self.views = images.each_ref().map(view);
        self.sources = sources;
        self.uploads += 1;
        true
    }
}

pub(crate) fn slot(slots: &Slots, fixed: &Fixed) -> Option<[f32; 4]> {
    slots.get(&(Arc::as_ptr(&fixed.samples) as usize)).copied()
}

// Keep the portable packet shader independent of native texture bindings. Its
// packer uses kind2/storage; all native consumers share this substitution.
pub(crate) fn shader() -> String {
    let (before,after)=include_str!("../scene.wgsl").split_once(
        "fn fixed_gpu_sample(info:vec4<u32>,uv:vec2<f32>,lod:f32)->SurfaceSample { return sample_load(info.y+2u); }")
        .expect("Native fixed-material shader insertion point");
    format!("{before}{}{after}", include_str!("fixed_materials.wgsl"))
}
