//! One bounded volume for the whole view. All rays integrate once, then
//! a single trilinear lookup at the opaque depth composites the result.
use super::{
    MAX_ZONES, Quality,
    sources::{Medium, SIDE},
};
use crate::{
    render::{RenderFrame, gpu_timing::Timing},
    render_pipelines as pipelines,
};
use glam::Vec3;
use wgpu::*;
type V = [f32; 4];
const UNIFORMS: usize = 12;
const FLOW_SIDE: usize = 25;
#[derive(Default)]
struct Pacing {
    target: u16,
    last: Option<std::time::Instant>,
    elapsed: f32,
    frames: u32,
    reduction: u8,
    fast_windows: u8,
}
impl Pacing {
    fn effective(&self, quality: Quality) -> Quality {
        match (quality, self.reduction) {
            (q, 0) => q,
            (Quality::High, 1) => Quality::Balanced,
            _ => Quality::Low,
        }
    }
}
#[derive(Default)]
pub(crate) struct Mist {
    pipeline: Option<Pipelines>,
    targets: Option<Targets>,
    scratch: Vec<Medium>,
    wet: usize,
    quality: Option<Quality>,
    pacing: Pacing,
    flow: Vec<V>,
}
struct Pipelines {
    integrate: ComputePipeline,
    mix: RenderPipeline,
    input: BindGroupLayout,
    output: BindGroupLayout,
}
struct Targets {
    dims: [u32; 3],
    params: Buffer,
    media: Buffer,
    ground: Buffer,
    map_id: u64,
    input: BindGroup,
    output: BindGroup,
    depth: TextureView,
}
pub(crate) fn warm(device: &Device, format: TextureFormat) {
    drop(Pipelines::new(device, format));
}
impl Pipelines {
    fn new(device: &Device, format: TextureFormat) -> Self {
        let shader = pipelines::shader(
            device,
            ShaderModuleDescriptor {
                label: Some("atmospheric media"),
                source: ShaderSource::Wgsl(include_str!("mist.wgsl").into()),
            },
        );
        let layout = |name, visibility, items: &[(u32, BindingType)]| {
            pipelines::bind_group_layout(
                device,
                &BindGroupLayoutDescriptor {
                    label: Some(name),
                    entries: &items
                        .iter()
                        .map(|(binding, ty)| BindGroupLayoutEntry {
                            binding: *binding,
                            visibility,
                            ty: *ty,
                            count: None,
                        })
                        .collect::<Vec<_>>(),
                },
            )
        };
        let buffer = |ty| BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let uniform = buffer(BufferBindingType::Uniform);
        let storage = buffer(BufferBindingType::Storage { read_only: true });
        let input = layout(
            "mist sources",
            ShaderStages::COMPUTE,
            &[
                (0, uniform),
                (1, storage),
                (2, storage),
                (
                    3,
                    BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D3,
                    },
                ),
            ],
        );
        let output = layout(
            "mist composition",
            ShaderStages::FRAGMENT,
            &[
                (0, uniform),
                (
                    4,
                    BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D3,
                        multisampled: false,
                    },
                ),
                (5, BindingType::Sampler(SamplerBindingType::Filtering)),
                (
                    6,
                    BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        );
        let pipe = |group| {
            pipelines::pipeline_layout(
                device,
                &PipelineLayoutDescriptor {
                    label: Some("mist"),
                    bind_group_layouts: &[group],
                    push_constant_ranges: &[],
                },
            )
        };
        let integrate = pipelines::compute(
            device,
            &ComputePipelineDescriptor {
                label: Some("mist integration"),
                layout: Some(&pipe(&input)),
                module: &shader,
                entry_point: Some("integrate"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let mix = pipelines::render(
            device,
            &RenderPipelineDescriptor {
                label: Some("mist composite"),
                layout: Some(&pipe(&output)),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: ColorWrites::COLOR,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            },
        );
        Self {
            integrate,
            mix,
            input,
            output,
        }
    }
    fn targets(&self, d: &Device, depth: &TextureView, dims: [u32; 3]) -> Targets {
        let buffer = |size: usize, usage| {
            d.create_buffer(&BufferDescriptor {
                label: Some("mist inputs"),
                size: size as u64,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let params = buffer(UNIFORMS * 16, BufferUsages::UNIFORM);
        let media = buffer(MAX_ZONES * size_of::<Medium>(), BufferUsages::STORAGE);
        let ground = buffer(
            (SIDE * SIDE + FLOW_SIDE * FLOW_SIDE) * 16,
            BufferUsages::STORAGE,
        );
        let volume = d
            .create_texture(&TextureDescriptor {
                label: Some("integrated atmospheric radiance and opacity"),
                size: Extent3d {
                    width: dims[0],
                    height: dims[1],
                    depth_or_array_layers: dims[2],
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D3,
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let sampler = d.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let entry = |binding, resource| BindGroupEntry { binding, resource };
        let input = d.create_bind_group(&BindGroupDescriptor {
            label: Some("mist inputs"),
            layout: &self.input,
            entries: &[
                entry(0, params.as_entire_binding()),
                entry(1, media.as_entire_binding()),
                entry(2, ground.as_entire_binding()),
                entry(3, BindingResource::TextureView(&volume)),
            ],
        });
        let output = d.create_bind_group(&BindGroupDescriptor {
            label: Some("mist composition"),
            layout: &self.output,
            entries: &[
                entry(0, params.as_entire_binding()),
                entry(4, BindingResource::TextureView(&volume)),
                entry(5, BindingResource::Sampler(&sampler)),
                entry(6, BindingResource::TextureView(depth)),
            ],
        });
        Targets {
            dims,
            params,
            media,
            ground,
            map_id: 0,
            input,
            output,
            depth: depth.clone(),
        }
    }
}

impl Mist {
    /// Wall cadence is deliberately isolated from simulation, captures and replays.
    /// Downshift after a slow half second. Require three seconds of headroom
    /// to go back up, excluding idle intervals between editor events.
    pub(crate) fn presented(&mut self) {
        let p = &mut self.pacing;
        if p.target == 0 || self.targets.is_none() {
            return;
        }
        let now = std::time::Instant::now();
        let Some(last) = p.last.replace(now) else {
            return;
        };
        let dt = (now - last).as_secs_f32();
        if dt > 0.25 {
            p.elapsed = 0.;
            p.frames = 0;
            p.fast_windows = 0;
            return;
        }
        p.elapsed += dt;
        p.frames += 1;
        if p.elapsed < 0.5 {
            return;
        }
        let load = p.elapsed * f32::from(p.target) / p.frames as f32;
        if load > 1.1 {
            let limit = if self.quality == Some(Quality::High) {
                2
            } else {
                1
            };
            p.reduction = (p.reduction + 1).min(limit);
            p.fast_windows = 0;
        } else if load <= 1.02 && p.reduction > 0 {
            p.fast_windows += 1;
            if p.fast_windows >= 6 {
                p.reduction -= 1;
                p.fast_windows = 0;
            }
        } else {
            p.fast_windows = 0;
        }
        p.frames = 0;
        p.elapsed = 0.;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        d: &Device,
        q: &Queue,
        format: TextureFormat,
        depth: &TextureView,
        scene: &RenderFrame,
        width: u32,
        height: u32,
        basis: [Vec3; 3],
    ) -> bool {
        let frame = &scene.meshes.mist;
        self.wet = frame.wet;
        self.scratch.clear();
        let Some(doc) = &frame.doc else {
            self.targets = None;
            self.quality = None;
            self.pacing = Pacing::default();
            return false;
        };
        let time = frame.tick as f64 / 60.;
        let wind = scene.meshes.wind.as_ref();
        let eye = Vec3::from(scene.camera.position);
        let adjusted;
        let a = if let Some([humidity, temperature_c, lapse_c_km]) = frame.weather {
            adjusted = super::Climate {
                humidity, temperature_c, lapse_c_km,
                ..doc.automatic.clone()
            };
            &adjusted
        } else {
            &doc.automatic
        };
        self.scratch.extend(
            doc.zones
                .iter()
                .filter_map(|z| Medium::prepare(z, a, time, wind, eye, doc.distance_m)),
        );
        if self.scratch.is_empty() && self.wet == 0 {
            self.targets = None;
            self.quality = None;
            self.pacing = Pacing::default();
            return false;
        }
        if self.quality != Some(doc.quality) || self.pacing.target != doc.target_fps {
            self.pacing = Pacing {
                target: doc.target_fps,
                ..Default::default()
            };
        }
        let (stride, limit, layers) = match self.pacing.effective(doc.quality) {
            Quality::Low => (14, 96, 32),
            Quality::Balanced => (9, 160, 48),
            Quality::High => (6, 256, 80),
        };
        let step = width.max(height).div_ceil(limit).max(stride);
        let dims = [width.div_ceil(step), height.div_ceil(step), layers];
        let pipes = self
            .pipeline
            .get_or_insert_with(|| Pipelines::new(d, format));
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.dims != dims || t.depth != *depth)
        {
            self.targets = Some(pipes.targets(d, depth, dims));
        }
        let t = self.targets.as_mut().unwrap();
        self.quality = Some(doc.quality);
        let [right, up, forward] = basis;
        let (n, f) = scene
            .clip
            .map_or((crate::picking::NEAR, crate::picking::FAR), |c| {
                if c.reverse_z {
                    (c.far, c.near)
                } else {
                    (c.near, c.far)
                }
            });
        let light = &scene.light;
        let sun = -Vec3::from(light.direction).normalize_or_zero();
        let direct = Vec3::from(light.direct_color) * light.direct_intensity;
        let solar = sun.y.max(0.) * light.direct_intensity.min(1.);
        let data: [V; UNIFORMS] = [
            eye.extend(doc.distance_m).to_array(),
            right.extend(width as f32).to_array(),
            up.extend(height as f32).to_array(),
            forward.extend(self.scratch.len() as f32).to_array(),
            [
                f / (f - n),
                n * (f / (f - n)),
                (time % 6.) as f32,
                layers as f32,
            ],
            sun.extend(light.ambient).to_array(),
            direct.extend(a.wind_drying).to_array(),
            if self.wet > 0 {
                frame.placement
            } else {
                [0.; 4]
            },
            Vec3::from(a.color).extend(a.density).to_array(),
            [
                a.humidity,
                a.temperature_c,
                a.cooling_c - 8. * a.solar_drying * solar,
                a.lapse_c_km,
            ],
            [a.height_m, a.variation, a.scale_m, a.wind],
            [
                FLOW_SIDE as f32,
                4.,
                (SIDE * SIDE) as f32,
                if wind.is_some() { 1. } else { 0. },
            ],
        ];
        q.write_buffer(&t.params, 0, bytemuck::cast_slice(&data));
        if !self.scratch.is_empty() {
            q.write_buffer(&t.media, 0, bytemuck::cast_slice(&self.scratch));
        }
        if self.wet > 0 {
            if t.map_id != frame.map_id {
                q.write_buffer(&t.ground, 0, bytemuck::cast_slice(frame.map.as_slice()));
                t.map_id = frame.map_id;
            }
            if let Some(w) = wind {
                // World-aligned velocity samples above the shore. The last row
                // extends one cell beyond the map to interpolate at its edge.
                let field = w.field.at_time(time);
                let [x, z, step, _] = frame.placement;
                self.flow.resize(FLOW_SIDE * FLOW_SIDE, [0.; 4]);
                for (i, v) in self.flow.iter_mut().enumerate() {
                    let u = (i % FLOW_SIDE) * 4;
                    let k = (i / FLOW_SIDE) * 4;
                    let h = frame.map[k.min(SIDE - 1) * SIDE + u.min(SIDE - 1)][0];
                    let p = Vec3::new(
                        x + step * u as f32,
                        h + 0.35 * a.height_m,
                        z + step * k as f32,
                    );
                    *v = field.sample(p.as_dvec3()).as_vec3().extend(0.).to_array();
                }
                q.write_buffer(
                    &t.ground,
                    (SIDE * SIDE * 16) as u64,
                    bytemuck::cast_slice(&self.flow),
                );
            }
        }
        true
    }
    pub fn draw(
        &self,
        encoder: &mut CommandEncoder,
        view: &TextureView,
        mut timer: Option<&mut Timing>,
    ) {
        let (Some(p), Some(t)) = (&self.pipeline, &self.targets) else {
            return;
        };
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("atmospheric integration"),
                timestamp_writes: timer.as_deref_mut().map(|t| t.compute("mist_integrate")),
            });
            pass.set_pipeline(&p.integrate);
            pass.set_bind_group(0, &t.input, &[]);
            pass.dispatch_workgroups(t.dims[0].div_ceil(8), t.dims[1].div_ceil(8), 1);
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("atmospheric composite"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timer.map(|t| t.pass("mist_composite")),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&p.mix);
        pass.set_bind_group(0, &t.output, &[]);
        pass.draw(0..3, 0..1);
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({"active":self.targets.is_some(),"quality":self.quality.map(|q|self.pacing.effective(q)),"requested_quality":self.quality,"target_fps":self.pacing.target,"zones":self.scratch.len(),"environment_samples":self.wet,
        "froxel_grid":self.targets.as_ref().map(|t|t.dims),"passes":if self.targets.is_some(){2}else{0},
        "gpu_bytes":self.targets.as_ref().map_or(0,|t|t.params.size()+t.media.size()+t.ground.size()+8*t.dims.iter().copied().map(u64::from).product::<u64>())})
    }
}
