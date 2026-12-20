//! Distant plants as hemi-octahedral images: one instanced draw for every
//! plant the selector ranks as an image, all packages in one texture array.
//! The card turns to the camera on the GPU, so a moving view costs the CPU
//! nothing; only the list of image-ranked plants is uploaded when it changes.
use crate::botany::representations::{FarPlant, Pack};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use serde::Serialize;
use std::sync::Arc;

/// Bands a card is drawn in (`PLANT_CARD_ROWS` in plant_impostor.wgsl).
pub(super) const CARD_ROWS: u32 = 4;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Kind {
    center_radius: [f32; 4],
    /// Frames per side, frame pixels, mips, array layer.
    grid: [u32; 4],
    /// First of this kind's frame rectangles in the rectangle buffer.
    frames: [u32; 4],
    /// Trunk wind rate, trunk hertz, trunk base height and bend power (0:
    /// it does not sway).
    wind: [f32; 4],
    /// Limb rate, bend power, frequency and RMS foliage reach in plant units.
    limbs: [f32; 4],
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Params {
    material: [u32; 4],
    /// Focal length in pixels.
    view: [f32; 4],
}

#[derive(Default, Serialize)]
pub(crate) struct Stats {
    pub packages: usize,
    pub layers: u32,
    pub atlas_px: u32,
    pub texture_bytes: u64,
    pub instances: u32,
    pub instance_uploads: u64,
    /// Packages whose image layout differs from the array's; their plants
    /// keep mesh levels.
    pub mismatched_packages: usize,
}

pub(crate) struct State {
    pipeline: wgpu::RenderPipeline,
    reverse_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    textures: Option<(wgpu::TextureView, wgpu::TextureView, wgpu::TextureView)>,
    kinds: wgpu::Buffer,
    rects: wgpu::Buffer,
    instances: wgpu::Buffer,
    params: wgpu::Buffer,
    bind: Option<wgpu::BindGroup>,
    packs: Vec<Arc<Pack>>,
    /// Array layer of each package's image, if it has one the array holds.
    layers: Vec<Option<u32>>,
    uploaded: Vec<FarPlant>,
    pub stats: Stats,
}

/// Two leaf/wood materials the images shade with, appended to the table.
pub(crate) fn materials() -> [crate::materials::Material; 2] {
    let wood = crate::materials::Material {
        rain: Some(crate::materials::wet::Receiver::Bark),
        ..Default::default()
    };
    let leaf = crate::materials::Material {
        rain: Some(crate::materials::wet::Receiver::Leaf),
        transmission: 0.35,
        ..Default::default()
    };
    [wood, leaf]
}

fn buffer(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(64),
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl State {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scene_layout: &wgpu::BindGroupLayout,
        shadow_scene_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        };
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("plant images"),
                entries: &[
                    texture(0),
                    texture(1),
                    texture(7),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    storage(3),
                    storage(4),
                    storage(6),
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            },
        );
        let shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("plant images"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n{}",
                        crate::render::shader_source(),
                        include_str!("plant_impostor.wgsl")
                    )
                    .into(),
                ),
            },
        );
        let color_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant images"),
                bind_group_layouts: &[scene_layout, &layout],
                push_constant_ranges: &[],
            },
        );
        let color = |reverse: bool| {
            crate::render_pipelines::render(
                device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("plant images"),
                    layout: Some(&color_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_plant_impostor"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_plant_impostor"),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &[("uniform_material", 1.)],
                            ..Default::default()
                        },
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: true,
                        depth_compare: if reverse {
                            wgpu::CompareFunction::Greater
                        } else {
                            wgpu::CompareFunction::Less
                        },
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    multiview: None,
                    cache: None,
                },
            )
        };
        let shadow_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant image shadows"),
                bind_group_layouts: &[shadow_scene_layout, &layout],
                push_constant_ranges: &[],
            },
        );
        let shadow_pipeline = crate::render_pipelines::render(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("plant image shadows"),
                layout: Some(&shadow_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_plant_shadow"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_plant_shadow"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("plant images"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let storage_usage = wgpu::BufferUsages::STORAGE;
        Self {
            pipeline: color(false),
            reverse_pipeline: color(true),
            shadow_pipeline,
            layout,
            sampler,
            textures: None,
            kinds: buffer(device, "plant image kinds", 64, storage_usage),
            rects: buffer(device, "plant image frame rectangles", 64, storage_usage),
            instances: buffer(device, "plant image instances", 64, storage_usage),
            params: buffer(
                device,
                "plant image parameters",
                std::mem::size_of::<Params>() as u64,
                wgpu::BufferUsages::UNIFORM,
            ),
            bind: None,
            packs: vec![],
            layers: vec![],
            uploaded: vec![],
            stats: Stats::default(),
        }
    }

    /// Upload the packages' images when the package list changes, and the
    /// image-ranked plants when they change.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<Pack>],
        far: &[FarPlant],
    ) -> Result<()> {
        let same = self.packs.len() == packs.len()
            && self.packs.iter().zip(packs).all(|(a, b)| Arc::ptr_eq(a, b));
        let mut rebind = false;
        if !same {
            self.upload_packs(device, queue, packs)?;
            rebind = true;
        }
        let usable: Vec<FarPlant> = far
            .iter()
            .filter(|p| {
                self.layers
                    .get(p.pack[0] as usize)
                    .is_some_and(Option::is_some)
            })
            .copied()
            .collect();
        if usable != self.uploaded {
            let bytes = bytemuck::cast_slice::<_, u8>(&usable);
            if bytes.len() as u64 > self.instances.size() {
                self.instances = buffer(
                    device,
                    "plant image instances",
                    (bytes.len() as u64).next_power_of_two(),
                    wgpu::BufferUsages::STORAGE,
                );
                rebind = true;
            }
            if !bytes.is_empty() {
                queue.write_buffer(&self.instances, 0, bytes);
            }
            self.uploaded = usable;
            self.stats.instance_uploads += 1;
        }
        self.stats.instances = self.uploaded.len() as u32;
        if rebind && let Some((albedo, surface, snow)) = &self.textures {
            self.bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plant images"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(albedo),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(surface),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.kinds.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.instances.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: self.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(snow),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: self.rects.as_entire_binding(),
                    },
                ],
            }));
        }
        Ok(())
    }

    /// `material` is the first of the two `materials()` in the renderer's
    /// table; `focal_px` the camera's focal length in pixels.
    pub fn set_view(&self, queue: &wgpu::Queue, material: u32, focal_px: f32) {
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Params {
                material: [material, 0, 0, 0],
                view: [focal_px, 0., 0., 0.],
            }),
        );
    }

    /// Nothing is drawn as an image this frame.
    pub fn clear(&mut self) {
        self.stats.instances = 0;
    }

    fn upload_packs(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<Pack>],
    ) -> Result<()> {
        self.packs = packs.to_vec();
        self.uploaded.clear();
        self.textures = None;
        self.layers = vec![None; packs.len()];
        let first = packs.iter().find_map(|p| p.impostor.as_ref());
        let Some(first) = first else {
            self.stats = Stats {
                packages: packs.len(),
                ..Default::default()
            };
            return Ok(());
        };
        let (atlas, mips) = (first.atlas_px(), first.mips);
        let mut images = vec![];
        for (pi, p) in packs.iter().enumerate() {
            if let Some(i) = p
                .impostor
                .as_ref()
                .filter(|i| i.atlas_px() == atlas && i.mips == mips)
            {
                self.layers[pi] = Some(images.len() as u32);
                images.push(i);
            }
        }
        let layers = images.len() as u32;
        let limits = device.limits();
        anyhow::ensure!(
            layers <= limits.max_texture_array_layers && atlas <= limits.max_texture_dimension_2d,
            "Plant images exceed this GPU's texture array limits"
        );
        // Only opt-in packages need an additional texture layer.
        let snowy: Vec<_> = images.iter().copied().filter(|i| !i.snow.is_empty()).collect();
        let make =
            |format: wgpu::TextureFormat,
             pick: &dyn Fn(&crate::botany::representations::Impostor) -> &[u8]| {
                let stride = if format == wgpu::TextureFormat::Rg8Unorm { 2 } else { 4 };
                let sources = if stride == 2 { &snowy } else { &images };
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("plant images"),
                    size: wgpu::Extent3d {
                        width: atlas,
                        height: atlas,
                        depth_or_array_layers: sources.len() as u32,
                    },
                    mip_level_count: u32::from(mips),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                for (layer, image) in sources.iter().enumerate() {
                    let bytes = pick(image);
                    if bytes.is_empty() { continue; }
                    let mut offset = 0;
                    for (mip, size) in image.mip_bytes().enumerate() {
                        let size = size / 4 * stride as usize;
                        let side = atlas >> mip;
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &texture,
                                mip_level: mip as u32,
                                origin: wgpu::Origin3d {
                                    x: 0,
                                    y: 0,
                                    z: layer as u32,
                                },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &bytes[offset..offset + size],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(side * stride),
                                rows_per_image: Some(side),
                            },
                            wgpu::Extent3d {
                                width: side,
                                height: side,
                                depth_or_array_layers: 1,
                            },
                        );
                        offset += size;
                    }
                }
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                })
            };
        let albedo = make(wgpu::TextureFormat::Rgba8UnormSrgb, &|i| &i.albedo);
        let surface = make(wgpu::TextureFormat::Rgba8Unorm, &|i| &i.surface);
        let snow = if snowy.is_empty() {
            surface.clone()
        } else {
            make(wgpu::TextureFormat::Rg8Unorm, &|i| &i.snow)
        };
        self.textures = Some((albedo, surface, snow));
        self.stats = Stats {
            packages: packs.len(),
            layers,
            atlas_px: atlas,
            texture_bytes: images
                .iter()
                .map(|i| (i.albedo.len() + i.surface.len() + i.snow.len()) as u64)
                .sum(),
            mismatched_packages: packs.iter().filter(|p| p.impostor.is_some()).count()
                - images.len(),
            ..Default::default()
        };
        let mut rects: Vec<[f32; 4]> = vec![[0.; 4]];
        let mut next_snow = 0;
        let kinds: Vec<Kind> = (0..packs.len())
            .map(|pi| {
                let p = &packs[pi];
                let first = rects.len() as u32;
                let mut snow_layer = 0;
                if let Some(i) = p.impostor.as_ref().filter(|_| self.layers[pi].is_some()) {
                    rects.extend(&i.rects);
                    if !i.snow.is_empty() {
                        next_snow += 1;
                        snow_layer = next_snow;
                    }
                }
                let plant_wind = p.materials.iter().find_map(|m| m.plant_wind);
                let wind = plant_wind.map_or([0.; 4], |w| [w.trunk, w.trunk_hz, w.base[1], w.trunk_power]);
                // Card padding and depth bias are raster choices. Neither
                // should lengthen the branches or change their response.
                let limbs = plant_wind.map_or([0.; 4], |w| {
                    let mut sum = 0.0_f64;
                    let mut count = 0;
                    for site in p.foliage.iter().flat_map(|f| f.placements.iter()) {
                        let dx = f64::from(site[0] - w.base[0]);
                        let dz = f64::from(site[2] - w.base[2]);
                        sum += dx * dx + dz * dz;
                        count += 1;
                    }
                    let reach = (sum / f64::from(count.max(1))).sqrt() as f32;
                    [w.limb, w.limb_power, w.limb_hz, reach]
                });
                Kind {
                    wind,
                    limbs,
                    frames: [first, snow_layer, 0, 0],
                    center_radius: [p.center[0], p.center[1], p.center[2], p.radius],
                    grid: p.impostor.as_ref().map_or([2, 16, 1, 0], |i| {
                        [
                            u32::from(i.grid),
                            u32::from(i.frame_px),
                            u32::from(i.mips),
                            self.layers[pi].unwrap_or(0),
                        ]
                    }),
                }
            })
            .collect();
        let bytes = bytemuck::cast_slice::<_, u8>(&kinds);
        if bytes.len() as u64 > self.kinds.size() {
            self.kinds = buffer(
                device,
                "plant image kinds",
                (bytes.len() as u64).next_power_of_two(),
                wgpu::BufferUsages::STORAGE,
            );
        }
        queue.write_buffer(&self.kinds, 0, bytes);
        let bytes = bytemuck::cast_slice::<_, u8>(&rects);
        if bytes.len() as u64 > self.rects.size() {
            self.rects = buffer(
                device,
                "plant image frame rectangles",
                (bytes.len() as u64).next_power_of_two(),
                wgpu::BufferUsages::STORAGE,
            );
        }
        queue.write_buffer(&self.rects, 0, bytes);
        Ok(())
    }

    pub fn active(&self) -> bool {
        self.stats.instances > 0 && self.bind.is_some()
    }
    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        scene: &'a wgpu::BindGroup,
        reverse: bool,
    ) {
        let Some(bind) = self.bind.as_ref().filter(|_| self.active()) else {
            return;
        };
        pass.set_pipeline(if reverse {
            &self.reverse_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(0, scene, &[]);
        pass.set_bind_group(1, bind, &[]);
        pass.draw(0..6 * CARD_ROWS, 0..self.stats.instances);
    }
    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, scene: &'a wgpu::BindGroup) {
        let Some(bind) = self.bind.as_ref().filter(|_| self.active()) else {
            return;
        };
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, scene, &[]);
        pass.set_bind_group(1, bind, &[]);
        pass.draw(0..6 * CARD_ROWS, 0..self.stats.instances);
    }
}
