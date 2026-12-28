//! Depth-derived contact/ambient obscurance of opaque scene color.
//! No scene traversal, species rules, offscreen visibility or light transport.
use glam::{Mat4, Vec3};

#[derive(Default)]
pub(crate) struct Occlusion {
    gpu: Option<Gpu>,
    targets: Option<Targets>,
    settings: Option<[f32; 3]>,
}
struct Gpu {
    pipeline: wgpu::RenderPipeline,
    mask_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
}
struct Targets {
    width: u32,
    height: u32,
    source: wgpu::TextureView,
    bind: wgpu::BindGroup,
    mask_bind: wgpu::BindGroup,
    mask: wgpu::TextureView,
    bytes: u64,
}
impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("screen contact obscurance"),
            source: wgpu::ShaderSource::Wgsl(include_str!("screen_occlusion.wgsl").into()),
        });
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
            label: Some("screen obscurance inputs"),
            entries: &[
                texture(0, wgpu::TextureSampleType::Float { filterable: false }),
                texture(1, wgpu::TextureSampleType::Depth),
                texture(3, wgpu::TextureSampleType::Float { filterable: false }),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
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
        let pipeline_layout = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("screen obscurance layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let make_pipeline = |entry, format| {
            crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some("screen contact obscurance"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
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
            })
        };
        let mask_pipeline = make_pipeline("fs_main", wgpu::TextureFormat::R8Unorm);
        let pipeline = make_pipeline("fs_composite", format);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen obscurance metric"),
            size: 192,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Gpu {
            pipeline,
            mask_pipeline,
            layout,
            uniform,
        }
    }
}
/// Precompiles the obscurance passes when they are requested.
pub(crate) fn warm(device: &wgpu::Device, format: wgpu::TextureFormat) {
    if Occlusion::requested() {
        drop(Gpu::new(device, format));
    }
}
impl Occlusion {
    pub fn requested() -> bool {
        // On by default; "IGNIS_SCREEN_OCCLUSION=0" turns it off.
        !std::env::var("IGNIS_SCREEN_OCCLUSION").is_ok_and(|v| v == "0")
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        depth: &wgpu::TextureView,
        width: u32,
        height: u32,
        vp: Mat4,
        eye: Vec3,
        fov: f32,
        light_direction: Vec3,
        eligible: bool,
    ) {
        if !eligible || !Self::requested() {
            self.targets = None;
            self.settings = None;
            return;
        }
        let gpu = self.gpu.get_or_insert_with(|| Gpu::new(device, format));
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height)
        {
            let source = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("opaque obscurance source"),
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
                .create_view(&Default::default());
            let mask = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("contact obscurance mask"),
                    size: wgpu::Extent3d {
                        width: width.div_ceil(2),
                        height: height.div_ceil(2),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let make_bind = |mask: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("screen obscurance color/depth"),
                    layout: &gpu.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&source),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(depth),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: gpu.uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(mask),
                        },
                    ],
                })
            };
            let bind = make_bind(&mask);
            let mask_bind = make_bind(&source);
            self.targets = Some(Targets {
                width,
                height,
                source,
                bind,
                mask_bind,
                mask,
                bytes: width as u64 * height as u64 * format.block_copy_size(None).unwrap() as u64
                    + width.div_ceil(2) as u64 * height.div_ceil(2) as u64,
            });
        }
        let setting = |name, default: f32, min, max| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
                .clamp(min, max)
        };
        let radius = setting("IGNIS_SCREEN_OCCLUSION_RADIUS", 1.5, 0.02, 10.);
        let strength = setting("IGNIS_SCREEN_OCCLUSION_STRENGTH", 2., 0., 4.);
        let contact_strength = setting("IGNIS_SCREEN_CONTACT_STRENGTH", 1., 0., 1.);
        self.settings = Some([radius, strength, contact_strength]);
        let mut data = [0f32; 48];
        // The pass measures small differences between reconstructed points.
        // Remove the camera translation before inverting so differences do
        // not inherit rounding from the world's coordinate magnitude.
        let relative = vp.as_dmat4() * glam::DMat4::from_translation(eye.as_dvec3());
        data[..16].copy_from_slice(&relative.inverse().as_mat4().to_cols_array());
        data[16..32].copy_from_slice(&relative.as_mat4().to_cols_array());
        data[35] = radius;
        data[36..40].copy_from_slice(&[
            width as f32,
            height as f32,
            height as f32 / (2. * (fov.to_radians() * 0.5).tan()),
            strength,
        ]);
        data[40..44].copy_from_slice(&[0.025, 0.12, 96., contact_strength]);
        let light = -light_direction.normalize();
        data[44..48].copy_from_slice(&[light.x, light.y, light.z, 0.2]);
        queue.write_buffer(&gpu.uniform, 0, bytemuck::cast_slice(&data));
    }
    pub fn source(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.source)
    }
    pub fn draw_mask(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        self.draw_pass(encoder, None, timestamps);
    }
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        self.draw_pass(encoder, Some(output), timestamps);
    }
    fn draw_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: Option<&wgpu::TextureView>,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let (Some(gpu), Some(targets)) = (&self.gpu, &self.targets) else {
            return;
        };
        let composite = output.is_some();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen contact obscurance"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output.unwrap_or(&targets.mask),
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: timestamps,
        });
        pass.set_pipeline(if composite {
            &gpu.pipeline
        } else {
            &gpu.mask_pipeline
        });
        pass.set_bind_group(
            0,
            if composite {
                &targets.bind
            } else {
                &targets.mask_bind
            },
            &[],
        );
        pass.draw(0..3, 0..1);
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({"requested":Self::requested(),"active":self.targets.is_some(),
            "image_bytes":self.targets.as_ref().map_or(0,|t|t.bytes),"passes":if self.targets.is_some(){2}else{0},"mask_dimensions":self.targets.as_ref().map(|t|[t.width.div_ceil(2),t.height.div_ceil(2)]),"samples":24,"contact_steps":6,"radius_ao_contact_strength":self.settings,
            "method":"Screen-space opaque-color obscurance and short sun-directed depth rays; not indirect-light transport or offscreen shadows"})
    }
}
