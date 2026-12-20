//! One bounded volume for the whole view. All rays integrate once, then
//! a single trilinear lookup at the opaque depth composites the result.
use super::{
    MAX_BANKS, MAX_ZONES, Quality,
    sources::{Medium, SIDE},
    transport::N,
};
use crate::{
    render::{RenderFrame, gpu_timing::Timing},
    render_pipelines as pipelines,
};
use glam::Vec3;
use wgpu::*;
type V = [f32; 4];
const UNIFORMS: usize = 29;
const SOLAR: [u32; 3] = [96, 56, 48];
const FLOW_SIDE: usize = 25;

// Allocate the existing slices to the world occupied by gas. A ray through
// normalised screen point (x,y) advances by 1 + tilt.x*x + tilt.y*y along
// the slicing axis. Its centre advances by exactly one. For overhead views
// level slices keep the same ground layer together across neighbouring rays.
fn volume_window(
    media: &[Medium],
    frame: &super::sources::Frame,
    eye: Vec3,
    [right, up, forward]: [Vec3; 3],
) -> (V, Vec3) {
    let inclination = ((forward.y.abs() - 0.15) / 0.60).clamp(0., 1.);
    let weight = inclination * inclination * (3. - 2. * inclination);
    let tilt = Vec3::Y * (forward.y.signum() / forward.y.abs().max(0.15)) - forward;
    // No ray may run parallel to the slices, including at very wide FOVs.
    let limit = tilt.dot(right).abs() + tilt.dot(up).abs();
    let axis = forward + tilt * weight.min(0.65 / limit.max(0.65));
    let mut near = f32::MAX;
    let mut far = 0_f32;
    let mut lower = Vec3::splat(f32::MAX);
    let mut upper = Vec3::splat(f32::MIN);
    for m in media {
        if m.bank[0] > 0.
            && let Some((lo, hi)) = m.bounds(&frame.floors)
        {
            lower = lower.min(lo);
            upper = upper.max(hi);
        }
    }
    let focus = (lower + upper) * 0.5;
    let mut altitude = 0_f32;
    for (lo, hi) in media
        .iter()
        .filter_map(|m| m.bounds(&frame.floors))
        .chain(frame.wet_bounds)
    {
        let center = (lo + hi) * 0.5 - eye;
        let half = (hi - lo) * 0.5;
        // Keep unrelated, distant off-screen banks out of the depth budget.
        let depth = center.dot(forward) + half.dot(forward.abs());
        if depth <= 0.
            || [right, up].iter().any(|v| {
                center.dot(*v).abs() > half.dot(v.abs()) + 1.05 * depth * v.length_squared()
            })
        {
            continue;
        }
        let z = center.dot(axis);
        let extent = half.dot(axis.abs());
        if z + extent <= 0. {
            continue;
        }
        near = near.min(z - extent);
        far = far.max(z + extent);
        altitude = altitude.max(lo.y.abs()).max(hi.y.abs());
    }
    if far <= 0. {
        return ([0., 0., 0., 1.], focus);
    }
    // Quadratic at the eye, nearly uniform when the bank is far away.
    // Both ends are padded for half precision ground and depth filtering.
    let pad = 0.15 + 0.001 * altitude;
    let start = (near - pad).max(0.).sqrt();
    let width = ((far + pad).sqrt() - start).max(0.0001);
    ([axis.dot(right), -axis.dot(up), start, width], focus)
}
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
    noise: Option<(bool, TextureView)>,
}
struct Pipelines {
    filter_cloud: ComputePipeline,
    filter_layout: BindGroupLayout,
    illuminate: ComputePipeline,
    solar_layout: BindGroupLayout,
    integrate: ComputePipeline,
    advance: ComputePipeline,
    transport: BindGroupLayout,
    mix: RenderPipeline,
    input: BindGroupLayout,
    output: BindGroupLayout,
}
struct Targets {
    filtered: Option<Texture>,
    filter_groups: Vec<BindGroup>,
    filter_dirty: bool,
    wake: Texture,
    wake_tick: Option<u64>,
    shadow: TextureView,
    clouds: bool,
    solar: bool,
    centers: [Vec3; 2],
    illuminate: [BindGroup; 2],
    dims: [u32; 3],
    params: Buffer,
    media: Buffer,
    ground: Buffer,
    map_id: u64,
    input: [BindGroup; 2],
    advance: [BindGroup; 2],
    surface: Buffer,
    history: [TextureView; 2],
    sunlight: [TextureView; 2],
    count: usize,
    current: usize,
    last: Option<u64>,
    step: bool,
    relight: bool,
    light_edited: bool,
    fresh: bool,
    phase: [glam::Vec2; MAX_BANKS],
    phase_tick: u64,
    doc: Option<std::sync::Arc<super::Document>>,
    environment: std::sync::Weak<crate::planet::environment::State>,
    revision: u64,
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
        let layers = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2Array,
            multisampled: false,
        };
        let linear = BindingType::Sampler(SamplerBindingType::Filtering);
        let transport = layout(
            "mist transport",
            ShaderStages::COMPUTE,
            &[
                (0, uniform),
                (1, storage),
                (5, linear),
                (7, layers),
                (9, storage),
                (
                    10,
                    BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D2Array,
                    },
                ),
            ],
        );
        let sampled_3d = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D3,
            multisampled: false,
        };
        let filter_layout = layout(
            "mist optical filter",
            ShaderStages::COMPUTE,
            &[
                (0, uniform),
                (11, sampled_3d),
                (12, linear),
                (
                    17,
                    BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba8Unorm,
                        view_dimension: TextureViewDimension::D3,
                    },
                ),
            ],
        );
        let wake_input = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let solar_layout = layout(
            "mist light march",
            ShaderStages::COMPUTE,
            &[
                (0, uniform),
                (1, storage),
                (2, storage),
                (5, linear),
                (7, layers),
                (8, layers),
                (18, wake_input),
                (11, sampled_3d),
                (19, sampled_3d),
                (12, linear),
                (
                    17,
                    BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba8Unorm,
                        view_dimension: TextureViewDimension::D3,
                    },
                ),
            ],
        );
        let input = layout(
            "mist sources",
            ShaderStages::COMPUTE,
            &[
                (0, uniform),
                (1, storage),
                (2, storage),
                (5, linear),
                (7, layers),
                (8, layers),
                (11, sampled_3d),
                (19, sampled_3d),
                (12, linear),
                (
                    13,
                    BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                (18, wake_input),
                (14, BindingType::Sampler(SamplerBindingType::Comparison)),
                (15, sampled_3d),
                (16, sampled_3d),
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
        let filter_cloud = pipelines::compute(
            device,
            &ComputePipelineDescriptor {
                label: Some("mist optical filter"),
                layout: Some(&pipe(&filter_layout)),
                module: &shader,
                entry_point: Some("filter_cloud"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let advance = pipelines::compute(
            device,
            &ComputePipelineDescriptor {
                label: Some("mist bank transport"),
                layout: Some(&pipe(&transport)),
                module: &shader,
                entry_point: Some("advance"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let illuminate = pipelines::compute(
            device,
            &ComputePipelineDescriptor {
                label: Some("mist solar attenuation"),
                layout: Some(&pipe(&solar_layout)),
                module: &shader,
                entry_point: Some("illuminate"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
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
            filter_cloud,
            filter_layout,
            integrate,
            illuminate,
            solar_layout,
            advance,
            transport,
            mix,
            input,
            output,
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn targets(
        &self,
        d: &Device,
        depth: &TextureView,
        shadow: &TextureView,
        dims: [u32; 3],
        count: usize,
        noise: &(bool, TextureView),
        solar: bool,
        local: bool,
        previous: Option<&Targets>,
    ) -> Targets {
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
        fn entry(binding: u32, resource: BindingResource<'_>) -> BindGroupEntry<'_> {
            BindGroupEntry { binding, resource }
        }
        let side = if count == 0 { 1 } else { N as u32 };
        // A zoom can change frame pacing and therefore the view resolution.
        // Keep the wind history, terrain and sunlight independent of that grid.
        let previous = previous.filter(|t| t.count == count && t.solar == solar && count > 0);
        let surface = previous
            .map(|t| t.surface.clone())
            .unwrap_or_else(|| buffer((count * N * N).max(1) * 16, BufferUsages::STORAGE));
        let history: [TextureView; 2] = std::array::from_fn(|index| {
            if let Some(t) = previous {
                return t.history[index].clone();
            }
            d.create_texture(&TextureDescriptor {
                label: Some("transported mist density and terrain"),
                size: Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: count.max(1) as u32,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba16Float,
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2Array),
                ..Default::default()
            })
        });
        let [width, height, layers] = if solar { SOLAR } else { [1; 3] };
        let sunlight: [TextureView; 2] = std::array::from_fn(|index| {
            if let Some(t) = previous {
                return t.sunlight[index].clone();
            }
            d.create_texture(&TextureDescriptor {
                label: Some("mist transmission along sunlight"),
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D3,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
        });
        let wrap = d.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        });
        // Filter the nonlinear optical response, not the raw noise. Averages
        // taken before thresholding would erase the cores of distant clouds.
        let side = super::clouds::SIDE;
        let levels = side.ilog2() + 1;
        let cached = previous.and_then(|t| t.filtered.as_ref());
        let filtered = noise.0.then(|| {
            cached.cloned().unwrap_or_else(|| {
                d.create_texture(&TextureDescriptor {
                    label: Some("mist optical coverage"),
                    size: Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: side,
                    },
                    mip_level_count: levels,
                    sample_count: 1,
                    dimension: TextureDimension::D3,
                    format: TextureFormat::Rgba8Unorm,
                    usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            })
        });
        let mut filter_groups = Vec::new();
        let mut coverage = noise.1.clone();
        if let Some(texture) = &filtered {
            for level in 0..levels {
                let output = texture.create_view(&TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                });
                filter_groups.push(d.create_bind_group(&BindGroupDescriptor {
                    label: Some("mist coverage level"),
                    layout: &self.filter_layout,
                    entries: &[
                        entry(0, params.as_entire_binding()),
                        entry(11, BindingResource::TextureView(&coverage)),
                        entry(12, BindingResource::Sampler(&wrap)),
                        entry(17, BindingResource::TextureView(&output)),
                    ],
                }));
                coverage = output;
            }
            coverage = texture.create_view(&Default::default());
        }
        let compare = d.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            compare: Some(CompareFunction::LessEqual),
            ..Default::default()
        });
        let side = if local { N as u32 } else { 1 };
        let wake = d.create_texture(&TextureDescriptor {
            label: Some("local body wake"),
            size: Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let wake_view = wake.create_view(&Default::default());
        let groups = |layout: &BindGroupLayout, sim: bool, lighting: bool| {
            std::array::from_fn(|index| {
                let mut entries = vec![
                    entry(0, params.as_entire_binding()),
                    entry(1, media.as_entire_binding()),
                    entry(5, BindingResource::Sampler(&sampler)),
                    entry(7, BindingResource::TextureView(&history[1 - index])),
                ];
                if sim {
                    entries.extend([
                        entry(9, surface.as_entire_binding()),
                        entry(10, BindingResource::TextureView(&history[index])),
                    ]);
                } else {
                    entries.extend([
                        entry(2, ground.as_entire_binding()),
                        entry(18, BindingResource::TextureView(&wake_view)),
                        entry(11, BindingResource::TextureView(&noise.1)),
                        entry(19, BindingResource::TextureView(&coverage)),
                        entry(12, BindingResource::Sampler(&wrap)),
                        entry(8, BindingResource::TextureView(&history[index])),
                    ]);
                    if lighting {
                        entries.push(entry(17, BindingResource::TextureView(&sunlight[index])));
                    } else {
                        entries.extend([
                            entry(3, BindingResource::TextureView(&volume)),
                            entry(13, BindingResource::TextureView(shadow)),
                            entry(14, BindingResource::Sampler(&compare)),
                            entry(15, BindingResource::TextureView(&sunlight[index])),
                            entry(16, BindingResource::TextureView(&sunlight[1 - index])),
                        ]);
                    }
                }
                d.create_bind_group(&BindGroupDescriptor {
                    label: Some("mist inputs"),
                    layout,
                    entries: &entries,
                })
            })
        };
        let input = groups(&self.input, false, false);
        let advance = groups(&self.transport, true, false);
        let illuminate = groups(&self.solar_layout, false, true);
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
            filtered,
            filter_groups,
            filter_dirty: false,
            wake,
            wake_tick: None,
            shadow: shadow.clone(),
            clouds: noise.0,
            solar,
            centers: previous.map(|t| t.centers).unwrap_or_default(),
            illuminate,
            dims,
            params,
            media,
            ground,
            map_id: 0,
            surface,
            history,
            sunlight,
            advance,
            count,
            current: previous.map_or(0, |t| t.current),
            last: previous.and_then(|t| t.last),
            step: false,
            relight: false,
            light_edited: previous.is_some_and(|t| t.light_edited),
            fresh: previous.is_none_or(|t| t.fresh),
            phase: previous.map(|t| t.phase).unwrap_or_default(),
            phase_tick: previous.map_or(0, |t| t.phase_tick),
            doc: previous.and_then(|t| t.doc.clone()),
            environment: previous.map(|t| t.environment.clone()).unwrap_or_default(),
            revision: previous.map_or(0, |t| t.revision),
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
        shadow: &TextureView,
        scene: &RenderFrame,
        width: u32,
        height: u32,
        basis: [Vec3; 3],
    ) -> bool {
        let frame = &scene.meshes.mist;
        self.wet = frame.wet;
        self.scratch.clear();
        let Some(doc) = &frame.doc else {
            self.noise = None;
            self.targets = None;
            self.quality = None;
            self.pacing = Pacing::default();
            return false;
        };
        let time = frame.tick as f64 / 60.;
        let wind = scene.meshes.wind.as_ref();
        let eye = Vec3::from(scene.camera.position);
        let (eye, rotation) = match frame.tangent {
            Some((origin, rotation)) => (
                (origin + rotation * eye.as_dvec3()).as_vec3(),
                rotation.as_quat(),
            ),
            None => (eye, glam::Quat::IDENTITY),
        };
        let a = &*doc.automatic.adjusted(frame.weather);
        self.scratch.extend(
            doc.zones
                .iter()
                .filter_map(|z| Medium::prepare(z, a, time, wind)),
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
        let count = frame.banks.len() / (N * N);
        let clouds = count > 0 && doc.clouds.is_some();
        let solar = count > 0 && doc.sunlight.as_ref().is_some_and(|s| s.self_shadow > 0.);
        if self.noise.as_ref().is_none_or(|(on, _)| *on != clouds) {
            self.noise = Some((clouds, super::clouds::bake(d, q, clouds)));
        }
        if self.targets.as_ref().is_none_or(|t| {
            t.dims != dims
                || t.depth != *depth
                || t.count != count
                || t.shadow != *shadow
                || t.clouds != clouds
                || (t.wake.width() > 1) != doc.interactions
                || t.solar != solar
        }) {
            self.targets = Some(pipes.targets(
                d,
                depth,
                shadow,
                dims,
                count,
                self.noise.as_ref().unwrap(),
                solar,
                doc.interactions,
                self.targets.as_ref(),
            ));
        }
        let t = self.targets.as_mut().unwrap();
        let edited = t
            .doc
            .as_ref()
            .is_none_or(|p| !std::sync::Arc::ptr_eq(p, doc));
        let reset = (edited && t.doc.as_ref().is_none_or(|p| !p.same_bank_layout(doc)))
            || t.revision != frame.revision
            || !t.environment.ptr_eq(&frame.environment);
        t.filter_dirty = clouds && edited && t.doc.as_ref().is_none_or(|p| p.clouds != doc.clouds);
        if edited {
            t.doc = Some(doc.clone());
        }
        if reset {
            t.environment.clone_from(&frame.environment);
            t.revision = frame.revision;
            t.wake_tick = None;
        }
        let local = &frame.fluids;
        let active_wake = doc.interactions && local.wake.len() == N * N;
        if active_wake && t.wake_tick != Some(local.tick) {
            q.write_texture(
                t.wake.as_image_copy(),
                bytemuck::cast_slice(local.wake.as_slice()),
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * N as u32),
                    rows_per_image: Some(N as u32),
                },
                t.wake.size(),
            );
            t.wake_tick = Some(local.tick);
        }
        self.quality = Some(doc.quality);
        // 60 Hz simulation clock, one history update per six ticks. Redrawing
        // a paused frame must neither advect nor consume an interpolation step.
        let mut indices = [[0.; 4]; 2];
        let mut clock = [0.; 4];
        if count > 0 {
            let tick = frame.tick / 6;
            if reset || t.last.is_none() {
                q.write_buffer(&t.surface, 0, bytemuck::cast_slice(frame.banks.as_slice()));
            }
            t.step = reset || t.last != Some(tick);
            // A paused edit needs new transmission, not a transport step.
            t.relight = solar && (t.step || edited);
            if t.step || edited {
                t.light_edited = edited;
            }
            let elapsed = tick.saturating_sub(t.last.unwrap_or(tick));
            if t.step {
                t.fresh = reset || t.last.is_none() || elapsed == 0 || elapsed > 10;
                t.current = 1 - t.current;
                t.last = Some(tick);
            }
            let blend = if t.fresh {
                1.
            } else {
                (frame.tick % 6) as f32 / 6.
            };
            let dt = elapsed as f32 * 0.1;
            clock = [
                blend,
                if t.fresh { 0. } else { dt },
                (tick % 2) as f32,
                if t.light_edited { 1. } else { blend },
            ];
            for (slot, (i, m)) in self
                .scratch
                .iter_mut()
                .enumerate()
                .filter(|(_, m)| m.bank[1] > 0.)
                .enumerate()
            {
                indices[slot / 4][slot % 4] = i as f32;
                m.bank[0] = (slot + 1) as f32;
                let start = slot * N * N;
                if m.path[0][3] < 0. && local.layers.len() < start + N * N {
                    m.path[0][1] = 1.;
                }
                if m.path[0][3] < 0. && t.step && local.layers.len() >= start + N * N {
                    q.write_buffer(
                        &t.surface,
                        (start * 16) as u64,
                        bytemuck::cast_slice(&local.layers[start..start + N * N]),
                    );
                }
                let shift = m.speed() / m.scale();
                if m.path[0][3] < 0. {
                    // Integrate a changing wind once per rendered interval. Recomputing
                    // the whole fractional step with each new gust causes a sawtooth.
                    let elapsed = frame.tick.saturating_sub(t.phase_tick);
                    let v = if t.step && t.fresh || frame.tick < t.phase_tick {
                        shift * ((time % 256.) as f32)
                    } else {
                        t.phase[slot] + shift * (elapsed as f32 / 60.)
                    };
                    t.phase[slot] = v.rem_euclid(glam::Vec2::splat(256.));
                    m.detail[2..].copy_from_slice(&t.phase[slot].to_array());
                    continue;
                }
                if t.step {
                    let v = if t.fresh {
                        shift * ((tick as f64 * 0.1) % 256.) as f32
                    } else {
                        t.phase[slot] + shift * dt
                    };
                    t.phase[slot] = v.rem_euclid(glam::Vec2::splat(256.));
                }
                let offset = t.phase[slot] + shift * ((frame.tick % 6) as f32 / 60.);
                m.detail[2..].copy_from_slice(&offset.to_array());
            }
            t.phase_tick = frame.tick;
        }
        let [right, up, forward] = basis.map(|v| rotation * v);
        let (window, focus) = volume_window(&self.scratch, frame, eye, [right, up, forward]);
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
        let sun = rotation * -Vec3::from(light.direction).normalize_or_zero();
        let direct = Vec3::from(light.direct_color) * light.direct_intensity;
        let insolation = sun.y.max(0.) * light.direct_intensity.min(1.);
        // Project relative to the eye so planet anchor changes cancel out.
        let projection = crate::render::shadow_view_projection(light)
            .unwrap_or(glam::Mat4::IDENTITY)
            * glam::Mat4::from_rotation_translation(
                rotation.inverse(),
                Vec3::from(scene.camera.position),
            );
        let [mx, my, mz, mw] = projection.to_cols_array_2d();
        let sky = doc.sunlight.as_ref();
        let shape = doc.clouds.as_ref().filter(|_| clouds);
        let cross = sun
            .cross(if sun.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y })
            .normalize_or_zero();
        let vertical = cross.cross(sun);
        // Snap the sun-space volume in whole voxels. The previous origin
        // remains available when the camera crosses a grid boundary.
        let span = (doc.distance_m * 1.65).clamp(48., 256.);
        let spans = Vec3::new(span, span * 0.62, span);
        if t.relight {
            let basis = glam::Mat3::from_cols(cross, vertical, sun);
            let spacing = spans / Vec3::from_array(SOLAR.map(|x| x as f32));
            t.centers[t.current] =
                basis * ((basis.transpose() * focus / spacing).round() * spacing);
            if t.fresh {
                t.centers[1 - t.current] = t.centers[t.current];
            }
        }
        let data: [V; UNIFORMS] = [
            eye.extend(2. * (right.length() / dims[0] as f32).max(up.length() / dims[1] as f32))
                .to_array(),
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
                a.cooling_c - 8. * a.solar_drying * insolation,
                a.lapse_c_km,
            ],
            [a.height_m, a.variation, a.scale_m, a.wind],
            [
                FLOW_SIDE as f32,
                4.,
                (SIDE * SIDE) as f32,
                if wind.is_some() { 1. } else { 0. },
            ],
            clock,
            indices[0],
            indices[1],
            shape.map_or([0.; 4], |c| {
                [c.grouping, c.porosity, c.erosion, c.filaments]
            }),
            [
                shape.map_or(-1., |c| c.contrast),
                light.shadow.as_ref().map_or(-1., |s| s.bias),
                f32::from(sky.is_some()),
                f32::from(solar),
            ],
            sky.map_or([0.; 4], |s| {
                [s.shadows, s.self_shadow, s.indirect, s.forward]
            }),
            mx,
            my,
            mz,
            mw,
            cross.extend(spans.x).to_array(),
            vertical.extend(spans.y).to_array(),
            sun.extend(spans.z).to_array(),
            t.centers[t.current].extend(0.).to_array(),
            t.centers[1 - t.current].extend(0.).to_array(),
            if active_wake { local.origin } else { [0.; 4] },
            window,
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
        if t.filter_dirty {
            for (i, group) in t.filter_groups.iter().enumerate() {
                let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                    label: Some("mist optical coverage"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&p.filter_cloud);
                pass.set_bind_group(0, group, &[]);
                let groups = (super::clouds::SIDE >> i).div_ceil(4);
                pass.dispatch_workgroups(groups, groups, groups);
            }
        }
        if t.step {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("mist bank transport"),
                timestamp_writes: timer.as_deref_mut().map(|t| t.compute("mist_transport")),
            });
            pass.set_pipeline(&p.advance);
            pass.set_bind_group(0, &t.advance[t.current], &[]);
            pass.dispatch_workgroups(N as u32 / 8, N as u32 / 8, t.count as u32);
        }
        if t.relight {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("mist sunlight"),
                timestamp_writes: timer.as_deref_mut().map(|t| t.compute("mist_sunlight")),
            });
            pass.set_pipeline(&p.illuminate);
            pass.set_bind_group(0, &t.illuminate[t.current], &[]);
            pass.dispatch_workgroups(SOLAR[0].div_ceil(8), SOLAR[1].div_ceil(8), 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("atmospheric integration"),
                timestamp_writes: timer.as_deref_mut().map(|t| t.compute("mist_integrate")),
            });
            pass.set_pipeline(&p.integrate);
            pass.set_bind_group(0, &t.input[t.current], &[]);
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
        "froxel_grid":self.targets.as_ref().map(|t|t.dims),"passes":self.targets.as_ref().map_or(0, |t|2+u32::from(t.step)+u32::from(t.relight)+u32::from(t.filter_dirty)*t.filter_groups.len() as u32),
        "optical_mip_levels":self.targets.as_ref().map_or(0, |t|t.filter_groups.len()),
        "transported_banks":self.targets.as_ref().map_or(0,|t| t.count),
        "sun_grid":self.targets.as_ref().filter(|t|t.solar).map(|_|SOLAR),
        "cloud_texture":self.targets.as_ref().filter(|t|t.clouds).map(|_|super::clouds::SIDE),
        "transport_grid":self.targets.as_ref().filter(|t|t.count>0).map(|_|[N,N,3]),
        "body_wake":self.targets.as_ref().filter(|t|t.wake.width()>1).map(|t|t.wake.width()),
        "gpu_bytes":self.targets.as_ref().map_or(0,|t|4*u64::from(t.wake.width()).pow(2)+t.params.size()+t.media.size()+t.ground.size()+2*t.surface.size()+if t.solar {8*SOLAR.iter().copied().map(u64::from).product::<u64>()}else{8}+if t.clouds {4*u64::from(super::clouds::SIDE).pow(3)}else{4}+(0..t.filter_groups.len()).map(|i|4*u64::from(super::clouds::SIDE >> i).pow(3)).sum::<u64>()+8*t.dims.iter().copied().map(u64::from).product::<u64>())})
    }
}
