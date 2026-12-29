//! Generator-owned levels of detail. A procedural generator that knows its own
//! structure hands Horizon coarser representations of what it built; Horizon
//! picks a level by camera distance and swaps it in for drawing only. The
//! scene, its saved files, collision and the source meshes are never changed.
//!
//! One pack describes one generated object as a set of source assets. Every
//! group of instances that places all of them with one shared pose is that
//! object, and it switches level as a whole, so levels never leave gaps
//! between parts. Copies of an object choose independently.
use crate::{
    meshes::{self, Asset, Geometry},
    model::{Result, invalid},
    render::RenderFrame,
};
use glam::{Quat, Vec3};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_LEVELS: usize = 4;

#[derive(Clone)]
pub struct Level {
    /// Camera distance from the object's centre (metres, scaled with the
    /// instance) at which this level starts.
    pub distance_m: f32,
    /// Assets in the source assets' local frame, with their instance colour.
    pub assets: Vec<(Asset, [f32; 3])>,
}

#[derive(Clone)]
pub struct Pack {
    /// Generator and object, for inspection, e.g. `massif:north-wall`.
    pub owner: String,
    /// Source assets; the pack applies only while these exact geometries are
    /// in the scene, so any change to the source makes it stale.
    pub source: Vec<(String, Arc<Geometry>)>,
    pub source_triangles: usize,
    /// Centre in the source frame.
    pub center: [f32; 3],
    /// When supplied, measure distance to the oriented box around the centre.
    pub half_extents: Option<[f32; 3]>,
    /// Fractional widening of each switching distance against the previous
    /// choice, so a camera at a boundary does not flicker.
    pub hysteresis: f32,
    pub levels: Vec<Level>,
    /// The single source asset as a Horizon cluster hierarchy: from the
    /// first level on, the object is drawn by clusters each picking its own
    /// detail on screen, instead of the level's assets.
    pub clusters: Option<Arc<super::clusters::Dag>>,
}

impl Pack {
    pub fn validate(&self) -> Result<()> {
        if self.owner.is_empty()
            || self.owner.len() > 96
            || self.source.is_empty()
            || self.levels.is_empty()
            || self.levels.len() > MAX_LEVELS
            || !Vec3::from(self.center).is_finite()
            || self.half_extents.is_some_and(|extents| {
                extents.into_iter().any(|extent| !extent.is_finite() || extent < 0.)
            })
            || !(0. ..=0.5).contains(&self.hysteresis)
        {
            return Err(invalid(
                "Generated LOD pack needs an owner, sources, 1..4 levels and hysteresis 0..0.5",
            ));
        }
        if let Some(d) = &self.clusters {
            let vertices = self.source.first().map_or(0, |(_, g)| g.positions.len());
            if self.source.len() != 1
                || d.triangles.iter().flatten().any(|v| *v as usize >= vertices)
                || d.clusters.iter().any(|c| (c.first as usize + c.count as usize) > d.triangles.len())
            {
                return Err(invalid("Generated LOD clusters need one source and valid triangles"));
            }
        }
        let mut previous = 0.;
        for l in &self.levels {
            if !l.distance_m.is_finite() || l.distance_m <= previous {
                return Err(invalid(
                    "Generated LOD distances must be finite and increasing",
                ));
            }
            previous = l.distance_m;
            for (a, _) in &l.assets {
                a.geometry.validate()?;
            }
        }
        Ok(())
    }

    /// Whether the scene still holds the exact source this pack was made from.
    pub fn matches(&self, doc: &meshes::Document) -> bool {
        self.source.iter().all(|(id, g)| {
            doc.assets
                .iter()
                .any(|a| &a.id == id && Arc::ptr_eq(&a.geometry, g))
        })
    }

    pub fn owns(&self, asset: &str) -> bool {
        self.source.iter().any(|(id, _)| id == asset)
    }

    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({
            "owner": self.owner,
            "source_assets": self.source.len(),
            "source_triangles": self.source_triangles,
            "half_extents": self.half_extents,
            "clusters": self.clusters.as_ref().map(|d| serde_json::json!({
                "clusters": d.clusters.len(),
                "levels": d.levels(),
                "stored_triangles": d.triangles.len(),
            })),
            "levels": self.levels.iter().map(|l| serde_json::json!({
                "distance_m": l.distance_m,
                "assets": l.assets.len(),
                "triangles": l.assets.iter().map(|(a, _)| a.geometry.triangles.len()).sum::<usize>(),
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Stats {
    pub objects: usize,
    pub replaced: usize,
    pub source_triangles: usize,
    pub selected_triangles: usize,
    pub per_level: [usize; MAX_LEVELS],
    pub cpu_ms: f64,
}

struct Group {
    pack: usize,
    /// Indices of the member instances in the source document.
    members: Vec<usize>,
    /// Members drawn from the frame's unique vertex stream, not shared.
    unique: Vec<std::ops::Range<usize>>,
}

struct DistanceFrame {
    center: Vec3,
    inverse_scale: f32,
    bounds: Option<(Quat, Vec3)>,
}

impl DistanceFrame {
    fn distance(&self, eye: Vec3) -> f32 {
        let delta = eye - self.center;
        match self.bounds {
            Some((rotation, half_extents)) => {
                ((rotation * delta * self.inverse_scale).abs() - half_extents)
                    .max(Vec3::ZERO)
                    .length()
            }
            None => delta.length() * self.inverse_scale,
        }
    }
}

#[derive(Default)]
pub(crate) struct Selector {
    packs: Vec<Arc<Pack>>,
    source: meshes::Document,
    doc: meshes::Document,
    /// Catalog slot of each level asset, per pack and level.
    slots: Vec<Vec<Vec<usize>>>,
    groups: Vec<Group>,
    /// Per group: world centre and inverse instance scale, so the per-frame
    /// level choice reads one compact array.
    distance_frames: Vec<DistanceFrame>,
    /// Per pack: switching distances and triangles per level.
    ladders: Vec<(Vec<f32>, Vec<usize>, f32)>,
    prior: Vec<usize>,
    /// Levels the current substituted frame was built with.
    built: Vec<usize>,
    /// Per source instance: its asset is a part some pack replaces.
    owned: Vec<bool>,
    /// Input draw count the groups were made over.
    drawn: usize,
    /// Input generation whose instances `source` holds.
    seen_generation: Option<u64>,
    templates: Vec<crate::distant::selection::Draw>,
    pub frame: Option<Box<RenderFrame>>,
    /// Objects drawn as their pack's cluster hierarchy this frame, with
    /// `pack[0]` the pack index (`pack[1]` is 0).
    pub clustered: Vec<crate::botany::representations::NearPlant>,
    pub stats: Stats,
}

impl Selector {
    pub(crate) fn reset_history(&mut self) {
        self.prior.fill(0);
    }

    /// Returns true when `frame` holds a substituted frame to draw instead.
    pub fn prepare(&mut self, input: &RenderFrame) -> Result<bool> {
        let started = std::time::Instant::now();
        self.stats = Stats::default();
        self.clustered.clear();
        let packs = &input.mesh_lods.generated;
        if packs.is_empty()
            || input.selection.is_some()
            || input.selection_mesh.is_some()
            || input.planet_air.is_some()
            || input.meshes.canonical_planet
        {
            return Ok(false);
        }
        let source = &input.meshes.source;
        let catalog_changed = self.packs.len() != packs.len()
            || self
                .packs
                .iter()
                .zip(packs)
                .any(|(a, b)| !Arc::ptr_eq(a, b))
            || self.source.assets.len() != source.assets.len()
            || self.source.assets.iter().zip(&source.assets).any(|(a, b)| {
                a.id != b.id || !Arc::ptr_eq(&a.geometry, &b.geometry) || a.material != b.material
            });
        let regroup = catalog_changed
            || self.drawn != input.meshes.draws.len()
            || (self.seen_generation != Some(input.meshes.generation)
                && !meshes::follow_unowned(
                    &mut self.source.instances,
                    &source.instances,
                    &self.owned,
                ));
        self.seen_generation = Some(input.meshes.generation);
        if regroup {
            if catalog_changed {
                self.packs = packs.clone();
                self.doc = source.clone();
                self.slots.clear();
                for p in &self.packs {
                    let live = p.matches(source);
                    self.slots.push(
                        p.levels
                            .iter()
                            .map(|l| {
                                if !live {
                                    return vec![];
                                }
                                l.assets
                                    .iter()
                                    .map(|(a, _)| {
                                        self.doc.assets.push(a.clone());
                                        self.doc.assets.len() - 1
                                    })
                                    .collect()
                            })
                            .collect(),
                    );
                }
                self.templates.clear();
                self.frame = None;
            }
            self.source.clone_from(source);
            self.group(input);
        }
        if self.groups.is_empty() {
            return Ok(false);
        }
        let eye = Vec3::from(input.camera.position);
        let mut levels = vec![0usize; self.groups.len()];
        for (gi, (g, frame)) in self.groups.iter().zip(&self.distance_frames).enumerate() {
            let (distances, triangles, hysteresis) = &self.ladders[g.pack];
            let d = frame.distance(eye);
            let old = self.prior[gi];
            let mut level = distances.iter().filter(|l| d >= **l).count();
            // Stay at the previous level until the camera is clearly past it.
            let rising = level > old && d < distances[level - 1] * (1. + hysteresis);
            let falling = level < old && d > distances[old - 1] * (1. - hysteresis);
            if rising || falling {
                level = old;
            }
            self.prior[gi] = level;
            levels[gi] = level;
            if level > 0 {
                self.stats.replaced += 1;
                self.stats.per_level[level - 1] += 1;
                self.stats.source_triangles += triangles[0];
                self.stats.selected_triangles += triangles[level];
            }
        }
        self.stats.objects = self.groups.len();
        for (g, &level) in self.groups.iter().zip(&levels) {
            if level == 0 || self.packs[g.pack].clusters.is_none() {
                continue;
            }
            let root = &source.instances[g.members[0]];
            self.clustered.push(crate::botany::representations::NearPlant {
                position_scale: [root.position[0], root.position[1], root.position[2], root.scale],
                rotation: root.rotation,
                tint: [root.color[0], root.color[1], root.color[2], 1.],
                pack: [g.pack as u32, 0, 0, 0],
            });
        }
        if self.stats.replaced == 0 {
            self.built.clear();
            return Ok(false);
        }
        // Same choices as the frame already built: only the view changes.
        if !regroup
            && levels == self.built
            && let Some(frame) = self.frame.as_mut()
        {
            refresh(frame, input);
            if frame.meshes.botanical_input_generation() != Some(input.meshes.generation) {
                frame
                    .meshes
                    .set_botanical_instances(&self.doc, &self.templates, &input.meshes)?;
                collapse_hidden(frame, &self.groups, &levels);
            }
            self.stats.cpu_ms = started.elapsed().as_secs_f64() * 1000.;
            return Ok(true);
        }
        // Drop replaced members, then place each group's level at its pose.
        let mut hidden = vec![false; source.instances.len()];
        for (g, &level) in self.groups.iter().zip(&levels) {
            if level > 0 {
                for &m in &g.members {
                    hidden[m] = true;
                }
            }
        }
        self.doc.instances.clear();
        self.doc.instances.extend(
            source
                .instances
                .iter()
                .zip(&hidden)
                .filter(|(_, h)| !**h)
                .map(|(i, _)| i.clone()),
        );
        for (gi, (g, &level)) in self.groups.iter().zip(&levels).enumerate() {
            if level == 0 {
                continue;
            }
            let root = &source.instances[g.members[0]];
            let slots = &self.slots[g.pack][level - 1];
            for (n, ((_, colour), &slot)) in self.packs[g.pack].levels[level - 1]
                .assets
                .iter()
                .zip(slots)
                .enumerate()
            {
                self.doc.instances.push(meshes::Instance {
                    id: format!("{}~lod{gi}.{level}.{n}", root.id),
                    asset: self.doc.assets[slot].id.clone(),
                    position: root.position,
                    rotation: root.rotation,
                    scale: root.scale,
                    color: *colour,
                    playback: None,
                    attachment: None,
                });
            }
        }
        self.doc.objects = source.objects.clone();
        let frame = self.frame.get_or_insert_with(|| {
            Box::new(RenderFrame {
                clip: input.clip,
                planet_air: None,
                suppress_diagnostic_grid: input.suppress_diagnostic_grid,
                meshes: Default::default(),
                particles: Default::default(),
                earthwork: Vec::new(),
                distant_meshes: input.distant_meshes.clone(),
                mesh_lods: input.mesh_lods.clone(),
                mesh_lod_settings: input.mesh_lod_settings,
                camera: input.camera.clone(),
                light: input.light.clone(),
                boxes: vec![],
                player_primitives: vec![],
                vision_guides: vec![],
                hearing_guides: vec![],
                noise_guides: vec![],
                route_guides: vec![],
                truncated_navigation_paths: 0,
                selection: None,
                selection_mesh: None,
            })
        });
        refresh(frame, input);
        if self.templates.is_empty() {
            self.templates = frame.meshes.prepare_botanical_catalog(&self.doc, &input.meshes)?;
        }
        frame
            .meshes
            .set_botanical_instances(&self.doc, &self.templates, &input.meshes)?;
        collapse_hidden(frame, &self.groups, &levels);
        frame.resolve_automatic_depth();
        self.built = levels;
        self.stats.cpu_ms = started.elapsed().as_secs_f64() * 1000.;
        Ok(true)
    }

    /// Finds the instances that together place every source asset of a pack
    /// with one shared pose.
    fn group(&mut self, input: &RenderFrame) {
        let source = &self.source;
        let mut owners = BTreeMap::new();
        for (pi, p) in self.packs.iter().enumerate() {
            let empty = if p.clusters.is_some() {
                !p.matches(source)
            } else {
                self.slots[pi].iter().all(Vec::is_empty)
            };
            if empty {
                continue;
            }
            for (part, (id, _)) in p.source.iter().enumerate() {
                owners.insert(id.as_str(), (pi, part));
            }
        }
        let drawn: BTreeMap<_, _> = input
            .meshes
            .draws
            .iter()
            .enumerate()
            .map(|(n, d)| (d.instance.as_str(), n))
            .collect();
        self.owned = source
            .instances
            .iter()
            .map(|i| owners.contains_key(i.asset.as_str()))
            .collect();
        self.drawn = input.meshes.draws.len();
        let mut found = BTreeMap::<(usize, [u32; 8]), (Vec<usize>, Vec<bool>)>::new();
        let mut excluded = std::collections::BTreeSet::new();
        for (n, i) in source.instances.iter().enumerate() {
            let Some(&draw) = drawn.get(i.id.as_str()) else {
                continue;
            };
            let Some(&(pi, part)) = owners.get(i.asset.as_str()) else {
                continue;
            };
            let key = [
                i.position[0].to_bits(),
                i.position[1].to_bits(),
                i.position[2].to_bits(),
                i.rotation[0].to_bits(),
                i.rotation[1].to_bits(),
                i.rotation[2].to_bits(),
                i.rotation[3].to_bits(),
                i.scale.to_bits(),
            ];
            // Animated, attached, wind-moved or live-material parts keep
            // their own path; their object is then left at full detail.
            if i.attachment.is_some()
                || i.playback.is_some()
                || !input.meshes.botanical_static_draw(draw)
            {
                excluded.insert((pi, key));
                continue;
            }
            let entry = found
                .entry((pi, key))
                .or_insert_with(|| (vec![], vec![false; self.packs[pi].source.len()]));
            entry.0.push(n);
            entry.1[part] = true;
        }
        let groups: Vec<Group> = found
            .into_iter()
            // An incomplete arrangement is not the object the levels show.
            .filter(|(k, (_, parts))| !excluded.contains(k) && parts.iter().all(|p| *p))
            .map(|((pack, _), (members, _))| Group {
                pack,
                unique: members
                    .iter()
                    .map(|&m| &input.meshes.draws[drawn[source.instances[m].id.as_str()]])
                    .filter(|d| !d.shared)
                    .map(|d| d.range.clone())
                    .collect(),
                members,
            })
            .collect();
        if groups.len() != self.groups.len()
            || groups
                .iter()
                .zip(&self.groups)
                .any(|(a, b)| a.pack != b.pack || a.members != b.members)
        {
            self.prior = vec![0; groups.len()];
        }
        self.groups = groups;
        self.ladders = self
            .packs
            .iter()
            .map(|p| {
                let mut triangles = vec![p.source_triangles];
                triangles.extend(p.levels.iter().map(|l| {
                    l.assets
                        .iter()
                        .map(|(a, _)| a.geometry.triangles.len())
                        .sum::<usize>()
                }));
                (
                    p.levels.iter().map(|l| l.distance_m).collect(),
                    triangles,
                    p.hysteresis,
                )
            })
            .collect();
        self.distance_frames = self
            .groups
            .iter()
            .map(|g| {
                let p = &self.packs[g.pack];
                let root = &source.instances[g.members[0]];
                let rotation = Quat::from_array(root.rotation);
                let center = rotation * (Vec3::from(p.center) * root.scale)
                    + Vec3::from(root.position);
                DistanceFrame {
                    center,
                    inverse_scale: 1. / root.scale.abs().max(1e-6),
                    bounds: p.half_extents.map(|e| (rotation.conjugate(), Vec3::from(e))),
                }
            })
            .collect();
    }
}

/// Copies everything but the meshes from the scene's frame, plus the
/// per-frame mesh inputs (wind, grass, horizon).
fn refresh(frame: &mut RenderFrame, input: &RenderFrame) {
    frame.meshes.follow_frame(&input.meshes);
    frame.meshes.mist.inherit(&input.meshes.mist);
    frame.camera = input.camera.clone();
    frame.earthwork.clone_from(&input.earthwork);
    frame.light = input.light.clone();
    frame.clip = input.clip;
    frame.suppress_diagnostic_grid = input.suppress_diagnostic_grid;
    frame.mesh_lods = input.mesh_lods.clone();
    frame.mesh_lod_settings = input.mesh_lod_settings;
    frame.distant_meshes = input.distant_meshes.clone();
    frame.particles.copy_draw_from(&input.particles);
    frame.boxes.clone_from(&input.boxes);
    frame.player_primitives.clone_from(&input.player_primitives);
    frame.vision_guides.clone_from(&input.vision_guides);
    frame.hearing_guides.clone_from(&input.hearing_guides);
    frame.noise_guides.clone_from(&input.noise_guides);
    frame.route_guides.clone_from(&input.route_guides);
    frame.truncated_navigation_paths = input.truncated_navigation_paths;
}

/// Hidden members drawn from the unique stream keep their vertices there;
/// collapse them so no trailing range is drawn by position.
fn collapse_hidden(frame: &mut RenderFrame, groups: &[Group], levels: &[usize]) {
    for (g, &level) in groups.iter().zip(levels) {
        if level == 0 {
            continue;
        }
        for r in &g.unique {
            if let Some(vertices) = frame.meshes.vertices.get_mut(r.clone())
                && let Some(first) = vertices.first().map(|v| v.position)
            {
                for v in vertices {
                    v.position = first;
                }
            }
        }
    }
}
