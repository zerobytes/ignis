use super::*;
use crate::render::RenderFrame;
#[derive(Default, Serialize)]
pub(crate) struct Stats {
    pub instances: usize,
    pub near: usize,
    pub geometric: usize,
    pub cards: usize,
    pub impostors: usize,
    pub billboards: usize,
    pub source_triangles: usize,
    pub selected_triangles: usize,
    /// Smallest scale on a plant's projected size that kept the frame
    /// within budget (the largest plants on screen keep 1).
    pub detail_bias: f32,
    /// Largest true on-screen diameter of a plant drawn as an image this frame;
    /// above the image's frame size it is magnified.
    pub image_max_px: f32,
    /// Plants left at full source detail, and why.
    pub source_groups: usize,
    pub unready_groups: usize,
    pub cpu_ms: f64,
}
/// A whole plant drawn this frame as its package's octahedral image.
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(crate) struct FarPlant {
    /// Instance position and uniform scale.
    pub position_scale: [f32; 4],
    pub rotation: [f32; 4],
    /// Package index among the selector's packages.
    pub pack: [u32; 4],
}
/// An image may cover at most this many times its frame's pixels on screen;
/// larger, its views smear, and the plant keeps geometry whatever the budget.
const IMAGE_MAGNIFICATION: f32 = 2.;
/// Cards may cover this many times their level's largest diameter.
const CARD_MAGNIFICATION: f32 = 4.;
fn image_fits(p: &Pack, px: f32) -> bool {
    p.impostor.as_ref().is_some_and(|i| px <= f32::from(i.frame_px) * IMAGE_MAGNIFICATION)
}
/// Triangles all plant representations may select in one view.
const PLANT_TRIANGLE_BUDGET: usize = 2_500_000;
#[derive(Clone)]
struct Grouped {
    pack: usize,
    members: Vec<(usize, usize)>,
    draws: Vec<usize>,
}
#[derive(Default)]
pub(crate) struct Selector {
    packs: Vec<Arc<Pack>>,
    lod_source: Option<Arc<crate::mesh_lods::Document>>,
    source: meshes::Document,
    doc: meshes::Document,
    groups: Vec<Grouped>,
    slots: Vec<Vec<usize>>,
    plan: Vec<Option<Option<(usize, usize)>>>,
    /// Plan and input generation the current frame's instances were built from.
    built: Vec<Option<Option<(usize, usize)>>>,
    /// Per source instance: its asset is a part some package replaces.
    owned: Vec<bool>,
    /// Input draw count the groups were made over.
    drawn: usize,
    /// Input generation whose instances `source` holds.
    seen_generation: Option<u64>,
    prior: Vec<u8>,
    templates: Vec<crate::distant::selection::Draw>,
    pub frame: Option<Box<RenderFrame>>,
    /// Plants drawn as images this frame, and the packages they index.
    pub far: Vec<FarPlant>,
    pub stats: Stats,
}
impl Selector {
    /// Packages `FarPlant::pack` indexes.
    pub fn packs(&self) -> &[Arc<Pack>] {
        &self.packs
    }
    pub fn prepare(&mut self, input: &RenderFrame, height: u32) -> Result<bool> {
        let started = std::time::Instant::now();
        self.stats = Stats::default();
        self.far.clear();
        if input.mesh_lods.botanical.is_empty()
            || input.selection.is_some()
            || input.selection_mesh.is_some()
            || input.planet_air.is_some()
            || input.meshes.canonical_planet
        {
            return Ok(false);
        }
        let source = &input.meshes.source;
        let catalog_changed = self
            .lod_source
            .as_ref()
            .is_none_or(|d| !Arc::ptr_eq(d, &input.mesh_lods))
            || self.packs.len() != input.mesh_lods.botanical.len()
            || self
                .packs
                .iter()
                .zip(&input.mesh_lods.botanical)
                .any(|(a, b)| !Arc::ptr_eq(a, b))
            || self.source.assets.len() != source.assets.len()
            || self.source.assets.iter().zip(&source.assets).any(|(a, b)| {
                a.id != b.id || !Arc::ptr_eq(&a.geometry, &b.geometry) || a.material != b.material
            });
        let changed = catalog_changed
            || !Arc::ptr_eq(&self.source.objects, &source.objects)
            || self.drawn != input.meshes.draws.len()
            || (self.seen_generation != Some(input.meshes.generation)
                && !meshes::follow_unowned(
                    &mut self.source.instances,
                    &source.instances,
                    &self.owned,
                ));
        self.seen_generation = Some(input.meshes.generation);
        if changed {
            self.lod_source = Some(input.mesh_lods.clone());
            self.packs = input.mesh_lods.botanical.clone();
            self.source.clone_from(source);
            if catalog_changed {
                self.doc = source.clone();
                self.slots.clear();
                self.templates.clear();
                self.frame = None;
            } else {
                self.doc.instances.clone_from(&source.instances);
            }
            self.groups.clear();
            let mut owners = BTreeMap::new();
            for (pi, p) in self.packs.iter().enumerate() {
                if !p.matches(source) {
                    if catalog_changed {
                        self.slots.push(vec![]);
                    }
                    continue;
                }
                if catalog_changed {
                    let mut slots = vec![];
                    for a in &p.assets {
                        slots.push(self.doc.assets.len());
                        self.doc.assets.push(a.to_asset(&p.materials));
                    }
                    self.slots.push(slots);
                }
                for (part, s) in p.source.iter().enumerate() {
                    owners.insert(s.id.as_str(), (pi, part));
                }
            }
            // Keep unrelated composite/region membership. Only plant-containing
            // objects lose membership because image tiers can hide their parts.
            self.owned = source
                .instances
                .iter()
                .map(|i| owners.contains_key(i.asset.as_str()))
                .collect();
            self.drawn = input.meshes.draws.len();
            let plant_ids = source
                .instances
                .iter()
                .filter(|i| owners.contains_key(i.asset.as_str()))
                .map(|i| i.id.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            self.doc.objects = Arc::new(
                source
                    .objects
                    .iter()
                    .filter(|o| !o.members.iter().any(|id| plant_ids.contains(id.as_str())))
                    .cloned()
                    .collect(),
            );
            // Co-transforming parts share a tree decision. Explicit source ownership, not
            // spelling of instance names, discovers copied plants. Ambiguous same-pose
            // duplicates remain separate via per-part occurrence rank.
            let draw_indices = input
                .meshes
                .draws
                .iter()
                .enumerate()
                .map(|(n, d)| (d.instance.as_str(), n))
                .collect::<BTreeMap<_, _>>();
            let mut groups = BTreeMap::<(usize, [u32; 8], usize), usize>::new();
            let mut occurrences = BTreeMap::<(usize, [u32; 8], usize), usize>::new();
            for (n, i) in source.instances.iter().enumerate() {
                if i.attachment.is_some() || i.playback.is_some() {
                    continue;
                }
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
                let occurrence = occurrences.entry((pi, key, part)).or_default();
                let rank = *occurrence;
                *occurrence += 1;
                let group = *groups.entry((pi, key, rank)).or_insert_with(|| {
                    let n = self.groups.len();
                    self.groups.push(Grouped {
                        pack: pi,
                        members: vec![],
                        draws: vec![],
                    });
                    n
                });
                self.groups[group].members.push((n, part));
                if let Some(draw) = draw_indices.get(i.id.as_str()) {
                    self.groups[group].draws.push(*draw);
                }
            }
            if catalog_changed {
                self.prior.clear();
            }
            self.prior.resize(self.groups.len(), 0);
        }
        let eye = Vec3::from(input.camera.position);
        let forward = (Vec3::from(input.camera.target) - eye).normalize();
        let focal = height as f32 / (2. * (input.camera.fov_degrees.to_radians() * 0.5).tan());
        let cone = (input.camera.fov_degrees.to_radians() * 0.5).tan() * 2.6;
        // Triangles each rank costs, per package: source, near, geometric,
        // cards, impostor, billboard.
        let costs: Vec<[usize; 6]> = self
            .packs
            .iter()
            .map(|p| {
                let level = |l: &[usize]| l.iter().map(|i| p.assets[*i].geometry.triangles.len()).sum::<usize>();
                [
                    p.source_triangles,
                    p.levels.get(2).map_or(p.source_triangles, |l| level(l)),
                    level(&p.levels[0]),
                    level(&p.levels[1]),
                    2,
                    2,
                ]
            })
            .collect();
        // A crowd of plants on screen would overrun any frame if every one got
        // the detail its size alone earns. Scale projected sizes down uniformly
        // until the selection fits the triangle budget.
        let measured: Vec<Option<(f32, bool)>> = self
            .groups
            .iter()
            .map(|g| {
                let p = &self.packs[g.pack];
                let root = &source.instances[g.members[0].0];
                let center = Quat::from_array(root.rotation) * (Vec3::from(p.center) * root.scale)
                    + Vec3::from(root.position);
                let radius = p.radius * root.scale.abs();
                let delta = center - eye;
                let z = delta.dot(forward);
                let lateral = delta.cross(forward).length();
                let complete = g.members.len() == p.source.len()
                    && g.members
                        .iter()
                        .all(|(i, part)| source.instances[*i].color == p.source[*part].tint);
                (z > radius + 0.05 && lateral <= z * cone + radius * (1. + cone * cone).sqrt()).then(|| {
                    (2. * radius * focal / (z - radius) * (1. + lateral.min(z * cone) / z), complete)
                })
            })
            .collect();
        let group_cost = |gi: usize, bias: f32| -> Option<usize> {
            let (px, complete) = measured[gi]?;
            let p = &self.packs[self.groups[gi].pack];
            let th = [p.limits_px[0] * NEAR_FACTOR, p.limits_px[0], p.limits_px[1], p.limits_px[2], p.limits_px[3]];
            let mut rank = th.iter().take_while(|t| px * bias <= **t).count();
            if rank == 1 && p.levels.len() <= 2 {
                rank = 0;
            }
            if rank >= 4 && (!complete || !image_fits(p, px)) {
                rank = 3;
            }
            if rank == 3 && px > p.limits_px[1] * CARD_MAGNIFICATION {
                rank = 2;
            }
            Some(costs[self.groups[gi].pack][rank])
        };
        let budget = std::env::var("IGNIS_PLANT_TRIANGLES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(PLANT_TRIANGLE_BUDGET);
        // Over budget, the largest plants on screen keep their detail and the
        // smallest give it up first. A uniform scale on every size used to
        // drop the tree right in front of the eye to its coarsest geometry
        // as soon as a few more trees came into view.
        let mut biases = vec![1f32; self.groups.len()];
        let full: usize = (0..self.groups.len()).filter_map(|gi| group_cost(gi, 1.)).sum();
        let mut bias = 1f32;
        if full > budget {
            const STEPS: [f32; 8] = [1., 0.5, 0.25, 0.125, 0.06, 0.03, 0.01, 1e-3];
            biases.fill(1e-3);
            let mut total: usize = (0..self.groups.len()).filter_map(|gi| group_cost(gi, 1e-3)).sum();
            // Plants that cannot go coarser (magnified cards, images that
            // would smear) may already pass the budget; the largest plants
            // still get half a budget of detail above that floor.
            let budget = budget.max(total + budget / 2);
            let mut order: Vec<usize> = (0..self.groups.len()).filter(|gi| measured[*gi].is_some()).collect();
            order.sort_by(|a, b| measured[*b].unwrap().0.total_cmp(&measured[*a].unwrap().0));
            for gi in order {
                let floor = group_cost(gi, 1e-3).unwrap_or(0);
                if let Some(&step) = STEPS
                    .iter()
                    .find(|&&b| total - floor + group_cost(gi, b).unwrap_or(0) <= budget)
                {
                    total = total - floor + group_cost(gi, step).unwrap_or(0);
                    biases[gi] = step;
                }
            }
            bias = biases.iter().copied().fold(1f32, f32::min);
        }
        self.stats.detail_bias = bias;
        self.plan.clear();
        self.plan.resize(source.instances.len(), None);
        self.far.clear();
        let plan = &mut self.plan;
        for (gi, g) in self.groups.iter().enumerate() {
            let p = &self.packs[g.pack];
            let root = &source.instances[g.members[0].0];
            if g.draws.len() != g.members.len()
                || !g
                    .draws
                    .iter()
                    .all(|n| input.meshes.botanical_static_draw(*n))
            {
                self.stats.unready_groups += 1;
                continue;
            }
            // Whole-object images cannot represent missing parts, independent tints or
            // per-part transforms. Keep semantic geometry for such authored arrangements.
            let complete = g.members.len() == p.source.len()
                && g.members
                    .iter()
                    .all(|(i, part)| source.instances[*i].color == p.source[*part].tint);
            let center = Quat::from_array(root.rotation) * (Vec3::from(p.center) * root.scale)
                + Vec3::from(root.position);
            let radius = p.radius * root.scale.abs();
            let delta = center - eye;
            let z = delta.dot(forward);
            // The eye within the plant's crown: the finest crowd-safe level, never
            // the full source, whose millions of triangles also fill the shadow map.
            let inside = delta.length() <= radius * 1.5;
            let behind = z <= radius + 0.05 && !inside;
            // Outside a generous view cone (wide aspect up to 2.4:1) the plant is
            // not on screen: the frustum culls it, and only shadows may show it.
            let lateral = delta.cross(forward).length();
            let outside = behind || lateral > z * cone + radius * (1. + cone * cone).sqrt();
            let bias = biases[gi];
            let px = bias * 2. * radius * focal / (z - radius).max(1e-3) * (1. + lateral.min(z * cone) / z);
            // Ranks from finest to coarsest: source, near, geometric, cards,
            // depth impostor, billboard. Each threshold is its rank's largest
            // projected diameter.
            let near = p.levels.len() > 2;
            let th = [
                p.limits_px[0] * NEAR_FACTOR,
                p.limits_px[0],
                p.limits_px[1],
                p.limits_px[2],
                p.limits_px[3],
            ];
            let mut rank = if outside {
                4
            } else {
                th.iter().take_while(|t| px <= **t).count() as u8
            };
            let old = self.prior[gi];
            // Ten-percent hysteresis around the boundary the plant would cross.
            // Off screen there is no boundary: the projected size is meaningless
            // (huge behind the eye) and would pin the source level for shadows.
            if !outside && ((rank > old && old < 5 && px > th[old as usize] * 0.9)
                || (rank < old && old > 0 && px < th[(old - 1) as usize] * 1.1))
            {
                rank = old;
            }
            if inside {
                rank = if near { 1 } else { 2 };
            }
            if let Some(preview) = p.preview {
                // Level 5 previews the near level, added after the first four.
                rank = [0, 2, 3, 4, 5, 1][preview.min(5) as usize];
            }
            if rank == 1 && !near {
                rank = 0;
            }
            // Off screen only shadows see the image; on screen its true size
            // decides, not the budget-scaled one.
            if rank >= 4 && (!complete || p.impostor.is_none() || (!outside && p.preview.is_none() && !image_fits(p, px / bias))) {
                rank = 3;
            }
            // Cards are as coarse as images: a magnified one shows its blobs.
            if rank == 3 && !outside && p.preview.is_none() && px / bias > p.limits_px[1] * CARD_MAGNIFICATION {
                rank = 2;
            }
            if rank == 0 {
                self.prior[gi] = 0;
                self.stats.source_groups += 1;
                continue;
            }
            let mut selected = 0;
            for &(instance, part) in &g.members {
                let asset = match rank {
                    1 => Some(p.levels[2][part]),
                    2 | 3 => Some(p.levels[(rank - 2) as usize][part]),
                    _ => None,
                };
                plan[instance] = Some(asset.map(|i| (g.pack, i)));
                if let Some(a) = asset {
                    selected += p.assets[a].geometry.triangles.len();
                }
            }
            if rank >= 4 {
                selected = 2;
            }
            if selected >= p.source_triangles {
                for &(i, _) in &g.members {
                    plan[i] = None;
                }
                continue;
            }
            if rank >= 4 {
                if !outside {
                    self.stats.image_max_px = self.stats.image_max_px.max(px / bias);
                }
                self.far.push(FarPlant {
                    position_scale: [root.position[0], root.position[1], root.position[2], root.scale],
                    rotation: root.rotation,
                    pack: [g.pack as u32, gi as u32, 0, 0],
                });
            }
            self.prior[gi] = rank;
            self.stats.instances += 1;
            self.stats.source_triangles += p.source_triangles;
            self.stats.selected_triangles += selected;
            match rank {
                1 => self.stats.near += 1,
                2 => self.stats.geometric += 1,
                3 => self.stats.cards += 1,
                4 => self.stats.impostors += 1,
                5 => self.stats.billboards += 1,
                _ => {}
            }
        }
        if self.stats.instances == 0 {
            return Ok(false);
        }
        // Same choices as the frame already holds. Images turn to the camera
        // on the GPU, so a moving view rebuilds nothing here.
        let reuse = !changed && self.frame.is_some() && *plan == self.built;
        // Reuse String/Vec storage on the warm path; image instances share one atlas.
        let mut out = 0;
        for (i, instance) in source.instances.iter().enumerate() {
            if reuse {
                break;
            }
            if matches!(plan[i], Some(None)) {
                continue;
            }
            if out == self.doc.instances.len() {
                self.doc.instances.push(instance.clone());
            } else {
                self.doc.instances[out].clone_from(instance);
            }
            if let Some(Some((pi, a))) = plan[i] {
                self.doc.instances[out]
                    .asset
                    .clone_from(&self.doc.assets[self.slots[pi][a]].id);
            }
            out += 1;
        }
        if !reuse {
            self.doc.instances.truncate(out);
        }
        // Membership no longer references hidden source parts in the derived catalog.

        let frame = self.frame.get_or_insert_with(|| {
            let mut lods = (*input.mesh_lods).clone();
            // Preserve Horizon optimization for terrain and unrelated meshes.
            // Only the provider-owned source parts must not be simplified twice.
            for pack in &self.packs {
                if pack.matches(source) {
                    lods.packs.retain(|p| !pack.owns(&p.asset));
                    for source in &pack.source {
                        lods.external_sources.insert(source.id.clone(), source.hash);
                    }
                }
            }
            Box::new(RenderFrame {
                clip: input.clip,
                planet_air: None,
                suppress_diagnostic_grid: input.suppress_diagnostic_grid,
                meshes: Default::default(),
                particles: Default::default(),
                distant_meshes: input.distant_meshes.clone(),
                mesh_lods: Arc::new(lods),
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
        frame.camera = input.camera.clone();
        frame.light = input.light.clone();
        frame.clip = input.clip;
        frame.suppress_diagnostic_grid = input.suppress_diagnostic_grid;
        frame.mesh_lod_settings = input.mesh_lod_settings;
        frame.distant_meshes = input.distant_meshes.clone();
        frame.particles.samples.clone_from(&input.particles.samples);
        frame
            .particles
            .materials
            .clone_from(&input.particles.materials);
        frame.particles.stats.clone_from(&input.particles.stats);
        frame.boxes.clone_from(&input.boxes);
        frame.player_primitives.clone_from(&input.player_primitives);
        frame.vision_guides.clone_from(&input.vision_guides);
        frame.hearing_guides.clone_from(&input.hearing_guides);
        frame.noise_guides.clone_from(&input.noise_guides);
        frame.route_guides.clone_from(&input.route_guides);
        frame.truncated_navigation_paths = input.truncated_navigation_paths;
        if self.templates.is_empty() {
            self.templates = frame.meshes.prepare_botanical_catalog(&self.doc)?;
            let normals = self
                .packs
                .iter()
                .zip(&self.slots)
                .flat_map(|(p, slots)| {
                    p.assets
                        .iter()
                        .zip(slots)
                        .map(|(a, s)| (*s, a.normals.clone()))
                })
                .collect::<Vec<_>>();
            frame.meshes.apply_proxy_normals(&normals)?;
        }
        if !reuse || frame.meshes.botanical_input_generation() != Some(input.meshes.generation) {
            frame
                .meshes
                .set_botanical_instances(&self.doc, &self.templates, &input.meshes)?;
        }
        if !reuse {
            self.built.clone_from(&self.plan);
        }
        frame.resolve_automatic_depth();
        self.stats.cpu_ms = started.elapsed().as_secs_f64() * 1000.;
        Ok(true)
    }
}
