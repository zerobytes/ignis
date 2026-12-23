//! Bounded, order-independent surface composition. No geometry-specific rules.
#[derive(Default)]
pub(crate) struct Transparency {
    gpu: Option<Gpu>,
    targets: Option<Targets>,
    pub draw_units: usize,
}
struct Gpu {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}
struct Targets {
    size: (u32, u32),
    background: wgpu::TextureView,
    layers: [wgpu::TextureView; 3],
    group: wgpu::BindGroup,
}
pub(crate) fn targets() -> [Option<wgpu::ColorTargetState>; 3] {
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let multiply = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    };
    [add, multiply, add].map(|component| {
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend: Some(wgpu::BlendState {
                color: component,
                alpha: component,
            }),
            write_mask: wgpu::ColorWrites::ALL,
        })
    })
}
impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("surface composition inputs"),
            entries: &(0..4)
                .map(|binding| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                })
                .collect::<Vec<_>>(),
        });
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("surface transparency composition"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render_transparency.wgsl").into()),
        });
        let pipeline_layout = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("surface composition"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
            label: Some("surface composition"),
            layout: Some(&pipeline_layout),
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
                    format,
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
        Gpu { layout, pipeline }
    }
}
/// Precompiles the composition pass, built on the first transparent frame.
pub(crate) fn warm(device: &wgpu::Device, format: wgpu::TextureFormat) {
    drop(Gpu::new(device, format));
}
impl Transparency {
    /// `reserve` keeps the targets allocated while nothing is transparent,
    /// so the first effect of a scene that declares effects does not allocate.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        draw_units: usize,
        reserve: bool,
    ) {
        self.draw_units = draw_units;
        if draw_units == 0 && !reserve {
            self.targets = None;
            return;
        }
        let gpu = self.gpu.get_or_insert_with(|| Gpu::new(device, format));
        if self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == (width, height))
        {
            return;
        }
        let image = |name, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(name),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let background = image("opaque background for surface composition", format);
        let layers = [
            "weighted surface radiance",
            "colored surface transmission",
            "additive surface radiance",
        ]
        .map(|name| image(name, wgpu::TextureFormat::Rgba16Float));
        let views = [&background, &layers[0], &layers[1], &layers[2]];
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface composition inputs"),
            layout: &gpu.layout,
            entries: &views
                .iter()
                .enumerate()
                .map(|(binding, view)| wgpu::BindGroupEntry {
                    binding: binding as u32,
                    resource: wgpu::BindingResource::TextureView(view),
                })
                .collect::<Vec<_>>(),
        });
        self.targets = Some(Targets {
            size: (width, height),
            background,
            layers,
            group,
        });
    }
    /// Targets of this frame; reserved but unused targets are not active.
    fn active(&self) -> Option<&Targets> {
        self.targets.as_ref().filter(|_| self.draw_units > 0)
    }
    pub fn background(&self) -> Option<&wgpu::TextureView> {
        self.active().map(|t| &t.background)
    }
    pub fn layers(&self) -> Option<&[wgpu::TextureView; 3]> {
        self.active().map(|t| &t.layers)
    }
    pub fn composite(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        let (Some(gpu), Some(t)) = (&self.gpu, self.active()) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("composite surface transparency"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timing.map(|t| t.pass("transparency_composite")),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &t.group, &[]);
        pass.draw(0..3, 0..1);
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({"active":self.active().is_some(),"reserved":self.targets.is_some(),"draw_units":self.draw_units,"method":"weighted_colored_transmission","image_bytes":self.targets.as_ref().map_or(0,|t|u64::from(t.size.0)*u64::from(t.size.1)*28),"spatial_refraction":false})
    }
}

/// The water pass reads the completed opaque frame and its read-only depth
/// attachment. Both views already exist for surface composition.
pub(crate) struct WaterInputs {
    pub layout: wgpu::BindGroupLayout,
    cached: Option<(wgpu::TextureView, wgpu::TextureView, wgpu::BindGroup)>,
}

impl WaterInputs {
    pub fn new(device: &wgpu::Device) -> Self {
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("opaque scene for water"),
            entries: &[
                texture(0, wgpu::TextureSampleType::Float { filterable: true }),
                texture(1, wgpu::TextureSampleType::Depth),
            ],
        });
        Self {layout, cached: None}
    }

    pub fn prepare(&mut self, device: &wgpu::Device, color: &wgpu::TextureView, depth: &wgpu::TextureView) -> &wgpu::BindGroup {
        if self.cached.as_ref().is_none_or(|(c,d,_)| c != color || d != depth) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water reflection and refraction"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {binding: 0, resource: wgpu::BindingResource::TextureView(color)},
                    wgpu::BindGroupEntry {binding: 1, resource: wgpu::BindingResource::TextureView(depth)},
                ],
            });
            self.cached=Some((color.clone(),depth.clone(),group));
        }
        &self.cached.as_ref().unwrap().2
    }

    pub fn clear(&mut self) {
        self.cached = None;
    }
}
