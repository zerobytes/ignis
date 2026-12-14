//! Earthwork chunks: one vertex buffer per chunk, uploaded only when the
//! chunk's ground or its detail level changed, drawn with the scene and
//! shadow pipelines, nearest first.
use crate::render::Vertex;
use glam::Vec3;
use std::collections::HashMap;
use std::sync::Arc;

/// Key bit of water surface chunks.
pub const WATER: u64 = 1 << 63;

/// One chunk as the simulation built it for this view.
#[derive(Clone)]
pub struct Chunk {
    pub key: u64,
    /// Changes whenever the vertices do (ground or level).
    pub revision: u64,
    pub level: usize,
    pub centre: Vec3,
    pub vertices: Arc<Vec<Vertex>>,
}

struct Entry {
    revision: u64,
    buffer: wgpu::Buffer,
    capacity: usize,
    count: u32,
}

#[derive(Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Stats {
    pub chunks: usize,
    /// Chunks drawn at each detail level last frame.
    pub drawn_by_level: [usize; 4],
    pub drawn_vertices: usize,
    pub uploads: u64,
    pub uploaded_bytes: u64,
    pub resident_bytes: u64,
}

#[derive(Default)]
pub(crate) struct Gpu {
    entries: HashMap<u64, Entry>,
    order: Vec<u64>,
    /// Water surfaces (keys with the top bit), drawn with transparency.
    water: Vec<u64>,
    pub stats: Stats,
}

impl Gpu {
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunks: &[Chunk],
        eye: Vec3,
    ) {
        if chunks.is_empty() && self.entries.is_empty() {
            return;
        }
        let live: std::collections::HashSet<u64> = chunks.iter().map(|c| c.key).collect();
        self.entries.retain(|k, _| live.contains(k));
        self.stats.drawn_by_level = [0; 4];
        self.stats.drawn_vertices = 0;
        for c in chunks {
            self.stats.drawn_by_level[c.level.min(3)] += 1;
            self.stats.drawn_vertices += c.vertices.len();
            if self
                .entries
                .get(&c.key)
                .is_some_and(|e| e.revision == c.revision)
            {
                continue;
            }
            let needed = c.vertices.len().max(1);
            let create = |capacity: usize| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("earthwork chunk"),
                    size: (capacity * std::mem::size_of::<Vertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            let entry = self.entries.entry(c.key).or_insert_with(|| Entry {
                revision: u64::MAX,
                buffer: create(needed),
                capacity: needed,
                count: 0,
            });
            // Grow with headroom so small edits do not reallocate.
            if entry.capacity < needed {
                entry.capacity = needed + needed / 4;
                entry.buffer = create(entry.capacity);
            }
            let bytes: &[u8] = bytemuck::cast_slice(&c.vertices);
            if !bytes.is_empty() {
                queue.write_buffer(&entry.buffer, 0, bytes);
            }
            entry.count = c.vertices.len() as u32;
            entry.revision = c.revision;
            self.stats.uploads += 1;
            self.stats.uploaded_bytes += bytes.len() as u64;
        }
        // Near chunks first, so depth testing rejects hidden ground early.
        self.order.clear();
        let mut by_distance: Vec<(f32, u64)> = chunks
            .iter()
            .map(|c| (c.centre.distance_squared(eye), c.key))
            .collect();
        by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.water.clear();
        for (_, k) in by_distance {
            if k & WATER != 0 {
                self.water.push(k);
            } else {
                self.order.push(k);
            }
        }
        self.stats.chunks = chunks.len();
        self.stats.resident_bytes = self
            .entries
            .values()
            .map(|e| (e.capacity * std::mem::size_of::<Vertex>()) as u64)
            .sum();
    }

    pub fn drawn(&self) -> bool {
        !self.order.is_empty()
    }
    pub fn has_water(&self) -> bool {
        !self.water.is_empty()
    }
    /// Draws the water surfaces with the transparent pipeline already set.
    pub fn draw_water<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        Self::draw_keys(&self.entries, &self.water, pass);
    }

    /// Draws every chunk with the pipeline and bind group already set.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        Self::draw_keys(&self.entries, &self.order, pass);
    }

    fn draw_keys<'a>(
        entries: &'a HashMap<u64, Entry>,
        keys: &[u64],
        pass: &mut wgpu::RenderPass<'a>,
    ) {
        for key in keys {
            if let Some(e) = entries.get(key)
                && e.count > 0
            {
                pass.set_vertex_buffer(0, e.buffer.slice(..));
                pass.draw(0..e.count, 0..1);
            }
        }
    }
}
