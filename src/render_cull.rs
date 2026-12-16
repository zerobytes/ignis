//! GPU frustum culling of a retained instance list. When the drawn set does
//! not depend on the camera, the instance list and its batches are built once;
//! each frame a compute pass keeps the camera- and light-visible instances of
//! every chunk and writes their indirect draw arguments.
use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use std::ops::Range;

/// Most instances one job keeps; a batch is split into jobs of this size.
pub(crate) const CHUNK: u32 = 1024;
const INSTANCE_BYTES: u64 = 80;
const ARGS_BYTES: u64 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Job {
    pub start: u32,
    pub count: u32,
    /// Index count of an indexed page, vertex count otherwise.
    pub vertices: u32,
    pub indexed: u32,
    pub lo: [f32; 4],
    pub hi: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct View {
    camera: [[f32; 4]; 4],
    shadow: [[f32; 4]; 4],
    flags: [u32; 4],
}

struct Resources {
    instances: usize,
    jobs: usize,
    job_buffer: wgpu::Buffer,
    camera_out: wgpu::Buffer,
    shadow_out: wgpu::Buffer,
    args: wgpu::Buffer,
}

#[derive(Default, Clone, serde::Serialize)]
pub(crate) struct Stats {
    pub active: bool,
    pub jobs: usize,
    pub instances: usize,
    pub rebuilds: u64,
}

pub(crate) struct Cull {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    view: wgpu::Buffer,
    resources: Option<Resources>,
    bind: Option<wgpu::BindGroup>,
    /// Per batch: the jobs that draw it, empty when the batch is drawn whole.
    batches: Vec<Range<usize>>,
    starts: Vec<u32>,
    counts: Vec<u32>,
    pub enabled: bool,
    pub stats: Stats,
}

impl Cull {
    pub fn new(device: &wgpu::Device) -> Self {
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = crate::render_pipelines::bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("instance cull"),
                entries: &[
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
                    storage(1, true),
                    storage(2, true),
                    storage(3, false),
                    storage(4, false),
                    storage(5, false),
                ],
            },
        );
        let pipeline_layout = crate::render_pipelines::pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("instance cull"),
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            },
        );
        let shader = crate::render_pipelines::shader(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("instance cull"),
                source: wgpu::ShaderSource::Wgsl(include_str!("render_cull.wgsl").into()),
            },
        );
        let pipeline = crate::render_pipelines::compute(
            device,
            &wgpu::ComputePipelineDescriptor {
                label: Some("instance cull"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            },
        );
        let view = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instance cull view"),
            size: std::mem::size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            view,
            resources: None,
            bind: None,
            batches: vec![],
            starts: vec![],
            counts: vec![],
            enabled: std::env::var("IGNIS_GPU_CULL").map_or(true, |v| v != "0"),
            stats: Stats::default(),
        }
    }

    pub fn active(&self) -> bool {
        self.stats.active
    }

    pub fn deactivate(&mut self) {
        self.stats.active = false;
        self.batches.clear();
    }

    /// Splits each culled batch into jobs and binds the retained instances.
    /// `batches` gives, per batch, its instance range and the job template
    /// (local bounds, vertex count, indexing), or None to draw it whole.
    /// Returns false, leaving culling off, when the device cannot hold it.
    pub fn build(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &wgpu::Buffer,
        instances: usize,
        batches: impl Iterator<Item = (Range<usize>, Option<Job>)>,
    ) -> bool {
        self.deactivate();
        let mut jobs = vec![];
        self.starts.clear();
        self.counts.clear();
        for (range, template) in batches {
            let first = jobs.len();
            if let Some(template) = template {
                let mut start = range.start;
                while start < range.end {
                    let count = (range.end - start).min(CHUNK as usize);
                    jobs.push(Job {
                        start: start as u32,
                        count: count as u32,
                        ..template
                    });
                    self.starts.push(start as u32);
                    self.counts.push(count as u32);
                    start += count;
                }
            }
            self.batches.push(first..jobs.len());
        }
        let limits = device.limits();
        let bytes = instances as u64 * INSTANCE_BYTES;
        if jobs.is_empty()
            || bytes > limits.max_storage_buffer_binding_size as u64
            || bytes > limits.max_buffer_size
            || jobs.len() > 65535 * 65535
            || source.size() < bytes
        {
            self.batches.clear();
            return false;
        }
        let fits = self
            .resources
            .as_ref()
            .is_some_and(|r| r.instances >= instances && r.jobs >= jobs.len());
        if !fits {
            let buffer = |label, size: u64, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: size.max(16),
                    usage,
                    mapped_at_creation: false,
                })
            };
            let out = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX;
            let job_buffer = buffer(
                "instance cull jobs",
                (jobs.len() * std::mem::size_of::<Job>()) as u64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            );
            let camera_out = buffer("camera culled instances", bytes, out);
            let shadow_out = buffer("light culled instances", bytes, out);
            let args = buffer(
                "instance cull arguments",
                jobs.len() as u64 * 2 * ARGS_BYTES,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT,
            );
            self.resources = Some(Resources {
                instances,
                jobs: jobs.len(),
                job_buffer,
                camera_out,
                shadow_out,
                args,
            });
        }
        let r = self.resources.as_ref().unwrap();
        // The arrays' lengths tell the shader how many jobs there are.
        let job_bytes = (jobs.len() * std::mem::size_of::<Job>()) as u64;
        queue.write_buffer(&r.job_buffer, 0, bytemuck::cast_slice(&jobs));
        self.bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("instance cull"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.view.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: whole(source, bytes),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: whole(&r.job_buffer, job_bytes),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: whole(&r.camera_out, bytes),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: whole(&r.shadow_out, bytes),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: whole(&r.args, jobs.len() as u64 * 2 * ARGS_BYTES),
                },
            ],
        }));
        self.stats = Stats {
            active: true,
            jobs: jobs.len(),
            instances,
            rebuilds: self.stats.rebuilds + 1,
        };
        true
    }

    pub fn update(&self, queue: &wgpu::Queue, camera: Mat4, shadow: Option<Mat4>) {
        if !self.stats.active {
            return;
        }
        let view = View {
            camera: camera.to_cols_array_2d(),
            shadow: shadow.unwrap_or(Mat4::IDENTITY).to_cols_array_2d(),
            flags: [u32::from(shadow.is_some()), 0, 0, 0],
        };
        queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&view));
    }

    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.stats.active {
            return;
        }
        let Some(bind) = &self.bind else {
            return;
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("instance cull"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind, &[]);
        let jobs = self.stats.jobs as u32;
        pass.dispatch_workgroups(jobs.min(65535), jobs.div_ceil(65535), 1);
    }

    /// Jobs of batch `index`, empty when it is drawn whole.
    pub fn jobs(&self, index: usize) -> Range<usize> {
        if !self.stats.active {
            return 0..0;
        }
        self.batches.get(index).cloned().unwrap_or(0..0)
    }

    /// Instances buffer slice and argument offset of job `job` for a view.
    pub fn job(&self, job: usize, shadow: bool) -> (wgpu::BufferSlice<'_>, &wgpu::Buffer, u64) {
        let r = self.resources.as_ref().unwrap();
        let out = if shadow { &r.shadow_out } else { &r.camera_out };
        let start = self.starts[job] as u64 * INSTANCE_BYTES;
        let end = start + self.counts[job] as u64 * INSTANCE_BYTES;
        let offset = if shadow {
            (self.stats.jobs + job) as u64
        } else {
            job as u64
        } * ARGS_BYTES;
        (out.slice(start..end), &r.args, offset)
    }
}

fn whole(buffer: &wgpu::Buffer, size: u64) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: wgpu::BufferSize::new(size),
    })
}
