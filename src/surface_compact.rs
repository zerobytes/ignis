//! Stable GPU removal of continuous surface occurrences with no visible organs.
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use std::ops::Range;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Control {
    eye: [f32; 3],
    blocks: u32,
    ranges: [[u32; 4]; 6],
    organs: [[u32; 4]; 6],
    arena: [u32; 4],
}
#[derive(Clone, Default, serde::Serialize)]
pub struct Stats {
    pub active: bool,
    pub candidate_occurrences: u64,
    pub candidate_triangles: u64,
    pub candidate_per_level: [u64; 6],
    pub candidate_vertices: u64,
    pub organ_predicates_upper_bound: u64,
    pub cached_organ_visibility: bool,
    pub gpu_bytes: u64,
    pub last_capture: Option<serde_json::Value>,
}
pub(crate) struct Compact {
    pub output: wgpu::Buffer,
    pub control: wgpu::Buffer,
    pub args: wgpu::Buffer,
    bind: wgpu::BindGroup,
    empty: wgpu::BindGroup,
    pipelines: [wgpu::ComputePipeline; 3],
    params: Control,
    vertex_counts: [u32; 6],
    pub stats: Stats,
}
fn layouts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
        let mut entries = Vec::new();
        for b in [0, 2, 4, 5, 6, 7, 8, 9, 10, 11] {
            let uniform = b == 2 || b == 11;
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: b,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: if uniform {
                        wgpu::BufferBindingType::Uniform
                    } else {
                        wgpu::BufferBindingType::Storage {
                            read_only: ![6, 7, 8, 9].contains(&b),
                        }
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        }
        let layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("surface compact compute data"),
            entries: &entries,
        });
        let empty_layout = crate::render_pipelines::bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("surface compact empty scene"),
            entries: &[],
        });
    (layout, empty_layout)
}
/// The selection layouts and compute pipelines; run inside an error scope.
#[allow(clippy::type_complexity)]
fn pipelines(
    device: &wgpu::Device,
) -> Option<((wgpu::BindGroupLayout, wgpu::BindGroupLayout), [wgpu::ComputePipeline; 3])> {
    let (layout, empty_layout) = layouts(device);
        let header = include_str!("surface_field.wgsl")
            .split("fn field_surface(")
            .next()?;
        let shader = crate::render_pipelines::shader(device, wgpu::ShaderModuleDescriptor {
            label: Some("early stable surface selection"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}",
                    crate::render_wind::SOURCE,
                    header,
                    include_str!("surface_compact.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = crate::render_pipelines::pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("surface compact compute layout"),
            bind_group_layouts: &[&empty_layout, &layout],
            push_constant_ranges: &[],
        });
        let pipelines = ["select_roots", "prefix_blocks", "scatter_roots"].map(|entry| {
            crate::render_pipelines::compute(device, &wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        });
    Some(((layout, empty_layout), pipelines))
}
/// Precompiles the selection passes; failures are left to the first real use.
pub(crate) fn warm(device: &wgpu::Device) {
    let _ = crate::render_pipelines::of(device).checked(|| pipelines(device));
}
impl Compact {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        heights: &wgpu::Buffer,
        params: &wgpu::Buffer,
        mask: &wgpu::Buffer,
        commands: &wgpu::Buffer,
        metadata: &[crate::surface_field::BladeVertex],
        levels: &[[u32; 4]; 6],
        ranges: &[Range<u32>; 6],
        source_indices: &[u32],
        capacity: u32,
    ) -> Option<Self> {
        use wgpu::util::DeviceExt;
        let limits = device.limits();
        let roots = u64::from(capacity).checked_mul(256)?;
        let output_bytes = roots.checked_mul(4)?;
        if capacity == 0
            || capacity > limits.max_compute_workgroups_per_dimension
            || output_bytes > u64::from(limits.max_storage_buffer_binding_size)
            || output_bytes > limits.max_buffer_size
            || limits.max_storage_buffers_per_shader_stage < 8
            || limits.max_compute_invocations_per_workgroup < 256
            || std::env::var("IGNIS_HORIZON_FIELD_COMPACT").as_deref() == Ok("0")
        {
            return None;
        }
        let mut organs = Vec::<[u32; 2]>::new();
        let mut organ_ranges = [[0; 4]; 6];
        let mut dense_maps = Vec::<u32>::new();
        let mut mask_words = 0u32;
        let vertex_counts = levels.map(|l| l[1]);
        for (level, l) in levels.iter().enumerate() {
            let start = organs.len() as u32;
            let end = l[0].checked_add(l[1])?;
            let mut ids = std::collections::BTreeMap::<u32, u32>::new();
            for a in metadata.get(l[0] as usize..end as usize)? {
                if !a.root[3].is_finite() || a.root[3] < 0. {
                    return None;
                }
                *ids.entry(a.root[3] as u32).or_default() += 1;
            }
            if ids.is_empty() {
                return None;
            }
            let mut unsafe_ids = std::collections::BTreeSet::new();
            for t in source_indices
                .get(ranges[level].start as usize..ranges[level].end as usize)?
                .chunks_exact(3)
            {
                let a = metadata.get(l[0] as usize + t[0] as usize)?.root[3] as u32;
                let b = metadata.get(l[0] as usize + t[1] as usize)?.root[3] as u32;
                let c = metadata.get(l[0] as usize + t[2] as usize)?.root[3] as u32;
                if a != b || a != c {
                    unsafe_ids.extend([a, b, c]);
                }
            }
            let count = ids.len() as u32;
            let mut map = u32::MAX;
            let length = usize::try_from(*ids.last_key_value()?.0)
                .ok()?
                .checked_add(1)?;
            if ids.keys().any(|id| !unsafe_ids.contains(id))
                && dense_maps.len().checked_add(length)?.checked_add(1)?
                    <= metadata.len().saturating_mul(8).saturating_add(4096)
            {
                map = dense_maps.len() as u32;
                dense_maps.push(length as u32);
                dense_maps.resize(dense_maps.len() + length, 0);
                for (i, id) in ids.keys().enumerate() {
                    if !unsafe_ids.contains(id) {
                        dense_maps[map as usize + 1 + *id as usize] = i as u32 + 1;
                    }
                }
                mask_words = mask_words.max(count.div_ceil(32));
            }
            organs.extend(ids.into_iter().map(|(id, count)| [id, count]));
            organ_ranges[level] = [start, count, l[0], map];
        }
        let cached_bytes = roots
            .checked_mul(u64::from(mask_words))?
            .checked_mul(4)?
            .checked_add(dense_maps.len() as u64 * 4)?
            .checked_add(output_bytes)?;
        if cached_bytes > u64::from(limits.max_storage_buffer_binding_size)
            || cached_bytes > limits.max_buffer_size
        {
            mask_words = 0;
            dense_maps.clear();
            for r in &mut organ_ranges {
                r[3] = u32::MAX;
            }
        }
        let root_start = dense_maps.len() as u32;
        let visibility_start = u64::from(root_start).checked_add(roots)?;
        let output_bytes = visibility_start
            .checked_add(roots.checked_mul(u64::from(mask_words))?)?
            .checked_mul(4)?;
        let make = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let output = make(
            "compact surface occurrences",
            output_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        if !dense_maps.is_empty() {
            queue.write_buffer(&output, 0, bytemuck::cast_slice(&dense_maps));
        }
        let scratch = make(
            "packed local surface roots",
            roots,
            wgpu::BufferUsages::STORAGE,
        );
        let counts = make(
            "stable surface block prefixes",
            u64::from(capacity) * 16,
            wgpu::BufferUsages::STORAGE,
        );
        let args = make(
            "selected surface draws",
            192,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_SRC,
        );
        let control = make(
            "surface selection controls",
            std::mem::size_of::<Control>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let ids = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("surface organ identities"),
            contents: bytemuck::cast_slice(&organs),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let (layout, empty_layout) = layouts(device);
        let empty = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface compact empty scene"),
            layout: &empty_layout,
            entries: &[],
        });
        let buffers = [
            (0, heights),
            (2, params),
            (4, mask),
            (5, commands),
            (6, &scratch),
            (7, &counts),
            (8, &output),
            (9, &args),
            (10, &ids),
            (11, &control),
        ];
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface compact inputs and outputs"),
            layout: &layout,
            entries: &buffers.map(|(binding, b)| wgpu::BindGroupEntry {
                binding,
                resource: b.as_entire_binding(),
            }),
        });
        let pipelines = match crate::render_pipelines::of(device).checked(|| pipelines(device)) {
            Ok(Some(pipelines)) => pipelines.1,
            Ok(None) => return None,
            Err(error) => {
                eprintln!("Horizon surface selection unavailable: {error}");
                return None;
            }
        };
        let mut params = Control {
            eye: [0.; 3],
            blocks: 0,
            ranges: [[0; 4]; 6],
            organs: organ_ranges,
            arena: [
                root_start,
                visibility_start as u32,
                mask_words,
                roots as u32,
            ],
        };
        for (i, r) in ranges.iter().enumerate() {
            params.ranges[i] = [0, 0, r.start, r.len() as u32];
        }
        queue.write_buffer(&control, 0, bytemuck::bytes_of(&params));
        let bytes = output_bytes
            + roots
            + u64::from(capacity) * 16
            + 192
            + std::mem::size_of::<Control>() as u64
            + organs.len() as u64 * 8;
        Some(Self {
            output,
            control,
            args,
            bind,
            empty,
            pipelines,
            params,
            vertex_counts,
            stats: Stats {
                cached_organ_visibility: mask_words > 0,
                gpu_bytes: bytes,
                ..Default::default()
            },
        })
    }
    pub fn prepare(&mut self, queue: &wgpu::Queue, eye: [f32; 3], ranges: &[Range<u32>; 6]) {
        self.params.eye = eye;
        self.params.blocks = 0;
        let mut triangles = 0u64;
        let mut vertices = 0u64;
        let mut predicates = 0u64;
        for (i, r) in ranges.iter().enumerate() {
            self.params.ranges[i][0] = r.start;
            self.params.ranges[i][1] = r.len() as u32;
            self.params.blocks += r.len() as u32;
            let occurrences = r.len() as u64 * 256;
            self.stats.candidate_per_level[i] = occurrences;
            vertices += occurrences * u64::from(self.vertex_counts[i]);
            predicates += occurrences * u64::from(self.params.organs[i][1]);
            triangles += r.len() as u64 * 256 * u64::from(self.params.ranges[i][3]) / 3;
        }
        self.stats.candidate_occurrences = u64::from(self.params.blocks) * 256;
        self.stats.candidate_triangles = triangles;
        // Selection must amortize three dispatches. Small views keep the original path.
        self.stats.candidate_vertices = vertices;
        self.stats.organ_predicates_upper_bound = predicates;
        self.stats.active = triangles >= 1_000_000 && predicates.saturating_mul(8) < vertices;
        self.stats.last_capture = None;
        if self.stats.active {
            queue.write_buffer(&self.control, 0, bytemuck::bytes_of(&self.params));
        }
    }
    pub fn encode_stage(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        stage: usize,
        timing: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) {
        if !self.stats.active {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(["surface_select", "surface_prefix", "surface_scatter"][stage]),
            timestamp_writes: timing,
        });
        pass.set_pipeline(&self.pipelines[stage]);
        pass.set_bind_group(0, &self.empty, &[]);
        pass.set_bind_group(1, &self.bind, &[]);
        pass.dispatch_workgroups(if stage == 1 { 6 } else { self.params.blocks }, 1, 1);
    }
    pub fn diagnostic(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
        if !self.stats.active {
            return Ok(());
        }
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("surface selected draw diagnostic"),
            size: 192,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.args, 0, &read, 0, 192);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })?;
        rx.recv()??;
        let bytes = read.slice(..).get_mapped_range();
        let words: &[u32] = bytemuck::cast_slice(&bytes);
        let mut occurrences = 0u64;
        let mut triangles = 0u64;
        let mut per_level = Vec::new();
        let mut full_vertices = 0u64;
        let mut heavy_vertices = 0u64;
        for (level, a) in words.chunks_exact(8).enumerate() {
            full_vertices += u64::from(a[1]) * u64::from(self.vertex_counts[level]);
            heavy_vertices += u64::from(a[6]) | (u64::from(a[7]) << 32);
            occurrences += u64::from(a[1]);
            triangles += u64::from(a[0]) / 3 * u64::from(a[1]);
            per_level.push(a[1]);
        }
        self.stats.last_capture = Some(
            serde_json::json!({"selected_occurrences":occurrences,"selected_triangles":triangles,"per_level":per_level,"selected_template_vertices":full_vertices,"heavy_template_vertices":heavy_vertices,"early_hidden_template_vertices":full_vertices-heavy_vertices,"diagnostic_readback":true}),
        );
        Ok(())
    }
}
