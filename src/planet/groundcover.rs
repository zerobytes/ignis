//! Offline groundcover exclusion compiler. Gameplay consumes immutable per-organ
//! bits; it never builds blocker BVHs or performs plant/mesh collision queries.
use super::{environment, grass, ground, residency::Anchor, runtime};
use crate::model::{Result, invalid};
use glam::{DVec2, Vec3};
use rapier3d::{
    na::{Isometry3, Point3, UnitQuaternion, Vector3},
    parry::{
        query::{PointQuery, intersection_test},
        shape::{Cuboid, TriMesh, TriMeshFlags},
    },
};
use ring::digest::{Context, SHA256};
use std::{
    fs,
    io::Read,
    path::{Component, Path},
    sync::Arc,
};

pub const MAX_BYTES: u64 = 96 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"IGVGMS1\0";
const ALL: u32 = (1u32 << (grass::LEAVES + 1)) - 1;
const HEADER: usize = 8;
const PREPARE: &str = "Groundcover mask is missing or stale; prepare the scene before Play";
fn hex(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .unwrap()
}

pub struct Baked {
    pub(crate) key: [u8; 32],
    pub(crate) data: Arc<Vec<u32>>,
    pub(crate) patches: u32,
    cells: usize,
    blocked: usize,
}
impl Baked {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 80 || bytes.len() as u64 > MAX_BYTES || &bytes[..8] != MAGIC {
            return Err(invalid(PREPARE));
        }
        if hash(&bytes[72..]) != bytes[40..72] {
            return Err(invalid("Corrupt prepared groundcover checksum"));
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let patches = word(72);
        let count = word(76) as usize;
        if patches > 16
            || count < patches as usize * HEADER
            || count.checked_mul(4).and_then(|v| v.checked_add(80)) != Some(bytes.len())
        {
            return Err(invalid("Invalid prepared groundcover domain"));
        }
        let data: Vec<_> = bytes[80..]
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let mut end = patches as usize * HEADER;
        let mut cells = 0;
        for p in 0..patches as usize {
            let h = &data[p * HEADER..p * HEADER + HEADER];
            let area = (h[2] as usize)
                .checked_mul(h[3] as usize)
                .ok_or_else(|| invalid("Groundcover dimensions overflow"))?;
            if area == 0
                || h[4] as usize != end
                || h[5..] != [0, 0, 0]
                || (h[0] as i32)
                    .checked_add(
                        i32::try_from(h[2]).map_err(|_| invalid("Groundcover width overflow"))?,
                    )
                    .is_none()
                || (h[1] as i32)
                    .checked_add(
                        i32::try_from(h[3]).map_err(|_| invalid("Groundcover height overflow"))?,
                    )
                    .is_none()
            {
                return Err(invalid("Invalid prepared groundcover patch"));
            }
            end = end
                .checked_add(area)
                .ok_or_else(|| invalid("Groundcover offset overflow"))?;
            if end > data.len() {
                return Err(invalid("Truncated groundcover patch"));
            }
            cells += area;
        }
        if end != data.len()
            || data[patches as usize * HEADER..]
                .iter()
                .any(|m| m & !ALL != 0)
        {
            return Err(invalid("Invalid groundcover organ mask"));
        }
        let blocked = data[patches as usize * HEADER..]
            .iter()
            .map(|m| m.count_ones() as usize)
            .sum();
        Ok(Self {
            key: bytes[8..40].try_into().unwrap(),
            data: Arc::new(data),
            patches,
            cells,
            blocked,
        })
    }
    /// The same prepared rule is available to grid-based manual authoring tools.
    pub fn blocked(&self, cell: [i32; 2], organ: usize) -> Result<bool> {
        let bit = if organ == grass::STEM_ID {
            grass::LEAVES
        } else {
            organ
        };
        if bit > grass::LEAVES {
            return Err(invalid("Unknown groundcover organ"));
        }
        for p in 0..self.patches as usize {
            let h = &self.data[p * HEADER..p * HEADER + HEADER];
            let x = i64::from(cell[0]) - i64::from(h[0] as i32);
            let z = i64::from(cell[1]) - i64::from(h[1] as i32);
            if x >= 0
                && z >= 0
                && x < i64::from(h[2])
                && z < i64::from(h[3])
                && self.data[h[4] as usize + z as usize * h[2] as usize + x as usize] & (1 << bit)
                    != 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"prepared":true,"format":1,"key":hex(&self.key),"patches":self.patches,
            "cells":self.cells,"blocked_organ_entries":self.blocked,"gpu_bytes":self.data.len()*4,
            "runtime_mesh_queries":false,"per_organ":true})
    }
    pub(crate) fn render_key(&self, source: [u8; 32]) -> [u8; 32] {
        let mut h = Context::new(&SHA256);
        h.update(&source);
        h.update(&self.key);
        h.finish().as_ref().try_into().unwrap()
    }
}

pub(super) fn key(
    config: &runtime::Config,
    env: &environment::State,
    grass: grass::Config,
    templates: &grass::Templates,
) -> Result<[u8; 32]> {
    let mut h = Context::new(&SHA256);
    h.update(MAGIC);
    h.update(&[config.level]);
    h.update(&config.subdivisions.to_le_bytes());
    let mut physical_environment=env.config.clone();
    physical_environment.visual_precipitation = None;
    physical_environment.weather_lighting = None;
    for prop in &mut physical_environment.props {prop.render_package=None;}
    for bytes in [
        serde_json::to_vec(&config.document),
        serde_json::to_vec(&physical_environment),
        serde_json::to_vec(&grass),
    ] {
        h.update(&bytes.map_err(|e| invalid(e.to_string()))?);
    }
    for (index, (landmark, prop)) in env.landmarks.iter().zip(&env.config.props).enumerate() {
        for b in &prop.groundcover_blockers {
            for i in &landmark.meshes.instances {
                if !b.assets.is_empty()
                    && !b
                        .assets
                        .iter()
                        .any(|id| i.asset == format!("prop{index}_{id}"))
                {
                    continue;
                }
                let a = landmark
                    .meshes
                    .assets
                    .iter()
                    .find(|a| a.id == i.asset)
                    .unwrap();
                h.update(a.id.as_bytes());
                h.update(bytemuck::cast_slice(&a.geometry.positions));
                h.update(bytemuck::cast_slice(&a.geometry.triangles));
                h.update(&serde_json::to_vec(i).map_err(|e| invalid(e.to_string()))?);
            }
        }
    }
    for (l, m) in templates.levels.iter().zip(&templates.metadata) {
        h.update(&l.stride.to_le_bytes());
        h.update(bytemuck::cast_slice(&l.vertices));
        h.update(bytemuck::cast_slice(m));
    }
    Ok(h.finish().as_ref().try_into().unwrap())
}

pub(super) fn load_for_grass(
    runtime: &runtime::Config,
    env: &environment::State,
    config: grass::Config,
    templates: &grass::Templates,
) -> Result<Option<Arc<Baked>>> {
    if !env
        .config
        .props
        .iter()
        .any(|p| !p.groundcover_blockers.is_empty())
    {
        return Ok(None);
    }
    let baked = env.groundcover.as_ref().ok_or_else(|| invalid(PREPARE))?;
    if baked.key != key(runtime, env, config, templates)? {
        return Err(invalid(PREPARE));
    }
    Ok(Some(baked.clone()))
}

#[derive(Clone, Copy)]
struct Envelope {
    lo: Vec3,
    hi: Vec3,
}
fn envelopes(templates: &grass::Templates) -> Result<Vec<Envelope>> {
    if templates.levels.iter().any(|l| l.stride != 1) {
        return Err(invalid(
            "Prepared organ exclusion requires stable unit-stride planting identities",
        ));
    }
    let mut out = vec![
        Envelope {
            lo: Vec3::splat(f32::INFINITY),
            hi: Vec3::splat(f32::NEG_INFINITY)
        };
        grass::LEAVES + 1
    ];
    for (level, meta) in templates.levels.iter().zip(&templates.metadata) {
        for (v, b) in level.vertices.iter().zip(meta) {
            let id = b.root[3] as usize;
            let bit = if id == grass::STEM_ID {
                grass::LEAVES
            } else {
                id
            };
            if bit > grass::LEAVES || b.center[3] <= 0. {
                return Err(invalid("Invalid botanical exclusion binding"));
            }
            let mut p = Vec3::from_array(v.position[..3].try_into().unwrap())
                - Vec3::from_array(b.root[..3].try_into().unwrap());
            p.y /= b.center[3];
            out[bit].lo = out[bit].lo.min(p);
            out[bit].hi = out[bit].hi.max(p);
        }
    }
    if out.iter().any(|b| !b.lo.is_finite() || !b.hi.is_finite()) {
        return Err(invalid("Missing native organ exclusion envelope"));
    }
    Ok(out)
}
struct Blocker {
    mesh: TriMesh,
    solid: bool,
    margin: f32,
    lo: Vec3,
    hi: Vec3,
}
impl Blocker {
    fn intersects(&self, pose: Isometry3<f32>, half: Vec3) -> Result<bool> {
        let h = half + Vec3::splat(self.margin);
        // Broad rejection is conservative for a rotated box.
        let q = pose.rotation.to_rotation_matrix();
        let a = q.matrix().map(|v| v.abs()) * Vector3::new(h.x, h.y, h.z);
        let center = Vec3::new(pose.translation.x, pose.translation.y, pose.translation.z);
        let extent = Vec3::new(a.x, a.y, a.z);
        if (center + extent).cmplt(self.lo).any() || (center - extent).cmpgt(self.hi).any() {
            return Ok(false);
        }
        let cuboid = Cuboid::new(Vector3::new(h.x, h.y, h.z));
        let touch = intersection_test(&pose, &cuboid, &Isometry3::identity(), &self.mesh)
            .map_err(|e| invalid(format!("Unsupported groundcover blocker: {e:?}")))?;
        Ok(touch
            || self.solid
                && self
                    .mesh
                    .contains_local_point(&Point3::new(center.x, center.y, center.z)))
    }
}
fn collider_inputs(env: &environment::State, index: usize, anchor: Anchor) -> Result<Vec<Blocker>> {
    let landmark = &env.landmarks[index];
    let prop = &env.config.props[index];
    let mut out = Vec::new();
    for rule in &prop.groundcover_blockers {
        if !rule.margin_meters.is_finite() || !(0.001..=1.).contains(&rule.margin_meters) {
            return Err(invalid("Groundcover blocker margin requires0.001..1m"));
        }
        for name in &rule.assets {
            if !landmark
                .meshes
                .assets
                .iter()
                .any(|a| a.id == format!("prop{index}_{name}"))
            {
                return Err(invalid(format!(
                    "Unknown groundcover blocker asset: {name}"
                )));
            }
        }
        for i in &landmark.meshes.instances {
            if !rule.assets.is_empty()
                && !rule
                    .assets
                    .iter()
                    .any(|id| i.asset == format!("prop{index}_{id}"))
            {
                continue;
            }
            let asset = landmark
                .meshes
                .assets
                .iter()
                .find(|a| a.id == i.asset)
                .unwrap();
            let transform = glam::Mat4::from_scale_rotation_translation(
                Vec3::splat(i.scale),
                glam::Quat::from_array(i.rotation),
                Vec3::from(i.position),
            );
            let positions: Vec<_> = asset
                .geometry
                .positions
                .iter()
                .map(|p| {
                    landmark
                        .anchor
                        .point_in(
                            anchor,
                            transform.transform_point3(Vec3::from(*p)).as_dvec3(),
                        )
                        .as_vec3()
                })
                .collect();
            let lo = positions
                .iter()
                .copied()
                .fold(Vec3::splat(f32::INFINITY), Vec3::min);
            let hi = positions
                .iter()
                .copied()
                .fold(Vec3::splat(f32::NEG_INFINITY), Vec3::max);
            let mesh = TriMesh::with_flags(
                positions
                    .into_iter()
                    .map(|p| Point3::new(p.x, p.y, p.z))
                    .collect(),
                asset.geometry.triangles.clone(),
                if rule.solid {
                    TriMeshFlags::ORIENTED
                } else {
                    TriMeshFlags::empty()
                },
            )
            .map_err(|e| invalid(format!("Groundcover blocker compilation: {e}")))?;
            out.push(Blocker {
                mesh,
                solid: rule.solid,
                margin: rule.margin_meters,
                lo,
                hi,
            });
        }
    }
    Ok(out)
}

fn bake(
    runtime: &runtime::Config,
    env: &environment::State,
    config: grass::Config,
    templates: &grass::Templates,
) -> Result<Vec<u8>> {
    let key = key(runtime, env, config, templates)?;
    let boxes = envelopes(templates)?;
    let bend = env.bend_bound();
    let mut max_extent = 0f32;
    for b in &boxes {
        max_extent = max_extent.max(
            b.lo.x
                .abs()
                .max(b.hi.x.abs())
                .hypot(b.lo.z.abs().max(b.hi.z.abs())),
        );
    }
    let mut height = 0f32;
    let mut bottom = 0f32;
    for (i, b) in boxes.iter().enumerate() {
        let limits = if i == grass::LEAVES {
            config.stalk_height_meters
        } else {
            config.blade_height_meters
        };
        height = height.max(b.hi.y * limits[0]).max(b.hi.y * limits[1]);
        bottom = bottom.min(b.lo.y * limits[0]).min(b.lo.y * limits[1]);
    }
    max_extent += bend * height * std::f32::consts::SQRT_2 + 1.;
    let anchor = Anchor::new(&runtime.document, config.center)?;
    let spacing = config.spacing();
    let mut patches = Vec::new();
    let mut masks = Vec::new();
    for index in 0..env.landmarks.len() {
        if env.config.props[index].groundcover_blockers.is_empty() {
            continue;
        }
        let blockers = collider_inputs(env, index, anchor)?;
        if blockers.is_empty() {
            return Err(invalid("Groundcover rule contains no blocker instances"));
        }
        let lo = blockers
            .iter()
            .map(|b| b.lo)
            .fold(Vec3::splat(f32::INFINITY), Vec3::min);
        let hi = blockers
            .iter()
            .map(|b| b.hi)
            .fold(Vec3::splat(f32::NEG_INFINITY), Vec3::max);
        let origin = [lo.x, lo.z].map(|v| ((v - max_extent) / spacing).floor() as i32);
        let end = [hi.x, hi.z].map(|v| ((v + max_extent) / spacing).ceil() as i32);
        let size = [(end[0] - origin[0]) as u32, (end[1] - origin[1]) as u32];
        let area = u64::from(size[0]) * u64::from(size[1]);
        let total = masks.len() as u64 + area;
        if total * 4 + 16 * HEADER as u64 * 4 + 80 > MAX_BYTES {
            return Err(invalid(
                "Groundcover mask exceeds96MiB; split the scene publication",
            ));
        }
        let center = DVec2::new(
            f64::from((lo.x + hi.x) * 0.5),
            f64::from((lo.z + hi.z) * 0.5),
        );
        let radius = f64::from((hi.x - lo.x).max(hi.z - lo.z) * 0.5 + max_extent + spacing * 2.);
        let terrain = ground::Surface::new_at(runtime, anchor, center, radius)?;
        let slope = terrain.max_slope() as f32;
        // Match the render field's planting-height interpolation, including
        // source-triangle seams. No physics/source-height mismatch at roots.
        let sample_width = size[0] as usize + 2;
        let sample_count = sample_width
            .checked_mul(size[1] as usize + 2)
            .ok_or_else(|| invalid("Groundcover support raster overflow"))?;
        if sample_count as u64 * 4 > MAX_BYTES {
            return Err(invalid("Groundcover support raster exceeds96MiB"));
        }
        let mut heights = Vec::with_capacity(sample_count);
        for gz in origin[1] - 1..=end[1] {
            for gx in origin[0] - 1..=end[0] {
                heights.push(terrain.height(DVec2::new(
                    f64::from((gx as f32 + 0.5) * spacing),
                    f64::from((gz as f32 + 0.5) * spacing),
                ))? as f32);
            }
        }
        patches.push([
            origin[0] as u32,
            origin[1] as u32,
            size[0],
            size[1],
            masks.len() as u32,
            0,
            0,
            0,
        ]);
        for z in origin[1]..end[1] {
            for x in origin[0]..end[0] {
                let cell_center =
                    Vec3::new((x as f32 + 0.5) * spacing, 0., (z as f32 + 0.5) * spacing);
                let ground = terrain.height(DVec2::new(
                    f64::from(cell_center.x),
                    f64::from(cell_center.z),
                ))? as f32;
                let reach = spacing * 0.71 + max_extent;
                let y_margin = slope * reach;
                let coarse_pose = Isometry3::translation(
                    cell_center.x,
                    ground + (height + bottom) * 0.5,
                    cell_center.z,
                );
                let coarse_half = Vec3::new(
                    reach,
                    (height - bottom) * 0.5 + y_margin + height * 0.15 + 0.1,
                    reach,
                );
                let mut near = false;
                for b in &blockers {
                    if b.intersects(coarse_pose, coarse_half)? {
                        near = true;
                        break;
                    }
                }
                if !near {
                    masks.push(0);
                    continue;
                }
                let root_id = crate::surface_field::hash(
                    (x as u32) ^ (z as u32).wrapping_mul(0x9e3779b9) ^ config.seed,
                );
                let mut mask = 0;
                for (bit, b) in boxes.iter().enumerate() {
                    let organ = if bit == grass::LEAVES {
                        grass::STEM_ID
                    } else {
                        bit
                    };
                    let seed = crate::surface_field::hash(
                        root_id ^ (organ as u32).wrapping_mul(0x9e3779b9),
                    );
                    let h2 = crate::surface_field::hash(seed ^ 0x85ebca6b);
                    let uv = [(seed & 65535) as f32 / 65536., (seed >> 16) as f32 / 65536.];
                    let xz = [(x as f32 + uv[0]) * spacing, (z as f32 + uv[1]) * spacing];
                    let bx = (x - origin[0] + 1 - if uv[0] < 0.5 { 1 } else { 0 }) as usize;
                    let bz = (z - origin[1] + 1 - if uv[1] < 0.5 { 1 } else { 0 }) as usize;
                    let tx = if uv[0] < 0.5 {
                        uv[0] + 0.5
                    } else {
                        uv[0] - 0.5
                    };
                    let tz = if uv[1] < 0.5 {
                        uv[1] + 0.5
                    } else {
                        uv[1] - 0.5
                    };
                    let a = heights[bz * sample_width + bx];
                    let c = heights[bz * sample_width + bx + 1];
                    let d = heights[(bz + 1) * sample_width + bx];
                    let e = heights[(bz + 1) * sample_width + bx + 1];
                    let y = if tx + tz <= 1. {
                        a + (c - a) * tx + (d - a) * tz
                    } else {
                        e + (d - e) * (1. - tx) + (c - e) * (1. - tz)
                    } - 0.002;
                    let t = (crate::surface_field::hash(h2 ^ 0xa341316c) & 65535) as f32 / 65536.;
                    let limits = if bit == grass::LEAVES {
                        config.stalk_height_meters
                    } else {
                        config.blade_height_meters
                    };
                    let scale = limits[0] + (limits[1] - limits[0]) * t;
                    let mut lo = b.lo;
                    let mut hi = b.hi;
                    lo.y *= scale;
                    hi.y *= scale;
                    let h = hi.y.max(0.);
                    let compliance = (h / 0.9).clamp(0., 1.);
                    let drift = bend * h * compliance;
                    lo -= Vec3::new(
                        drift,
                        0.5 * bend * bend * h * compliance * compliance,
                        drift,
                    );
                    hi += Vec3::new(drift, 0., drift);
                    let rotation = UnitQuaternion::from_axis_angle(
                        &Vector3::y_axis(),
                        -((h2 >> 16) as f32 / 65536. * std::f32::consts::TAU),
                    );
                    let center = rotation
                        * Vector3::from_column_slice(&((lo + hi) * 0.5).to_array())
                        + Vector3::new(xz[0], y, xz[1]);
                    let pose = Isometry3::from_parts(center.into(), rotation);
                    let half = (hi - lo) * 0.5;
                    for blocker in &blockers {
                        if blocker.intersects(pose, half)? {
                            mask |= 1u32 << bit;
                            break;
                        }
                    }
                }
                masks.push(mask);
            }
        }
    }
    let mut words = Vec::with_capacity(patches.len() * HEADER + masks.len());
    let table = patches.len() * HEADER;
    for mut p in patches {
        p[4] += table as u32;
        words.extend(p);
    }
    words.extend(masks);
    let count = env
        .config
        .props
        .iter()
        .filter(|p| !p.groundcover_blockers.is_empty())
        .count() as u32;
    let mut payload = Vec::with_capacity(words.len() * 4 + 8);
    payload.extend(count.to_le_bytes());
    payload.extend((words.len() as u32).to_le_bytes());
    for w in words {
        payload.extend(w.to_le_bytes());
    }
    let mut bytes = Vec::with_capacity(payload.len() + 72);
    bytes.extend(MAGIC);
    bytes.extend(key);
    bytes.extend(hash(&payload));
    bytes.extend(payload);
    Ok(bytes)
}
fn json<T: serde::de::DeserializeOwned>(root: &Path, path: &str) -> Result<T> {
    if !Path::new(path)
        .components()
        .all(|p| matches!(p, Component::Normal(_)))
    {
        return Err(invalid(
            "Prepared scene inputs require relative project paths",
        ));
    }
    let path = root
        .join(path)
        .canonicalize()
        .map_err(|e| invalid(e.to_string()))?;
    if !path.starts_with(root) {
        return Err(invalid("Prepared scene input escapes project"));
    }
    let file = fs::File::open(path).map_err(|e| invalid(e.to_string()))?;
    if file.metadata().map_err(|e| invalid(e.to_string()))?.len() > 8 * 1024 * 1024 {
        return Err(invalid("Prepared scene input exceeds8MiB"));
    }
    serde_json::from_reader(file.take(8 * 1024 * 1024 + 1)).map_err(|e| invalid(e.to_string()))
}
/// Explicit authoring/build operation. Never called by runtime admission or Play.
pub fn prepare(
    root: &Path,
    runtime_path: &str,
    environment_path: &str,
    config_path: &str,
    sources_path: &str,
) -> Result<(Vec<u8>, serde_json::Value)> {
    let root = root.canonicalize().map_err(|e| invalid(e.to_string()))?;
    let runtime: runtime::Config = json(&root, runtime_path)?;
    let env = environment::State::load_for_bake(&root, environment_path, &runtime)?;
    let grass = grass::load_project(&root, config_path, sources_path)?
        .ok_or_else(|| invalid("Enable grass before preparing its exclusion mask"))?;
    let templates = grass
        .prepared
        .as_deref()
        .map(|b| grass::Templates::load_prepared(b, grass.config, &grass.sources))
        .transpose()?
        .flatten()
        .ok_or_else(|| invalid("Prepare botanical grass templates before its exclusion mask"))?;
    let bytes = bake(&runtime, &env, grass.config, &templates)?;
    let report = Baked::read(&bytes)?.inspect();
    Ok((bytes, report))
}
