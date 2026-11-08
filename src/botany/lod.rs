//! Optional semantic botanical render caches. Never modify the living source or physics.
use super::{Recipe, bake};
use crate::{
    meshes,
    model::{Result, invalid},
};
use glam::{Quat, Vec3};
use rapier3d::{na::Point3, parry::transformation::try_convex_hull};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub distance_m: f32,
    /// Spatial aggregation cell as a fraction of the full plant's largest span.
    pub cell_fraction: f32,
    pub wood_sections: u8,
    /// Only foliage-bearing plants may omit wood thinner than this span fraction.
    #[serde(default)]
    pub min_wood_radius_fraction: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub regenerate_on_edit: bool,
    pub hysteresis: f32,
    pub tiers: Vec<Tier>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            regenerate_on_edit: true,
            hysteresis: 0.1,
            tiers: vec![
                Tier {
                    distance_m: 20.,
                    cell_fraction: 0.025,
                    wood_sections: 6,
                    min_wood_radius_fraction: 0.,
                },
                Tier {
                    distance_m: 60.,
                    cell_fraction: 0.06,
                    wood_sections: 3,
                    min_wood_radius_fraction: 0.0006,
                },
                Tier {
                    distance_m: 160.,
                    cell_fraction: 0.13,
                    wood_sections: 2,
                    min_wood_radius_fraction: 0.0013,
                },
            ],
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !self.hysteresis.is_finite() || !(0.0..=0.4).contains(&self.hysteresis) {
            return Err(invalid("Botanical LOD hysteresis requires0..0.4"));
        }
        if self.tiers.is_empty() || self.tiers.len() > 8 {
            return Err(invalid("Botanical LOD requires1..8 tiers"));
        }
        let mut previous = 0.;
        let mut cell = 0.;
        for t in &self.tiers {
            if !t.distance_m.is_finite()
                || t.distance_m <= previous
                || t.distance_m > 1e7
                || !t.cell_fraction.is_finite()
                || t.cell_fraction < cell
                || !(0.002..=0.5).contains(&t.cell_fraction)
                || !(1..=16).contains(&t.wood_sections)
                || !t.min_wood_radius_fraction.is_finite()
                || !(0.0..=0.02).contains(&t.min_wood_radius_fraction)
            {
                return Err(invalid(
                    "LOD tiers require increasing finite distances/cells and1..16 wood sections",
                ));
            }
            previous = t.distance_m;
            cell = t.cell_fraction;
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub geometry: Vec<Arc<meshes::Geometry>>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub version: u8,
    pub prefix: String,
    pub source_hash: [u8; 32],
    pub settings: Settings,
    pub center: [f32; 3],
    pub radius: f32,
    pub levels: Vec<Level>,
}
#[derive(Clone)]
pub struct Pack {
    pub stored: Stored,
    source: Vec<(String, Arc<meshes::Geometry>)>,
    pub preview_level: Option<usize>,
    names: Vec<Vec<String>>,
}
#[derive(Clone, Default)]
pub struct Cache {
    pub packs: Vec<Arc<Pack>>,
    rendered: std::cell::RefCell<RenderState>,
}
#[derive(Clone, Default)]
struct RenderState {
    document: Option<Arc<meshes::Document>>,
    base_assets: usize,
    plan: Vec<Option<(usize, usize, usize)>>,
}

// Keep directional support samples, rather than randomly deleting foliage.
// Each cell's envelope comes from actual posed/sculpted vertices and material coordinates.
#[derive(Clone, Copy)]
struct Sample {
    p: [f32; 3],
    uv: [f32; 3],
}
struct Cloud {
    points: [Option<Sample>; 26],
}
fn directions() -> [Vec3; 26] {
    let mut out = [Vec3::ZERO; 26];
    let mut i = 0;
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if x != 0 || y != 0 || z != 0 {
                    out[i] = Vec3::new(x as f32, y as f32, z as f32);
                    i += 1;
                }
            }
        }
    }
    out
}
impl Cloud {
    fn new() -> Self {
        Self { points: [None; 26] }
    }
    fn add(&mut self, s: Sample, dirs: &[Vec3; 26]) {
        for (slot, d) in self.points.iter_mut().zip(dirs) {
            if slot.is_none_or(|old| Vec3::from(s.p).dot(*d) > Vec3::from(old.p).dot(*d)) {
                *slot = Some(s);
            }
        }
    }
    // Rare tip/border cells can be coplanar or contain only a line. A finite
    // thin envelope retains that support instead of dropping the cell.
    fn append_box(&self, g: &mut meshes::Geometry, samples: &[Sample]) -> Result<()> {
        if samples.is_empty() {
            return Ok(());
        }
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for s in samples {
            lo = lo.min(Vec3::from(s.p));
            hi = hi.max(Vec3::from(s.p));
        }
        let epsilon = ((hi - lo).max_element() * 0.0001).max(0.000001);
        let center = (hi + lo) * 0.5;
        let extent = ((hi - lo) * 0.5).max(Vec3::splat(epsilon));
        let base = g.positions.len() as u32;
        for k in 0..8 {
            let d = Vec3::new(
                if k & 1 == 0 { -1. } else { 1. },
                if k & 2 == 0 { -1. } else { 1. },
                if k & 4 == 0 { -1. } else { 1. },
            );
            let p = center + extent * d;
            let donor = samples
                .iter()
                .min_by(|a, b| {
                    Vec3::from(a.p)
                        .distance_squared(p)
                        .total_cmp(&Vec3::from(b.p).distance_squared(p))
                })
                .unwrap();
            g.positions.push(p.to_array());
            g.material_coordinates.as_mut().unwrap().push(donor.uv);
        }
        g.triangles.extend(
            [
                [0, 2, 3],
                [0, 3, 1],
                [4, 5, 7],
                [4, 7, 6],
                [0, 1, 5],
                [0, 5, 4],
                [2, 6, 7],
                [2, 7, 3],
                [0, 4, 6],
                [0, 6, 2],
                [1, 3, 7],
                [1, 7, 5],
            ]
            .map(|t| t.map(|i| i + base)),
        );
        Ok(())
    }
    fn append(&self, g: &mut meshes::Geometry) -> Result<()> {
        let mut samples: Vec<Sample> = vec![];
        for s in self.points.iter().flatten() {
            if !samples.iter().any(|p| p.p == s.p) {
                samples.push(*s);
            }
        }
        if samples.len() < 4 {
            return self.append_box(g, &samples);
        }
        let center =
            samples.iter().fold(Vec3::ZERO, |a, s| a + Vec3::from(s.p)) / samples.len() as f32;
        let scale = samples
            .iter()
            .map(|s| Vec3::from(s.p).distance(center))
            .fold(0f32, f32::max);
        if scale <= 1e-8 {
            return self.append_box(g, &samples);
        }
        let points: Vec<_> = samples
            .iter()
            .map(|s| {
                let p = (Vec3::from(s.p) - center) / scale;
                Point3::new(p.x, p.y, p.z)
            })
            .collect();
        let Ok((vertices, triangles)) = try_convex_hull(&points) else {
            return self.append_box(g, &samples);
        };
        if triangles.iter().any(|t| {
            t[0] == t[1]
                || t[1] == t[2]
                || t[0] == t[2]
                || t.iter().any(|i| *i as usize >= vertices.len())
        }) {
            return self.append_box(g, &samples);
        }
        let base = g.positions.len() as u32;
        for p in vertices {
            let v = Vec3::new(p.x, p.y, p.z);
            let donor = samples
                .iter()
                .min_by(|a, b| {
                    ((Vec3::from(a.p) - center) / scale)
                        .distance_squared(v)
                        .total_cmp(&((Vec3::from(b.p) - center) / scale).distance_squared(v))
                })
                .unwrap();
            g.positions.push(donor.p);
            g.material_coordinates.as_mut().unwrap().push(donor.uv);
        }
        g.triangles
            .extend(triangles.into_iter().map(|t| t.map(|i| i + base)));
        Ok(())
    }
}
fn empty() -> meshes::Geometry {
    meshes::Geometry {
        positions: vec![],
        triangles: vec![],
        material_edge: None, material_coordinates: Some(vec![]),
    }
}
fn signature(recipe: &Recipe, source: &meshes::Document) -> Result<[u8; 32]> {
    struct Sink(ring::digest::Context);
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.update(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut s = Sink(ring::digest::Context::new(&ring::digest::SHA256));
    serde_json::to_writer(&mut s, recipe).map_err(|e| invalid(e.to_string()))?;
    for id in recipe.all_parts() {
        serde_json::to_writer(&mut s, &source.asset(&id)?.geometry)
            .map_err(|e| invalid(e.to_string()))?;
    }
    Ok(s.0.finish().as_ref().try_into().unwrap())
}
pub fn compile(recipe: &Recipe, source: &meshes::Document, settings: Settings) -> Result<Pack> {
    let full = bake::compile(recipe)?;
    compile_prepared(recipe, source, settings, &full)
}
pub(crate) fn compile_prepared(
    recipe: &Recipe,
    source: &meshes::Document,
    settings: Settings,
    full: &bake::Compiled,
) -> Result<Pack> {
    settings.validate()?;
    if recipe.settings.moss_layer.is_some() {
        return Err(invalid(
            "Independent moss coating requires its matching full bark surface; coating-aware LOD compilation is not available",
        ));
    }
    let mut references = vec![];
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for a in &full.document.assets {
        let current = source.asset(&a.id)?;
        if current.rig.is_some()
            || !current.clips.is_empty()
            || current.geometry.triangles != a.geometry.triangles
            || current.geometry.positions.len() != a.geometry.positions.len()
        {
            return Err(invalid(
                "Botanical LOD requires unchanged source topology and no rig",
            ));
        }
        for p in &current.geometry.positions {
            lo = lo.min(Vec3::from(*p));
            hi = hi.max(Vec3::from(*p));
        }
        references.push((a.id.clone(), current.geometry.clone()));
    }
    let center = (hi + lo) * 0.5;
    let span = (hi - lo).max_element().max(0.001);
    let dirs = directions();
    let mut axis_radius: Vec<f64> = full.poses.iter().map(|p| p.radius).collect();
    for b in &full.vertices[0] {
        axis_radius[b.organ] = axis_radius[b.organ].max(b.local.x.hypot(b.local.z));
    }
    let mut levels = vec![];
    for (tier_index, tier) in settings.tiers.iter().enumerate() {
        let cell = span * tier.cell_fraction;
        let mut geometry = vec![];
        for (part, (_, original)) in references.iter().enumerate() {
            // Flower/fruit identity and visibility are retained at every distance.
            if part >= 2 {
                geometry.push(original.clone());
                continue;
            }
            // Assign complete leaves to cells by their center. Splitting vertices
            // at cell boundaries produces planar grid cuts and loses leaf shape.
            let mut leaf_centers = vec![(Vec3::ZERO, 0u32); full.poses.len()];
            if part == 1 {
                for (i, binding) in full.vertices[part].iter().enumerate() {
                    leaf_centers[binding.organ].0 += Vec3::from(original.positions[i]);
                    leaf_centers[binding.organ].1 += 1;
                }
                for (center, count) in &mut leaf_centers {
                    if *count > 0 {
                        *center /= *count as f32;
                    }
                }
            }
            let native_wood: Vec<bool> = full
                .poses
                .iter()
                .map(|p| {
                    part == 0
                        && tier_index == 0
                        && p.width == 0.
                        && (p.parent.is_none() || p.radius >= span as f64 * 0.015)
                })
                .collect();
            let mut cells: BTreeMap<(usize, i32, i32, i32), Cloud> = BTreeMap::new();
            for (i, binding) in full.vertices[part].iter().enumerate() {
                if native_wood[binding.organ] {
                    continue;
                }
                if part == 0
                    && !full.vertices[1].is_empty()
                    && full.poses[binding.organ].parent.is_some()
                    && axis_radius[binding.organ] < (span * tier.min_wood_radius_fraction) as f64
                {
                    continue;
                }
                let p = original.positions[i];
                let uv = original.material_coordinates.as_ref().map_or(p, |u| u[i]);
                let key = if part == 1 {
                    let v = (leaf_centers[binding.organ].0 - lo) / cell;
                    (
                        0,
                        v.x.floor() as i32,
                        v.y.floor() as i32,
                        v.z.floor() as i32,
                    )
                } else {
                    // Overlapping consecutive curve sections avoid gaps along curved wood.
                    let section = (binding.u * tier.wood_sections as f64).floor() as i32;
                    (
                        binding.organ,
                        section.min(tier.wood_sections as i32 - 1),
                        0,
                        0,
                    )
                };
                if cells.len() >= 131072 && !cells.contains_key(&key) {
                    return Err(invalid(
                        "Botanical LOD compiler cell budget exceeded; use a larger grouping fraction",
                    ));
                }
                let s = Sample { p, uv };
                cells.entry(key).or_insert_with(Cloud::new).add(s, &dirs);
                if part == 0 && key.1 > 0 {
                    cells
                        .entry((key.0, key.1 - 1, 0, 0))
                        .or_insert_with(Cloud::new)
                        .add(s, &dirs);
                }
            }
            if cells.len() > 131072 {
                return Err(invalid(
                    "Botanical LOD compiler cell budget exceeded; use a larger grouping fraction",
                ));
            }
            let mut g = empty();
            for cloud in cells.values() {
                cloud.append(&mut g)?;
            }
            if part == 0 && native_wood.iter().any(|v| *v) {
                let mut indices = BTreeMap::new();
                for (triangle, &owner) in original
                    .triangles
                    .iter()
                    .zip(&full.triangles_by_organ[part])
                {
                    if !native_wood[owner] {
                        continue;
                    }
                    let mut face = [0; 3];
                    for (target, &index) in face.iter_mut().zip(triangle) {
                        *target = *indices.entry(index).or_insert_with(|| {
                            let next = g.positions.len() as u32;
                            let p = original.positions[index as usize];
                            g.positions.push(p);
                            g.material_coordinates.as_mut().unwrap().push(
                                original
                                    .material_coordinates
                                    .as_ref()
                                    .map_or(p, |u| u[index as usize]),
                            );
                            next
                        });
                    }
                    g.triangles.push(face);
                }
            }
            if !g.triangles.is_empty() {
                g.validate().map_err(|e| {
                    invalid(format!(
                        "Botanical LOD part {part} at {}m: {}",
                        tier.distance_m, e.message
                    ))
                })?;
            }
            if g.triangles.is_empty() || g.triangles.len() >= original.triangles.len() {
                geometry.push(
                    levels
                        .last()
                        .map_or_else(|| original.clone(), |l: &Level| l.geometry[part].clone()),
                );
            } else if let Some(previous) = levels
                .last()
                .filter(|l: &&Level| l.geometry[part].triangles.len() <= g.triangles.len())
            {
                geometry.push(previous.geometry[part].clone());
            } else {
                geometry.push(Arc::new(g));
            }
        }
        let mut candidate = full.document.clone();
        for (a, g) in candidate.assets.iter_mut().zip(&geometry) {
            a.geometry = g.clone();
        }
        candidate.validate()?;
        let resident: usize = levels
            .iter()
            .flat_map(|l: &Level| &l.geometry)
            .chain(&geometry)
            .map(|g| g.positions.len() * 24 + g.triangles.len() * 12)
            .sum();
        if resident > 256 * 1024 * 1024 {
            return Err(invalid(
                "Botanical LOD generated geometry exceeds256MiB work budget",
            ));
        }
        levels.push(Level { geometry });
    }
    Ok(Pack::new(
        Stored {
            version: 1,
            prefix: recipe.prefix.clone(),
            source_hash: signature(recipe, source)?,
            settings,
            center: center.to_array(),
            radius: hi.distance(lo) * 0.5,
            levels,
        },
        references,
    ))
}
impl Pack {
    fn new(stored: Stored, source: Vec<(String, Arc<meshes::Geometry>)>) -> Self {
        let token = u64::from_le_bytes(stored.source_hash[..8].try_into().unwrap());
        let names = stored
            .levels
            .iter()
            .enumerate()
            .map(|(level, l)| {
                l.geometry
                    .iter()
                    .enumerate()
                    .map(|(part, _)| format!("blod_{token:016x}_{level}_{part}"))
                    .collect()
            })
            .collect();
        Self {
            stored,
            source,
            preview_level: None,
            names,
        }
    }
    /// Read-only ownership metadata for render-LOD provider integration.
    pub fn source_asset_ids(&self) -> impl Iterator<Item = &str> {
        self.source.iter().map(|(id, _)| id.as_str())
    }
    pub fn matches(&self, source: &meshes::Document) -> bool {
        self.source.iter().all(|(id, g)| {
            source.assets.iter().any(|a| {
                a.id == *id && Arc::ptr_eq(g, &a.geometry) && a.rig.is_none() && a.clips.is_empty()
            })
        })
    }
    pub fn inspect(&self, source: &meshes::Document) -> serde_json::Value {
        let original: usize = self.source.iter().map(|(_, g)| g.triangles.len()).sum();
        serde_json::json!({"prefix":self.stored.prefix,"enabled":self.stored.settings.enabled,"valid":self.matches(source),"settings":self.stored.settings,"preview_level":self.preview_level,"source_triangles":original,
            "levels":self.stored.levels.iter().enumerate().map(|(i,l)|{let triangles:usize=l.geometry.iter().map(|g|g.triangles.len()).sum();serde_json::json!({"level":i+1,"distance_m":self.stored.settings.tiers[i].distance_m,"triangles":triangles,"reduction":1.-triangles as f64/original.max(1) as f64})}).collect::<Vec<_>>(),"silhouette":"spatial_envelope_approximation_not_pixel_certificate","physics":"unchanged","session_only":true})
    }
}
impl Cache {
    pub fn inspect(&self, source: &meshes::Document) -> serde_json::Value {
        serde_json::json!({"plants":self.packs.iter().map(|p|p.inspect(source)).collect::<Vec<_>>()})
    }
    pub fn insert(&mut self, p: Pack) {
        *self.rendered.get_mut() = RenderState::default();
        self.packs
            .retain(|old| old.stored.prefix != p.stored.prefix);
        self.packs.push(Arc::new(p));
    }
    pub fn preview(&mut self, prefix: &str, level: Option<usize>) -> Result<()> {
        let p = self
            .packs
            .iter_mut()
            .find(|p| p.stored.prefix == prefix)
            .ok_or_else(|| invalid("Compile botanical LODs first"))?;
        if level.is_some_and(|l| l > p.stored.levels.len()) {
            return Err(invalid("LOD preview level outside compiled range"));
        }
        Arc::make_mut(p).preview_level = level;
        Ok(())
    }
    pub fn remove(&mut self, prefix: &str) {
        *self.rendered.get_mut() = RenderState::default();
        self.packs.retain(|p| p.stored.prefix != prefix);
    }
    pub fn set_enabled(&mut self, prefix: &str, enabled: bool) -> Result<()> {
        let p = self
            .packs
            .iter_mut()
            .find(|p| p.stored.prefix == prefix)
            .ok_or_else(|| invalid("Compile botanical LODs first"))?;
        Arc::make_mut(p).stored.settings.enabled = enabled;
        Ok(())
    }
    /// Cold explicit import; never trust a sidecar for a different living state.
    pub fn load(&mut self, s: Stored, r: &Recipe, source: &meshes::Document) -> Result<()> {
        s.settings.validate()?;
        if s.version != 1
            || s.prefix != r.prefix
            || s.source_hash != signature(r, source)?
            || s.levels.len() != s.settings.tiers.len()
            || !Vec3::from(s.center).is_finite()
            || !s.radius.is_finite()
            || s.radius < 0.
        {
            return Err(invalid("Botanical LOD source/state mismatch"));
        }
        let ids = r.all_parts();
        let mut references = vec![];
        for id in ids {
            references.push((id.clone(), source.asset(&id)?.geometry.clone()));
        }
        for l in &s.levels {
            if l.geometry.len() != references.len() {
                return Err(invalid("Botanical LOD part count mismatch"));
            }
            let mut d = meshes::Document::default();
            for ((id, _), g) in references.iter().zip(&l.geometry) {
                let mut a = source.asset(id)?.clone();
                a.geometry = g.clone();
                d.assets.push(a);
            }
            d.validate()?;
        }
        self.insert(Pack::new(s, references));
        Ok(())
    }
    pub fn render(
        &self,
        source: &meshes::Document,
        camera: &crate::model::Camera,
        previous: &meshes::Document,
    ) -> Option<Arc<meshes::Document>> {
        self.render_excluding(source,camera,previous,&[])
    }
    pub(crate) fn render_excluding(&self,source:&meshes::Document,camera:&crate::model::Camera,previous:&meshes::Document,excluded:&[Arc<super::representations::Pack>])->Option<Arc<meshes::Document>> {
        let mut memo = self.rendered.borrow_mut();
        memo.plan.clear();
        memo.plan.resize(source.instances.len(), None);
        for (pack_index, p) in self.packs.iter().enumerate() {
            if !p.stored.settings.enabled || !p.matches(source) || excluded.iter().any(|e|e.prefix==p.stored.prefix&&e.matches(source)) {
                continue;
            }
            for (instance_index, instance) in source.instances.iter().enumerate() {
                if instance.attachment.is_some() || instance.playback.is_some() {
                    continue;
                }
                let Some(part) = p.source.iter().position(|(id, _)| *id == instance.asset) else {
                    continue;
                };
                let center = Quat::from_array(instance.rotation)
                    * Vec3::from(p.stored.center)
                    * instance.scale
                    + Vec3::from(instance.position);
                let distance = (center.distance(Vec3::from(camera.position))
                    - p.stored.radius * instance.scale.abs())
                .max(0.);
                let mut level = match p.preview_level {
                    Some(0) => None,
                    Some(l) => Some(l - 1),
                    None => p
                        .stored
                        .settings
                        .tiers
                        .iter()
                        .rposition(|t| distance >= t.distance_m * instance.scale.abs()),
                };
                if p.preview_level.is_none()
                    && let Some(old) = previous
                        .instances
                        .get(instance_index)
                        .filter(|i| i.id == instance.id)
                {
                    let prior = p.names.iter().position(|n| old.asset == n[part]);
                    if level > prior {
                        level = p
                            .stored
                            .settings
                            .tiers
                            .iter()
                            .rposition(|t| {
                                distance
                                    >= t.distance_m
                                        * instance.scale.abs()
                                        * (1. + p.stored.settings.hysteresis)
                            })
                            .max(prior);
                    } else if level < prior {
                        level = p
                            .stored
                            .settings
                            .tiers
                            .iter()
                            .rposition(|t| {
                                distance
                                    >= t.distance_m
                                        * instance.scale.abs()
                                        * (1. - p.stored.settings.hysteresis)
                            })
                            .min(prior);
                    }
                }
                if let Some(level) = level {
                    let id = &p.names[level][part];
                    if !source.assets.iter().any(|a| a.id == *id) {
                        memo.plan[instance_index] = Some((pack_index, level, part));
                    }
                }
            }
        }
        if memo.plan.iter().all(Option::is_none) {
            memo.document = None;
            return None;
        }
        if memo.base_assets == source.assets.len()
            && let Some(d) = &memo.document
            && d.objects == source.objects
            && d.instances.len() == source.instances.len()
            && source.assets.iter().zip(&d.assets).all(|(a, b)| {
                a.id == b.id
                    && Arc::ptr_eq(&a.geometry, &b.geometry)
                    && a.shading == b.shading
                    && a.material.resources_match(&b.material)
                    && a.material == b.material
                    && match (&a.rig, &b.rig) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
                    && a.clips.len() == b.clips.len()
                    && a.clips.iter().zip(&b.clips).all(|(a, b)| Arc::ptr_eq(a, b))
            })
            && source
                .instances
                .iter()
                .zip(&d.instances)
                .zip(&memo.plan)
                .all(|((a, b), selection)| {
                    let asset = selection.map_or(a.asset.as_str(), |(p, l, part)| {
                        self.packs[p].names[l][part].as_str()
                    });
                    b.asset == asset
                        && a.id == b.id
                        && a.position == b.position
                        && a.rotation == b.rotation
                        && a.scale == b.scale
                        && a.color == b.color
                        && a.playback == b.playback
                        && a.attachment == b.attachment
                })
        {
            return Some(d.clone());
        }
        let mut document = source.clone();
        for (index, selection) in memo.plan.iter().enumerate() {
            let Some((p, l, part)) = *selection else {
                continue;
            };
            let pack = &self.packs[p];
            let id = &pack.names[l][part];
            if !document.assets.iter().any(|a| a.id == *id) {
                let mut a = source.asset(&source.instances[index].asset).ok()?.clone();
                a.id = id.clone();
                a.geometry = pack.stored.levels[l].geometry[part].clone();
                document.assets.push(a);
            }
            document.instances[index].asset = id.clone();
        }
        let document = Arc::new(document);
        memo.base_assets = source.assets.len();
        memo.document = Some(document.clone());
        Some(document)
    }
}
