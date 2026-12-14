//! Opt-in GPU consumer. No geometry expansion and no simplification in the frame loop.
use crate::{microgeometry::Pack, render::RenderFrame};
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::{collections::BTreeMap, ops::Range};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
struct Object {
    world: [[f32; 4]; 4],
    tint: [f32; 3],
    material: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Block {
    rows: [[f32; 4]; 3],
    normal_rows: [[f32; 4]; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
struct Reference {
    block: u32,
    object: u32,
}
#[derive(Clone, PartialEq)]
struct Pending {
    object: Object,
    mask: u8,
}
struct Level {
    indices: Range<u32>,
    base: i32,
}
struct Group {
    indices: Range<u32>,
    base: i32,
    instances: Range<u32>,
}
#[derive(Default)]
struct Draw {
    main: Vec<Group>,
    shadow: Vec<Group>,
}
#[derive(Default, Clone, serde::Serialize)]
pub(crate) struct Stats {
    pub active: bool,
    pub objects: usize,
    pub blocks: usize,
    pub models: usize,
    pub source_triangles: usize,
    pub camera_triangles: usize,
    pub shadow_triangles: usize,
    pub camera_draws: usize,
    pub shadow_draws: usize,
    pub geometry_bytes: u64,
    pub occurrence_bytes: u64,
    pub object_bytes: u64,
    pub reference_bytes: u64,
    pub levels: [usize; 4],
    pub uploads: u64,
    pub camera_rejected_blocks: usize,
    pub prepare_wall_ms: f64,
}
pub(crate) struct Gpu {
    pack: Pack,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    binding_layout: wgpu::BindGroupLayout,
    bindings: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    blocks: wgpu::Buffer,
    objects: wgpu::Buffer,
    references: wgpu::Buffer,
    levels: Vec<Vec<Level>>,
    pending: Vec<Pending>,
    previous: Vec<Pending>,
    previous_vp: Option<([[f32; 4]; 4], u32, u32)>,
    draws: Vec<Draw>,
    generation: Option<u64>,
    compatible: bool,
    matches: BTreeMap<usize, (std::sync::Arc<crate::meshes::Geometry>, bool)>,
    forced_level: Option<usize>,
    cull_blocks: bool,
    vp: Mat4,
    size: [u32; 2],
    pub stats: Stats,
}
impl Gpu {
    pub fn from_env(
        device: &wgpu::Device,
        full: &wgpu::RenderPipeline,
        shadow: &wgpu::RenderPipeline,
        format: wgpu::TextureFormat,
    ) -> Option<Self> {
        let path = std::env::var_os("IGNIS_HORIZON_MICROGEOMETRY")?;
        match std::fs::read(&path)
            .map_err(anyhow::Error::from)
            .and_then(|b| Pack::decode(&b))
            .and_then(|p| Self::new(device, p, full, shadow, format))
        {
            Ok(g) => Some(g),
            Err(e) => {
                eprintln!("Horizon microgeometry fallback: {e:#}");
                None
            }
        }
    }
    fn new(
        device: &wgpu::Device,
        pack: Pack,
        full: &wgpu::RenderPipeline,
        shadow: &wgpu::RenderPipeline,
        format: wgpu::TextureFormat,
    ) -> Result<Self> {
        let mut v = Vec::new();
        let mut indices = Vec::new();
        let mut levels = Vec::new();
        for t in &pack.templates {
            let base = i32::try_from(v.len())?;
            v.extend(
                t.positions
                    .iter()
                    .zip(&t.normals)
                    .map(|(&position, &normal)| Vertex { position, normal }),
            );
            let mut ls = Vec::new();
            for l in &t.levels {
                let start = u32::try_from(indices.len())?;
                indices.extend_from_slice(&l.indices);
                ls.push(Level {
                    indices: start..u32::try_from(indices.len())?,
                    base,
                });
            }
            levels.push(ls);
        }
        if !indices.len().is_multiple_of(2) {
            indices.push(0);
        }
        let block_data: Vec<_> = pack
            .occurrences
            .iter()
            .map(|o| Block {
                rows: o.rows,
                normal_rows: o.normal_rows,
            })
            .collect();
        for n in [
            std::mem::size_of_val(v.as_slice()),
            std::mem::size_of_val(indices.as_slice()),
            std::mem::size_of_val(block_data.as_slice()),
        ] {
            ensure!(
                n as u64 <= device.limits().max_buffer_size,
                "Dictionary exceeds device buffer limit"
            );
        }
        ensure!(
            std::mem::size_of_val(block_data.as_slice())
                <= device.limits().max_storage_buffer_binding_size as usize,
            "Dictionary exceeds storage binding limit"
        );
        let buffer = |label, bytes: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage,
            })
        };
        let vertices = buffer(
            "micro shared models",
            bytemuck::cast_slice(&v),
            wgpu::BufferUsages::VERTEX,
        );
        let indices = buffer(
            "micro compiled model LOD indices",
            bytemuck::cast_slice(&indices),
            wgpu::BufferUsages::INDEX,
        );
        let blocks = buffer(
            "micro immutable affine occurrences",
            bytemuck::cast_slice(&block_data),
            wgpu::BufferUsages::STORAGE,
        );
        let objects = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("micro objects"),
            size: 80,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let references = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("micro grouped references"),
            size: 8,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let binding_layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("micro model transforms"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("microgeometry full material shader"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    crate::render::shader_source(),
                    include_str!("microgeometry.wgsl")
                )
                .into(),
            ),
        });
        let make = |shadow_pass: bool| {
            let targets = [Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let scene_layout = if shadow_pass {
                shadow.get_bind_group_layout(0)
            } else {
                full.get_bind_group_layout(0)
            };
            let layout = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
                label: Some("micro full scene pipeline"),
                bind_group_layouts: &[&scene_layout, &binding_layout],
                push_constant_ranges: &[],
            });
            crate::render_pipelines::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some(if shadow_pass {
                    "micro full detail shadow"
                } else {
                    "micro shared model raster"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if shadow_pass {
                        "vs_micro_shadow"
                    } else {
                        "vs_micro"
                    }),
                    compilation_options: Default::default(),
                    buffers: &[
                        wgpu::VertexBufferLayout {
                            array_stride: 24,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3],
                        },
                        wgpu::VertexBufferLayout {
                            array_stride: 8,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![6=>Uint32,7=>Uint32],
                        },
                    ],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if shadow_pass { "fs_shadow" } else { "fs_main" }),
                    compilation_options: Default::default(),
                    targets: if shadow_pass { &[] } else { &targets },
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: if shadow_pass {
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
        let pipeline = make(false);
        let shadow_pipeline = make(true);
        let bindings = Self::bindings(device, &binding_layout, &blocks, &objects);
        let stats = Stats {
            models: pack.templates.len(),
            geometry_bytes: vertices.size() + indices.size(),
            occurrence_bytes: blocks.size(),
            ..Default::default()
        };
        let forced_level = std::env::var("IGNIS_HORIZON_MICRO_LEVEL")
            .ok()
            .and_then(|v| v.parse::<usize>().ok());
        Ok(Self {
            pack,
            pipeline,
            shadow_pipeline,
            binding_layout,
            bindings,
            vertices,
            indices,
            blocks,
            objects,
            references,
            levels,
            pending: vec![],
            previous: vec![],
            previous_vp: None,
            draws: vec![],
            generation: None,
            compatible: false,
            matches: BTreeMap::new(),
            forced_level,
            cull_blocks: std::env::var("IGNIS_HORIZON_MICRO_FRUSTUM").is_ok_and(|v| v == "1"),
            vp: Mat4::IDENTITY,
            size: [1, 1],
            stats,
        })
    }
    fn bindings(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        blocks: &wgpu::Buffer,
        objects: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("micro immutable shapes and objects"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: blocks.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: objects.as_entire_binding(),
                },
            ],
        })
    }
    pub fn begin(&mut self, frame: &RenderFrame, width: u32, height: u32) {
        self.pending.clear();
        self.compatible = frame.meshes.regional_visibility_compatible();
        self.vp = crate::picking::view_projection_clip(&frame.camera, width, height, frame.clip);
        self.size = [width, height];
        if self.generation != Some(frame.meshes.geometry_generation) {
            // Frame generations can change while immutable asset Arcs survive.
            // Retain verified source identity; owning the Arc prevents pointer reuse.
            let live: std::collections::BTreeSet<_> = frame
                .meshes
                .source
                .assets
                .iter()
                .map(|a| std::sync::Arc::as_ptr(&a.geometry) as usize)
                .collect();
            self.matches.retain(|key, _| live.contains(key));
            self.generation = Some(frame.meshes.geometry_generation);
        }
    }
    pub fn push(
        &mut self,
        frame: &RenderFrame,
        draw: &crate::distant::selection::Draw,
        mask: u8,
    ) -> Option<usize> {
        let asset = &frame.meshes.source.assets[draw.asset];
        if frame.clip.is_some_and(|c| c.reverse_z)
            || frame.planet_air.is_some()
            || frame.meshes.canonical_planet
            || !self.compatible
            || !draw.eligible
            || frame.selection_mesh.is_some()
            || asset.shading != crate::meshes::Shading::Smooth
            || asset.rig.is_some()
            || !asset.clips.is_empty()
            || asset.geometry.material_coordinates.is_some()
            || asset.material.transparent()
            || asset
                .material
                .surface
                .as_ref()
                .is_some_and(|s| s.coverage.is_some() || s.glass.is_some())
            || frame
                .meshes
                .normal_overrides
                .get(draw.asset)
                .is_some_and(|n| n.is_some())
        {
            return None;
        }
        let key = std::sync::Arc::as_ptr(&asset.geometry) as usize;
        if !self
            .matches
            .entry(key)
            .or_insert_with(|| {
                (
                    asset.geometry.clone(),
                    crate::microgeometry::geometry_hash(&asset.geometry) == self.pack.source,
                )
            })
            .1
        {
            return None;
        }
        let i = self.pending.len();
        self.pending.push(Pending {
            object: Object {
                world: draw.world.to_cols_array_2d(),
                tint: draw.color,
                material: draw.material,
            },
            mask,
        });
        Some(i)
    }
    fn projected_error(&self, center: Vec3, radius: f32, error: f32) -> f32 {
        let c = self.vp * center.extend(1.);
        let m = self.vp.transpose();
        let lx = m.x_axis.truncate().length();
        let ly = m.y_axis.truncate().length();
        let lw = m.w_axis.truncate().length();
        let wmin = c.w - radius * lw;
        let wmax = c.w.abs() + radius * lw;
        if wmin <= error * lw + 1e-6 {
            return f32::INFINITY;
        }
        let denom = wmin * (wmin - error * lw);
        let ex = error * (lx * wmax + (c.x.abs() + radius * lx) * lw) / denom
            * self.size[0] as f32
            * 0.5;
        let ey = error * (ly * wmax + (c.y.abs() + radius * ly) * lw) / denom
            * self.size[1] as f32
            * 0.5;
        ex.max(ey)
    }
    pub fn finish(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
        let started = std::time::Instant::now();
        let signature = (self.vp.to_cols_array_2d(), self.size[0], self.size[1]);
        if self.pending == self.previous && self.previous_vp == Some(signature) {
            self.stats.prepare_wall_ms = started.elapsed().as_secs_f64() * 1000.;
            return Ok(());
        }
        let mut refs = Vec::new();
        self.draws.clear();
        self.stats.active = !self.pending.is_empty();
        self.stats.objects = self.pending.len();
        self.stats.blocks = 0;
        self.stats.camera_triangles = 0;
        self.stats.shadow_triangles = 0;
        self.stats.camera_draws = 0;
        self.stats.shadow_draws = 0;
        self.stats.levels = [0; 4];
        self.stats.camera_rejected_blocks = 0;
        self.stats.source_triangles = self.pack.source_triangles as usize * self.pending.len();
        // Batch models across owners as well as within each owner. A forest must
        // not multiply model-group draw calls by its object count.
        let mut main: BTreeMap<(usize, usize), Vec<Reference>> = BTreeMap::new();
        let mut shadow: BTreeMap<usize, Vec<Reference>> = BTreeMap::new();
        let rows = self.vp.transpose();
        let planes = [
            rows.w_axis + rows.x_axis,
            rows.w_axis - rows.x_axis,
            rows.w_axis + rows.y_axis,
            rows.w_axis - rows.y_axis,
            rows.z_axis,
            rows.w_axis - rows.z_axis,
        ];
        for (object, p) in self.pending.iter().enumerate() {
            let world = Mat4::from_cols_array_2d(&p.object.world);
            let scale = world
                .x_axis
                .truncate()
                .length()
                .max(world.y_axis.truncate().length())
                .max(world.z_axis.truncate().length());
            for (bi, b) in self.pack.occurrences.iter().enumerate() {
                let t = b.ids[0] as usize;
                let reference = Reference {
                    block: bi as u32,
                    object: object as u32,
                };
                if p.mask & crate::render_visibility::CAMERA != 0 {
                    let center = world.transform_point3(Vec3::new(
                        b.center_error[0],
                        b.center_error[1],
                        b.center_error[2],
                    ));
                    let radius = b.radius_stretch[0] * scale;
                    // Reject only spheres wholly outside a homogeneous clip
                    // half-space. No perspective divide or near-plane guess.
                    let outside = self.cull_blocks
                        && planes.iter().any(|plane| {
                            let support =
                                plane.dot(center.extend(1.)) + plane.truncate().length() * radius;
                            let margin = 1e-5
                                * (plane.dot(center.extend(1.)).abs()
                                    + plane.truncate().length() * radius
                                    + 1.);
                            support < -margin
                        });
                    if outside {
                        self.stats.camera_rejected_blocks += 1;
                    } else {
                        let mut level = 0;
                        for (l, model) in self.pack.templates[t].levels.iter().enumerate().skip(1) {
                            let error =
                                (model.error * b.radius_stretch[1] + b.center_error[3]) * scale;
                            if self.projected_error(center, radius, error) <= 0.5 {
                                level = l;
                            }
                        }
                        if let Some(l) = self.forced_level {
                            level = l.min(self.levels[t].len() - 1);
                        }
                        self.stats.levels[level] += 1;
                        self.stats.blocks += 1;
                        self.stats.camera_triangles +=
                            self.pack.templates[t].levels[level].indices.len() / 3;
                        main.entry((t, level)).or_default().push(reference);
                    }
                }
                if p.mask & crate::render_visibility::SHADOW != 0 {
                    shadow.entry(t).or_default().push(reference);
                    self.stats.shadow_triangles +=
                        self.pack.templates[t].levels[0].indices.len() / 3;
                }
            }
        }
        let mut draw = Draw::default();
        for ((t, l), entries) in main {
            let start = u32::try_from(refs.len())?;
            refs.extend_from_slice(&entries);
            let level = &self.levels[t][l];
            draw.main.push(Group {
                indices: level.indices.clone(),
                base: level.base,
                instances: start..u32::try_from(refs.len())?,
            });
        }
        for (t, entries) in shadow {
            let start = u32::try_from(refs.len())?;
            refs.extend_from_slice(&entries);
            let level = &self.levels[t][0];
            draw.shadow.push(Group {
                indices: level.indices.clone(),
                base: level.base,
                instances: start..u32::try_from(refs.len())?,
            });
        }
        self.stats.camera_draws += draw.main.len();
        self.stats.shadow_draws += draw.shadow.len();
        self.draws.push(draw);
        let objects: Vec<_> = self.pending.iter().map(|p| p.object).collect();
        let object_bytes = bytemuck::cast_slice(&objects);
        let reference_bytes = bytemuck::cast_slice(&refs);
        ensure!(
            object_bytes.len() <= device.limits().max_storage_buffer_binding_size as usize
                && reference_bytes.len() as u64 <= device.limits().max_buffer_size,
            "Microgeometry occurrences exceed device limits"
        );
        if self.objects.size() < object_bytes.len() as u64 {
            self.objects = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("micro object instances"),
                size: object_bytes.len() as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bindings =
                Self::bindings(device, &self.binding_layout, &self.blocks, &self.objects);
        }
        if self.references.size() < reference_bytes.len() as u64 {
            self.references = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("micro instance references"),
                size: reference_bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !object_bytes.is_empty() {
            queue.write_buffer(&self.objects, 0, object_bytes);
        }
        if !reference_bytes.is_empty() {
            queue.write_buffer(&self.references, 0, reference_bytes);
        }
        self.stats.object_bytes = self.objects.size();
        self.stats.reference_bytes = self.references.size();
        self.stats.uploads += 1;
        self.previous.clone_from(&self.pending);
        self.previous_vp = Some(signature);
        self.stats.prepare_wall_ms = started.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, index: usize, shadow: bool) {
        // The first participating source command draws all opaque model groups.
        // Remaining commands retain barriers in the ordinary command stream.
        if index != 0 {
            return;
        }
        let groups = if shadow {
            &self.draws[0].shadow
        } else {
            &self.draws[0].main
        };
        if groups.is_empty() {
            return;
        }
        pass.set_pipeline(if shadow {
            &self.shadow_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(1, &self.bindings, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.references.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        for g in groups {
            pass.draw_indexed(g.indices.clone(), g.base, g.instances.clone());
        }
    }
}
