//! Feed the planar world's resident terrain and water levels to native hydrography.
use super::Biome;
use crate::meshes::Geometry;
use crate::planet::{
    hydrography::{StillWater, still_vertex},
    wet::Gpu,
};
use crate::render::Vertex;
use crate::weather::surface::Surfaces;
use glam::DVec3;
use std::collections::BTreeMap;

const BATCH_METERS: f32 = 128.;

pub(super) fn surface(
    ground: &Geometry,
    stages: &[Option<(usize, f32)>],
    biomes: &[Biome],
) -> Vec<StillWater> {
    let defaults = Surfaces::default().water_optics;
    let mut batches = BTreeMap::<[u32; 2], Vec<Vertex>>::new();
    for face in &ground.triangles {
        let indices = face.map(|i| i as usize);
        let [Some(stage), Some(b), Some(c)] = indices.map(|i| stages[i]) else {
            continue;
        };
        if stage != b || stage != c {
            continue;
        }
        let (biome, level) = stage;
        let positions = indices.map(|i| ground.positions[i]);
        if !positions.iter().any(|p| p[1] < level) {
            continue;
        }
        let appearance = biomes[biome].water_appearance.as_ref();
        let color = appearance.map_or(defaults.color, |a| a.color);
        let clarity = appearance
            .and_then(|a| a.clarity_m)
            .unwrap_or(defaults.clarity_m);
        let [x, _, z] = positions[0];
        let block = [(x / BATCH_METERS) as u32, (z / BATCH_METERS) as u32];
        batches
            .entry(block)
            .or_default()
            .extend(positions.map(|[x, bed, z]| {
                // Keep the signed column through the whole face. Interpolation
                // reaches zero exactly where this surface meets the terrain.
                still_vertex([x, level, z], level - bed, color, clarity)
            }));
    }
    batches.into_values().map(StillWater::new).collect()
}

pub(super) fn frame(tick: u64, origin: DVec3) -> Gpu {
    let mut frame = Gpu::perennial(tick, &Surfaces::default());
    frame.origin[0] = origin.x as f32;
    frame.origin[1] = origin.z as f32;
    frame
}
