//! Static geometry is uploaded once per asset/level. Instance and geometry pages
//! follow device buffer limits; there is no authored object-count ceiling.
use crate::{distant::selection::Selection, render::RenderFrame};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
struct Instance {
    world: [[f32; 4]; 4],
    color: [f32; 3],
    material: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompactVertex {
    position: [f32; 3],
    normal: [f32; 3],
    rest: [f32; 3],
    weights: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MinimalVertex {
    position: [f32; 3],
    normal: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PlanetVertex {
    high: [f32; 3],
    normal: [f32; 3],
    low: [f32; 3],
    rest: [f32; 3],
    weights: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PlanetCompactVertex {
    high: [f32; 3],
    normal: [f32; 3],
    low: [f32; 3],
    rest: [f32; 3],
}
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    mesh_projection: bool,
    adaptive: Option<crate::materials::adaptive::ProjectionKey>,
    source: usize,
    anatomy: usize,
    smooth: bool,
    normal: usize,
    representation: usize,
    level: Option<usize>,
    cheap: bool,
    full_material_slot: usize,
    layout: u8,
    indexed: bool,
}
#[derive(Default)]
struct Representations {
    position_coordinates: bool,
    planet: Option<Arc<Vec<crate::meshes::SplitPosition>>>,
    normals: Option<Arc<Vec<[f32; 3]>>>,
    atmosphere: Option<Arc<Vec<u8>>>,
    lod: Option<Arc<crate::mesh_lods::Pack>>,
}
struct Geometry {
    // Own the identity behind pointer keys: allocator address reuse cannot alias
    // an old payload while its GPU entry survives.
    _source: Arc<crate::meshes::Geometry>,
    _anatomy: Option<Arc<crate::materials::anatomy::Domain>>,
    _planet: Option<Arc<Vec<crate::meshes::SplitPosition>>>,
    planet: bool,
    planet_compact: bool,
    _normals: Option<Arc<Vec<[f32; 3]>>>,
    _atmosphere: Option<Arc<Vec<u8>>>,
    _lod: Option<Arc<crate::mesh_lods::Pack>>,
    pages: Vec<crate::render_geometry::Page>,
    bytes: usize,
    index_bytes: usize,
    triangles: usize,
    regions: Option<crate::render_regions::Compiled>,
    region_pack: Option<Arc<crate::horizon_lod::Pack>>,
    region_prepared: bool,
    compact: bool,
    minimal: bool,
    position_coordinates: bool,
    indexing_allowed: bool,
}
#[derive(Clone, PartialEq)]
struct Batch {
    key: Key,
    asset: usize,
    mask: u8,
    transparent: bool,
    fixed_recipe: bool,
    opaque_no_discard: bool,
    instances: Range<usize>,
}
enum Command {
    Shared(usize),
    Micro(usize),
    Legacy(bool, Range<u32>, u8, bool),
}
fn legacy(
    commands: &mut Vec<Command>,
    cheap: bool,
    range: Range<u32>,
    mask: u8,
    transparent: bool,
) {
    if range.is_empty() || mask == 0 {
        return;
    }
    if let Some(Command::Legacy(last_cheap, last, last_mask, last_transparent)) =
        commands.last_mut()
        && *last_transparent == transparent
        && *last_mask == mask
        && *last_cheap == cheap
        && last.end == range.start
    {
        last.end = range.end;
    } else {
        commands.push(Command::Legacy(cheap, range, mask, transparent));
    }
}
#[derive(Default, serde::Serialize)]
pub(crate) struct Footprint {
    pub instances: usize,
    pub source_triangles: usize,
    pub drawn_triangles: usize,
}
#[derive(Default, serde::Serialize)]
pub(crate) struct Stats {
    pub microgeometry: crate::render_microgeometry::Stats,
    pub instances: usize,
    pub occluder_work_budget_triangles: usize,
    pub adaptive_occluder_budget: bool,
    pub minimal_instances: usize,
    pub minimal_triangles: usize,
    pub detailed_triangles: usize,
    pub prepared_anatomy_triangles: usize,
    pub cheap_triangles: usize,
    pub selected_geometry_bytes: usize,
    pub allocated_geometry_bytes: usize,
    pub selected_index_bytes: usize,
    pub allocated_index_bytes: usize,
    pub regional_compiled_bytes: u64,
    pub selected_vertices: usize,
    pub selected_indices: usize,
    /// Camera bounds: <=1, <=2, <=4, <=16, <=64, >64 pixels (or unknown).
    pub camera_footprint: [Footprint; 6],
    pub instance_bytes: usize,
    pub allocated_instance_bytes: u64,
    pub draw_calls: usize,
    pub reordered_instances: usize,
    pub gpu_cull: crate::render_cull::Stats,
    pub geometry_uploads: u64,
    pub instance_uploads: u64,
}
pub(crate) enum Pass {
    Opaque,
    Shadow,
    StaticShadow,
    DynamicShadow,
    Transparent,
}
pub(crate) struct Gpu {
    pub shadow_revision: u64,
    /// First vertex of each hair strand quad (two triangles, six vertices)
    /// in the vertex buffer: guides for the strand rasterizer.
    pub hair_quads: Vec<u32>,
    microgeometry: Option<crate::render_microgeometry::Gpu>,
    occluder_pipelines: [wgpu::RenderPipeline; 6],
    pub occlusion: crate::render_occlusion::Gpu,
    coverage_pipelines: [wgpu::RenderPipeline; 4],
    regional_occluders: Vec<(usize, usize, u32, u32)>,
    pub regions: crate::render_regions::Gpu,
    occluders: Vec<(usize, usize)>,
    legacy_occluders: Vec<(bool, Range<u32>)>,
    occlusion_bounds: Vec<crate::render_occlusion::Bound>,
    occlusion_jobs: Vec<crate::render_occlusion::Job>,
    empty_occlusion_input: Option<wgpu::Buffer>,
    source_ids: Vec<usize>,
    transparent: [wgpu::RenderPipeline; 3],
    full: wgpu::RenderPipeline,
    full_reverse: [wgpu::RenderPipeline; 3],
    inspection_reverse: Option<[wgpu::RenderPipeline; 5]>,
    planet: wgpu::RenderPipeline,
    planet_compact: wgpu::RenderPipeline,
    reverse_z: bool,
    full_compact: wgpu::RenderPipeline,
    full_anatomy: wgpu::RenderPipeline,
    full_anatomy_fixed: wgpu::RenderPipeline,
    full_fixed: wgpu::RenderPipeline,
    full_compact_fixed: wgpu::RenderPipeline,
    shadow_anatomy: wgpu::RenderPipeline,
    full_minimal: wgpu::RenderPipeline,
    full_minimal_opaque: wgpu::RenderPipeline,
    full_position_coordinates: wgpu::RenderPipeline,
    cheap: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    shadow_compact: wgpu::RenderPipeline,
    shadow_minimal: wgpu::RenderPipeline,
    geometry: BTreeMap<Key, Geometry>,
    generation: Option<u64>,
    representations: Vec<Representations>,
    packs: Option<std::sync::Arc<Vec<crate::distant::Pack>>>,
    lods: Option<std::sync::Arc<crate::mesh_lods::Document>>,
    batches: Vec<Batch>,
    shadow_batches: Vec<Batch>,
    commands: Vec<Command>,
    order: Vec<usize>,
    instances: Vec<Instance>,
    scratch: Vec<Instance>,
    instance_pages: Vec<wgpu::Buffer>,
    per_page: usize,
    indexing: bool,
    compact_vertices: bool,
    minimal_vertices: bool,
    reconstruct_coordinates: bool,
    reconstruct_indexing: bool,
    prepare_anatomy: bool,
    adaptive_occluders: bool,
    /// Retained instances culled on the GPU, while the drawn set does not
    /// depend on the camera.
    pub cull: crate::render_cull::Cull,
    stable_key: Option<StableKey>,
    stable_plan: Vec<PlanEntry>,
    pub stats: Stats,
}
/// Representation a distant plan chose for a draw: level, colour, geometric level.
type PlanEntry = (Option<usize>, Option<[f32; 3]>, Option<usize>);
/// What the retained instance list was built from.
#[derive(PartialEq)]
struct StableKey {
    generation: u64,
    geometry_generation: u64,
    lods: usize,
    packs: usize,
    selected: bool,
    tail: Range<u32>,
    shadow: bool,
    draws: usize,
}
impl Gpu {
    pub fn has_microgeometry(&self) -> bool {
        self.microgeometry.is_some()
    }
    pub fn has_dynamic_shadows(&self) -> bool {
        self.commands.iter().any(|c| {
            matches!(c,Command::Legacy(_,range,mask,false)
            if !range.is_empty() && mask & crate::render_visibility::SHADOW != 0)
        })
    }
    pub fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
        shadow_layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        shadow_work_culling: bool,
    ) -> Self {
        let attrs = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32x3,4=>Uint32,5=>Float32x3];
        let compact_attrs =
            wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,3=>Float32x3,5=>Float32x3];
        let anatomy_attrs = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,3=>Float32x3,5=>Float32x3,12=>Float32x4,13=>Float32x4,14=>Float32x4,15=>Float32x4,2=>Float32x4,4=>Float32x4];
        let planet_attrs = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,3=>Float32x3,5=>Float32x3,12=>Float32x3];
        let transforms = wgpu::vertex_attr_array![6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4,10=>Float32x3,11=>Uint32];
        let pipeline = |cheap: bool,
                        shadow: bool,
                        compact: bool,
                        minimal_mode: u8,
                        transparent: bool,
                        reverse: bool,
                        planet: bool| {
            let anatomy = matches!(minimal_mode, 3 | 5);
            let fixed = matches!(minimal_mode, 4 | 5);
            let minimal = matches!(minimal_mode, 1 | 2 | 6);
            let opaque_targets = [Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let transparent_targets = crate::render_transparency::targets();
            crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some(if shadow {
                    "shared static shadow"
                } else if cheap {
                    "shared atmospheric geometry"
                } else {
                    "shared static geometry"
                }),
                layout: Some(if shadow { shadow_layout } else { layout }),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(if planet {
                        if compact {
                            "vs_shared_planet_compact"
                        } else {
                            "vs_shared_planet"
                        }
                    } else if shadow {
                        if minimal {
                            "vs_shared_shadow_minimal"
                        } else if compact {
                            "vs_shared_shadow_compact"
                        } else {
                            "vs_shared_shadow"
                        }
                    } else if cheap {
                        "vs_shared_distant"
                    } else if minimal_mode == 2 {
                        "vs_shared_position_coordinates"
                    } else if minimal {
                        "vs_shared_minimal"
                    } else if anatomy {
                        "vs_shared_anatomy"
                    } else if compact {
                        "vs_shared_compact"
                    } else {
                        "vs_shared"
                    }),
                    compilation_options: Default::default(),
                    buffers: &[
                        wgpu::VertexBufferLayout {
                            array_stride: if planet {
                                if compact { 48 } else { 60 }
                            } else if cheap {
                                12
                            } else if minimal {
                                24
                            } else if anatomy {
                                144
                            } else if compact {
                                48
                            } else {
                                64
                            },
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: if planet {
                                if compact {
                                    &planet_attrs[..4]
                                } else {
                                    &planet_attrs
                                }
                            } else if cheap {
                                &attrs[..1]
                            } else if minimal {
                                &attrs[..2]
                            } else if anatomy {
                                &anatomy_attrs
                            } else if compact {
                                &compact_attrs
                            } else {
                                &attrs
                            },
                        },
                        wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<Instance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &transforms,
                        },
                    ],
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(if shadow {
                        "fs_shadow"
                    } else if transparent {
                        "fs_transparent"
                    } else if cheap {
                        "fs_distant"
                    } else if matches!(minimal_mode, 3..=6) {
                        "fs_opaque"
                    } else {
                        "fs_main"
                    }),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[
                            ("fixed_recipe", if fixed { 1. } else { 0. }),
                            (
                                "anatomical_material",
                                if fixed && !anatomy { 0. } else { 1. },
                            ),
                            ("prepared_anatomy", if anatomy && !shadow { 1. } else { 0. }),
                            (
                                "uniform_material",
                                if matches!(minimal_mode, 1 | 6) {
                                    1.
                                } else {
                                    0.
                                },
                            ),
                            (
                                "cull_zero_light_shadow",
                                if shadow_work_culling { 1. } else { 0. },
                            ),
                        ],
                        ..Default::default()
                    },
                    targets: if shadow {
                        &[]
                    } else if transparent {
                        &transparent_targets
                    } else {
                        &opaque_targets
                    },
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: !transparent,
                    depth_compare: if reverse {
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
            })
        };
        let coverage_pipelines =
            [(64, false), (48, false), (24, true), (144, false)].map(|(stride, position)| {
                let attributes = if position {
                    vec![attrs[0], attrs[1]]
                } else if stride == 48 || stride == 144 {
                    vec![compact_attrs[0], compact_attrs[1], compact_attrs[2]]
                } else {
                    vec![attrs[0], attrs[1], attrs[3]]
                };
                crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                    label: Some("coverage-exact depth seed"),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some(if position {
                            "vs_shared_position_depth"
                        } else {
                            "vs_shared_coverage_depth"
                        }),
                        compilation_options: Default::default(),
                        buffers: &[
                            wgpu::VertexBufferLayout {
                                array_stride: stride,
                                step_mode: wgpu::VertexStepMode::Vertex,
                                attributes: &attributes,
                            },
                            wgpu::VertexBufferLayout {
                                array_stride: 80,
                                step_mode: wgpu::VertexStepMode::Instance,
                                attributes: &transforms,
                            },
                        ],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fs_coverage_depth"),
                        compilation_options: Default::default(),
                        targets: &[],
                    }),
                    primitive: Default::default(),
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: true,
                        depth_compare: wgpu::CompareFunction::Greater,
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    multiview: None,
                    cache: None,
                })
            });
        let occluder_pipelines = [
            (64, true),
            (48, true),
            (12, true),
            (64, false),
            (24, false),
            (24, true),
        ]
        .map(|(stride, shared)| {
            crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some("current reverse-Z occluder"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(if stride == 12 {
                        "vs_distant_occlusion"
                    } else if shared {
                        "vs_shared_occlusion"
                    } else {
                        "vs_occlusion"
                    }),
                    compilation_options: Default::default(),
                    buffers: &[
                        wgpu::VertexBufferLayout {
                            array_stride: stride,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &attrs[..if shared && stride != 12 { 2 } else { 1 }],
                        },
                        wgpu::VertexBufferLayout {
                            array_stride: 80,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &transforms,
                        },
                    ][..if shared { 2 } else { 1 }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_occlusion"),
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
                    depth_compare: wgpu::CompareFunction::Greater,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        });
        let full = pipeline(false, false, false, 0, false, false, false);
        let shadow = pipeline(false, true, false, 0, false, false, false);
        let microgeometry =
            crate::render_microgeometry::Gpu::from_env(device, &full, &shadow, format);
        Self {
            shadow_revision: 0,
            microgeometry,
            occluder_pipelines,
            occlusion: crate::render_occlusion::Gpu::new(device),
            regions: crate::render_regions::Gpu::new(device),
            coverage_pipelines,
            regional_occluders: vec![],
            occluders: Vec::new(),
            legacy_occluders: Vec::new(),
            occlusion_bounds: Vec::new(),
            occlusion_jobs: Vec::new(),
            empty_occlusion_input: None,
            source_ids: Vec::new(),
            transparent: [
                pipeline(false, false, false, 0, true, false, false),
                pipeline(false, false, true, 0, true, false, false),
                pipeline(false, false, true, 1, true, false, false),
            ],
            full,
            full_reverse: [
                pipeline(false, false, false, 0, false, true, false),
                pipeline(false, false, true, 0, false, true, false),
                pipeline(false, false, true, 1, false, true, false),
            ],
            inspection_reverse: Some({
                [
                    pipeline(false, false, true, 3, false, true, false),
                    pipeline(false, false, true, 5, false, true, false),
                    pipeline(false, false, false, 4, false, true, false),
                    pipeline(false, false, true, 4, false, true, false),
                    pipeline(false, false, true, 6, false, true, false),
                ]
            }),
            planet: pipeline(false, false, false, 0, false, true, true),
            planet_compact: pipeline(false, false, true, 0, false, true, true),
            reverse_z: false,
            full_compact: pipeline(false, false, true, 0, false, false, false),
            full_anatomy: pipeline(false, false, true, 3, false, false, false),
            full_anatomy_fixed: pipeline(false, false, true, 5, false, false, false),
            full_fixed: pipeline(false, false, false, 4, false, false, false),
            full_compact_fixed: pipeline(false, false, true, 4, false, false, false),
            shadow_anatomy: pipeline(false, true, true, 3, false, false, false),
            full_minimal: pipeline(false, false, true, 1, false, false, false),
            full_minimal_opaque: pipeline(false, false, true, 6, false, false, false),
            full_position_coordinates: pipeline(false, false, true, 2, false, false, false),
            cheap: pipeline(true, false, false, 0, false, false, false),
            shadow,
            shadow_compact: pipeline(false, true, true, 0, false, false, false),
            shadow_minimal: pipeline(false, true, true, 1, false, false, false),
            geometry: BTreeMap::new(),
            generation: None,
            representations: Vec::new(),
            packs: None,
            lods: None,
            batches: Vec::new(),
            shadow_batches: Vec::new(),
            commands: Vec::new(),
            hair_quads: Vec::new(),
            order: Vec::new(),
            instances: Vec::new(),
            scratch: Vec::new(),
            instance_pages: Vec::new(),
            per_page: (device.limits().max_buffer_size as usize / std::mem::size_of::<Instance>())
                .min(u32::MAX as usize),
            indexing: true,
            compact_vertices: true,
            minimal_vertices: true,
            reconstruct_coordinates: false,
            reconstruct_indexing: false,
            prepare_anatomy: !std::env::var("IGNIS_PREPARED_ANATOMY").is_ok_and(|v| v == "0"),
            adaptive_occluders: true,
            cull: crate::render_cull::Cull::new(device),
            stable_key: None,
            stable_plan: vec![],
            stats: Stats::default(),
        }
    }
    pub fn set_fine_occlusion(&mut self, enabled: bool) {
        self.occlusion.fine_enabled = enabled;
    }
    pub fn set_adaptive_occluders(&mut self, enabled: bool) {
        self.adaptive_occluders = enabled;
    }
    pub fn set_minimal_vertices(&mut self, enabled: bool) {
        if self.minimal_vertices != enabled {
            self.geometry.clear();
            self.minimal_vertices = enabled;
        }
    }
    pub fn set_reconstructed_coordinates(&mut self, enabled: bool, indexed: bool) {
        if self.reconstruct_coordinates != enabled || self.reconstruct_indexing != indexed {
            self.geometry.clear();
            self.reconstruct_coordinates = enabled;
            self.reconstruct_indexing = indexed;
        }
    }
    pub fn set_indexing(&mut self, enabled: bool) {
        if self.indexing != enabled {
            self.geometry.clear();
            self.indexing = enabled;
        }
    }
    pub fn set_compact_vertices(&mut self, enabled: bool) {
        if self.compact_vertices != enabled {
            self.geometry.clear();
            self.compact_vertices = enabled;
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &RenderFrame,
        selected: &Selection,
        visibility: &crate::render_visibility::Visibility,
        width: u32,
        height: u32,
    ) -> Result<()> {
        self.reverse_z = frame.clip.is_some_and(|c| c.reverse_z);
        let live_domains: BTreeSet<_> = frame
            .meshes
            .source
            .assets
            .iter()
            .filter_map(|a| a.material.procedural.as_ref()?.recipe.anatomy.as_ref())
            .map(|d| Arc::as_ptr(d) as usize)
            .collect();
        self.geometry
            .retain(|k, _| k.anatomy == 0 || live_domains.contains(&k.anatomy));
        let lod_changed = self
            .lods
            .as_ref()
            .is_none_or(|d| !std::sync::Arc::ptr_eq(d, &frame.mesh_lods));
        let pack_changed = lod_changed
            || self
                .packs
                .as_ref()
                .is_none_or(|p| !std::sync::Arc::ptr_eq(p, &frame.distant_meshes));
        if self.generation != Some(frame.meshes.geometry_generation) || pack_changed {
            let mut live = BTreeSet::new();
            self.representations.clear();
            for (slot, asset) in frame.meshes.source.assets.iter().enumerate() {
                let source = Arc::as_ptr(&asset.geometry) as usize;
                let smooth = asset.shading == crate::meshes::Shading::Smooth;
                let normals = frame.meshes.normal_overrides.get(slot).cloned().flatten();
                let planet = frame.meshes.planet_coordinates.get(slot).cloned().flatten();
                if let Some(p) = &planet {
                    live.insert((
                        source,
                        smooth,
                        normals.as_ref().map_or(0, |n| Arc::as_ptr(n) as usize),
                        Arc::as_ptr(p) as usize,
                        0,
                    ));
                }
                let normal = normals.as_ref().map_or(0, |n| Arc::as_ptr(n) as usize);
                live.insert((source, smooth, normal, 0, 0));
                live.insert((source, smooth, normal, 0, slot + 1));
                let atmosphere = frame
                    .distant_meshes
                    .iter()
                    .find(|p| p.asset == asset.id && p.matches(asset))
                    .map(|p| p.data.clone());
                let lod = frame
                    .mesh_lods
                    .packs
                    .iter()
                    .find(|p| p.matches(asset))
                    .cloned();
                if let Some(p) = &atmosphere {
                    live.insert((source, smooth, normal, Arc::as_ptr(p) as usize, 0));
                    live.insert((source, smooth, normal, Arc::as_ptr(p) as usize, slot + 1));
                }
                if let Some(p) = &lod {
                    live.insert((source, smooth, normal, Arc::as_ptr(p) as usize, 0));
                    live.insert((source, smooth, normal, Arc::as_ptr(p) as usize, slot + 1));
                }
                self.representations.push(Representations {
                    position_coordinates: asset.geometry.material_coordinates.is_none()
                        && asset.rig.is_none()
                        && asset.clips.is_empty()
                        && asset
                            .geometry
                            .positions
                            .iter()
                            .flatten()
                            .all(|v| v.to_bits() != 0x80000000),
                    planet,
                    atmosphere,
                    lod,
                    normals,
                });
            }
            // Catalog/list changes retire only obsolete sources/representations.
            // Device resources referenced by submitted work retain wgpu ownership.
            self.geometry.retain(|key, _| {
                live.contains(&(
                    key.source,
                    key.smooth,
                    key.normal,
                    key.representation,
                    key.full_material_slot,
                ))
            });
            self.packs = Some(frame.distant_meshes.clone());
            self.lods = Some(frame.mesh_lods.clone());
            self.generation = Some(frame.meshes.geometry_generation);
        }
        // With no camera-dependent policy in play, every draw is listed and the
        // GPU culls each frame; the list is rebuilt only when its sources change.
        let stable = self.cull.enabled
            && visibility.stats.enabled
            && !self.reverse_z
            && self.microgeometry.is_none()
            && !self.regions.enabled
            && frame.meshes.horizon_distance.is_none()
            && frame.planet_air.is_none()
            && !frame.meshes.canonical_planet
            && frame.meshes.draws.len() <= self.per_page;
        let shadow_view = crate::render::shadow_view_projection(&frame.light);
        let stable_key = stable.then(|| StableKey {
            generation: frame.meshes.generation,
            geometry_generation: frame.meshes.geometry_generation,
            lods: std::sync::Arc::as_ptr(&frame.mesh_lods) as usize,
            packs: std::sync::Arc::as_ptr(&frame.distant_meshes) as *const u8 as usize,
            selected: selected.active,
            tail: selected.tail.clone(),
            shadow: shadow_view.is_some(),
            draws: frame.meshes.draws.len(),
        });
        let plan_same = self.stable_plan.len() == selected.plan.len()
            && self
                .stable_plan
                .iter()
                .zip(&selected.plan)
                .all(|(a, c)| a.0 == c.level && a.1 == c.color && a.2 == c.geometric);
        if stable && self.cull.active() && stable_key == self.stable_key && plan_same {
            let vp = crate::picking::view_projection_clip(&frame.camera, width, height, frame.clip);
            self.cull.update(queue, vp, shadow_view);
            return Ok(());
        }
        let full_mask = |n: usize| {
            let casts = frame
                .meshes
                .materials
                .get(frame.meshes.draws[n].material as usize)
                .is_none_or(|m| m.shadows.cast);
            crate::render_visibility::CAMERA
                | if shadow_view.is_some() && casts {
                    crate::render_visibility::SHADOW
                } else {
                    0
                }
        };
        let mask_of = |n: usize| {
            if stable {
                full_mask(n)
            } else {
                visibility.masks[n]
            }
        };
        let tail_mask = if stable {
            crate::render_visibility::CAMERA
                | if shadow_view.is_some() {
                    crate::render_visibility::SHADOW
                } else {
                    0
                }
        } else {
            visibility.tail
        };
        let geometry_uploads = self.stats.geometry_uploads;
        let instance_uploads = self.stats.instance_uploads;
        self.stats = Stats {
            geometry_uploads,
            instance_uploads,
            ..Default::default()
        };
        if let Some(micro) = &mut self.microgeometry {
            micro.begin(frame, width, height);
        }
        let mut instances = std::mem::take(&mut self.scratch);
        instances.clear();
        self.source_ids.clear();
        let mut batches = std::mem::take(&mut self.batches);
        batches.clear();
        self.commands.clear();
        self.hair_quads.clear();
        let mut end = 0;
        let mut used = BTreeSet::new();
        self.order.clear();
        let key_for = |n: usize| {
            let draw = &frame.meshes.draws[n];
            let c = selected.plan.get(n);
            (
                draw.asset,
                c.and_then(|c| {
                    if c.color.is_some() {
                        c.level
                    } else {
                        c.geometric
                    }
                }),
                c.is_some_and(|c| c.color.is_some()),
                mask_of(n),
            )
        };
        let coordinates_compatible =
            self.reconstruct_coordinates && frame.meshes.reconstructed_coordinates_compatible();
        if stable {
            // The retained list is drawn from every view: group each run of
            // shared draws by key so that it becomes few, large batches.
            // Legacy draws stay barriers; only coplanar coincident surfaces
            // of different assets could resolve a depth tie differently.
            let mut run_start = 0;
            for (n, draw) in frame.meshes.draws.iter().enumerate() {
                if !draw.shared {
                    self.order[run_start..].sort_by_key(|&m| key_for(m));
                    self.order.push(n);
                    run_start = self.order.len();
                } else {
                    self.order.push(n);
                }
            }
            self.order[run_start..].sort_by_key(|&m| key_for(m));
        }
        for (n, draw) in frame.meshes.draws.iter().enumerate() {
            if stable {
                break;
            }
            if draw.shared && mask_of(n) == 0 {
                continue;
            }
            // Only commute disjoint shared draws, across at most32 neighbours.
            // Legacy draws are barriers; stable order retains all depth ties.
            let mut at = self.order.len();
            if visibility.stats.enabled && draw.shared && mask_of(n) != 0 {
                for p in (self.order.len().saturating_sub(32)..self.order.len()).rev() {
                    let previous = self.order[p];
                    if !frame.meshes.draws[previous].shared {
                        break;
                    }
                    if key_for(previous) == key_for(n) {
                        at = p + 1;
                        break;
                    }
                    if !(if stable {
                        visibility.world_disjoint(frame, n, previous)
                    } else {
                        visibility.independent(n, previous)
                    }) {
                        break;
                    }
                }
            }
            self.stats.reordered_instances += usize::from(at < self.order.len());
            self.order.insert(at, n);
        }
        for &n in &self.order {
            let draw = &frame.meshes.draws[n];
            let transparent = frame.meshes.source.assets[draw.asset]
                .material
                .transparent();
            let mask = mask_of(n)
                & if transparent {
                    crate::render_visibility::CAMERA
                } else {
                    u8::MAX
                };
            if mask != 0
                && !transparent
                && selected
                    .plan
                    .get(n)
                    .is_none_or(|c| c.color.is_none() && c.geometric.is_none())
                && let Some(micro) = &mut self.microgeometry
                && let Some(index) = micro.push(frame, draw, mask)
            {
                if !draw.shared {
                    end = draw.range.end;
                }
                self.commands.push(Command::Micro(index));
                continue;
            }
            if !draw.shared {
                end = draw.range.end;
                let (cheap, range) = if selected.active {
                    selected.draw_ranges[n].clone()
                } else {
                    (false, draw.range.start as u32..draw.range.end as u32)
                };
                legacy(&mut self.commands, cheap, range, mask, transparent);
                continue;
            }
            if mask == 0 {
                continue;
            }
            let choice = selected.plan.get(n);
            let color = choice.and_then(|c| c.color);
            let level = choice.and_then(|c| {
                if c.color.is_some() {
                    c.level
                } else {
                    c.geometric
                }
            });
            // A material-only edit can leave all vertex bytes unchanged.
            // Re-evaluate this policy independently of geometry invalidation.
            let material = &frame.meshes.source.assets[draw.asset].material;
            // Planet tuples use the global high/low coordinate pipeline and have
            // a separate exact raster oracle. Keep the legacy unique-surface
            // corner policy: that pipeline exposed indexed interpolation drift.
            let planet = frame
                .meshes
                .planet_coordinates
                .get(draw.asset)
                .and_then(|p| p.as_ref());
            let planet_compact =
                planet.is_some() && self.compact_vertices && material.detail.is_none()
                && frame.meshes.source.assets[draw.asset].adaptation().is_none();
            let asset = &frame.meshes.source.assets[draw.asset];
            let representations = &self.representations[draw.asset];
            let opaque_no_discard = material
                .surface
                .as_ref()
                .is_none_or(|s| s.mode == crate::materials::BlendMode::Opaque)
                // The horizon discard only matters for an object that reaches it.
                && frame.meshes.horizon_distance.is_none_or(|d| {
                    d <= 0. || visibility.within(frame, n, glam::Vec3::from(frame.camera.position), d)
                });
            let anatomy = material
                .procedural
                .as_ref()
                .and_then(|p| p.recipe.anatomy.as_ref())
                .filter(|d| {
                    self.prepare_anatomy
                        && !frame.meshes.dynamic_material_assets.contains(&asset.id)
                        && self.compact_vertices
                        && (!self.reverse_z || self.inspection_reverse.is_some())
                        && planet.is_none()
                        && color.is_none()
                        && level.is_none()
                        && !transparent
                        && opaque_no_discard
                        && material
                            .surface
                            .as_ref()
                            .is_none_or(|s| s.mode == crate::materials::BlendMode::Opaque)
                        && !d.diagnostic
                        && d.moss.as_ref().is_none_or(|m| m.coverage == 0.)
                });
            // Explicit experimental path: the static source uses position as its
            // procedural domain. Keep the full material shader, reconstruct only
            // redundant vertex attributes. No planet, coverage or projected detail.
            let position_coordinates = self.reconstruct_coordinates
                && self.compact_vertices
                && self.minimal_vertices
                && !self.reverse_z
                && frame.planet_air.is_none()
                && planet.is_none()
                && level.is_none()
                && color.is_none()
                && draw.repeated
                && representations.position_coordinates
                && material.detail.is_none()
                && !material.has_coverage()
                && material.surface.is_none()
                && material.procedural.is_none()
                && coordinates_compatible
                && material.transmission == 0.;
            let indexed = self.indexing
                && (anatomy.is_some()
                    || (position_coordinates && self.reconstruct_indexing)
                    || (planet.is_some() && material.detail.is_none() && !material.has_coverage())
                    || color.is_some()
                    || (material.pattern.is_none()
                        && material.secondary_pattern.is_none()
                        && material.detail.is_none()
                        && !material.has_coverage()));

            let minimal_material = self.minimal_vertices
                // The resident river bed carries a material blend and fixed
                // chart coordinates even without an authored texture.
                && !frame.meshes.shared_vertices.get(draw.range.start)
                    .is_some_and(|v| v.material_projection_weights[0] <= -4.)
                // Finite planet optics also consumes the canonical radial domain,
                // even when the authored material has no procedural channels.
                && !frame.planet_air.is_some_and(|p| draw.asset < p.terrain_materials as usize)
                && (position_coordinates || (material.pattern.is_none()
                && material.secondary_pattern.is_none()))
                && material.detail.is_none()
                && !material.has_coverage();
            let representation = if let Some(p) = planet {
                Arc::as_ptr(p) as usize
            } else if level.is_none() {
                0
            } else if color.is_some() {
                representations
                    .atmosphere
                    .as_ref()
                    .map_or(0, |p| Arc::as_ptr(p) as usize)
            } else {
                representations
                    .lod
                    .as_ref()
                    .map_or(0, |p| Arc::as_ptr(p) as usize)
            };
            // Shared static streams are white and use the owning asset's material.
            // Compact/minimal layouts remap material via Instance; full64 embeds it.
            let key = Key {
                mesh_projection: asset.projects_mesh(),
                adaptive: asset.adaptation(),
                source: Arc::as_ptr(&asset.geometry) as usize,
                anatomy: anatomy.map_or(0, |d| Arc::as_ptr(d) as usize),
                smooth: asset.shading == crate::meshes::Shading::Smooth,
                normal: representations
                    .normals
                    .as_ref()
                    .map_or(0, |n| Arc::as_ptr(n) as usize),
                representation,
                level,
                cheap: color.is_some(),
                full_material_slot: if planet.is_none() && color.is_none() && !self.compact_vertices
                {
                    draw.asset + 1
                } else {
                    0
                },
                layout: if planet.is_some() {
                    if planet_compact { 5 } else { 4 }
                } else if color.is_some() {
                    0
                } else if anatomy.is_some() {
                    7
                } else if !self.compact_vertices {
                    3
                } else if position_coordinates {
                    6
                } else if minimal_material {
                    1
                } else {
                    2
                },
                indexed,
            };
            if self.geometry.get(&key).is_some_and(|g| {
                g.indexing_allowed != indexed || g.minimal != (minimal_material && g.compact)
            }) {
                self.geometry.remove(&key);
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = self.geometry.entry(key.clone()) {
                let corner_count = asset.geometry.triangles.len() * 3;
                let direct_planet = planet.is_some()
                    && asset.geometry.positions.len() * 48 + asset.geometry.triangles.len() * 6
                        < corner_count * 48
                    && planet_compact
                    && indexed
                    && representations.normals.is_some()
                    && asset.geometry.positions.len() * 48
                        <= device.limits().max_buffer_size as usize
                    && (corner_count
                        * if asset.geometry.positions.len() <= 65536 {
                            2
                        } else {
                            4
                        })
                    .next_multiple_of(4)
                        <= device.limits().max_buffer_size as usize;
                let canonical_vertices;
                let lod_vertices: Vec<crate::render::Vertex>;
                let mut compiled_indices = None;
                let source_vertices = if frame.meshes.canonical_planet && planet.is_some() {
                    if direct_planet {
                        &[][..]
                    } else {
                        canonical_vertices = frame.meshes.expanded_planet_asset(draw.asset);
                        canonical_vertices.as_slice()
                    }
                } else if let Some(level) = level.filter(|_| color.is_none()) {
                    let asset = &frame.meshes.source.assets[draw.asset];
                    let pack = frame
                        .mesh_lods
                        .packs
                        .iter()
                        .find(|p| p.matches(asset))
                        .expect("selected matching LOD");
                    let l = &pack.levels[level];
                    if indexed
                        && l.corners.len() * 64 <= device.limits().max_buffer_size as usize
                        && (l.triangles.len() * 6).next_multiple_of(4)
                            <= device.limits().max_buffer_size as usize
                    {
                        compiled_indices = Some(l.triangles.as_slice());
                        lod_vertices = l
                            .corners
                            .iter()
                            .map(|&c| frame.meshes.shared_vertices[draw.range.start + c as usize])
                            .collect();
                    } else {
                        // Hardware-sized fallback follows the existing paginated path.
                        lod_vertices = l
                            .triangles
                            .iter()
                            .flatten()
                            .map(|&i| {
                                frame.meshes.shared_vertices
                                    [draw.range.start + l.corners[i as usize] as usize]
                            })
                            .collect();
                    }
                    lod_vertices.as_slice()
                } else {
                    &frame.meshes.shared_vertices[draw.range.clone()]
                };
                let cheap_positions: Vec<[f32; 3]>;
                let compact = planet.is_none()
                    && color.is_none()
                    && self.compact_vertices
                    && source_vertices
                        .iter()
                        .all(|v| v.color == [1.; 3] && v.material as usize == draw.asset + 1);
                let minimal = compact && minimal_material;
                let planet_data: Vec<PlanetVertex>;
                let planet_compact_data: Vec<PlanetCompactVertex>;
                let minimal_data: Vec<MinimalVertex>;
                let compact_data: Vec<CompactVertex>;
                let prepared_data: Vec<crate::render::anatomy::Prepared>;
                let bytes = if let Some(p) = planet {
                    anyhow::ensure!(
                        direct_planet
                            || source_vertices.len() == asset.geometry.triangles.len() * 3,
                        "Planet payload requires the full canonical triangle stream"
                    );
                    if direct_planet {
                        let normals = representations.normals.as_ref().unwrap();
                        let rest = asset.material_positions();
                        planet_compact_data = p
                            .iter()
                            .enumerate()
                            .map(|(i, c)| PlanetCompactVertex {
                                high: c.high,
                                low: c.low,
                                normal: normals[i],
                                rest: rest[i],
                            })
                            .collect();
                        bytemuck::cast_slice(&planet_compact_data)
                    } else if planet_compact {
                        planet_compact_data = source_vertices
                            .iter()
                            .zip(asset.geometry.triangles.iter().flatten())
                            .map(|(v, &i)| {
                                let c = p[i as usize];
                                PlanetCompactVertex {
                                    high: c.high,
                                    normal: v.normal,
                                    low: c.low,
                                    rest: v.rest_position,
                                }
                            })
                            .collect();
                        bytemuck::cast_slice(&planet_compact_data)
                    } else {
                        planet_data = source_vertices
                            .iter()
                            .zip(asset.geometry.triangles.iter().flatten())
                            .map(|(v, &i)| {
                                let c = p[i as usize];
                                PlanetVertex {
                                    high: c.high,
                                    normal: v.normal,
                                    low: c.low,
                                    rest: v.rest_position,
                                    weights: v.material_projection_weights,
                                }
                            })
                            .collect();
                        bytemuck::cast_slice(&planet_data)
                    }
                } else if color.is_some() {
                    if let Some(level) = level {
                        let level = selected.level(draw.asset, level);
                        cheap_positions = level
                            .triangles
                            .iter()
                            .flatten()
                            .map(|&i| level.positions[i as usize])
                            .collect();
                    } else {
                        cheap_positions = frame.meshes.shared_vertices[draw.range.clone()]
                            .iter()
                            .map(|v| v.position)
                            .collect();
                    }
                    bytemuck::cast_slice(&cheap_positions)
                } else if let Some(domain) = anatomy {
                    prepared_data = crate::render::anatomy::prepare(source_vertices, domain);
                    bytemuck::cast_slice(&prepared_data)
                } else if minimal {
                    minimal_data = source_vertices
                        .iter()
                        .map(|v| MinimalVertex {
                            position: v.position,
                            normal: v.normal,
                        })
                        .collect();
                    bytemuck::cast_slice(&minimal_data)
                } else if compact {
                    compact_data = source_vertices
                        .iter()
                        .map(|v| CompactVertex {
                            position: v.position,
                            normal: v.normal,
                            rest: v.rest_position,
                            weights: v.material_projection_weights,
                        })
                        .collect();
                    bytemuck::cast_slice(&compact_data)
                } else {
                    bytemuck::cast_slice(source_vertices)
                };
                let stride = if planet.is_some() {
                    if planet_compact { 48 } else { 60 }
                } else if color.is_some() {
                    12
                } else if anatomy.is_some() {
                    144
                } else if minimal {
                    24
                } else if compact {
                    48
                } else {
                    64
                };
                anyhow::ensure!(
                    device.limits().max_buffer_size as usize >= stride * 3,
                    "GPU cannot allocate one triangle"
                );
                // Detailed procedural surfaces showed a first/repeated-draw
                // discrepancy on Metal with indexing. Retain their stream until
                // interpolation/derivative stability is demonstrated; atmospheric
                // substitution no longer evaluates that material.
                let pages = if direct_planet {
                    vec![crate::render_geometry::source_indexed(
                        device,
                        bytes,
                        &asset.geometry.triangles,
                        asset.geometry.positions.len(),
                    )]
                } else if planet.is_some() {
                    if planet_compact {
                        crate::render_geometry::upload::<12>(device, bytes, indexed)
                    } else {
                        crate::render_geometry::upload::<15>(device, bytes, indexed)
                    }
                } else if anatomy.is_some() {
                    crate::render_geometry::upload::<36>(device, bytes, indexed)
                } else if let Some(indices) = compiled_indices {
                    vec![crate::render_geometry::compiled(
                        device,
                        bytes,
                        indices,
                        source_vertices.len(),
                    )]
                } else if color.is_some() {
                    crate::render_geometry::upload::<3>(device, bytes, indexed)
                } else if minimal {
                    crate::render_geometry::upload::<6>(device, bytes, indexed)
                } else if compact {
                    crate::render_geometry::upload::<12>(device, bytes, indexed)
                } else {
                    crate::render_geometry::upload::<16>(device, bytes, indexed)
                };
                let allocated_bytes = pages.iter().map(|p| p.bytes()).sum();
                let index_bytes = pages
                    .iter()
                    .filter_map(|p| p.indices.as_ref())
                    .map(|b| b.buffer.size() as usize)
                    .sum();
                entry.insert(Geometry {
                    _planet: representations.planet.clone(),
                    planet: planet.is_some(),
                    planet_compact,
                    _source: asset.geometry.clone(),
                    _anatomy: anatomy.cloned(),
                    _normals: representations.normals.clone(),
                    _atmosphere: if key.cheap && key.level.is_some() {
                        representations.atmosphere.clone()
                    } else {
                        None
                    },
                    _lod: if !key.cheap && key.level.is_some() {
                        representations.lod.clone()
                    } else {
                        None
                    },
                    pages,
                    bytes: allocated_bytes,
                    index_bytes,
                    triangles: if direct_planet {
                        asset.geometry.triangles.len()
                    } else {
                        compiled_indices.map_or(bytes.len() / stride / 3, |i| i.len())
                    },
                    regions: None,
                    region_pack: None,
                    region_prepared: false,
                    compact,
                    minimal,
                    position_coordinates: position_coordinates && minimal,
                    indexing_allowed: indexed,
                });
                self.stats.geometry_uploads += 1;
            }
            let geometry = self.geometry.get_mut(&key).unwrap();
            if self.regions.enabled
                && frame.meshes.static_visibility_draw(n)
                && !geometry.planet
                && geometry.triangles >= 16384
                && !key.cheap
                && key.level.is_none()
                && (!geometry.region_prepared
                    || !match (&geometry.region_pack, &frame.mesh_lods.generic) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    })
            {
                geometry.regions = frame.mesh_lods.generic.as_ref().and_then(|p| {
                    p.regions
                        .iter()
                        .find(|r| r.asset == asset.id && r.matches(asset))
                        .and_then(|r| {
                            crate::render_regions::Compiled::new(
                                device,
                                r,
                                asset,
                                geometry.pages[0].indices.is_some(),
                            )
                        })
                });
                if geometry.regions.is_none() {
                    geometry.regions =
                        crate::horizon_lod::RegionSource::compile(asset).and_then(|r| {
                            crate::render_regions::Compiled::new(
                                device,
                                &r,
                                asset,
                                geometry.pages[0].indices.is_some(),
                            )
                        });
                }
                geometry.region_prepared = true;
                geometry.region_pack = frame.mesh_lods.generic.clone();
            }
            if geometry.minimal {
                self.stats.minimal_instances += 1;
                self.stats.minimal_triangles += geometry.triangles;
            }
            if key.anatomy != 0 {
                self.stats.prepared_anatomy_triangles += geometry.triangles;
            }
            if mask & crate::render_visibility::CAMERA != 0 {
                let bucket = &mut self.stats.camera_footprint[visibility.size_bucket(n)];
                bucket.instances += 1;
                bucket.source_triangles += draw.range.len() / 3;
                bucket.drawn_triangles += geometry.triangles;
            }
            self.stats.selected_vertices +=
                geometry.pages.iter().map(|p| p.vertex_count).sum::<usize>();
            self.stats.selected_indices += geometry
                .pages
                .iter()
                .filter(|p| p.indices.is_some())
                .map(|p| p.count as usize)
                .sum::<usize>();
            if color.is_some() {
                self.stats.cheap_triangles += geometry.triangles;
            } else {
                self.stats.detailed_triangles += geometry.triangles;
            }
            if batches.last().is_none_or(|l: &Batch| l.key != key) {
                used.insert(key.clone());
            }
            let start = instances.len();
            self.source_ids.push(n);
            instances.push(Instance {
                world: draw.world.to_cols_array_2d(),
                color: color.unwrap_or(draw.color),
                material: draw.material,
            });
            if let Some(last) = batches.last_mut()
                && last.mask == mask
                && last.key == key
                && last.asset == draw.asset
                && last.opaque_no_discard == opaque_no_discard
                && matches!(self.commands.last(), Some(Command::Shared(_)))
            {
                last.instances.end += 1;
            } else {
                self.commands.push(Command::Shared(batches.len()));
                batches.push(Batch {
                    key,
                    asset: draw.asset,
                    mask,
                    transparent,
                    fixed_recipe: material.procedural.as_ref().is_some_and(|p| {
                        p.fixed.is_some() && (p.recipe.anatomy.is_none() || anatomy.is_some())
                    }) && material.pattern.is_none() && material.secondary_pattern.is_none()
                        && material.detail.is_none() && opaque_no_discard,
                    opaque_no_discard,
                    instances: start..start + 1,
                });
            }
        }
        let tail = if selected.active {
            selected.tail.clone()
        } else {
            end as u32..frame.meshes.vertices.len() as u32
        };
        if frame
            .meshes
            .materials
            .iter()
            .any(|m| m.transparent() || m.hair.is_some())
        {
            // Avatar tails may mix materials. Partition runs without changing vertex order.
            // Hair strands are drawn by the strand rasterizer from their quads;
            // here they only cast shadows. The root shell draws as a surface:
            // its core opaque, its feathered edge blended.
            let mut hair_tail: Vec<Range<u32>> = Vec::new();
            let mut strand_run = 0u32..0u32;
            for at in (tail.start..tail.end).step_by(3) {
                let vertices = if selected.active {
                    &selected.full
                } else {
                    &frame.meshes.vertices
                };
                let vertex = &vertices[at as usize];
                let material = vertex.material as usize;
                let transparent = frame.meshes.materials[material].transparent();
                if frame.meshes.materials[material].hair.is_some() {
                    if vertex.rest_position[0] >= 0. {
                        if strand_run.end != at {
                            strand_run = at..at;
                        }
                        if (at - strand_run.start) % 6 == 0
                            && tail_mask & crate::render_visibility::CAMERA != 0
                        {
                            self.hair_quads.push(at);
                        }
                        strand_run.end = at + 3;
                        legacy(
                            &mut self.commands,
                            false,
                            at..at + 3,
                            tail_mask & crate::render_visibility::SHADOW,
                            false,
                        );
                        continue;
                    }
                    match hair_tail.last_mut() {
                        Some(r) if r.end == at => r.end = at + 3,
                        _ => hair_tail.push(at..at + 3),
                    }
                }
                let mask = tail_mask
                    & if transparent {
                        crate::render_visibility::CAMERA
                    } else {
                        u8::MAX
                    };
                legacy(&mut self.commands, false, at..at + 3, mask, transparent);
            }
            for range in hair_tail {
                legacy(
                    &mut self.commands,
                    false,
                    range,
                    tail_mask & crate::render_visibility::CAMERA,
                    true,
                );
            }
        } else {
            legacy(&mut self.commands, false, tail, tail_mask, false);
        }
        if instances != self.instances
            || batches != self.shadow_batches
            || geometry_uploads != self.stats.geometry_uploads
        {
            self.shadow_revision = self.shadow_revision.wrapping_add(1);
            self.shadow_batches.clone_from(&batches);
        }
        if instances != self.instances {
            let page_count = instances.len().div_ceil(self.per_page);
            self.instance_pages.truncate(page_count);
            for (i, page) in instances.chunks(self.per_page).enumerate() {
                let bytes = bytemuck::cast_slice(page);
                if self
                    .instance_pages
                    .get(i)
                    .is_none_or(|b| b.size() < bytes.len() as u64)
                {
                    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("static instance page"),
                        size: bytes.len() as u64,
                        usage: wgpu::BufferUsages::VERTEX
                            | wgpu::BufferUsages::COPY_DST
                            | wgpu::BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    });
                    if i == self.instance_pages.len() {
                        self.instance_pages.push(buffer);
                    } else {
                        self.instance_pages[i] = buffer;
                    }
                }
                queue.write_buffer(&self.instance_pages[i], 0, bytes);
            }
            self.stats.instance_uploads += 1;
        }
        self.stats.instances = instances.len();
        self.stats.instance_bytes = instances.len() * std::mem::size_of::<Instance>();
        self.stats.allocated_instance_bytes =
            self.instance_pages.iter().map(wgpu::Buffer::size).sum();
        self.stats.selected_geometry_bytes = used.iter().map(|key| self.geometry[key].bytes).sum();
        self.stats.allocated_geometry_bytes = self.geometry.values().map(|g| g.bytes).sum();
        self.stats.selected_index_bytes =
            used.iter().map(|key| self.geometry[key].index_bytes).sum();
        self.stats.allocated_index_bytes = self.geometry.values().map(|g| g.index_bytes).sum();
        self.stats.regional_compiled_bytes = self
            .geometry
            .values()
            .filter_map(|g| g.regions.as_ref())
            .map(|r| r.bytes())
            .sum();
        for batch in &batches {
            let pages = self.geometry[&batch.key].pages.len();
            self.stats.draw_calls += if pages > 1 {
                // Device-sized geometry pages must retain instance-major order.
                batch.instances.len() * pages
            } else {
                ((batch.instances.end - 1) / self.per_page - batch.instances.start / self.per_page
                    + 1)
                    * pages
            };
        }
        self.scratch = std::mem::replace(&mut self.instances, instances);
        self.batches = batches;
        self.cull.deactivate();
        self.stable_key = None;
        if stable && self.instance_pages.len() == 1 {
            let jobs: Vec<_> = self
                .batches
                .iter()
                .map(|b| {
                    let pages = &self.geometry[&b.key].pages;
                    let template = (pages.len() == 1)
                        .then(|| visibility.local_bounds(self.source_ids[b.instances.start]))
                        .flatten()
                        .map(|(lo, hi)| crate::render_cull::Job {
                            start: 0,
                            count: 0,
                            vertices: pages[0].count,
                            indexed: u32::from(pages[0].indices.is_some()),
                            lo: [lo[0], lo[1], lo[2], 0.],
                            hi: [hi[0], hi[1], hi[2], 0.],
                        });
                    (b.instances.clone(), template)
                })
                .collect();
            if self.cull.build(
                device,
                queue,
                &self.instance_pages[0],
                self.instances.len(),
                jobs.into_iter(),
            ) {
                let vp =
                    crate::picking::view_projection_clip(&frame.camera, width, height, frame.clip);
                self.cull.update(queue, vp, shadow_view);
                self.stable_key = stable_key;
                self.stable_plan.clear();
                self.stable_plan.extend(
                    selected
                        .plan
                        .iter()
                        .map(|c| (c.level, c.color, c.geometric)),
                );
            }
        }
        self.stats.gpu_cull = self.cull.stats.clone();
        if let Some(micro) = &mut self.microgeometry {
            micro.finish(device, queue)?;
            self.stats.microgeometry = micro.stats.clone();
            self.stats.draw_calls += micro.stats.camera_draws;
            self.stats.detailed_triangles += micro.stats.camera_triangles;
            self.stats.selected_geometry_bytes +=
                (micro.stats.geometry_bytes + micro.stats.occurrence_bytes) as usize;
            self.stats.allocated_geometry_bytes +=
                (micro.stats.geometry_bytes + micro.stats.occurrence_bytes) as usize;
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_occlusion(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &RenderFrame,
        selected: &Selection,
        visibility: &crate::render_visibility::Visibility,
        width: u32,
        height: u32,
        enabled: bool,
        extra_work: usize,
    ) {
        self.occlusion.reset();
        self.regions.begin();
        self.regional_occluders.clear();
        self.occluders.clear();
        self.legacy_occluders.clear();
        self.occlusion_bounds.clear();
        self.occlusion_jobs.clear();
        if self.cull.active() {
            return;
        }
        // Spend at most1/64 of candidate instance geometry on depth seeds when
        // the fixed budget is too small. A large seed must cost <=1/256 of that
        // work. Both paths draw CURRENT opaque geometry exactly; only the
        // profitability policy changes, never coverage/depth or main geometry.
        let work = self
            .stats
            .detailed_triangles
            .saturating_add(self.stats.cheap_triangles)
            .saturating_add(extra_work);
        let adaptive = self.adaptive_occluders && work > 262_144 * 64;
        let budget = if adaptive {
            262_144.max(work / 64)
        } else {
            262_144
        };
        self.stats.occluder_work_budget_triangles = budget;
        self.stats.adaptive_occluder_budget = adaptive;
        let limits = device.limits();
        let maximum = limits.max_storage_buffer_binding_size as usize;
        if !enabled
            || work < 1_000_000
            || self.instance_pages.len() > 1
            || (self.instance_pages.is_empty() && extra_work == 0)
            || self
                .instance_pages
                .first()
                .is_some_and(|page| page.size() as usize > maximum)
            || self.instances.len().next_power_of_two().saturating_mul(80) > maximum
            || self.batches.len().next_power_of_two().saturating_mul(32) > maximum
            || self.batches.len() > limits.max_compute_workgroups_per_dimension as usize
            || self
                .batches
                .iter()
                .any(|b| self.geometry[&b.key].pages.len() != 1)
        {
            self.regions.finish();
            return;
        }
        self.occlusion_bounds.extend(
            self.source_ids
                .iter()
                .map(|&n| visibility.occlusion_bound(n)),
        );
        let mut triangles = 0;
        let area = (width as f32) * (height as f32);
        for (n, draw) in frame.meshes.draws.iter().enumerate() {
            if draw.shared
                || visibility.masks[n] & crate::render_visibility::CAMERA == 0
                || !frame.meshes.source.assets[draw.asset]
                    .material
                    .opaque_occluder()
            {
                continue;
            }
            let (cheap, range) = if selected.active {
                selected.draw_ranges[n].clone()
            } else {
                (false, draw.range.start as u32..draw.range.end as u32)
            };
            let count = range.len() / 3;
            let r = visibility.occlusion_bound(n).rect;
            let w = (r[2].min(width as f32) - r[0].max(0.)).max(0.);
            let h = (r[3].min(height as f32) - r[1].max(0.)).max(0.);
            if w * h >= area / 64.
                && w.max(h) >= 128.
                && (count <= ((w * h) as usize) / 2 || (adaptive && count <= work / 256))
                && triangles + count <= budget
                && self.legacy_occluders.len() < 128
            {
                self.legacy_occluders.push((cheap, range));
                triangles += count;
            }
        }
        for (b, batch) in self.batches.iter().enumerate() {
            let geometry = &self.geometry[&batch.key];
            self.occlusion_jobs.push(crate::render_occlusion::Job {
                start: batch.instances.start as u32,
                count: if batch.mask & crate::render_visibility::CAMERA != 0 {
                    batch.instances.len() as u32
                } else {
                    0
                },
                vertices: geometry.pages[0].count,
                indexed: u32::from(geometry.pages[0].indices.is_some()),
            });
            if (!batch.key.cheap && batch.key.level.is_some())
                || batch.mask & crate::render_visibility::CAMERA == 0
                || !frame.meshes.source.assets[batch.asset]
                    .material
                    .coverage_occluder()
            {
                continue;
            }
            for i in batch.instances.clone() {
                let bounds = &self.occlusion_bounds[i];
                let r = bounds.rect;
                let w = (r[2].min(width as f32) - r[0].max(0.)).max(0.);
                let h = (r[3].min(height as f32) - r[1].max(0.)).max(0.);
                // A work budget for occluders, never a bound on authored objects.
                if w * h >= area / 64.
                    && w.max(h) >= 128.
                    && (geometry.triangles <= ((w * h) as usize) / 2
                        || (adaptive && geometry.triangles <= work / 256))
                    && triangles + geometry.triangles <= budget
                    && self.occluders.len() + self.legacy_occluders.len() < 128
                {
                    self.occluders.push((b, i));
                    triangles += geometry.triangles;
                    self.occlusion_bounds[i].nearest = 1.; // Occluders always keep their main draw.
                }
            }
        }
        let vp = crate::picking::view_projection_clip(&frame.camera, width, height, frame.clip);
        if self.regions.enabled
            && !frame.meshes.canonical_planet
            && self.occluders.is_empty()
            && self.legacy_occluders.is_empty()
        {
            let mut candidates = Vec::new();
            for (b, batch) in self.batches.iter().enumerate() {
                let g = &self.geometry[&batch.key];
                let asset = &frame.meshes.source.assets[batch.asset];
                if batch.key.cheap
                    || batch.key.level.is_some()
                    || !self.source_ids[batch.instances.clone()]
                        .iter()
                        .all(|&n| frame.meshes.static_visibility_draw(n))
                    || g.planet
                    || g.pages.len() != 1
                    || g.pages[0].indices.is_some()
                    || !asset.material.coverage_occluder()
                    || batch.mask & crate::render_visibility::CAMERA == 0
                {
                    continue;
                }
                let Some(regions) = g.regions.as_ref() else {
                    continue;
                };
                for i in batch.instances.clone() {
                    if self.occluders.contains(&(b, i)) {
                        continue;
                    }
                    let parent = &self.occlusion_bounds[i];
                    if parent.nearest > 0.
                        && parent.rect[2] - parent.rect[0] >= 32.
                        && parent.rect[3] - parent.rect[1] >= 32.
                    {
                        candidates.push((parent.nearest, b, i, regions));
                    }
                }
            }
            candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
            // A small, exact front sample. This is a seed-work policy, not an
            // authored object cap and never a visibility decision.
            let mut seeds = Vec::new();
            let initial_seeds = self.occluders.len();
            for (_, b, i, regions) in candidates.into_iter().take(8) {
                let count = self.geometry[&self.batches[b].key].triangles;
                if triangles + count <= budget {
                    self.occluders.push((b, i));
                    triangles += count;
                    self.occlusion_bounds[i].nearest = 1.;
                    continue;
                }
                // Once a complete close surface is available, avoid a CPU
                // projection/sort of thousands of additional regional seeds.
                if self.occluders.len() > initial_seeds {
                    continue;
                }
                let world = glam::Mat4::from_cols_array_2d(&self.instances[i].world);
                for r in regions.nodes.iter() {
                    let bound = crate::render_visibility::region_bound(
                        r, world, vp, width, height, frame.clip,
                    );
                    let w = bound.rect[2].min(width as f32) - bound.rect[0].max(0.);
                    let h = bound.rect[3].min(height as f32) - bound.rect[1].max(0.);
                    if bound.nearest > 0. && bound.nearest < 1. && w >= 4. && h >= 4. {
                        seeds.push((bound.nearest, b, i, r.first, r.count));
                    }
                }
            }
            seeds.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, b, i, first, count) in
                seeds
                    .into_iter()
                    .take(if self.occluders.len() > initial_seeds {
                        0
                    } else {
                        512
                    })
            {
                if triangles + count as usize / 3 > budget {
                    continue;
                }
                self.regional_occluders.push((b, i, first, count));
                triangles += count as usize / 3;
            }
        }
        if self.occluders.is_empty()
            && self.legacy_occluders.is_empty()
            && self.regional_occluders.is_empty()
        {
            self.regions.finish();
            return;
        }
        if self.instance_pages.is_empty() && self.empty_occlusion_input.is_none() {
            self.empty_occlusion_input = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("empty native input for collective depth seeds"),
                size: 80,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
        let input = self
            .instance_pages
            .first()
            .or(self.empty_occlusion_input.as_ref())
            .unwrap();
        self.occlusion.prepare(
            device,
            queue,
            input,
            &self.occlusion_bounds,
            &self.occlusion_jobs,
            width,
            height,
            self.occluders.len() + self.legacy_occluders.len(),
            triangles,
        );
        self.occlusion.stats.seed_regions = self.regional_occluders.len();
        if self.regions.enabled
            && frame
                .mesh_lods
                .generic
                .as_ref()
                .is_some_and(|p| !p.regions.is_empty())
        {
            self.occlusion.stats.fine_tiles = self.occlusion.fine_enabled;
        }
        if self.regions.enabled && !frame.meshes.canonical_planet {
            let mut used: BTreeMap<Key, usize> = BTreeMap::new();
            for (b, batch) in self.batches.iter().enumerate() {
                let g = &self.geometry[&batch.key];
                let count = batch.instances.len();
                if batch.key.cheap
                    || batch.key.level.is_some()
                    || batch.transparent
                    || !self.source_ids[batch.instances.clone()]
                        .iter()
                        .all(|&n| frame.meshes.static_visibility_draw(n))
                    || g.planet
                    || g.pages.len() != 1
                    || g.triangles < 16384
                    || batch.mask & crate::render_visibility::CAMERA == 0
                {
                    continue;
                }
                let Some(regions) = g.regions.as_ref() else {
                    continue;
                };
                let Some(bytes) = count
                    .checked_mul(g.pages[0].count as usize)
                    .and_then(|n| n.checked_mul(4))
                else {
                    continue;
                };
                let bytes = bytes + regions.scratch_bytes(count);
                let previous = *used.get(&batch.key).unwrap_or(&0);
                // Scratch must fit within this geometry's resident allocation;
                // fallback preserves the source when the optional path cannot pay.
                if previous.saturating_add(bytes) > g.bytes {
                    continue;
                }
                if self.regions.prepare(
                    device,
                    queue,
                    b,
                    regions,
                    self.occlusion.output(),
                    self.occlusion.args(),
                    g.pages[0].indices.as_ref().map(|i| (&i.buffer, i.format)),
                    self.occlusion.depth(),
                    self.occlusion.fine_depth(),
                    self.occlusion.hierarchy_depth(),
                    batch.instances.start,
                    count,
                    g.pages[0].count,
                    vp,
                    width,
                    height,
                    crate::render_occlusion::depth_parameters(frame.clip),
                ) {
                    used.insert(batch.key.clone(), previous + bytes);
                }
            }
        }
        self.regions.finish();
    }
    pub fn encode_occlusion(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        globals: &wgpu::BindGroup,
        vertices: &wgpu::Buffer,
        cheap_vertices: &wgpu::Buffer,
        indices: &wgpu::Buffer,
        mut timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        if !self.occlusion.stats.active {
            return;
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("current opaque occluders"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.occlusion.depth(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: timing.as_deref_mut().map(|t| t.pass("occlusion_depth")),
            });
            pass.set_bind_group(0, globals, &[]);
            for (cheap, range) in &self.legacy_occluders {
                pass.set_pipeline(&self.occluder_pipelines[if *cheap { 4 } else { 3 }]);
                if *cheap {
                    pass.set_vertex_buffer(0, cheap_vertices.slice(..));
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(range.clone(), 0, 0..1);
                } else {
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.draw(range.clone(), 0..1);
                }
            }
            if let Some(input) = self.instance_pages.first() {
                pass.set_vertex_buffer(1, input.slice(..));
            }
            for &(b, i) in &self.occluders {
                let batch = &self.batches[b];
                let geometry = &self.geometry[&batch.key];
                let page = &geometry.pages[0];
                pass.set_pipeline(if batch.key.cheap {
                    &self.occluder_pipelines[2]
                } else {
                    &self.coverage_pipelines[if batch.key.anatomy != 0 {
                        3
                    } else if geometry.minimal {
                        2
                    } else if geometry.compact {
                        1
                    } else {
                        0
                    }]
                });
                pass.set_vertex_buffer(0, page.vertices.slice(..));
                if let Some(index) = &page.indices {
                    pass.set_index_buffer(index.buffer.slice(..), index.format);
                    pass.draw_indexed(0..page.count, 0, i as u32..i as u32 + 1);
                } else {
                    pass.draw(0..page.count, i as u32..i as u32 + 1);
                }
            }
            for &(b, i, first, count) in &self.regional_occluders {
                let batch = &self.batches[b];
                let g = &self.geometry[&batch.key];
                pass.set_pipeline(
                    &self.coverage_pipelines[if batch.key.anatomy != 0 {
                        3
                    } else if g.minimal {
                        2
                    } else if g.compact {
                        1
                    } else {
                        0
                    }],
                );
                pass.set_vertex_buffer(0, g.pages[0].vertices.slice(..));
                pass.set_index_buffer(
                    g.regions.as_ref().unwrap().seed.as_ref().unwrap().slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(first..first + count, 0, i as u32..i as u32 + 1);
            }
        }
        self.occlusion
            .encode_timed(encoder, timing.as_deref_mut(), self.regions.stats.active);
        self.regions.encode(encoder, timing);
    }
    pub fn transparent_draw_units(&self) -> usize {
        self.commands
            .iter()
            .map(|c| match c {
                Command::Shared(i) => {
                    let b = &self.batches[*i];
                    if b.transparent && b.mask & crate::render_visibility::CAMERA != 0 {
                        b.instances.len()
                    } else {
                        0
                    }
                }
                Command::Legacy(_, _, mask, true)
                    if mask & crate::render_visibility::CAMERA != 0 =>
                {
                    1
                }
                _ => 0,
            })
            .sum()
    }
    #[allow(clippy::too_many_arguments)]
    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        kind: Pass,
        full: &'a wgpu::RenderPipeline,
        cheap: &'a wgpu::RenderPipeline,
        vertices: &'a wgpu::Buffer,
        cheap_vertices: &'a wgpu::Buffer,
        indices: &'a wgpu::Buffer,
    ) {
        let shadow = matches!(
            kind,
            Pass::Shadow | Pass::StaticShadow | Pass::DynamicShadow
        );
        let transparent = matches!(kind, Pass::Transparent);
        let view_mask = if shadow {
            crate::render_visibility::SHADOW
        } else {
            crate::render_visibility::CAMERA
        };
        for command in &self.commands {
            let batch = match command {
                Command::Micro(index) => {
                    if matches!(kind, Pass::StaticShadow | Pass::DynamicShadow) {
                        continue;
                    }
                    if !transparent && let Some(micro) = &self.microgeometry {
                        micro.draw(pass, *index, shadow);
                    }
                    continue;
                }
                Command::Shared(index) => {
                    if matches!(kind, Pass::DynamicShadow) {
                        continue;
                    }
                    &self.batches[*index]
                }
                Command::Legacy(is_cheap, range, mask, is_transparent) => {
                    if matches!(kind, Pass::StaticShadow) {
                        continue;
                    }
                    if *is_transparent != transparent || mask & view_mask == 0 {
                        continue;
                    }
                    if *is_cheap && !shadow {
                        pass.set_pipeline(cheap);
                        pass.set_vertex_buffer(0, cheap_vertices.slice(..));
                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(range.clone(), 0, 0..1);
                    } else {
                        pass.set_pipeline(full);
                        pass.set_vertex_buffer(0, vertices.slice(..));
                        pass.draw(range.clone(), 0..1);
                    }
                    continue;
                }
            };
            if batch.transparent != transparent || batch.mask & view_mask == 0 {
                continue;
            }
            let compact = self.geometry[&batch.key].compact;
            let minimal = self.geometry[&batch.key].minimal;
            pass.set_pipeline(if batch.key.anatomy != 0 {
                if shadow {
                    &self.shadow_anatomy
                } else if self.reverse_z && self.inspection_reverse.is_some() {
                    &self.inspection_reverse.as_ref().unwrap()[usize::from(batch.fixed_recipe)]
                } else if batch.fixed_recipe {
                    &self.full_anatomy_fixed
                } else {
                    &self.full_anatomy
                }
            } else if self.geometry[&batch.key].planet && !shadow {
                if self.geometry[&batch.key].planet_compact {
                    &self.planet_compact
                } else {
                    &self.planet
                }
            } else if !shadow && !transparent && self.reverse_z {
                if let Some(inspection) = self.inspection_reverse.as_ref().filter(|_| batch.fixed_recipe) {
                    &inspection[if compact { 3 } else { 2 }]
                } else if let Some(inspection) = self
                    .inspection_reverse
                    .as_ref()
                    .filter(|_| minimal && batch.opaque_no_discard)
                {
                    &inspection[4]
                } else {
                    &self.full_reverse[if minimal {
                        2
                    } else if compact {
                        1
                    } else {
                        0
                    }]
                }
            } else if transparent {
                &self.transparent[if minimal {
                    2
                } else if compact {
                    1
                } else {
                    0
                }]
            } else if shadow && minimal {
                &self.shadow_minimal
            } else if shadow && compact {
                &self.shadow_compact
            } else if shadow {
                &self.shadow
            } else if batch.key.cheap {
                &self.cheap
            } else if minimal && self.geometry[&batch.key].position_coordinates {
                &self.full_position_coordinates
            } else if minimal {
                if batch.opaque_no_discard {
                    &self.full_minimal_opaque
                } else {
                    &self.full_minimal
                }
            } else if compact {
                if batch.fixed_recipe {
                    &self.full_compact_fixed
                } else {
                    &self.full_compact
                }
            } else {
                if batch.fixed_recipe {
                    &self.full_fixed
                } else {
                    &self.full
                }
            });
            let pages = &self.geometry[&batch.key].pages;
            if let Command::Shared(index) = command
                && let jobs = self.cull.jobs(*index)
                && !jobs.is_empty()
            {
                let page = &pages[0];
                pass.set_vertex_buffer(0, page.vertices.slice(..));
                if let Some(indices) = &page.indices {
                    pass.set_index_buffer(indices.buffer.slice(..), indices.format);
                }
                for job in jobs {
                    let (instances, args, offset) = self.cull.job(job, shadow);
                    pass.set_vertex_buffer(1, instances);
                    if page.indices.is_some() {
                        pass.draw_indexed_indirect(args, offset);
                    } else {
                        pass.draw_indirect(args, offset);
                    }
                }
                continue;
            }
            if !shadow && !transparent && self.regions.stats.active {
                let Command::Shared(index) = command else {
                    unreachable!()
                };
                pass.set_vertex_buffer(0, pages[0].vertices.slice(..));
                if self
                    .regions
                    .draw(pass, *index, self.occlusion.output(), batch.instances.start)
                {
                    continue;
                }
            }
            if !shadow && self.occlusion.stats.active {
                let Command::Shared(index) = command else {
                    unreachable!()
                };
                let page = &pages[0];
                pass.set_vertex_buffer(
                    1,
                    self.occlusion
                        .output()
                        .slice(batch.instances.start as u64 * 80..batch.instances.end as u64 * 80),
                );
                pass.set_vertex_buffer(0, page.vertices.slice(..));
                if let Some(indices) = &page.indices {
                    pass.set_index_buffer(indices.buffer.slice(..), indices.format);
                    pass.draw_indexed_indirect(self.occlusion.args(), *index as u64 * 32);
                } else {
                    pass.draw_indirect(self.occlusion.args(), *index as u64 * 32);
                }
                continue;
            }
            let mut start = batch.instances.start;
            while start < batch.instances.end {
                let instance_page = start / self.per_page;
                let base = instance_page * self.per_page;
                // Serialise only device-sized multi-page assets. Drawing every
                // instance's first page before their second pages changes depth ties.
                let end = if pages.len() > 1 {
                    start + 1
                } else {
                    batch.instances.end.min(base + self.per_page)
                };
                pass.set_vertex_buffer(1, self.instance_pages[instance_page].slice(..));
                for page in pages {
                    pass.set_vertex_buffer(0, page.vertices.slice(..));
                    let instances = (start - base) as u32..(end - base) as u32;
                    if let Some(indices) = &page.indices {
                        pass.set_index_buffer(indices.buffer.slice(..), indices.format);
                        pass.draw_indexed(0..page.count, 0, instances);
                    } else {
                        pass.draw(0..page.count, instances);
                    }
                }
                start = end;
            }
        }
    }
}
