//! Optional exact-source regional index compaction. No CPU readback is used to
//! decide what to draw; captures can explicitly inspect the resulting commands.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use wgpu::util::DeviceExt;
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    vp: [[f32; 4]; 4],
    view: [f32; 4],
    config: [u32; 4],
    depth: [f32; 4],
}
pub(crate) struct Compiled {
    pub nodes: Arc<Vec<crate::horizon_lod::Region>>,
    source: wgpu::Buffer,
    map: wgpu::Buffer,
    pub seed: wgpu::Buffer,
}
impl Compiled {
    pub fn new(device: &wgpu::Device, r: &crate::horizon_lod::RegionSource) -> Option<Self> {
        let limits = device.limits();
        let storage = u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
        if (r.nodes.len() as u64) * 32 > storage
            || (r.triangle_regions.len() as u64) * 4 > storage
            || (r.face_ids.len() as u64) * 12 > limits.max_buffer_size
        {
            return None;
        }
        // Cold parent bounds: one conservative parent per GPU workgroup.
        let mut hierarchy = (*r.nodes).clone();
        for children in r.nodes.chunks(64) {
            let mut parent = children[0];
            for child in &children[1..] {
                for axis in 0..3 {
                    parent.lo[axis] = parent.lo[axis].min(child.lo[axis]);
                    parent.hi[axis] = parent.hi[axis].max(child.hi[axis]);
                }
            }
            hierarchy.push(parent);
        }
        if hierarchy.len() as u64 * 32 > storage {
            return None;
        }
        let source = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("compiled spatial regions"),
            contents: bytemuck::cast_slice(&hierarchy),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let map = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("compiled triangle membership"),
            contents: bytemuck::cast_slice(r.triangle_regions.as_slice()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let indices: Vec<u32> = r
            .face_ids
            .iter()
            .flat_map(|i| [*i * 3, *i * 3 + 1, *i * 3 + 2])
            .collect();
        let seed = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exact source seed indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Some(Self {
            nodes: r.nodes.clone(),
            source,
            map,
            seed,
        })
    }
    pub fn bytes(&self) -> u64 {
        self.source.size() + self.map.size() + self.seed.size()
    }
}
struct Cached {
    nodes: Arc<Vec<crate::horizon_lod::Region>>,
    input: wgpu::Buffer,
    depth: wgpu::TextureView,
    fine: wgpu::TextureView,
    coarse: wgpu::TextureView,
    source: wgpu::Buffer,
    map: wgpu::Buffer,
    flags: wgpu::Buffer,
    ranks: wgpu::Buffer,
    offsets: wgpu::Buffer,
    count: usize,
    draw_count: usize,
    vertices: u32,
    uniform: wgpu::Buffer,
    index: wgpu::Buffer,
    args: wgpu::Buffer,
    bind: wgpu::BindGroup,
}
#[derive(Default, serde::Serialize)]
pub(crate) struct Stats {
    pub active: bool,
    pub batches: usize,
    pub instances: usize,
    pub source_triangles: usize,
    pub regions: usize,
    pub index_bytes: u64,
    pub scratch_bytes: u64,
    pub additional_draws: usize,
    pub last_capture: Option<serde_json::Value>,
}
pub(crate) struct Gpu {
    pub enabled: bool,
    pipelines: [wgpu::ComputePipeline; 4],
    layout: wgpu::BindGroupLayout,
    cached: BTreeMap<usize, Cached>,
    active: BTreeSet<usize>,
    pub stats: Stats,
}
impl Gpu {
    pub fn new(device: &wgpu::Device) -> Self {
        let entries = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            storage(2, true),
            storage(3, true),
            storage(4, false),
            storage(5, false),
            sampled(6),
            sampled(7),
            storage(8, true),
            storage(9, false),
            storage(10, false),
            storage(11, false),
        ];
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("regional visibility"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("regional visibility"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("regional visibility"),
            source: wgpu::ShaderSource::Wgsl(include_str!("region_visibility.wgsl").into()),
        });
        let pipelines = ["classify", "scan_faces", "scan_blocks", "scatter"].map(|entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        Self {
            enabled: std::env::var("IGNIS_HORIZON_REGIONS").is_ok_and(|v| v == "1"),
            pipelines,
            layout,
            cached: Default::default(),
            active: Default::default(),
            stats: Default::default(),
        }
    }
    pub fn begin(&mut self) {
        self.active.clear();
        self.stats = Stats::default();
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batch: usize,
        compiled: &Compiled,
        input: &wgpu::Buffer,
        depth: &wgpu::TextureView,
        fine: &wgpu::TextureView,
        coarse: &wgpu::TextureView,
        fine_active: bool,
        first: usize,
        count: usize,
        vertices: u32,
        vp: glam::Mat4,
        width: u32,
        height: u32,
        parameters: [f32; 3],
    ) -> bool {
        let nodes = &compiled.nodes;
        let faces = vertices as usize / 3;
        let blocks = faces.div_ceil(128);
        let Some(bytes) = count
            .checked_mul(vertices as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return false;
        };
        let limits = device.limits();
        let maximum = limits
            .max_buffer_size
            .min(u64::from(limits.max_storage_buffer_binding_size));
        let flags = count * nodes.len() * 4;
        let ranks = count * faces * 4;
        let offsets = count * blocks * 4;
        if count == 0
            || count > limits.max_compute_workgroups_per_dimension as usize
            || nodes.len().div_ceil(64) > limits.max_compute_workgroups_per_dimension as usize
            || blocks > limits.max_compute_workgroups_per_dimension as usize
            || [bytes, flags, ranks, offsets, count * 20]
                .iter()
                .any(|n| *n as u64 > maximum)
        {
            return false;
        }
        let p = Params {
            vp: vp.to_cols_array_2d(),
            view: [width as f32, height as f32, parameters[0], parameters[1]],
            config: [first as u32, count as u32, nodes.len() as u32, vertices],
            depth: [parameters[2], f32::from(fine_active), blocks as f32, 0.],
        };
        let recreate = self.cached.get(&batch).is_none_or(|c| {
            c.count < count
                || c.vertices != vertices
                || !Arc::ptr_eq(&c.nodes, nodes)
                || c.input != *input
        });
        if recreate {
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("regional parameters"),
                contents: bytemuck::bytes_of(&p),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let index = buffer(
                device,
                bytes,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDEX,
            );
            let args = buffer(
                device,
                count * 20,
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::COPY_SRC,
            );
            let flags = buffer(device, flags, wgpu::BufferUsages::STORAGE);
            let ranks = buffer(device, ranks, wgpu::BufferUsages::STORAGE);
            let offsets = buffer(device, offsets, wgpu::BufferUsages::STORAGE);
            let bind = self.make_bind(
                device,
                &uniform,
                input,
                depth,
                fine,
                coarse,
                &compiled.source,
                &compiled.map,
                &index,
                &args,
                &flags,
                &ranks,
                &offsets,
            );
            self.cached.insert(
                batch,
                Cached {
                    nodes: nodes.clone(),
                    input: input.clone(),
                    count,
                    draw_count: count,
                    vertices,
                    uniform,
                    index,
                    args,
                    bind,
                    depth: depth.clone(),
                    fine: fine.clone(),
                    coarse: coarse.clone(),
                    source: compiled.source.clone(),
                    map: compiled.map.clone(),
                    flags,
                    ranks,
                    offsets,
                },
            );
        } else {
            let c = self.cached.get_mut(&batch).unwrap();
            c.draw_count = count;
            queue.write_buffer(&c.uniform, 0, bytemuck::bytes_of(&p));
            if c.depth != *depth || c.fine != *fine || c.coarse != *coarse {
                c.depth = depth.clone();
                c.fine = fine.clone();
                c.coarse = coarse.clone();
                c.bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("regional visibility"),
                    layout: &self.layout,
                    entries: &[
                        bind_buffer(0, &c.uniform),
                        sample(1, depth),
                        bind_buffer(2, input),
                        bind_buffer(3, &c.source),
                        bind_buffer(4, &c.index),
                        bind_buffer(5, &c.args),
                        sample(6, fine),
                        sample(7, coarse),
                        bind_buffer(8, &c.map),
                        bind_buffer(9, &c.flags),
                        bind_buffer(10, &c.ranks),
                        bind_buffer(11, &c.offsets),
                    ],
                });
            }
        }
        self.active.insert(batch);
        self.stats.active = true;
        self.stats.batches += 1;
        self.stats.instances += count;
        self.stats.source_triangles += count * faces;
        self.stats.regions += count * nodes.len();
        self.stats.index_bytes += bytes as u64;
        self.stats.scratch_bytes += (flags + ranks + offsets) as u64;
        self.stats.additional_draws += count.saturating_sub(1);
        true
    }
    #[allow(clippy::too_many_arguments)]
    fn make_bind(
        &self,
        device: &wgpu::Device,
        u: &wgpu::Buffer,
        input: &wgpu::Buffer,
        depth: &wgpu::TextureView,
        fine: &wgpu::TextureView,
        coarse: &wgpu::TextureView,
        source: &wgpu::Buffer,
        map: &wgpu::Buffer,
        index: &wgpu::Buffer,
        args: &wgpu::Buffer,
        flags: &wgpu::Buffer,
        ranks: &wgpu::Buffer,
        offsets: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("regional visibility"),
            layout: &self.layout,
            entries: &[
                bind_buffer(0, u),
                sample(1, depth),
                bind_buffer(2, input),
                bind_buffer(3, source),
                bind_buffer(4, index),
                bind_buffer(5, args),
                sample(6, fine),
                sample(7, coarse),
                bind_buffer(8, map),
                bind_buffer(9, flags),
                bind_buffer(10, ranks),
                bind_buffer(11, offsets),
            ],
        })
    }
    pub fn finish(&mut self) {
        self.cached.retain(|k, _| self.active.contains(k));
    }
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.stats.active {
            return;
        }
        for (stage, pipeline) in self.pipelines.iter().enumerate() {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("regional visibility"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            for key in &self.active {
                let c = &self.cached[key];
                pass.set_bind_group(0, &c.bind, &[]);
                match stage {
                    0 => pass.dispatch_workgroups(
                        c.nodes.len().div_ceil(64) as u32,
                        c.draw_count as u32,
                        1,
                    ),
                    1 | 3 => pass.dispatch_workgroups(
                        (c.vertices / 3).div_ceil(128),
                        c.draw_count as u32,
                        1,
                    ),
                    _ => pass.dispatch_workgroups(c.draw_count as u32, 1, 1),
                }
            }
        }
    }
    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        batch: usize,
        input: &'a wgpu::Buffer,
        first: usize,
    ) -> bool {
        if !self.active.contains(&batch) {
            return false;
        }
        let c = &self.cached[&batch];
        pass.set_index_buffer(c.index.slice(..), wgpu::IndexFormat::Uint32);
        for index in 0..c.draw_count {
            pass.set_vertex_buffer(
                1,
                input.slice(((first + index) * 80) as u64..((first + index + 1) * 80) as u64),
            );
            pass.draw_indexed_indirect(&c.args, (index * 20) as u64);
        }
        true
    }
    pub fn diagnostic(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> anyhow::Result<serde_json::Value> {
        let mut kept = 0u64;
        let mut total = 0u64;
        for key in &self.active {
            let c = &self.cached[key];
            let size = (c.draw_count * 20) as u64;
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("regional diagnostic"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&c.args, 0, &read, 0, size);
            queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device.poll(wgpu::PollType::wait_indefinitely())?;
            rx.recv()??;
            let data = read.slice(..).get_mapped_range();
            let words: &[u32] = bytemuck::cast_slice(&data);
            for a in words.chunks_exact(5) {
                kept += u64::from(a[0]) / 3;
                total += u64::from(c.vertices) / 3;
            }
        }
        Ok(
            serde_json::json!({"active":self.stats.active,"source_triangles":total,"kept_triangles":kept,"rejected_triangles":total-kept,"diagnostic_readback":true}),
        )
    }
}
fn storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
fn bind_buffer(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: b.as_entire_binding(),
    }
}
fn sampled(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
fn sample(binding: u32, t: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(t),
    }
}

fn buffer(device: &wgpu::Device, size: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("regional scratch"),
        size: size as u64,
        usage,
        mapped_at_creation: false,
    })
}
