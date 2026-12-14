//! Optional HDR scene output, filmic display transform and spatial edge antialiasing.
pub(crate) struct Quality {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    target: Option<(u32, u32, wgpu::TextureView, wgpu::BindGroup)>,
}
impl Quality {
    pub fn requested() -> bool {
        std::env::var("IGNIS_RENDER_QUALITY").is_ok_and(|v| v == "1")
    }
    pub fn new(device: &wgpu::Device, output: wgpu::TextureFormat) -> Self {
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("HDR display and spatial antialiasing"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render_quality.wgsl").into()),
        });
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("HDR display inputs"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("HDR display"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
            label: Some("HDR filmic and spatial AA"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HDR exposure"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            params,
            target: None,
        }
    }
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) -> wgpu::TextureView {
        let exposure = std::env::var("IGNIS_RENDER_EXPOSURE_EV")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.)
            .clamp(-16., 16.);
        let aa = !std::env::var("IGNIS_RENDER_AA").is_ok_and(|v| v == "0");
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::cast_slice(&[exposure.exp2(), f32::from(aa), 0., 0.]),
        );
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.0 != width || t.1 != height)
        {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("HDR scene linear RGBA16F"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("HDR display source"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.params.as_entire_binding(),
                    },
                ],
            });
            self.target = Some((width, height, view, bind));
        }
        self.target.as_ref().unwrap().2.clone()
    }
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("HDR display resolve"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timing.map(|t| t.pass("hdr_resolve")),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.target.as_ref().unwrap().3, &[]);
        pass.draw(0..3, 0..1);
    }
}
