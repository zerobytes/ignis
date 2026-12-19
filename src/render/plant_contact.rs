//! Trilinear samples of the same mechanical state for surface and depth draws.
use crate::{
    botany::contact::field::{HEIGHT, SIDE},
    planet::contact::Frame,
};

pub(super) struct Volume {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    uploaded: std::sync::Weak<Vec<[i8; 4]>>,
}

impl Volume {
    pub fn new(device: &wgpu::Device) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("plant contact"),
            size: wgpu::Extent3d {
                width: SIDE as u32,
                height: HEIGHT as u32,
                depth_or_array_layers: 2 * SIDE as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Snorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            texture,
            view,
            sampler,
            uploaded: Default::default(),
        }
    }
    pub fn upload(&mut self, queue: &wgpu::Queue, frame: &Frame) {
        if self
            .uploaded
            .upgrade()
            .is_some_and(|v| std::sync::Arc::ptr_eq(&v, &frame.pixels))
        {
            return;
        }
        queue.write_texture(
            self.texture.as_image_copy(),
            bytemuck::cast_slice(frame.pixels.as_slice()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * SIDE as u32),
                rows_per_image: Some(HEIGHT as u32),
            },
            self.texture.size(),
        );
        self.uploaded = std::sync::Arc::downgrade(&frame.pixels);
    }
    pub fn entries(&self) -> [wgpu::BindGroupEntry<'_>; 2] {
        [
            wgpu::BindGroupEntry {
                binding: 17,
                resource: wgpu::BindingResource::TextureView(&self.view),
            },
            wgpu::BindGroupEntry {
                binding: 18,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            },
        ]
    }
}
pub(super) const LAYOUT: [wgpu::BindGroupLayoutEntry; 2] = [
    wgpu::BindGroupLayoutEntry {
        binding: 17,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    },
    wgpu::BindGroupLayoutEntry {
        binding: 18,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    },
];
