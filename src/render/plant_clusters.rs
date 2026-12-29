//! Plant parts drawn as Horizon cluster hierarchies: the wood of every plant
//! the selector draws up close is its source wood, cut into clusters
//! (`horizon_lod::clusters`), instead of a fixed level. Each frame a compute
//! pass looks at every cluster of every such plant and keeps those whose own
//! error is under a pixel on screen while their parent's is not, inside the
//! view; one indirect draw draws them. Source vertices, cluster triangles
//! and bounds are uploaded once per package list; only the plants change
//! from frame to frame.
use crate::botany::representations::{NearPlant, Pack};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use serde::Serialize;
use std::sync::Arc;

/// Screen error a cluster may show, in pixels.
const TOLERANCE_PX: f32 = 1.;
/// Shadow maps are coarser than the screen.
const SHADOW_TOLERANCE_PX: f32 = 4.;
/// Vertices drawn per selected cluster: its largest triangle count.
const CLUSTER_VERTICES: u32 = crate::horizon_lod::clusters::CLUSTER_TRIANGLES as u32 * 3;
const WORKGROUP: u32 = 64;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Vertex {
    /// Position and rest x.
    a: [f32; 4],
    /// Rest y and z, octahedral normal (two snorm16), projection weights
    /// (unorm8 x, y, z).
    b: [u32; 4],
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct ClusterInfo {
    own: [f32; 4],
    parent: [f32; 4],
    errors: [f32; 2],
    /// First packed triangle (three 8-bit corners into the cluster's
    /// vertices) and triangle count.
    first: u32,
    count: u32,
    /// First of the cluster's vertices in the vertex list.
    vertices: u32,
    pad: [u32; 3],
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
    pad: u32,
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SelectParams {
    planes: [[f32; 4]; 6],
    eye: [f32; 4],
    lod: [f32; 4],
}
/// One package's clustered part in the shared buffers.
#[derive(Clone)]
struct Part {
    clusters: std::ops::Range<u32>,
    material: u32,
    /// Faceted asset: shade each triangle with its own face normal.
    flat: bool,
}
/// What the uploaded parts were made from: plant packages or the scene's
/// generated packs, by identity.
#[derive(PartialEq, Default)]
enum Origin {
    #[default]
    None,
    Plants(Vec<usize>),
    Generated(Vec<usize>),
}
/// One part to upload: its source asset and hierarchy.
type PartSource<'a> = Option<(
    &'a crate::meshes::Asset,
    &'a crate::horizon_lod::clusters::Dag,
    Option<&'a crate::botany::contact::wood::Tree>,
)>;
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
    pub parts: usize,
    pub clusters: usize,
    pub source_triangles: usize,
    pub stored_triangles: usize,
    pub buffer_bytes: u64,
    pub plants: usize,
    /// Clusters the selection looks at each frame (per view).
    pub tested: usize,
    pub tolerance_px: f32,
}

pub(crate) struct State {
    pipeline: wgpu::RenderPipeline,
    reverse_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    select_pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    select_layout: wgpu::BindGroupLayout,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    refs: wgpu::Buffer,
    clusters: wgpu::Buffer,
    plants: wgpu::Buffer,
    jobs: wgpu::Buffer,
    camera: Lists,
    shadow: Lists,
    origin: Origin,
    static_generation: Option<u64>,
    /// Per package, per clustered entry: its part, if uploaded.
    parts: Vec<Vec<Option<Part>>>,
    materials: Vec<crate::materials::Material>,
    near: Vec<NearPlant>,
    uploaded: Vec<Plant>,
    job_count: u32,
    widest_job: u32,
    pub stats: Stats,
}

fn entries<'a>(buffers: &[&'a wgpu::Buffer]) -> Vec<wgpu::BindGroupEntry<'a>> {
    buffers
        .iter()
        .enumerate()
        .map(|(binding, b)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: b.as_entire_binding(),
        })
        .collect()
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
        let storage = |read_only| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let vertex = wgpu::ShaderStages::VERTEX;
        let layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("plant clusters"),
                entries: &[
                    entry(0, vertex, storage(true)),
                    entry(1, vertex, storage(true)),
                    entry(2, vertex, storage(true)),
                    entry(3, vertex, storage(true)),
                    entry(4, vertex, storage(true)),
                    entry(5, vertex, storage(true)),
                ],
            },
        );
        let compute = wgpu::ShaderStages::COMPUTE;
        let select_layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("plant cluster selection"),
                entries: &[
                    entry(0, compute, storage(true)),
                    entry(1, compute, storage(true)),
                    entry(2, compute, storage(true)),
                    entry(
                        3,
                        compute,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                    entry(4, compute, storage(false)),
                    entry(5, compute, storage(false)),
                ],
            },
        );
        let shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("plant clusters"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n{}",
                        crate::render::shader_source(),
                        include_str!("plant_clusters.wgsl")
                    )
                    .into(),
                ),
            },
        );
        let select_shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("plant cluster selection"),
                source: wgpu::ShaderSource::Wgsl(include_str!("plant_clusters_select.wgsl").into()),
            },
        );
        let color_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant clusters"),
                bind_group_layouts: &[scene_layout, &layout],
                push_constant_ranges: &[],
            },
        );
        let shadow_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("plant cluster shadows"),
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
                    label: Some("plant clusters"),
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
                label: Some("plant cluster selection"),
                bind_group_layouts: &[&select_layout],
                push_constant_ranges: &[],
            },
        );
        let select_pipeline = crate::render_pipelines::compute(
            device,
            &wgpu::ComputePipelineDescriptor {
                label: Some("plant cluster selection"),
                layout: Some(&select_pipeline_layout),
                module: &select_shader,
                entry_point: Some("select_clusters_main"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let lists = |label: &str| Lists {
            list: buffer(device, label, 64, wgpu::BufferUsages::STORAGE),
            args: buffer(
                device,
                label,
                16,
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
            pipeline: pipeline("vs_plant_cluster", "fs_main", false, false),
            reverse_pipeline: pipeline("vs_plant_cluster", "fs_main", true, false),
            shadow_pipeline: pipeline("vs_plant_cluster_shadow", "fs_shadow", false, true),
            select_pipeline,
            layout,
            select_layout,
            vertices: buffer(device, "plant cluster vertices", 64, storage_usage),
            indices: buffer(device, "plant cluster triangles", 64, storage_usage),
            refs: buffer(device, "plant cluster vertex lists", 64, storage_usage),
            clusters: buffer(device, "plant clusters", 64, storage_usage),
            plants: buffer(device, "plant cluster plants", 64, storage_usage),
            jobs: buffer(device, "plant cluster jobs", 64, storage_usage),
            camera: lists("plant cluster camera list"),
            shadow: lists("plant cluster shadow list"),
            origin: Origin::None,
            static_generation: None,
            parts: vec![],
            materials: vec![],
            near: vec![],
            uploaded: vec![],
            job_count: 0,
            widest_job: 0,
            stats: Stats::default(),
        }
    }

    /// Materials the clusters shade with, to append to the renderer's
    /// material table; `set_view` gives their first slot.
    pub fn materials(&self) -> &[crate::materials::Material] {
        &self.materials
    }

    /// Upload the packages' clustered parts when the package list changes
    /// (vertices from `source`, the frame's source meshes), and keep this
    /// frame's plants.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<Pack>],
        source: &crate::meshes::Document,
        near: &[NearPlant],
    ) -> Result<()> {
        let origin = Origin::Plants(packs.iter().map(|p| Arc::as_ptr(p) as usize).collect());
        if self.origin != origin {
            let parts: Vec<Vec<PartSource>> = packs
                .iter()
                .map(|p| {
                    p.clustered
                        .iter()
                        .map(|c| {
                            p.source
                                .get(c.part)
                                .and_then(|s| {
                                    source
                                        .asset(&s.id)
                                        .ok()
                                        .filter(|a| crate::distant::digest(a) == s.hash)
                                })
                                .filter(|a| a.shading == crate::meshes::Shading::Smooth)
                                .map(|a| (a, &*c.dag, p.rig.as_deref()))
                        })
                        .collect()
                })
                .collect();
            self.upload_parts(device, queue, &parts);
            self.origin = origin;
        }
        self.keep(near);
        Ok(())
    }

    /// Upload the scene's generated packs that carry a hierarchy (vertices
    /// from `source`) when they change, and keep this frame's instances;
    /// `near` names entry 0 of a pack.
    pub fn update_generated(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Arc<crate::horizon_lod::generated::Pack>],
        frame: &crate::meshes::Frame,
        near: &[NearPlant],
    ) {
        let source = &frame.source;
        let origin = Origin::Generated(packs.iter().map(|p| Arc::as_ptr(p) as usize).collect());
        // A material edit keeps the hierarchy but can change the projection
        // frame, vertex masks and recipe. Avoid reuploading for placement edits.
        let changed = self.origin != origin
            || (self.static_generation != Some(frame.static_generation)
                && packs.iter().zip(&self.parts).any(|(pack, list)| {
                    let Some(part) = list.first().and_then(Option::as_ref) else {
                        return false;
                    };
                    let Some((id, _)) = pack.source.first() else {
                        return false;
                    };
                    source.asset(id).map_or(true, |asset| {
                        let old = &self.materials[part.material as usize];
                        old != &asset.material
                            || part.flat != (asset.shading == crate::meshes::Shading::Flat)
                    })
                }));
        self.static_generation = Some(frame.static_generation);
        if changed {
            let parts: Vec<Vec<PartSource>> = packs
                .iter()
                .map(|p| {
                    vec![p.clusters.as_deref().and_then(|dag| {
                        let (id, g) = p.source.first()?;
                        source
                            .asset(id)
                            .ok()
                            .filter(|a| Arc::ptr_eq(&a.geometry, g))
                            .map(|a| (a, dag, None))
                    })]
                })
                .collect();
            self.upload_parts(device, queue, &parts);
            self.origin = origin;
        }
        self.keep(near);
    }

    fn keep(&mut self, near: &[NearPlant]) {
        self.near.clear();
        self.near.extend(near.iter().filter(|p| {
            self.parts
                .get(p.pack[0] as usize)
                .and_then(|l| l.get(p.pack[1] as usize))
                .is_some_and(Option::is_some)
        }));
        self.stats.plants = self.near.len();
    }

    /// Nothing is drawn as clusters this frame.
    pub fn clear(&mut self) {
        self.uploaded.clear();
        self.near.clear();
        self.stats.plants = 0;
        self.stats.tested = 0;
    }

    fn upload_parts(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        packs: &[Vec<PartSource>],
    ) {
        self.uploaded.clear();
        self.parts.clear();
        self.materials.clear();
        let mut vertices: Vec<Vertex> = vec![];
        // Packed cluster triangles and each cluster's vertex list.
        let mut triangles: Vec<u32> = vec![];
        let mut refs_list: Vec<u32> = vec![];
        let mut clusters: Vec<ClusterInfo> = vec![];
        let mut stats = Stats {
            packages: packs.len(),
            ..Default::default()
        };
        for p in packs {
            let mut list = vec![];
            for &entry in p {
                let part = entry
                    .filter(|(a, dag, _)| {
                        dag.triangles
                            .iter()
                            .flatten()
                            .all(|v| (*v as usize) < a.geometry.positions.len())
                    })
                    .and_then(|(a, dag, rig)| {
                        let g = &a.geometry;
                        let adaptive = crate::materials::adaptive::Projection::new(a);
                        let legacy;
                        let (rest, weights) = if let Some(p) = &adaptive {
                            (p.rest.as_slice(), p.masks.as_slice())
                        } else {
                            legacy = crate::mesh_projection::weights(g).ok()?;
                            (a.material_positions(), legacy.as_slice())
                        };
                        let mut normals = vec![glam::Vec3::ZERO; g.positions.len()];
                        crate::mesh_normals::accumulate(&g.triangles, &g.positions, &mut normals);
                        let base = vertices.len() as u32;
                        let pack_normal = |n: glam::Vec3| {
                            let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-12);
                            let (x, z) = if n.y >= 0. {
                                (n.x, n.z)
                            } else {
                                (
                                    (1. - n.z.abs()) * n.x.signum(),
                                    (1. - n.x.abs()) * n.z.signum(),
                                )
                            };
                            let q =
                                |v: f32| ((v.clamp(-1., 1.) * 32767.).round() as i16) as u16 as u32;
                            q(x) | (q(z) << 16)
                        };
                        let unorm = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
                        vertices.extend((0..g.positions.len()).map(|i| {
                            let (p, r, w) = (g.positions[i], rest[i], weights[i]);
                            Vertex {
                                a: [p[0], p[1], p[2], r[0]],
                                b: [
                                    r[1].to_bits(),
                                    r[2].to_bits(),
                                    pack_normal(normals[i].normalize_or(glam::Vec3::Y)),
                                    if w[2] < 0. {
                                        crate::materials::coating::cluster(w)
                                    } else {
                                        unorm(w[0]) | unorm(w[1]) << 8 | unorm(w[2]) << 16
                                    },
                                ],
                            }
                        }));
                        // Append one binding per original vertex. All cluster
                        // levels reference the same rest vertex and joint.
                        let binding=if let Some(tree)=rig{
                            let address=refs_list.len() as u32;
                            refs_list.extend(g.positions.iter().map(|p|tree.bind((*p).into())));
                            address
                        }else{0};
                        let start = clusters.len() as u32;
                        let finite = |e: f32| if e.is_finite() { e } else { f32::MAX };
                        let mut local: Vec<u32> = Vec::with_capacity(384);
                        for k in &dag.clusters {
                            local.clear();
                            let first = triangles.len() as u32;
                            let refs = refs_list.len() as u32;
                            for t in &dag.triangles[k.first as usize..(k.first + k.count) as usize]
                            {
                                let mut packed = 0u32;
                                for (corner, v) in t.iter().enumerate() {
                                    let slot =
                                        local.iter().position(|x| x == v).unwrap_or_else(|| {
                                            local.push(*v);
                                            local.len() - 1
                                        });
                                    packed |= (slot as u32) << (8 * corner);
                                }
                                triangles.push(packed);
                            }
                            if local.len() > 256 {
                                return None;
                            }
                            refs_list.extend(local.iter().map(|v| v + base));
                            clusters.push(ClusterInfo {
                                own: [
                                    k.own.center[0],
                                    k.own.center[1],
                                    k.own.center[2],
                                    k.own.radius,
                                ],
                                parent: [
                                    k.parent.center[0],
                                    k.parent.center[1],
                                    k.parent.center[2],
                                    k.parent.radius,
                                ],
                                errors: [finite(k.own.error), finite(k.parent.error)],
                                first,
                                count: k.count,
                                vertices: refs,
                                pad: [binding,base,0],
                            });
                        }
                        stats.parts += 1;
                        stats.clusters += dag.clusters.len();
                        stats.source_triangles += g.triangles.len();
                        stats.stored_triangles += dag.triangles.len();
                        Some((
                            start..clusters.len() as u32,
                            a.material.clone(),
                            a.shading == crate::meshes::Shading::Flat,
                        ))
                    })
                    .map(|(range, material, flat)| {
                        let slot = self
                            .materials
                            .iter()
                            .position(|x| *x == material)
                            .unwrap_or_else(|| {
                                self.materials.push(material);
                                self.materials.len() - 1
                            });
                        Part {
                            clusters: range,
                            material: slot as u32,
                            flat,
                        }
                    });
                list.push(part);
            }
            self.parts.push(list);
        }
        let upload = |buffer: &mut wgpu::Buffer, label: &str, bytes: &[u8]| {
            if bytes.len() as u64 > buffer.size() {
                *buffer = self::buffer(
                    device,
                    label,
                    bytes.len() as u64,
                    wgpu::BufferUsages::STORAGE,
                );
            }
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        };
        upload(
            &mut self.vertices,
            "plant cluster vertices",
            bytemuck::cast_slice(&vertices),
        );
        upload(
            &mut self.indices,
            "plant cluster triangles",
            bytemuck::cast_slice(&triangles),
        );
        upload(
            &mut self.refs,
            "plant cluster vertex lists",
            bytemuck::cast_slice(&refs_list),
        );
        upload(
            &mut self.clusters,
            "plant clusters",
            bytemuck::cast_slice(&clusters),
        );
        stats.buffer_bytes = (std::mem::size_of_val(vertices.as_slice())
            + std::mem::size_of_val(triangles.as_slice())
            + std::mem::size_of_val(refs_list.as_slice())
            + std::mem::size_of_val(clusters.as_slice())) as u64;
        self.stats = stats;
        self.rebind(device);
    }

    /// `material` is the slot of the first of `materials()` in the renderer's
    /// table. Uploads this frame's plants and jobs when they changed, and the
    /// view the selection measures against.
    #[allow(clippy::too_many_arguments)]
    pub fn set_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        material: u32,
        view_projection: glam::Mat4,
        eye: glam::Vec3,
        focal_px: f32,
        air_density: f32,
    ) {
        let plants: Vec<Plant> = self
            .near
            .iter()
            .map(|p| Plant {
                position_scale: p.position_scale,
                rotation: p.rotation,
                tint: p.tint,
                material: {
                    let part = self.parts[p.pack[0] as usize][p.pack[1] as usize].as_ref();
                    [
                        material + part.map_or(0, |part| part.material),
                        u32::from(part.is_some_and(|part| part.flat)),
                        p.pack[2],
                        p.pack[3],
                    ]
                },
            })
            .collect();
        if plants != self.uploaded {
            self.upload_plants(device, queue, &plants);
            self.uploaded = plants;
        }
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
        .map(|p| (p / p.truncate().length().max(1e-12)).to_array());
        let tolerance = std::env::var("IGNIS_CLUSTER_TOLERANCE_PX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(TOLERANCE_PX);
        for (lists, tolerance, cull) in [
            (&self.camera, tolerance, 1.),
            (&self.shadow, SHADOW_TOLERANCE_PX, 0.),
        ] {
            queue.write_buffer(
                &lists.params,
                0,
                bytemuck::bytes_of(&SelectParams {
                    planes,
                    eye: [eye.x, eye.y, eye.z, focal_px],
                    lod: [tolerance, cull, air_density, 0.],
                }),
            );
            queue.write_buffer(
                &lists.args,
                0,
                bytemuck::cast_slice(&[CLUSTER_VERTICES, 0, 0, 0]),
            );
        }
        self.stats.tolerance_px = tolerance;
    }

    fn upload_plants(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, plants: &[Plant]) {
        let mut jobs = vec![];
        for (k, p) in self.near.iter().enumerate() {
            if let Some(part) = &self.parts[p.pack[0] as usize][p.pack[1] as usize] {
                jobs.push(Job {
                    plant: k as u32,
                    first: part.clusters.start,
                    count: part.clusters.end - part.clusters.start,
                    pad: 0,
                });
            }
        }
        let total: u64 = jobs.iter().map(|j| u64::from(j.count)).sum();
        self.stats.tested = total as usize;
        self.job_count = jobs.len() as u32;
        self.widest_job = jobs.iter().map(|j| j.count).max().unwrap_or(0);
        let mut rebind = false;
        let mut write = |buffer: &mut wgpu::Buffer, label: &str, bytes: &[u8]| {
            if bytes.len() as u64 > buffer.size() {
                *buffer = self::buffer(
                    device,
                    label,
                    bytes.len() as u64,
                    wgpu::BufferUsages::STORAGE,
                );
                rebind = true;
            }
            if !bytes.is_empty() {
                queue.write_buffer(buffer, 0, bytes);
            }
        };
        write(
            &mut self.plants,
            "plant cluster plants",
            bytemuck::cast_slice(plants),
        );
        write(
            &mut self.jobs,
            "plant cluster jobs",
            bytemuck::cast_slice(&jobs),
        );
        for lists in [&mut self.camera, &mut self.shadow] {
            if total * 8 > lists.list.size() {
                lists.list = buffer(
                    device,
                    "plant cluster list",
                    total * 8,
                    wgpu::BufferUsages::STORAGE,
                );
                rebind = true;
            }
        }
        if rebind {
            self.rebind(device);
        }
    }

    fn rebind(&mut self, device: &wgpu::Device) {
        for lists in [&mut self.camera, &mut self.shadow] {
            lists.select = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plant cluster selection"),
                layout: &self.select_layout,
                entries: &entries(&[
                    &self.clusters,
                    &self.plants,
                    &self.jobs,
                    &lists.params,
                    &lists.args,
                    &lists.list,
                ]),
            }));
            lists.draw = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("plant clusters"),
                layout: &self.layout,
                entries: &entries(&[
                    &self.vertices,
                    &self.indices,
                    &self.clusters,
                    &self.plants,
                    &lists.list,
                    &self.refs,
                ]),
            }));
        }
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
            label: Some("plant cluster selection"),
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

    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        scene: &'a wgpu::BindGroup,
        reverse: bool,
    ) {
        if !self.active() {
            return;
        }
        let Some(bind) = &self.camera.draw else {
            return;
        };
        pass.set_bind_group(0, scene, &[]);
        pass.set_pipeline(if reverse {
            &self.reverse_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(1, bind, &[]);
        pass.draw_indirect(&self.camera.args, 0);
    }

    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, scene: &'a wgpu::BindGroup) {
        if !self.active() {
            return;
        }
        let Some(bind) = &self.shadow.draw else {
            return;
        };
        pass.set_bind_group(0, scene, &[]);
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(1, bind, &[]);
        pass.draw_indirect(&self.shadow.args, 0);
    }
}
