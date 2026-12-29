//! Keep a single filtered atlas for the current resident tile set.
use crate::overworld::LightField;
use std::sync::Arc;

pub(super) struct Atlas {
    pub view: wgpu::TextureView,
    source: Option<Arc<LightField>>,
}

impl Atlas {
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        field: Option<&Arc<LightField>>,
    ) -> bool {
        match (&self.source, field) {
            (None, None) => return false,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => return false,
            _ => {}
        }
        *self = Self::new(device, queue, field);
        true
    }

    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        field: Option<&Arc<LightField>>,
    ) -> Self {
        let side = field.map_or(1, |f| f.side);
        let size = wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 3,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Biome direct, fill and air"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if let Some(field) = field {
            queue.write_texture(
                texture.as_image_copy(),
                bytemuck::cast_slice(&field.pixels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 8),
                    rows_per_image: Some(side),
                },
                size,
            );
        }
        Self {
            view: texture.create_view(&Default::default()),
            source: field.cloned(),
        }
    }
}
