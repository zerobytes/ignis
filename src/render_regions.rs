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
    metric: f32,
    leaves: u32,
    index_stride: u32,
    batch: u32,
}
pub(crate) struct Compiled {
    pub nodes: Arc<Vec<crate::horizon_lod::Region>>,
    source: wgpu::Buffer,
    pub seed: Option<wgpu::Buffer>,
    tree: Arc<Vec<crate::horizon_lod::Region>>,
    roots: usize,
    leaves: usize,
}
impl Compiled {
    pub fn new(
        device: &wgpu::Device,
        r: &crate::horizon_lod::RegionSource,
        asset: &crate::meshes::Asset,
        indexed: bool,
    ) -> Option<Self> {
        let limits = device.limits();
        let storage = u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
        let ordered = if r.ordered.is_empty() {
            Arc::new(crate::horizon_lod::ordered_geometry(asset))
        } else {
            r.ordered.clone()
        };
        let mut roots = 0usize;
        let mut heap = Vec::<crate::horizon_lod::Region>::new();
        let mut at = 0usize;
        let mut leaf = 0u32;
        while at < ordered.len() {
            let end = if ordered[at].count == 0 {
                ordered[at].first as usize
            } else {
                at + 1
            };
            if end <= at || end > ordered.len() {
                return None;
            }
            let leaves: Vec<_> = ordered[at..end]
                .iter()
                .filter(|n| n.count != 0)
                .copied()
                .collect();
            let count = leaves.len();
            if count == 0 || count > 256 {
                return None;
            }
            let capacity = count.next_power_of_two();
            if end < ordered.len() && count != 256 {
                return None;
            }
            let base = heap.len();
            let empty = crate::horizon_lod::Region {
                lo: [0.; 3],
                hi: [0.; 3],
                first: 0,
                count: u32::MAX,
            };
            heap.resize(base + capacity * 2 - 1, empty);
            heap[base + capacity - 1..base + capacity - 1 + count].copy_from_slice(&leaves);
            for local in (0..capacity - 1).rev() {
                let left = heap[base + local * 2 + 1];
                let right = heap[base + local * 2 + 2];
                let mut node = if left.count == u32::MAX { right } else { left };
                if node.count != u32::MAX {
                    if left.count != u32::MAX && right.count != u32::MAX {
                        for axis in 0..3 {
                            node.lo[axis] = left.lo[axis].min(right.lo[axis]);
                            node.hi[axis] = left.hi[axis].max(right.hi[axis]);
                        }
                    }
                    node.count = 0;
                }
                heap[base + local] = node;
            }
            roots += 1;
            leaf += count as u32;
            at = end;
        }
        if heap.len() as u64 * 32 > storage {
            return None;
        }
        let ordered = Arc::new(heap);
        let source = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("compiled spatial regions"),
            contents: bytemuck::cast_slice(ordered.as_slice()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        // A bounded cold seed set, not a per-frame scan of all spatial leaves.
        // Every seed is still an exact subset of source triangles/coverage.
        let mut indices = Vec::<u32>::new();
        let mut seeds = Vec::new();
        if !indexed {
            for rnode in r.nodes.iter().step_by(r.nodes.len().div_ceil(256).max(1)) {
                let mut node = *rnode;
                node.first = indices.len() as u32;
                for face in
                    &r.face_ids[rnode.first as usize / 3..(rnode.first + rnode.count) as usize / 3]
                {
                    indices.extend([*face * 3, *face * 3 + 1, *face * 3 + 2]);
                }
                seeds.push(node);
            }
        }
        let seed = (!indices.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("exact source seed indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            })
        });
        Some(Self {
            nodes: Arc::new(seeds),
            tree: ordered,
            roots,
            leaves: leaf as usize,
            source,
            seed,
        })
    }
    pub fn scratch_bytes(&self, count: usize) -> usize {
        count.saturating_mul((self.leaves + self.roots) * 16)
    }
    pub fn bytes(&self) -> u64 {
        self.source.size() + self.seed.as_ref().map_or(0, wgpu::Buffer::size)
    }
}
struct Cached {
    nodes: Arc<Vec<crate::horizon_lod::Region>>,
    input: wgpu::Buffer,
    source_indices: wgpu::Buffer,
    object_args: wgpu::Buffer,
    depth: wgpu::TextureView,
    fine: wgpu::TextureView,
    coarse: wgpu::TextureView,
    source: wgpu::Buffer,
    flags: wgpu::Buffer,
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
    pub hierarchy_before_faces: bool,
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
            storage(11, true),
        ];
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("regional visibility"),
            entries: &entries,
        });
        let pipeline_layout = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("regional visibility"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let module = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("regional visibility"),
            source: wgpu::ShaderSource::Wgsl(include_str!("region_visibility.wgsl").into()),
        });
        let pipelines = [
            "prepare_roots",
            "traverse",
            "prefix_roots",
            "scatter_visible",
        ]
        .map(|entry| {
            crate::render_pipelines::compute(device, &wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[(
                        "dispatch_limit",
                        device.limits().max_compute_workgroups_per_dimension as f64,
                    )],
                    ..Default::default()
                },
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
        object_args: &wgpu::Buffer,
        source_indices: Option<(&wgpu::Buffer, wgpu::IndexFormat)>,
        depth: &wgpu::TextureView,
        fine: &wgpu::TextureView,
        coarse: &wgpu::TextureView,
        first: usize,
        count: usize,
        vertices: u32,
        vp: glam::Mat4,
        width: u32,
        height: u32,
        parameters: [f32; 3],
    ) -> bool {
        let (source_indices, index_stride) = source_indices
            .map_or((&compiled.source, 0u32), |(b, f)| {
                (b, if f == wgpu::IndexFormat::Uint16 { 2 } else { 4 })
            });
        let nodes = &compiled.tree;
        let faces = vertices as usize / 3;
        let roots = compiled.roots;
        let leaves = compiled.leaves;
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
        let flags = count * leaves * 16;
        let offsets = count * roots * 16;
        if count == 0
            || count > limits.max_compute_workgroups_per_dimension as usize
            || roots > limits.max_compute_workgroups_per_dimension as usize
            || (count * leaves)
                .div_ceil(limits.max_compute_workgroups_per_dimension.min(256) as usize)
                > limits.max_compute_workgroups_per_dimension as usize
            || source_indices.size() > maximum
            || [bytes, flags, offsets, count * 20 + 12]
                .iter()
                .any(|n| *n as u64 > maximum)
        {
            return false;
        }
        let p = Params {
            vp: vp.to_cols_array_2d(),
            view: [width as f32, height as f32, parameters[0], parameters[1]],
            config: [first as u32, count as u32, roots as u32, vertices],
            metric: parameters[2],
            leaves: leaves as u32,
            index_stride,
            batch: batch as u32,
        };
        let recreate = self.cached.get(&batch).is_none_or(|c| {
            c.count < count
                || c.vertices != vertices
                || !Arc::ptr_eq(&c.nodes, nodes)
                || c.input != *input
                || c.source_indices != *source_indices
                || c.object_args != *object_args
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
                count * 20 + 12,
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::COPY_SRC,
            );
            let flags = buffer(device, flags, wgpu::BufferUsages::STORAGE);
            let offsets = buffer(device, offsets, wgpu::BufferUsages::STORAGE);
            let bind = self.make_bind(
                device,
                &uniform,
                input,
                depth,
                fine,
                coarse,
                &compiled.source,
                object_args,
                &index,
                &args,
                &flags,
                &offsets,
                source_indices,
            );
            self.cached.insert(
                batch,
                Cached {
                    nodes: nodes.clone(),
                    input: input.clone(),
                    source_indices: source_indices.clone(),
                    object_args: object_args.clone(),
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
                    flags,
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
                        bind_buffer(8, &c.object_args),
                        bind_buffer(9, &c.flags),
                        bind_buffer(10, &c.offsets),
                        bind_buffer(11, &c.source_indices),
                    ],
                });
            }
        }
        self.active.insert(batch);
        self.stats.active = true;
        self.stats.hierarchy_before_faces = true;
        self.stats.batches += 1;
        self.stats.instances += count;
        self.stats.source_triangles += count * faces;
        self.stats.regions += count * nodes.len();
        self.stats.index_bytes += bytes as u64;
        self.stats.scratch_bytes += (flags + offsets) as u64;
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
        object_args: &wgpu::Buffer,
        index: &wgpu::Buffer,
        args: &wgpu::Buffer,
        flags: &wgpu::Buffer,
        offsets: &wgpu::Buffer,
        source_indices: &wgpu::Buffer,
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
                bind_buffer(8, object_args),
                bind_buffer(9, flags),
                bind_buffer(10, offsets),
                bind_buffer(11, source_indices),
            ],
        })
    }
    pub fn finish(&mut self) {
        self.cached.retain(|k, _| self.active.contains(k));
    }
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mut timing: Option<&mut crate::render::gpu_timing::Timing>,
    ) {
        if !self.stats.active {
            return;
        }
        for (stage, pipeline) in self.pipelines.iter().enumerate() {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("regional visibility"),
                timestamp_writes: timing.as_deref_mut().map(|t| {
                    t.compute(
                        [
                            "hierarchy_dispatch",
                            "hierarchy_traverse",
                            "hierarchy_prefix",
                            "hierarchy_emit",
                        ][stage],
                    )
                }),
            });
            pass.set_pipeline(pipeline);
            for key in &self.active {
                let c = &self.cached[key];
                pass.set_bind_group(0, &c.bind, &[]);
                match stage {
                    0 | 2 => pass.dispatch_workgroups(1, 1, 1),
                    _ => pass.dispatch_workgroups_indirect(&c.args, (c.draw_count * 20) as u64),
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
        let mut dispatched_leaf_workgroups = 0u64;
        for key in &self.active {
            let c = &self.cached[key];
            let size = (c.draw_count * 20 + 12) as u64;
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
            dispatched_leaf_workgroups += u64::from(words[c.draw_count * 5])
                * u64::from(words[c.draw_count * 5 + 1]);
            for a in words[..c.draw_count * 5].chunks_exact(5) {
                kept += u64::from(a[0]) / 3;
                total += u64::from(c.vertices) / 3;
            }
        }
        Ok(
            serde_json::json!({"active":self.stats.active,"source_triangles":total,"kept_triangles":kept,"rejected_triangles":total-kept,"dispatched_leaf_workgroups":dispatched_leaf_workgroups,"source_face_scan":false,"diagnostic_readback":true}),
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
            view_dimension: if binding == 7 {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            },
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
