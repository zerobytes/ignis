//! The world wind grid as a shared renderer resource.
//!
//! Each frame the renderer samples the world wind (`wind::grid`) around the
//! camera and uploads it here. Any pipeline that bends with the wind adds
//! [`layout`] as bind group 2, prepends `render_wind.wgsl` to its shader and
//! calls `wind_at(position)`. The layout is fixed, so declaring it in a
//! system's warmup compiles every consumer before play; nothing here builds a
//! pipeline.
use crate::wind::grid;
use bytemuck::{Pod, Zeroable};
use std::time::Instant;

pub const SOURCE: &str = concat!(
    include_str!("render_wind.wgsl"),
    "\n",
    include_str!("wind/adaptive.wgsl")
);
/// The bind group index consumers place the grid at.
pub const GROUP: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
struct Params {
    corner: [f32; 4],
    cells: [u32; 4],
    spacing: [f32; 4],
    origin: [f32; 4],
    rotation: [[f32; 4]; 3],
    bounds: [f32; 4],
}

use crate::wind::emitters::{SHADER_EMITTERS, ShaderRow};
/// The emitters `wind_at` evaluates per sample (`WindEmitters`).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Emitters {
    count: [u32; 4],
    items: [ShaderRow; SHADER_EMITTERS],
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    pub active: bool,
    pub cells: [u32; 3],
    pub spacing_meters: [f32; 2],
    pub corner: [f32; 3],
    pub gpu_bytes: u64,
    /// Field terms evaluated by the last refresh.
    pub field_terms: usize,
    pub last_sample_ms: f64,
    /// Emitters evaluated per sample in the shader (left out of the grid).
    pub shader_emitters: usize,
    pub refreshes: u64,
    /// Frames that reused the uploaded grid: same field, time and corner.
    pub reuses: u64,
}

pub(crate) fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    crate::render_pipelines::bind_group_layout(
        device,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("world wind grid"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform),
                entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(2, wgpu::BufferBindingType::Uniform),
            ],
        },
    )
}

pub(crate) struct Gpu {
    params: wgpu::Buffer,
    velocities: wgpu::Buffer,
    emitters: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    uploaded: Params,
    /// Field identity, time, placement and corner of the uploaded samples.
    stamp: Option<(u64, [u64; 7], [u32; 3])>,
    // Prevent address reuse across several field replacements at one tick.
    field: std::sync::Weak<crate::wind::CompiledField>,
    scratch: Vec<[f32; 4]>,
    atlas: std::sync::Weak<crate::wind::adaptive::Atlas>,
    pub stats: Stats,
}

impl Gpu {
    pub fn new(device: &wgpu::Device) -> Self {
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world wind grid params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let velocities = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world wind grid velocities"),
            size: (grid::BYTES + 16 * crate::wind::adaptive::ROWS) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let emitters = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world wind emitters"),
            size: std::mem::size_of::<Emitters>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world wind grid"),
            layout: &layout(device),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: velocities.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: emitters.as_entire_binding(),
                },
            ],
        });
        Self {
            params,
            velocities,
            emitters,
            bind_group,
            // Buffers start zeroed: an inactive grid.
            uploaded: Params::zeroed(),
            stamp: None,
            field: Default::default(),
            scratch: Vec::new(),
            atlas: Default::default(),
            stats: Stats {
                cells: [grid::SIDE, grid::LAYERS, grid::SIDE],
                spacing_meters: [grid::SPACING_METERS, grid::LAYER_METERS],
                gpu_bytes: (grid::BYTES
                    + 16 * crate::wind::adaptive::ROWS
                    + std::mem::size_of::<Params>()
                    + std::mem::size_of::<Emitters>()) as u64,
                ..Default::default()
            },
        }
    }
    /// Samples the frame's wind around the camera, unless the uploaded grid
    /// already holds the same field, time and corner.
    pub fn update(
        &mut self,
        queue: &wgpu::Queue,
        source: Option<&grid::Source>,
        camera: glam::Vec3,
    ) {
        let Some(source) = source else {
            self.stamp = None;
            self.stats.active = false;
            self.write_params(queue, Params::zeroed());
            if self.stats.shader_emitters > 0 {
                queue.write_buffer(&self.emitters, 0, bytemuck::bytes_of(&Emitters::zeroed()));
                self.stats.shader_emitters = 0;
            }
            return;
        };
        let corner = grid::Source::corner(camera);
        let stamp = (
            source.time.to_bits(),
            [
                source.origin.x,
                source.origin.y,
                source.origin.z,
                source.rotation.x,
                source.rotation.y,
                source.rotation.z,
                source.rotation.w,
            ]
            .map(f64::to_bits),
            corner.to_array().map(f32::to_bits),
        );
        self.stats.active = true;
        let field = std::sync::Arc::downgrade(&source.field);
        if self.stamp == Some(stamp) && self.field.ptr_eq(&field) {
            self.stats.reuses += 1;
            return;
        }
        let start = Instant::now();
        // Emitters near the camera are evaluated per sample in the shader
        // (a blower is far finer than a grid cell); the grid leaves them out.
        let (rows, skip) = source.emitter_rows(camera);
        if !rows.is_empty() || self.stats.shader_emitters > 0 {
            let mut block = Emitters::zeroed();
            block.count[0] = rows.len() as u32;
            block.items[..rows.len()].copy_from_slice(&rows);
            queue.write_buffer(&self.emitters, 0, bytemuck::bytes_of(&block));
            self.stats.shader_emitters = rows.len();
        }
        let mut bounds = [0.; 4];
        if let Some(a) = &source.field.local {
            bounds = a.bounds();
            let stamp = std::sync::Arc::downgrade(a);
            if !self.atlas.ptr_eq(&stamp) {
                queue.write_buffer(
                    &self.velocities,
                    grid::BYTES as u64,
                    bytemuck::cast_slice(&a.rows),
                );
                self.atlas = stamp;
            }
        }
        source.sample(corner, &mut self.scratch, skip);
        queue.write_buffer(&self.velocities, 0, bytemuck::cast_slice(&self.scratch));
        self.write_params(
            queue,
            Params {
                corner: [corner.x, corner.y, corner.z, grid::SPACING_METERS],
                cells: [grid::SIDE, grid::LAYERS, grid::SIDE, 1],
                spacing: [grid::LAYER_METERS, 0., 0., 0.],
                bounds,
                origin: source.origin.as_vec3().extend(0.).to_array(),
                rotation: glam::Mat3::from_quat(source.rotation.as_quat())
                    .to_cols_array_2d()
                    .map(|a| [a[0], a[1], a[2], 0.]),
            },
        );
        self.stamp = Some(stamp);
        self.field = field;
        self.stats.corner = corner.to_array();
        self.stats.field_terms = source.work();
        self.stats.last_sample_ms = start.elapsed().as_secs_f64() * 1e3;
        self.stats.refreshes += 1;
    }
    fn write_params(&mut self, queue: &wgpu::Queue, params: Params) {
        if self.uploaded != params {
            queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
            self.uploaded = params;
        }
    }
}
