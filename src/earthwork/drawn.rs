//! Drawn earthwork: chunk meshes built lazily per detail level and water
//! surfaces, shared by the simulation and by remote views of it.
use super::{Document, Grid};
use std::sync::{Arc, OnceLock};

/// Detail levels: full, then every 2nd, 4th and 8th column.
pub const LEVELS: usize = 4;
/// Columns across the full-detail distance; each level doubles it.
const DETAIL_COLUMNS: f32 = 40.;

static NEXT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A revision no drawn chunk has used, unique across simulations and views:
/// a reset must not reuse one a renderer already holds.
pub fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// One chunk's triangles, shared with the renderer until the chunk changes;
/// the revision tells the renderer when to upload again.
#[derive(Default, Clone)]
pub struct ChunkMesh {
    grass: [OnceLock<Arc<Vec<crate::render::Vertex>>>; 2],
    pub revision: u64,
    /// Each level built the first time a view needs it.
    pub levels: [OnceLock<Arc<Vec<crate::render::Vertex>>>; LEVELS],
    pub centre: glam::Vec3,
    pub radius: f32,
}

impl ChunkMesh {
    /// A new drawn mesh for chunk `c` of `grid` (levels built lazily).
    pub fn new(grid: &Grid, c: usize) -> Self {
        let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
        let (x0, x1, z0, z1, heights) = super::chunk_heights(grid, cx, cz);
        let (low, high) = heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        let lo = grid.origin
            + glam::Vec3::new(
                (x0 as f32 + 0.5) * grid.cell,
                low,
                (z0 as f32 + 0.5) * grid.cell,
            );
        let hi = grid.origin
            + glam::Vec3::new(
                (x1 as f32 - 0.5) * grid.cell,
                high,
                (z1 as f32 - 0.5) * grid.cell,
            );
        Self {
            revision: next_revision(),
            levels: Default::default(),
            grass: Default::default(),
            centre: (lo + hi) * 0.5,
            radius: (hi - lo).length() * 0.5,
        }
    }
}

/// One chunk's water surface.
#[derive(Default, Clone)]
pub struct WaterMesh {
    pub revision: u64,
    pub centre: glam::Vec3,
    pub vertices: Arc<Vec<crate::render::Vertex>>,
}

impl WaterMesh {
    /// Static water is built once against the authored bed. Discard its
    /// temporary depth raster before handing the grid to the simulation.
    pub(crate) fn initial(grid: &mut Grid, document: &Document, mirror: bool) -> Vec<Self> {
        let Some(params) = &document.water else {
            return Vec::new();
        };
        let chunks = grid.chunks_x * grid.chunks_z;
        if !params.visual_only && !mirror {
            return vec![Self::default(); chunks];
        }
        let meshes = (0..chunks).map(|c| Self::new(grid, c, params)).collect();
        if params.visual_only {
            grid.water = Default::default();
        }
        meshes
    }

    pub fn new(grid: &Grid, c: usize, params: &super::water::Water) -> Self {
        let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
        let vertices = super::water::chunk_vertices(grid, cx, cz, params);
        let centre = vertices
            .iter()
            .fold(glam::Vec3::ZERO, |a, v| a + glam::Vec3::from(v.position))
            / vertices.len().max(1) as f32;
        Self {
            revision: next_revision(),
            centre,
            vertices: Arc::new(vertices),
        }
    }
}

/// The chunks to draw from `eye`, each at the level its distance calls for,
/// reusing `out` (the frame keeps it between frames).
pub fn draw(
    document: &Document,
    grids: &[Grid],
    meshes: &[Vec<ChunkMesh>],
    water: &[Vec<WaterMesh>],
    eye: glam::Vec3,
    out: &mut Vec<crate::render_earthwork::Chunk>,
) {
    out.clear();
    let materials = &document.materials;
    for (s, chunks) in meshes.iter().enumerate() {
        let grid = &grids[s];
        let walls = document.sites[s].walls;
        let landscape = document.sites[s].landscape.as_ref();
        if let Some(l) = landscape {
            out.push(grid.backdrop.get_or_init(|| l.backdrop(grid, s)).0.clone());
        }
        let near = grid.cell * DETAIL_COLUMNS;
        for (c, chunk) in chunks.iter().enumerate() {
            let distance = (chunk.centre.distance(eye) - chunk.radius).max(0.);
            if let Some(l) = landscape
                && distance < 32.
            {
                let tier = usize::from(distance > 10.);
                let blades = chunk.grass[tier].get_or_init(|| Arc::new(l.grass(grid, c, tier)));
                if !blades.is_empty() {
                    out.push(crate::render_earthwork::Chunk {
                        key: (1 << 59) | ((s as u64) << 32) | c as u64,
                        revision: chunk.revision * 2 + tier as u64,
                        level: tier,
                        centre: chunk.centre,
                        vertices: blades.clone(),
                    });
                }
            }
            let level = if distance < near {
                0
            } else {
                ((distance / near).log2().floor() as usize + 1).min(LEVELS - 1)
            };
            let vertices = chunk.levels[level].get_or_init(|| {
                let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
                Arc::new(super::chunk_vertices(
                    grid,
                    cx,
                    cz,
                    walls,
                    materials,
                    1 << level,
                ))
            });
            if let Some(w) = water.get(s).and_then(|m| m.get(c))
                && !w.vertices.is_empty()
            {
                out.push(crate::render_earthwork::Chunk {
                    key: crate::render_earthwork::WATER | ((s as u64) << 32) | c as u64,
                    revision: w.revision,
                    level: 0,
                    centre: w.centre,
                    vertices: w.vertices.clone(),
                });
            }
            out.push(crate::render_earthwork::Chunk {
                key: ((s as u64) << 32) | c as u64,
                // A new level is new data for the renderer too.
                revision: chunk.revision * LEVELS as u64 + level as u64,
                level,
                centre: chunk.centre,
                vertices: vertices.clone(),
            });
        }
    }
}
