//! Earthwork as a host shares it with remote views: the chunks whose ground
//! or water differs from the document, each with the host's revisions, and
//! the drawn copy a remote client keeps from them. Remote views draw the
//! ground; they do not simulate it.
use super::{
    Document, Grid, chunk_range, decode_chunk,
    drawn::{ChunkMesh, WaterMesh},
    encode_chunk,
};
use crate::model::{Result, invalid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most chunk bytes one feed message carries; the rest follows in the
/// next one.
pub const MAX_FEED_BYTES: usize = 4 * 1024 * 1024;

/// One chunk as a remote view needs it. A revision is the host's; a newer
/// one replaces an older, and 0 means the document's own.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ChunkState {
    pub site: u16,
    pub chunk: u32,
    pub ground_revision: u64,
    pub water_revision: u64,
    /// Encoded columns, when the ground differs from the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    /// Encoded water depths; none with a water revision means dry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<String>,
}

impl ChunkState {
    pub fn bytes(&self) -> usize {
        64 + self.ground.as_ref().map_or(0, String::len)
            + self.water.as_ref().map_or(0, String::len)
            + self.components.iter().map(String::len).sum::<usize>()
            + self.excluded.as_ref().map_or(0, String::len)
    }
}

/// Every chunk that differs from the document, by (site, chunk).
pub type Shared = BTreeMap<(u16, u32), Arc<ChunkState>>;

/// The host's feed from its drawn chunks: a chunk is encoded again only when
/// its drawn ground or water got a new revision since `previous`.
pub fn capture(
    grids: &[Grid],
    meshes: &[Vec<ChunkMesh>],
    water: &[Vec<WaterMesh>],
    previous: &Shared,
) -> Shared {
    let mut out = Shared::new();
    for (s, grid) in grids.iter().enumerate() {
        for c in 0..grid.chunks_x * grid.chunks_z {
            let ground_revision = if grid.changed[c] {
                meshes[s][c].revision
            } else {
                0
            };
            let water_revision = if grid.water.changed.get(c).copied().unwrap_or(false) {
                water[s][c].revision
            } else {
                0
            };
            if ground_revision == 0 && water_revision == 0 {
                continue;
            }
            let key = (s as u16, c as u32);
            if let Some(p) = previous.get(&key)
                && p.ground_revision == ground_revision
                && p.water_revision == water_revision
            {
                out.insert(key, p.clone());
                continue;
            }
            let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
            out.insert(
                key,
                Arc::new(ChunkState {
                    site: key.0,
                    chunk: key.1,
                    ground_revision,
                    water_revision,
                    ground: (ground_revision > 0).then(|| encode_chunk(grid, cx, cz)),
                    components: if water_revision > 0 && !grid.water.parts.is_empty() {
                        let (x0, x1, z0, z1) =
                            chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
                        grid.water
                            .parts
                            .iter()
                            .map(|v| {
                                super::pack((z0..z1).flat_map(|z| {
                                    v[z * grid.nx + x0..z * grid.nx + x1].iter().copied()
                                }))
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                    excluded: if water_revision > 0 && !grid.water.excluded.is_empty() {
                        let (x0, x1, z0, z1) =
                            chunk_range([grid.nx as u32, grid.nz as u32], cx, cz);
                        let values = (z0..z1).flat_map(|z| {
                            (x0..x1).map(move |x| grid.water.excluded[z * grid.nx + x])
                        });
                        values.clone().any(|v| v != 0.).then(|| super::pack(values))
                    } else {
                        None
                    },
                    water: if water_revision > 0 {
                        super::water::encode(grid, cx, cz)
                    } else {
                        None
                    },
                }),
            );
        }
    }
    out
}

/// One feed message from a host.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    pub world: u64,
    pub chunks: Vec<ChunkState>,
}

impl Feed {
    /// Deflated JSON: column layers and water depths repeat a lot.
    pub fn encode(&self) -> Result<Vec<u8>> {
        use std::io::Write;
        let json = serde_json::to_vec(self).map_err(|e| invalid(e.to_string()))?;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&json).map_err(|e| invalid(e.to_string()))?;
        z.finish().map_err(|e| invalid(e.to_string()))
    }
    pub fn decode(world: u64, bytes: &[u8]) -> Result<Self> {
        use std::io::Read;
        let mut json = Vec::new();
        flate2::read::DeflateDecoder::new(bytes)
            .take((MAX_FEED_BYTES + 64 * 1024) as u64 + 1)
            .read_to_end(&mut json)
            .map_err(|e| invalid(e.to_string()))?;
        if json.len() > MAX_FEED_BYTES + 64 * 1024 {
            return Err(invalid("Earthwork feed exceeds its budget"));
        }
        let feed: Self = serde_json::from_slice(&json).map_err(|e| invalid(e.to_string()))?;
        if feed.world != world {
            return Err(invalid("Earthwork feed world mismatch"));
        }
        Ok(feed)
    }
}

/// A remote client's drawn copy of the host's earthwork.
pub struct Mirror {
    document: Arc<Document>,
    pub(crate) grids: Vec<Grid>,
    /// Host revisions held per chunk: ground, water.
    held: Vec<Vec<(u64, u64)>>,
    meshes: Vec<Vec<ChunkMesh>>,
    water: Vec<Vec<WaterMesh>>,
    /// Chunk updates applied so far.
    pub applied: u64,
}

impl Mirror {
    pub fn new(document: Arc<Document>) -> Result<Self> {
        let mut grids = document
            .sites
            .iter()
            .map(|s| Grid::new(s, &document))
            .collect::<Result<Vec<_>>>()?;
        let meshes = grids
            .iter()
            .map(|g| {
                (0..g.chunks_x * g.chunks_z)
                    .map(|c| ChunkMesh::new(g, c))
                    .collect()
            })
            .collect();
        let water = grids
            .iter_mut()
            .map(|g| WaterMesh::initial(g, &document, true))
            .collect();
        let held = grids
            .iter()
            .map(|g| vec![(0, 0); g.chunks_x * g.chunks_z])
            .collect();
        Ok(Self {
            document,
            grids,
            held,
            meshes,
            water,
            applied: 0,
        })
    }

    /// Takes the newer parts of each chunk; older or repeated ones are
    /// ignored (feed messages may arrive out of order).
    pub fn apply(&mut self, chunks: Vec<ChunkState>) -> Result<()> {
        let materials = self.document.materials.len();
        let mut redraw = Vec::new();
        for state in chunks {
            let s = state.site as usize;
            let c = state.chunk as usize;
            let (Some(site), Some(grid)) = (self.document.sites.get(s), self.grids.get_mut(s))
            else {
                return Err(invalid("Earthwork feed names an unknown site"));
            };
            if c >= grid.chunks_x * grid.chunks_z {
                return Err(invalid("Earthwork feed names an unknown chunk"));
            }
            let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
            let (x0, x1, z0, z1) = chunk_range(site.cells, cx, cz);
            let held = &mut self.held[s][c];
            if state.ground_revision > held.0 {
                let data = state
                    .ground
                    .as_deref()
                    .ok_or_else(|| invalid("Earthwork feed chunk has no ground"))?;
                let mut it = decode_chunk(site, cx, cz, data, materials)?.into_iter();
                for k in z0..z1 {
                    for i in x0..x1 {
                        grid.columns[k * grid.nx + i] = it.next().unwrap();
                    }
                }
                held.0 = state.ground_revision;
                redraw.push((s, cx, cz));
                self.applied += 1;
            }
            if state.water_revision > held.1 && self.document.simulated_water().is_some() {
                let depths = match &state.water {
                    Some(data) => super::water::decode(site, cx, cz, data)?,
                    None => vec![0.; (x1 - x0) * (z1 - z0)],
                };
                if state.components.len() != grid.water.parts.len() {
                    return Err(invalid("Unexpected water component count"));
                }
                let components = state
                    .components
                    .iter()
                    .map(|s| super::unpack(s, depths.len()))
                    .collect::<Result<Vec<_>>>()?;
                if !super::water::mix::valid_columns(&components, &depths) {
                    return Err(invalid("Invalid water components in replica"));
                }
                if let Some(data) = &state.excluded {
                    if grid.water.excluded.is_empty() {
                        return Err(invalid("Unexpected water displacement"));
                    }
                    let values = super::unpack(data, depths.len())?;
                    if values.iter().any(|v| !(0. ..=20.).contains(v)) {
                        return Err(invalid("Invalid water displacement"));
                    }
                    for (k, row) in (z0..z1).zip(values.chunks_exact(x1 - x0)) {
                        grid.water.excluded[k * grid.nx + x0..k * grid.nx + x1]
                            .copy_from_slice(row);
                    }
                } else if !grid.water.excluded.is_empty() {
                    for k in z0..z1 {
                        grid.water.excluded[k * grid.nx + x0..k * grid.nx + x1].fill(0.);
                    }
                }
                for (layer, values) in grid.water.parts.iter_mut().zip(components) {
                    for (k, row) in (z0..z1).zip(values.chunks_exact(x1 - x0)) {
                        layer[k * grid.nx + x0..k * grid.nx + x1].copy_from_slice(row);
                    }
                }
                let mut it = depths.into_iter();
                for k in z0..z1 {
                    for i in x0..x1 {
                        grid.water.depth[k * grid.nx + i] = it.next().unwrap();
                    }
                }
                held.1 = state.water_revision;
                redraw.push((s, cx, cz));
                self.applied += 1;
            }
        }
        // A chunk's edges and water corners read its neighbours.
        redraw.sort_unstable();
        redraw.dedup();
        let mut cells = Vec::new();
        for (s, cx, cz) in redraw {
            let g = &self.grids[s];
            for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (x, z) = (cx as i64 + dx, cz as i64 + dz);
                if x >= 0 && z >= 0 && (x as usize) < g.chunks_x && (z as usize) < g.chunks_z {
                    cells.push((s, z as usize * g.chunks_x + x as usize));
                }
            }
        }
        cells.sort_unstable();
        cells.dedup();
        for (s, c) in cells {
            let g = &self.grids[s];
            self.meshes[s][c] = ChunkMesh::new(g, c);
            if let Some(p) = self.document.simulated_water() {
                self.water[s][c] = WaterMesh::new(g, c, p);
            }
        }
        Ok(())
    }

    pub fn draw(&self, eye: glam::Vec3, out: &mut Vec<crate::render_earthwork::Chunk>) {
        super::drawn::draw(
            &self.document,
            &self.grids,
            &self.meshes,
            &self.water,
            eye,
            out,
        );
    }

    /// What this view holds: updates applied, chunks held, and the ground
    /// and water volume it draws (to compare with the host's inspect).
    pub fn summary(&self) -> serde_json::Value {
        let held = self.held.iter().flatten();
        serde_json::json!({
            "applied": self.applied,
            "ground_chunks": held.clone().filter(|h| h.0 > 0).count(),
            "water_chunks": held.filter(|h| h.1 > 0).count(),
            "ground_m3": self.grids.iter().map(|g| super::volumes(g, &self.document.materials).values().sum::<f64>()).sum::<f64>(),
            "water_m3": self.grids.iter().map(super::water::volume).sum::<f64>(),
        })
    }

    /// Ground height (world Y) at (x, z) over any site.
    /// The earthwork document the host's ground started from.
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.grids.iter().find_map(|g| g.height_at(x, z))
    }
}
