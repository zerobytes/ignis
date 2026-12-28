//! Optional HDR scene output, filmic display transform, and temporal
//! antialiasing (sub-pixel camera jitter accumulated in a reprojected
//! history), with the spatial edge filter as the fallback.
use glam::Mat4;

/// Bytes of the resolve parameters: settings, size and three matrices.
const PARAMS_BYTES: u64 = 16 + 16 + 64 + 16;
/// Draws a capture makes of the same view so the temporal history converges.
pub(crate) const CAPTURE_CONVERGENCE_DRAWS: u32 = 8;

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn color_target(device: &wgpu::Device, label: &str, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// Halton (2, 3) point `index`, centred: a sub-pixel offset in [-0.5, 0.5).
fn halton(index: u64) -> [f32; 2] {
    let radical = |mut i: u64, base: u64| {
        let (mut f, mut r) = (1.0f64, 0.0f64);
        while i > 0 {
            f /= base as f64;
            r += f * (i % base) as f64;
            i /= base;
        }
        r as f32
    };
    [radical(index, 2) - 0.5, radical(index, 3) - 0.5]
}

pub(crate) struct Quality {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    sampler: wgpu::Sampler,
    target: Option<(u32, u32, wgpu::TextureView)>,
    /// Ping-pong history; `read` names the one written last frame.
    history: Option<(u32, u32, [wgpu::TextureView; 2])>,
    read: usize,
    temporal: bool,
    frame: u64,
    /// This frame's unjittered and jittered view projections, when temporal
    /// antialiasing applies to it.
    current: Option<(Mat4, Mat4)>,
    /// Last frame's unjittered view projection, when its history is valid.
    previous: Option<Mat4>,
    /// Where this frame's and last frame's render origins sit in a fixed
    /// world frame (origin, rotation), when the render frame travels with
    /// the eye: the history moves with the world, not with the origin.
    placement: Option<(glam::DVec3, glam::DQuat)>,
    previous_placement: Option<(glam::DVec3, glam::DQuat)>,
}
impl Quality {
    pub fn requested() -> bool {
        // On by default; "IGNIS_RENDER_QUALITY=0" turns it off.
        !std::env::var("IGNIS_RENDER_QUALITY").is_ok_and(|v| v == "0")
    }
    pub fn new(device: &wgpu::Device, output: wgpu::TextureFormat) -> Self {
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("HDR display and antialiasing"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render_quality.wgsl").into()),
        });
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("HDR display inputs"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: false }),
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
                texture_entry(2, wgpu::TextureSampleType::Depth),
                texture_entry(3, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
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
            label: Some("HDR filmic and antialiasing"),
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
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: output,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HDR resolve parameters"),
            size: PARAMS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Temporal history"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            layout,
            params,
            sampler,
            target: None,
            history: None,
            read: 0,
            // On by default; "IGNIS_RENDER_TAA=0" keeps the spatial filter only.
            temporal: !std::env::var("IGNIS_RENDER_TAA").is_ok_and(|v| v == "0"),
            frame: 0,
            current: None,
            previous: None,
            placement: None,
            previous_placement: None,
        }
    }
    /// Start the same subpixel sequence with no contribution from earlier views.
    pub(crate) fn reset_history(&mut self) {
        self.frame = 0;
        self.previous = None;
        self.previous_placement = None;
    }

    /// Whether temporal antialiasing is enabled at all.
    pub fn temporal(&self) -> bool {
        self.temporal
    }
    pub fn prepare(&mut self, device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.0 != width || t.1 != height)
        {
            let view = color_target(device, "HDR scene linear RGBA16F", width, height);
            self.target = Some((width, height, view));
        }
        if self
            .history
            .as_ref()
            .is_none_or(|t| t.0 != width || t.1 != height)
        {
            self.history = Some((
                width,
                height,
                [
                    color_target(device, "Temporal history A", width, height),
                    color_target(device, "Temporal history B", width, height),
                ],
            ));
            self.previous = None;
        }
        self.target.as_ref().unwrap().2.clone()
    }
    /// This frame's view projection with its sub-pixel jitter, when temporal
    /// antialiasing applies (`eligible`: an ordinary depth the resolve can
    /// reproject). Culling keeps the unjittered matrix.
    pub fn jitter(
        &mut self,
        vp: Mat4,
        width: u32,
        height: u32,
        eligible: bool,
        placement: Option<(glam::DVec3, glam::DQuat)>,
    ) -> Mat4 {
        self.placement = placement;
        if !(self.temporal && eligible) {
            self.current = None;
            return vp;
        }
        let [x, y] = halton(self.frame % 8 + 1);
        let offset = Mat4::from_cols(
            glam::Vec4::X,
            glam::Vec4::Y,
            glam::Vec4::Z,
            glam::Vec4::new(2. * x / width as f32, 2. * y / height as f32, 0., 1.),
        );
        let jittered = offset * vp;
        self.current = Some((vp, jittered));
        jittered
    }
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        let exposure = std::env::var("IGNIS_RENDER_EXPOSURE_EV")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.)
            .clamp(-16., 16.);
        let aa = !std::env::var("IGNIS_RENDER_AA").is_ok_and(|v| v == "0");
        let (width, height, source) = self.target.as_ref().unwrap();
        let (_, _, history) = self.history.as_ref().unwrap();
        let temporal = self.current.is_some();
        let valid = temporal && self.previous.is_some();
        let inverse = self.current.map_or(glam::DMat4::IDENTITY, |(_, jittered)| {
            jittered.as_dmat4().inverse()
        });
        let mut data = vec![
            exposure.exp2(),
            f32::from(aa),
            f32::from(temporal),
            f32::from(valid),
            *width as f32,
            *height as f32,
            0.,
            0.,
        ];
        // Compose clip-to-clip on the CPU. Unprojecting to world coordinates
        // and projecting again per pixel loses precision away from the origin.
        let travel = match (self.placement, self.previous_placement) {
            (Some((o, r)), Some((po, pr))) => {
                let back = pr.inverse();
                glam::DMat4::from_rotation_translation(back * r, back * (o - po))
            }
            _ => glam::DMat4::IDENTITY,
        };
        let previous = self.previous.unwrap_or(Mat4::IDENTITY).as_dmat4();
        data.extend((previous * travel * inverse).as_mat4().to_cols_array());
        data.extend(inverse.row(3).as_vec4().to_array());
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&data));
        let write = 1 - self.read;
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HDR resolve inputs"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&history[self.read]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        {
            let attachment = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("HDR display resolve"),
                color_attachments: &[attachment(output), attachment(&history[write])],
                depth_stencil_attachment: None,
                timestamp_writes: timing.map(|t| t.pass("hdr_resolve")),
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.read = write;
        self.previous = self.current.map(|(plain, _)| plain);
        self.previous_placement = self.placement;
        self.frame += 1;
    }
}
