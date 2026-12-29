//! Plant leaves as copies of their species' leaf geometry. A package keeps
//! one geometry per leaf-bearing organ and, per copy, a position, rotation
//! and scale (`Pack::foliage`); every plant the selector draws up close has
//! its leaves drawn here instead of a geometry of its own.
//!
//! Each frame a compute pass looks at every copy of every such plant: copies
//! outside the view are dropped, copies long on screen go to their
//! template's geometry list and the rest to its card list (the geometry's
//! two crossed silhouettes). Indirect draws then draw each list. Templates,
//! placements and card images are uploaded once per package list; only the
//! list of plants changes from frame to frame.
use crate::botany::representations::{
    FOLIAGE_CARD_MIPS, FOLIAGE_CARD_PX, FoliageCard, NearPlant, Pack,
};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use serde::Serialize;
use std::sync::Arc;

/// Low bits of a list entry that hold the placement; the plant takes the
/// rest (`FOLIAGE_PLACEMENT_BITS` in the shaders).
const PLACEMENT_BITS: u32 = 21;
const MAX_PLANTS: usize = 1 << (32 - PLACEMENT_BITS);
/// A copy at least this many pixels long draws its geometry; shorter ones
/// draw its cards, whose image is 128 pixels along the same length.
const GEOMETRY_PX: f32 = 40.;
/// Shadow maps are coarser than the screen: cards serve them from closer.
const SHADOW_GEOMETRY_PX: f32 = 120.;
/// Words per indirect draw slot (an indexed draw's five; a plain draw uses four).
const ARGS_WORDS: usize = 5;
const WORKGROUP: u32 = 64;
/// Bytes per list entry: plant and placement, then the card's scale.
const ENTRY_BYTES: u32 = 8;
/// Cards shorter than this on screen thin out: a nested share of them
/// stays, enlarged so the crown keeps its coverage.
const THIN_PX: f32 = 10.;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 4],
    normal: [f32; 4],
}
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct Plant {
    position_scale: [f32; 4],
    rotation: [f32; 4],
    tint: [f32; 4],
    material: [u32; 4],
}
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct Job {
    plant: u32,
    first: u32,
    count: u32,
    kind: u32,
}
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
struct ListStarts {
    geometry: u32,
    card: u32,
    /// The template's card reach, as f32 bits.
    reach: u32,
    snow: u32,
    coarse_snow: u32,
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct CardInfo {
    low: [f32; 4],
    high: [f32; 4],
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SelectParams {
    planes: [[f32; 4]; 6],
    eye: [f32; 4],
    lod: [f32; 4],
    snow: [f32; 4],
}
/// One leaf geometry in the shared buffers and its copies' range.
#[derive(Clone)]
struct Template {
    indices: std::ops::Range<u32>,
    base_vertex: i32,
    snow_ranges: [std::ops::Range<u32>; 2],
    burial_counts: Vec<u32>,
    placements: std::ops::Range<u32>,
    /// Its card serves copies up to this many times the geometry length.
    reach: f32,
}
/// One list set (camera or shadow): where each template's lists start, in
/// bytes, for the draws' dynamic offsets.
struct Lists {
    list: wgpu::Buffer,
    args: wgpu::Buffer,
    params: wgpu::Buffer,
    select: Option<wgpu::BindGroup>,
    draw: Option<wgpu::BindGroup>,
}

#[derive(Default, Serialize)]
pub(crate) struct Stats {
    pub packages: usize,
    pub templates: usize,
    pub template_triangles: usize,
    pub deposit_triangles: [usize; 2],
    pub snow_ready_templates: usize,
    pub buried_shoots: usize,
    pub snow_culled_copies: usize,
    pub placements: usize,
    pub buffer_bytes: u64,
    pub card_bytes: u64,
    pub plants: usize,
    /// Plants beyond what a list entry can address; drawn without leaves.
    pub dropped_plants: usize,
    /// Copies the selection looks at each frame (per view).
    pub copies: usize,
    pub geometry_px: f32,
}

pub(crate) struct State {
    pipeline: wgpu::RenderPipeline,
    reverse_pipeline: wgpu::RenderPipeline,
    card_pipeline: wgpu::RenderPipeline,
    reverse_card_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    card_shadow_pipeline: wgpu::RenderPipeline,
    snow_pipeline: wgpu::RenderPipeline,
    reverse_snow_pipeline: wgpu::RenderPipeline,
    snow_shadow_pipeline: wgpu::RenderPipeline,
    loaded: bool,
    select_pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    select_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    placements: wgpu::Buffer,
    template_of: wgpu::Buffer,
    cards: wgpu::Buffer,
    image: Option<wgpu::TextureView>,
    plants: wgpu::Buffer,
    jobs: wgpu::Buffer,
    starts: wgpu::Buffer,
    camera: Lists,
    shadow: Lists,
    packs: Vec<Arc<Pack>>,
    /// Per package: its leaf geometries' indices into `templates`, and its
    /// leaf material's slot in `materials`.
    pack_templates: Vec<Vec<usize>>,
    templates: Vec<Template>,
    material_of: Vec<Option<[u32; 2]>>,
    materials: Vec<crate::materials::Material>,
    near: Vec<NearPlant>,
    uploaded: Vec<Plant>,
    job_count: u32,
    widest_job: u32,
    /// Per template: its geometry and card lists' first entry.
    list_starts: Vec<ListStarts>,
    /// Entries one list may hold: the largest template's copies this frame.
    list_span: u32,
    pub stats: Stats,
}

fn buffer(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(64).next_power_of_two(),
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
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let storage = |read_only, dynamic| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        };
        let vertex = wgpu::ShaderStages::VERTEX;
        let layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("plant foliage"),
                entries: &[
                    entry(0, vertex, storage(true, false)),
                    entry(1, vertex, storage(true, false)),
                    entry(2, vertex, storage(true, false)),
                    entry(3, vertex, storage(true, true)),
                    entry(4, vertex, storage(true, false)),
                    entry(5, vertex, storage(true, false)),
                    entry(
                        6,
                        wgpu::ShaderStages::FRAGMENT,
                        wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                    ),
                    entry(
                        7,
                        wgpu::ShaderStages::FRAGMENT,
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    ),
                ],
            },
        );
        let compute = wgpu::ShaderStages::COMPUTE;
        let select_layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("plant foliage selection"),
                entries: &[
                    entry(0, compute, storage(true, false)),
                    entry(1, compute, storage(true, false)),
                    entry(2, compute, storage(true, false)),
                    entry(3, compute, storage(true, false)),
                    entry(
                        4,
                        compute,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                    entry(5, compute, storage(false, false)),
                    entry(6, compute, storage(false, false)),
                    entry(7, compute, storage(true, false)),
                ],
            },
        );
        let shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("plant foliage"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n{}",
                        crate::render::shader_source(),
                        include_str!("plant_foliage.wgsl")
                    )
                    .into(),
                ),
            },
        );
        let select_shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("plant foliage selection"),
                source: wgpu::ShaderSource::Wgsl(include_str!("plant_foliage_select.wgsl").into()),
            },
        );
        let color_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant foliage"),
                bind_group_layouts: &[scene_layout, &layout],
                push_constant_ranges: &[],
            },
        );
        let shadow_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant foliage shadows"),
                bind_group_layouts: &[shadow_scene_layout, &layout],
                push_constant_ranges: &[],
            },
        );
        let pipeline = |vs: &str, fs: &str, reverse: bool, shadow: bool| {
            let targets = [Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            crate::render_pipelines::render(
                device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("plant foliage"),
                    layout: Some(if shadow {
                        &shadow_layout
                    } else {
                        &color_layout
                    }),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: if shadow { &[] } else { &targets },
                    }),
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: true,
                        depth_compare: if shadow {
                            wgpu::CompareFunction::LessEqual
                        } else if reverse {
                            wgpu::CompareFunction::Greater
                        } else {
                            wgpu::CompareFunction::Less
                        },
                        stencil: Default::default(),
                        bias: if shadow {
                            wgpu::DepthBiasState {
                                constant: 1,
                                slope_scale: 1.,
                                clamp: 0.,
                            }
                        } else {
                            Default::default()
                        },
                    }),
                    multisample: Default::default(),
                    multiview: None,
                    cache: None,
                },
            )
        };
        let select_pipeline_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant foliage selection"),
                bind_group_layouts: &[&select_layout],
                push_constant_ranges: &[],
            },
        );
        let select_pipeline = crate::render_pipelines::compute(
            device,
            &wgpu::ComputePipelineDescriptor {
                label: Some("plant foliage selection"),
                layout: Some(&select_pipeline_layout),
                module: &select_shader,
                entry_point: Some("select_foliage"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let lists = |label: &str| Lists {
            list: buffer(device, label, 64, wgpu::BufferUsages::STORAGE),
            args: buffer(
                device,
                label,
                64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT,
            ),
            params: buffer(
                device,
                label,
                std::mem::size_of::<SelectParams>() as u64,
                wgpu::BufferUsages::UNIFORM,
            ),
            select: None,
            draw: None,
        };
        let storage_usage = wgpu::BufferUsages::STORAGE;
        Self {
            snow_pipeline: pipeline("vs_crown_deposit", "fs_crown_deposit", false, false),
            reverse_snow_pipeline: pipeline("vs_crown_deposit", "fs_crown_deposit", true, false),
            snow_shadow_pipeline: pipeline(
                "vs_crown_deposit_shadow",
                "fs_crown_deposit_shadow",
                false,
                true,
            ),
            loaded: false,
            pipeline: pipeline("vs_plant_foliage", "fs_main", false, false),
            reverse_pipeline: pipeline("vs_plant_foliage", "fs_main", true, false),
            card_pipeline: pipeline(
                "vs_plant_foliage_card",
                "fs_plant_foliage_card",
                false,
                false,
            ),
            reverse_card_pipeline: pipeline(
                "vs_plant_foliage_card",
                "fs_plant_foliage_card",
                true,
                false,
            ),
            shadow_pipeline: pipeline("vs_plant_foliage_shadow", "fs_shadow", false, true),
            card_shadow_pipeline: pipeline(
                "vs_plant_foliage_card_shadow",
                "fs_plant_foliage_card_shadow",
                false,
                true,
            ),
            select_pipeline,
            layout,
            select_layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("plant foliage cards"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            vertices: buffer(device, "plant foliage vertices", 64, storage_usage),
            indices: buffer(
                device,
                "plant foliage indices",
                64,
                wgpu::BufferUsages::INDEX,
            ),
            placements: buffer(device, "plant foliage placements", 64, storage_usage),
            template_of: buffer(
                device,
                "plant foliage placement templates",
                64,
                storage_usage,
            ),
            cards: buffer(device, "plant foliage cards", 64, storage_usage),
            image: None,
            plants: buffer(device, "plant foliage plants", 64, storage_usage),
            jobs: buffer(device, "plant foliage jobs", 64, storage_usage),
            starts: buffer(device, "plant foliage list starts", 64, storage_usage),
            camera: lists("plant foliage camera lists"),
            shadow: lists("plant foliage shadow lists"),
            packs: vec![],
            pack_templates: vec![],
            templates: vec![],
            material_of: vec![],
            materials: vec![],
            near: vec![],
            uploaded: vec![],
            job_count: 0,
            widest_job: 0,
            list_starts: vec![],
            list_span: 0,
            stats: Stats::default(),
        }
    }

    /// Leaf materials the copies shade with, to append to the renderer's
    /// material table; `set_view` gives their first slot.
    pub fn materials(&self) -> &[crate::materials::Material] {
        &self.materials
    }

    /// Upload the packages' leaf geometries when the package list changes,
    /// and keep this frame's plants.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<Pack>],
        near: &[NearPlant],
    ) -> Result<()> {
        let same = self.packs.len() == packs.len()
            && self.packs.iter().zip(packs).all(|(a, b)| Arc::ptr_eq(a, b));
        if !same {
            self.upload_packs(device, queue, packs)?;
        }
        self.near.clear();
        self.near.extend(near.iter().filter(|p| {
            self.pack_templates
                .get(p.pack[0] as usize)
                .is_some_and(|t| !t.is_empty())
        }));
        self.stats.dropped_plants = self.near.len().saturating_sub(MAX_PLANTS);
        self.near.truncate(MAX_PLANTS);
        self.stats.plants = self.near.len();
        Ok(())
    }

    /// Nothing is drawn as copies this frame.
    pub fn clear(&mut self) {
        self.near.clear();
        self.stats.plants = 0;
        self.stats.copies = 0;
    }

    /// `material` is the slot of the first of `materials()` in the renderer's
    /// table. Uploads this frame's plants and selection jobs when they
    /// changed, and the view the selection culls and measures against.
    #[allow(clippy::too_many_arguments)]
    pub fn set_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        material: u32,
        snow: [f32; 2],
        view_projection: glam::Mat4,
        eye: glam::Vec3,
        focal_px: f32,
        air_density: f32,
    ) {
        self.loaded = snow[0] > 0.;
        let plants: Vec<Plant> = self
            .near
            .iter()
            .map(|p| Plant {
                position_scale: p.position_scale,
                rotation: p.rotation,
                tint: p.tint,
                material: [
                    material + self.material_of[p.pack[0] as usize].unwrap_or_default()[0],
                    material + self.material_of[p.pack[0] as usize].unwrap_or_default()[1],
                    p.pack[2],
                    p.pack[3],
                ],
            })
            .collect();
        if plants != self.uploaded {
            self.upload_plants(device, queue, &plants);
            self.uploaded = plants;
        }
        // Same bins as the GPU. Count rejected camera copies before the
        // frustum without GPU readback or walking individual shoots.
        let depth = (snow[0]*1000.).clamp(0.,30.) as usize;
        let cover = (snow[1]*32.).clamp(0.,32.) as usize;
        self.stats.snow_culled_copies = self.near.iter()
            .flat_map(|p| &self.pack_templates[p.pack[0] as usize])
            .map(|&t| self.templates[t].burial_counts.get(depth*33+cover).copied().unwrap_or(0) as usize)
            .sum();
        // Frustum planes (inward) from the rows of the view projection.
        let m = view_projection.transpose();
        let rows = [m.x_axis, m.y_axis, m.z_axis, m.w_axis];
        let planes = [
            rows[3] + rows[0],
            rows[3] - rows[0],
            rows[3] + rows[1],
            rows[3] - rows[1],
            rows[2],
            rows[3] - rows[2],
        ]
        .map(|p| {
            let p = p / p.truncate().length().max(1e-12);
            p.to_array()
        });
        let geometry_px = std::env::var("IGNIS_LEAF_GEOMETRY_PX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(GEOMETRY_PX);
        let thin_px = std::env::var("IGNIS_LEAF_THIN_PX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(THIN_PX);
        for (lists, geometry_px, cull) in [
            (&self.camera, geometry_px, 1.),
            (&self.shadow, SHADOW_GEOMETRY_PX, 0.),
        ] {
            queue.write_buffer(
                &lists.params,
                0,
                bytemuck::bytes_of(&SelectParams {
                    planes,
                    eye: [eye.x, eye.y, eye.z, focal_px],
                    snow: [snow[0], snow[1], depth as f32, cover as f32],
                    lod: [geometry_px, cull, air_density, thin_px],
                }),
            );
        }
        self.stats.geometry_px = GEOMETRY_PX;
        // Every frame starts its lists empty.
        let mut args = vec![0u32; self.templates.len() * 4 * ARGS_WORDS];
        for (t, template) in self.templates.iter().enumerate() {
            let g = t * 4 * ARGS_WORDS;
            args[g] = template.indices.end - template.indices.start;
            args[g + 2] = template.indices.start;
            args[g + 3] = template.base_vertex as u32;
            args[g + ARGS_WORDS] = 12;
            for (lod, range) in template.snow_ranges.iter().enumerate() {
                let draw = g + (2 + lod) * ARGS_WORDS;
                args[draw] = range.end - range.start;
                args[draw + 2] = range.start;
            }
        }
        for lists in [&self.camera, &self.shadow] {
            if !args.is_empty() {
                queue.write_buffer(&lists.args, 0, bytemuck::cast_slice(&args));
            }
        }
    }

    fn upload_plants(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, plants: &[Plant]) {
        let alignment = device
            .limits()
            .min_storage_buffer_offset_alignment
            .max(ENTRY_BYTES)
            / ENTRY_BYTES;
        let mut jobs = vec![];
        let mut receivers = vec![0u32; self.templates.len()];
        let mut copies = vec![0u32; self.templates.len()];
        for (k, p) in self.near.iter().enumerate() {
            for &t in &self.pack_templates[p.pack[0] as usize] {
                let r = &self.templates[t].placements;
                jobs.push(Job {
                    plant: k as u32,
                    first: r.start,
                    count: r.end - r.start,
                    kind: t as u32,
                });
                receivers[t] += 1;
                copies[t] += r.end - r.start;
            }
        }
        // Each list holds every copy of its template at most; starts are
        // aligned for the draws' dynamic offsets.
        let span = copies
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .div_ceil(alignment)
            * alignment;
        let mut starts = vec![];
        let mut next = 0;
        for ((c, t), count) in copies.iter().zip(&self.templates).zip(receivers) {
            let near = count.next_multiple_of(alignment);
            let c = c.div_ceil(alignment) * alignment;
            starts.push(ListStarts {
                geometry: next,
                card: next + c,
                reach: t.reach.to_bits(),
                snow: next + 2 * c,
                coarse_snow: next + 2 * c + near,
            });
            next += 2 * c + 2 * near;
        }
        self.stats.copies = copies.iter().map(|c| *c as usize).sum();
        self.job_count = jobs.len() as u32;
        self.widest_job = jobs.iter().map(|j| j.count).max().unwrap_or(0);
        let words = u64::from(next + span) * u64::from(ENTRY_BYTES);
        let mut rebind = false;
        let mut write = |buffer: &mut wgpu::Buffer, label: &str, usage, bytes: &[u8]| {
            if bytes.len() as u64 > buffer.size() {
                *buffer = self::buffer(device, label, bytes.len() as u64, usage);
                rebind = true;
            }
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        };
        write(
            &mut self.plants,
            "plant foliage plants",
            wgpu::BufferUsages::STORAGE,
            bytemuck::cast_slice(plants),
        );
        write(
            &mut self.jobs,
            "plant foliage jobs",
            wgpu::BufferUsages::STORAGE,
            bytemuck::cast_slice(&jobs),
        );
        write(
            &mut self.starts,
            "plant foliage list starts",
            wgpu::BufferUsages::STORAGE,
            bytemuck::cast_slice(&starts),
        );
        let args_bytes = (self.templates.len() * 4 * ARGS_WORDS * 4) as u64;
        for lists in [&mut self.camera, &mut self.shadow] {
            if words > lists.list.size() {
                lists.list = buffer(
                    device,
                    "plant foliage list",
                    words,
                    wgpu::BufferUsages::STORAGE,
                );
                rebind = true;
            }
            if args_bytes > lists.args.size() {
                lists.args = buffer(
                    device,
                    "plant foliage indirect draws",
                    args_bytes,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT,
                );
                rebind = true;
            }
        }
        if rebind || span != self.list_span {
            self.list_span = span;
            self.rebind(device);
        }
        self.list_starts = starts;
    }

    fn rebind(&mut self, device: &wgpu::Device) {
        let Some(image) = &self.image else {
            return;
        };
        let span = (u64::from(self.list_span) * u64::from(ENTRY_BYTES)).max(u64::from(ENTRY_BYTES));
        for lists in [&mut self.camera, &mut self.shadow] {
            lists.select = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plant foliage selection"),
                layout: &self.select_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.placements.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.plants.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.jobs.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.starts.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: lists.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: lists.args.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: lists.list.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: self.template_of.as_entire_binding(),
                    },
                ],
            }));
            lists.draw = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plant foliage"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.vertices.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.placements.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.plants.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &lists.list,
                            offset: 0,
                            size: wgpu::BufferSize::new(span),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.template_of.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: self.cards.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(image),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
        }
    }

    fn upload_packs(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<Pack>],
    ) -> Result<()> {
        self.packs = packs.to_vec();
        self.uploaded.clear();
        self.pack_templates.clear();
        self.templates.clear();
        self.material_of.clear();
        self.materials.clear();
        let mut vertices: Vec<Vertex> = vec![];
        let mut indices: Vec<u32> = vec![];
        let mut placements: Vec<[f32; 8]> = vec![];
        let mut template_of: Vec<u32> = vec![];
        let mut cards: Vec<CardInfo> = vec![];
        let mut images: Vec<&FoliageCard> = vec![];
        let mut stats = Stats {
            packages: packs.len(),
            ..Default::default()
        };
        // Reserve space for all authored leaves first. One isolated grid
        // cell needs at most ten vertices and sixteen triangles.
        let mut available_vertices = device.limits().max_storage_buffer_binding_size as usize
            / std::mem::size_of::<Vertex>();
        let mut available_indices = device.limits().max_buffer_size as usize / 4;
        for pack in packs {
            for leaf in &pack.foliage {
                let geo = &pack.assets[leaf.asset].geometry;
                available_vertices = available_vertices.saturating_sub(geo.positions.len());
                available_indices = available_indices.saturating_sub(geo.triangles.len() * 3);
            }
        }
        // Draw lists and snow remain per package. Identical leaf meshes and
        // their card silhouettes occupy one range even across distinct seeds.
        let mut shared = Vec::new();
        for p in packs {
            let mut list = vec![];
            for (part, f) in p.foliage.iter().enumerate() {
                let a = &p.assets[f.asset];
                let g = &a.geometry;
                if placements.len() + f.placements.len() > 1 << PLACEMENT_BITS
                    || images.len() as u32 >= device.limits().max_texture_array_layers
                {
                    break;
                }
                let t = self.templates.len() as u32;
                let common = p.materials[a.material].procedural.is_some() || f.card.reach > 1.;
                let reuse = common.then(|| shared.iter().position(|old: &(&crate::meshes::Geometry, i32, std::ops::Range<u32>, usize)| {
                    // Different needle cores may yield identical near tufts.
                    old.0 == g.as_ref() && images[old.3].extent == f.card.extent
                        && images[old.3].texels == f.card.texels
                })).flatten();
                let (base_vertex, leaf_indices, layer) = if let Some(k) = reuse {
                    let (_, base, range, layer) = &shared[k];
                    (*base, range.clone(), *layer)
                } else {
                    let base = vertices.len() as i32;
                    vertices.extend(g.positions.iter().zip(a.normals.iter()).map(|(v,n)| Vertex {
                        position: [v[0], v[1], v[2], 1.],
                        normal: [n[0], n[1], n[2], 0.],
                    }));
                    let first = indices.len() as u32;
                    indices.extend(g.triangles.iter().flatten());
                    let range = first..indices.len() as u32;
                    let layer = images.len();
                    images.push(&f.card);
                    if common { shared.push((g.as_ref(), base, range.clone(), layer)); }
                    stats.template_triangles += g.triangles.len();
                    stats.templates += 1;
                    (base, range, layer)
                };
                let start = placements.len() as u32;
                placements.extend(f.placements.iter());
                // Each leaf copy rides its insertion, including both cards.
                let mut bindings = Vec::with_capacity(f.placements.len());
                for placement in f.placements.iter() {
                    let binding = p
                        .rig
                        .as_ref()
                        .map_or(0, |tree| tree.bind(glam::Vec3::from_slice(placement)));
                    template_of.extend([t, binding, 0]);
                    bindings.push(binding);
                }
                let e = f.card.extent;
                cards.push(CardInfo {
                    low: [e[0], e[2], e[4], layer as f32],
                    high: [e[1], e[3], e[5], 0.],
                });
                list.push(self.templates.len());

                let cached = p.snow.as_ref().and_then(|model| model.get(part));
                stats.snow_ready_templates += usize::from(cached.is_some());
                let mut fallback = None;
                let snow_ranges = [0, 1].map(|lod| {
                    if p.materials[a.material].rain_receiver()
                        != crate::materials::wet::Receiver::Leaf
                        || (p.snow.is_some() && cached.is_none())
                    {
                        return 0..0;
                    }
                    let levels = cached.unwrap_or_else(|| fallback.get_or_insert_with(|| {
                        crate::botany::canopy_deposit::bake(
                            p.rig.as_deref(),
                            &f.placements,
                            &bindings,
                            (available_vertices / 34).min(available_indices / 192),
                            &g.positions,
                        )
                    }));
                    let patch = &levels[lod];
                    if patch.samples.len() > available_vertices
                        || patch.indices.len() > available_indices
                    {
                        return 0..0;
                    }
                    available_vertices -= patch.samples.len();
                    available_indices -= patch.indices.len();
                    let base = vertices.len() as u32;
                    let offset = indices.len() as u32;
                    vertices.extend(patch.samples.iter().map(|v| {
                        Vertex {
                            position: v.base.extend(v.relief).to_array(),
                            normal: v
                                .normal
                                .extend(f32::from_bits(
                                    if p.rig.as_ref().is_some_and(|t| t.valid_snow_joint(v.code)) {
                                        v.code
                                    } else {
                                        0
                                    },
                                ))
                                .to_array(),
                        }
                    }));
                    indices.extend(patch.indices.iter().map(|&i| base + i));
                    offset..indices.len() as u32
                });
                let mut burial_counts = Vec::new();
                // Never suppress foliage if either LOD failed its buffer budget.
                if snow_ranges.iter().all(|r| !r.is_empty())
                    && let Some(levels) = cached.or(fallback.as_ref())
                    && !levels[0].buried.is_empty()
                {
                    let patch = &levels[0];
                    burial_counts.resize(31*33,0u32);
                    for (k,&id) in patch.buried.iter().enumerate() {
                        let [d,c] = patch.burial.get(k).copied().unwrap_or([30,32]);
                        let at = start as usize + id as usize;
                        placements[at][3] = -placements[at][3].abs();
                        template_of[3*at+2] = u32::from(d) | (u32::from(c)<<8);
                        burial_counts[d as usize*33+c as usize] += 1;
                    }
                    for i in 33..burial_counts.len() {
                        burial_counts[i] += burial_counts[i-33];
                    }
                    for row in burial_counts.chunks_exact_mut(33) {
                        for c in 1..33 { row[c] += row[c-1]; }
                    }
                    stats.buried_shoots += patch.buried.len();
                }
                for (total, range) in stats.deposit_triangles.iter_mut().zip(&snow_ranges) {
                    *total += range.len() / 3;
                }
                self.templates.push(Template {
                    indices: leaf_indices,
                    snow_ranges,
                    burial_counts,
                    base_vertex,
                    placements: start..placements.len() as u32,
                    reach: f.card.reach,
                });

                stats.placements += f.placements.len();
            }
            let material = p
                .foliage
                .first()
                .map(|f| p.materials[p.assets[f.asset].material].clone());
            let mut slot_for = |m: crate::materials::Material| {
                let slot = self
                    .materials
                    .iter()
                    .position(|x| *x == m)
                    .unwrap_or_else(|| {
                        self.materials.push(m);
                        self.materials.len() - 1
                    });
                slot as u32
            };
            self.material_of.push(material.map(|mut m| {
                let fine = slot_for(m.clone());
                // Crossed silhouettes keep the species tint and mean optical
                // properties but need neither UVs nor the vein texture.
                let card = if let Some(program) = m.procedural.take() {
                    m.transmission = program.recipe.base.emission[3];
                    m.reflectance = Some(crate::materials::Reflectance {
                        roughness: program.recipe.base.color_roughness[3],
                        metallic: 0.,
                        f0: 0.04,
                    });
                    slot_for(m)
                } else { fine };
                [fine, card]
            }));
            self.pack_templates.push(list);
        }
        let upload = |buffer: &mut wgpu::Buffer, label: &str, usage, bytes: &[u8]| {
            if bytes.len() as u64 > buffer.size() {
                *buffer = self::buffer(device, label, bytes.len() as u64, usage);
            }
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        };
        let storage = wgpu::BufferUsages::STORAGE;
        upload(
            &mut self.vertices,
            "plant foliage vertices",
            storage,
            bytemuck::cast_slice(&vertices),
        );
        upload(
            &mut self.indices,
            "plant foliage indices",
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&indices),
        );
        upload(
            &mut self.placements,
            "plant foliage placements",
            storage,
            bytemuck::cast_slice(&placements),
        );
        upload(
            &mut self.template_of,
            "plant foliage placement templates",
            storage,
            bytemuck::cast_slice(&template_of),
        );
        upload(
            &mut self.cards,
            "plant foliage cards",
            storage,
            bytemuck::cast_slice(&cards),
        );
        let layers = (images.len() as u32).max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("plant foliage cards"),
            size: wgpu::Extent3d {
                width: FOLIAGE_CARD_PX,
                height: FOLIAGE_CARD_PX,
                depth_or_array_layers: layers,
            },
            mip_level_count: FOLIAGE_CARD_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, card) in images.iter().enumerate() {
            let mut offset = 0;
            for (mip, size) in FoliageCard::mip_bytes().enumerate() {
                let side = FOLIAGE_CARD_PX >> mip;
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
                    &card.texels[offset..offset + size],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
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
        self.image = Some(texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        }));
        stats.card_bytes = images.iter().map(|c| c.texels.len() as u64).sum();
        stats.buffer_bytes = (std::mem::size_of_val(vertices.as_slice())
            + std::mem::size_of_val(indices.as_slice())
            + std::mem::size_of_val(placements.as_slice())
            + std::mem::size_of_val(template_of.as_slice())) as u64;
        self.stats = stats;
        self.rebind(device);
        Ok(())
    }

    pub fn active(&self) -> bool {
        !self.near.is_empty() && self.camera.draw.is_some() && self.job_count > 0
    }

    /// The compute pass that fills this frame's camera and shadow lists.
    pub fn select(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.active() {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("plant foliage selection"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.select_pipeline);
        for lists in [&self.camera, &self.shadow] {
            if let Some(bind) = &lists.select {
                pass.set_bind_group(0, bind, &[]);
                pass.dispatch_workgroups(self.widest_job.div_ceil(WORKGROUP), self.job_count, 1);
            }
        }
    }

    fn draws<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        lists: &'a Lists,
        geometry: &'a wgpu::RenderPipeline,
        card: &'a wgpu::RenderPipeline,
        snow: &'a wgpu::RenderPipeline,
    ) {
        let Some(bind) = &lists.draw else {
            return;
        };
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for (pipeline, kind) in [(geometry, 0), (card, 1), (snow, 2), (snow, 3)] {
            if kind >= 2 && !self.loaded {
                continue;
            }
            pass.set_pipeline(pipeline);
            for (t, starts) in self.list_starts.iter().enumerate() {
                let start = [
                    starts.geometry,
                    starts.card,
                    starts.snow,
                    starts.coarse_snow,
                ][kind];
                pass.set_bind_group(1, bind, &[start * ENTRY_BYTES]);
                let offset = ((t * 4 + kind) * ARGS_WORDS * 4) as u64;
                if kind != 1 {
                    pass.draw_indexed_indirect(&lists.args, offset);
                } else {
                    pass.draw_indirect(&lists.args, offset);
                }
            }
        }
    }

    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        scene: &'a wgpu::BindGroup,
        reverse: bool,
    ) {
        if !self.active() {
            return;
        }
        pass.set_bind_group(0, scene, &[]);
        if reverse {
            self.draws(
                pass,
                &self.camera,
                &self.reverse_pipeline,
                &self.reverse_card_pipeline,
                &self.reverse_snow_pipeline,
            );
        } else {
            self.draws(
                pass,
                &self.camera,
                &self.pipeline,
                &self.card_pipeline,
                &self.snow_pipeline,
            );
        }
    }

    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, scene: &'a wgpu::BindGroup) {
        if !self.active() {
            return;
        }
        pass.set_bind_group(0, scene, &[]);
        self.draws(
            pass,
            &self.shadow,
            &self.shadow_pipeline,
            &self.card_shadow_pipeline,
            &self.snow_shadow_pipeline,
        );
    }
}
