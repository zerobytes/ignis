//! Hair as real strands: each guide ribbon quad grows up to 16 render
//! strands (about one per pixel of its width), drawn by a compute rasterizer into three nearest layers and a
//! coverage sum, then shaded and blended over the scene by a composite pass.
//! The ribbons themselves only cast shadows.
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    view_projection: [[f32; 4]; 4],
    camera: [f32; 4],
    viewport: [f32; 4],
    counts: [u32; 4],
}

fn source(body: &str) -> String {
    format!("{body}\n{}", include_str!("hair_strand.wgsl"))
}

struct Gpu {
    raster_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    /// Cull, dispatch size, raster, resolve.
    raster: [wgpu::ComputePipeline; 4],
    composite: wgpu::RenderPipeline,
    params: wgpu::Buffer,
}

fn storage(
    binding: u32,
    visibility: wgpu::ShaderStages,
    read_only: bool,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform(visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Gpu {
    fn new(
        device: &wgpu::Device,
        scene_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> Self {
        use crate::render_pipelines as p;
        let compute = wgpu::ShaderStages::COMPUTE;
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let raster_layout = p::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("hair strand raster"),
                entries: &[
                    uniform(compute),
                    storage(1, compute, true),
                    storage(2, compute, true),
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: compute,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    storage(4, compute, false),
                    storage(5, compute, false),
                    storage(6, compute, false),
                    storage(7, compute, false),
                    storage(8, compute, false),
                ],
            },
        );
        let composite_layout = p::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("hair strand composite"),
                entries: &[
                    uniform(fragment),
                    storage(1, fragment, true),
                    storage(2, fragment, true),
                    storage(3, fragment, true),
                    storage(4, fragment, true),
                ],
            },
        );
        let raster_module = p::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("hair strand raster"),
                source: wgpu::ShaderSource::Wgsl(source(include_str!("hair_raster.wgsl")).into()),
            },
        );
        let raster_pipeline_layout = p::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("hair strand raster"),
                bind_group_layouts: &[&raster_layout],
                push_constant_ranges: &[],
            },
        );
        let raster = [
            ("cull", 0.),
            ("dispatch", 0.),
            ("raster", 0.),
            ("raster", 1.),
        ]
        .map(|(entry, resolve)| {
            p::compute(
                device,
                &wgpu::ComputePipelineDescriptor {
                    label: Some("hair strand raster"),
                    layout: Some(&raster_pipeline_layout),
                    module: &raster_module,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("resolve", resolve)],
                        ..Default::default()
                    },
                    cache: None,
                },
            )
        });
        let composite_module = p::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("hair strand composite"),
                source: wgpu::ShaderSource::Wgsl(
                    source(&format!(
                        "{}\n{}",
                        crate::render::scene_shader_source(),
                        include_str!("hair_composite.wgsl")
                    ))
                    .into(),
                ),
            },
        );
        let composite = p::render(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("hair strand composite"),
                layout: Some(&p::pipeline_layout(
                    device,
                    &wgpu::PipelineLayoutDescriptor {
                        label: Some("hair strand composite"),
                        bind_group_layouts: &[scene_layout, &composite_layout],
                        push_constant_ranges: &[],
                    },
                )),
                vertex: wgpu::VertexState {
                    module: &composite_module,
                    entry_point: Some("vs_hair_composite"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &composite_module,
                    entry_point: Some("fs_hair_composite"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            },
        );
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hair strand parameters"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            raster_layout,
            composite_layout,
            raster,
            composite,
            params,
        }
    }
}

/// Compiles the strand pipelines while loading.
pub(crate) fn warm(
    device: &wgpu::Device,
    scene_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) {
    drop(Gpu::new(device, scene_layout, format));
}

struct Quads {
    list: wgpu::Buffer,
    /// The visible quads the raster passes read, and their dispatch size.
    visible: wgpu::Buffer,
    dispatch: wgpu::Buffer,
    size: usize,
}

struct Targets {
    size: (u32, u32),
    layers: wgpu::Buffer,
    ids: wgpu::Buffer,
    coverage: wgpu::Buffer,
}

#[derive(Default)]
pub(crate) struct Hair {
    gpu: Option<Gpu>,
    targets: Option<Targets>,
    quads: Option<Quads>,
    segments: u32,
}

impl Hair {
    /// Uploads this frame's guide quads and parameters. Returns whether
    /// there is hair to draw.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        quads: &[u32],
        vertices: &[crate::render::Vertex],
        view_projection: Mat4,
        camera: Vec3,
        fov_degrees: f32,
        (width, height): (u32, u32),
    ) -> bool {
        self.segments = 0;
        if quads.is_empty() || width == 0 || height == 0 {
            return false;
        }
        let gpu = self
            .gpu
            .get_or_insert_with(|| Gpu::new(device, scene_layout, format));
        self.segments = quads.len() as u32;
        // Depth range of the hair, for the 10-bit layer keys.
        let row = view_projection.row(3);
        let (mut near, mut far) = (f32::MAX, f32::MIN);
        for &q in quads {
            for v in [q as usize, q as usize + 4] {
                if let Some(v) = vertices.get(v) {
                    let w = row.dot(Vec3::from(v.position).extend(1.));
                    near = near.min(w);
                    far = far.max(w);
                }
            }
        }
        let margin = 0.01;
        let params = Params {
            view_projection: view_projection.to_cols_array_2d(),
            camera: [
                camera.x,
                camera.y,
                camera.z,
                2. * (fov_degrees.to_radians() * 0.5).tan() / height as f32,
            ],
            viewport: [
                width as f32,
                height as f32,
                (near - margin).max(0.),
                far + margin,
            ],
            counts: [quads.len() as u32, 0, 0, 0],
        };
        queue.write_buffer(&gpu.params, 0, bytemuck::bytes_of(&params));
        let bytes = std::mem::size_of_val(quads);
        if self.quads.as_ref().is_none_or(|q| q.size < bytes) {
            let size = bytes.next_power_of_two();
            let buffer = |label, size, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | usage,
                    mapped_at_creation: false,
                })
            };
            self.quads = Some(Quads {
                list: buffer("hair guide quads", size as u64, wgpu::BufferUsages::empty()),
                visible: buffer(
                    "hair visible quads",
                    size as u64,
                    wgpu::BufferUsages::empty(),
                ),
                dispatch: buffer("hair raster dispatch", 16, wgpu::BufferUsages::INDIRECT),
                size,
            });
        }
        queue.write_buffer(
            &self.quads.as_ref().unwrap().list,
            0,
            bytemuck::cast_slice(quads),
        );
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != (width, height))
        {
            let plane = u64::from(width) * u64::from(height) * 4;
            let buffer = |label, size| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            self.targets = Some(Targets {
                size: (width, height),
                layers: buffer("hair strand layers", plane * 3),
                ids: buffer("hair strand ids", plane * 3),
                coverage: buffer("hair strand coverage", plane),
            });
        }
        true
    }

    /// Rasterizes the strands against the scene depth and blends them over
    /// the scene colour.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        scene_bind_group: &wgpu::BindGroup,
        vertices: &wgpu::Buffer,
        depth: &wgpu::TextureView,
        target: &wgpu::TextureView,
        mut timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        let (Some(gpu), Some(targets), Some(quads)) = (&self.gpu, &self.targets, &self.quads)
        else {
            return;
        };
        if self.segments == 0 {
            return;
        }
        encoder.clear_buffer(&targets.layers, 0, None);
        encoder.clear_buffer(&targets.ids, 0, None);
        encoder.clear_buffer(&quads.dispatch, 0, None);
        encoder.clear_buffer(&targets.coverage, 0, None);
        let raster_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hair strand raster"),
            layout: &gpu.raster_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: vertices.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: quads.list.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: targets.layers.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: targets.coverage.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: targets.ids.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: quads.dispatch.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: quads.visible.as_entire_binding(),
                },
            ],
        });
        let composite_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hair strand composite"),
            layout: &gpu.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: vertices.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: quads.list.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: targets.ids.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: targets.coverage.as_entire_binding(),
                },
            ],
        });
        let labels = ["hair_cull", "hair_dispatch", "hair_raster", "hair_resolve"];
        for (step, (pipeline, label)) in gpu.raster.iter().zip(labels).enumerate() {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: timing.as_deref_mut().map(|t| t.compute(label)),
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &raster_group, &[]);
            match step {
                0 => {
                    let groups = self.segments.div_ceil(64);
                    let x = groups.min(65_535);
                    pass.dispatch_workgroups(x, groups.div_ceil(x), 1);
                }
                1 => pass.dispatch_workgroups(1, 1, 1),
                _ => pass.dispatch_workgroups_indirect(&quads.dispatch, 0),
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hair strand composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: timing.map(|t| t.pass("hair_composite")),
        });
        pass.set_pipeline(&gpu.composite);
        pass.set_bind_group(0, scene_bind_group, &[]);
        pass.set_bind_group(1, &composite_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
