use super::*;
use crate::render::RenderFrame;
#[derive(Default, Serialize)]
pub(crate) struct Stats {
    pub instances: usize,
    pub near: usize,
    /// Subset of near trees sharing coverage with their image.
    pub transitioning: usize,
    /// Geometry omitted outside the view while the image still casts a shadow.
    pub shadow_only: usize,
    pub geometric: usize,
    pub cards: usize,
    pub impostors: usize,
    pub billboards: usize,
    pub source_triangles: usize,
    pub selected_triangles: usize,
    /// Scale on projected sizes; 1 since detail follows distance only.
    pub detail_bias: f32,
    /// Plants whose leaves are drawn as copies of their species' leaf.
    pub foliage_plants: usize,
    /// Plants whose wood is drawn as a cluster hierarchy this frame.
    pub clustered_plants: usize,
    /// Largest true on-screen diameter of a plant drawn as an image this frame;
    /// above the image's frame size it is magnified.
    pub image_max_px: f32,
    /// Plants left at full source detail, and why.
    pub source_groups: usize,
    pub unready_groups: usize,
    pub cpu_ms: f64,
}
/// A plant whose leaves are drawn this frame as copies of its package's leaf
/// geometries (`Pack::foliage`).
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(crate) struct NearPlant {
    /// Instance position and uniform scale.
    pub position_scale: [f32; 4],
    pub rotation: [f32; 4],
    /// RGB multiplier and fraction of pixels assigned to geometry.
    pub tint: [f32; 4],
    /// Package index, cluster part, shadow image fraction (f32 bits), first posed joint + 1.
    pub pack: [u32; 4],
}
/// A whole plant drawn this frame as its package's octahedral image.
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(crate) struct FarPlant {
    /// Instance position and uniform scale.
    pub position_scale: [f32; 4],
    pub rotation: [f32; 4],
    /// Package index, group index, geometry fraction and shadow image fraction (f32 bits).
    pub pack: [u32; 4],
}
/// Maximum image magnification for discrete swaps and base for the blended path.
const IMAGE_MAGNIFICATION: f32 = 2.;
/// Cards may cover this many times their level's largest diameter.
const CARD_MAGNIFICATION: f32 = 4.;
/// How much of an object's own contrast the scene's air leaves at a
/// distance: details it dims may be coarser by the same factor. One when
/// the scene does not ask for atmospheric reduction.
#[derive(Clone, Copy)]
pub(crate) struct Air {
    pub density: f32,
}
impl Air {
    pub fn of(light: &crate::model::Light) -> Self {
        let density = light
            .atmosphere
            .filter(|a| a.reduce_details && a.density > 0.)
            .map_or(0., |a| a.density);
        Self { density }
    }
    pub fn contrast(self, distance: f32) -> f32 {
        (-self.density * distance.max(0.)).exp()
    }
}
fn image_fits(p: &Pack, px: f32) -> bool {
    p.impostor.as_ref().is_some_and(|i| px <= f32::from(i.frame_px) * IMAGE_MAGNIFICATION)
}
#[derive(Clone)]
struct Grouped {
    pack: usize,
    members: Vec<(usize, usize)>,
    draws: Vec<usize>,
}
#[derive(Default)]
pub(crate) struct Selector {
    packs: Vec<Arc<Pack>>,
    // Sphere enclosing the cropped card and its maximum wind displacement.
    image_bounds: Vec<f32>,
    lod_source: Option<Arc<crate::mesh_lods::Document>>,
    source: meshes::Document,
    doc: meshes::Document,
    groups: Vec<Grouped>,
    slots: Vec<Vec<usize>>,
    plan: Vec<Option<Option<(usize, usize)>>>,
    /// Plan and input generation the current frame's instances were built from.
    built: Vec<Option<Option<(usize, usize)>>>,
    /// Input draw count the groups were made over.
    drawn: usize,
    /// Input generation whose instances `source` holds.
    seen_generation: Option<u64>,
    prior: Vec<u8>,
    templates: Vec<crate::distant::selection::Draw>,
    pub frame: Option<Box<RenderFrame>>,
    /// Plants drawn as images this frame, and the packages they index.
    pub far: Vec<FarPlant>,
    /// Plants whose leaves are copies of their species' leaf this frame.
    pub near: Vec<NearPlant>,
    /// Plants with source parts drawn as cluster hierarchies this frame:
    /// `pack[1]` is the index in `Pack::clustered`.
    pub clustered: Vec<NearPlant>,
    pub stats: Stats,
}
fn ordered_groups(
    input: &RenderFrame,
    owners: &BTreeMap<&str, (usize, usize)>,
    packs: &[Arc<Pack>],
    groups: &mut Vec<Grouped>,
) -> bool {
    let instances = &input.meshes.source.instances;
    let mut cursor = 0;
    let mut draw = 0;
    while cursor < instances.len() {
        let root = &instances[cursor];
        let Some(&(pack, _)) = owners.get(root.asset.as_str()) else {
            cursor += 1;
            continue;
        };
        let parts = &packs[pack].source;
        let end = cursor + parts.len();
        let Some(copy) = instances.get(cursor..end) else { return false };
        if copy.is_empty() {
            return false;
        }
        let mut group = Grouped {
            pack,
            members: Vec::with_capacity(parts.len()),
            draws: Vec::with_capacity(parts.len()),
        };
        for (offset, part) in copy.iter().enumerate() {
            if part.playback.is_some() || part.attachment.is_some()
                || part.position != root.position || part.rotation != root.rotation
                || part.scale != root.scale
            {
                return false;
            }
            let Some(&(owner, slot)) = owners.get(part.asset.as_str()) else { return false };
            if owner != pack || group.members.iter().any(|&(_, k)| k == slot) {
                return false;
            }
            while draw < input.meshes.draws.len() && input.meshes.draws[draw].instance != part.id {
                draw += 1;
            }
            if draw == input.meshes.draws.len() {
                return false;
            }
            group.members.push((cursor + offset, slot));
            group.draws.push(draw);
            draw += 1;
        }
        groups.push(group);
        cursor = end;
    }
    true
}

impl Selector {
    pub(crate) fn reset_history(&mut self) {
        self.prior.fill(0);
    }

    /// Packages `FarPlant::pack` indexes.
    pub fn packs(&self) -> &[Arc<Pack>] {
        &self.packs
    }
    // A planet rebase moves all the copies together. Reuse the partition
    // only while every plant remains complete, its slots keep their identities,
    // and each wood/leaf pair still has exactly the same placement. Consume
    // fresh transforms below; never cache the old camera-relative positions.
    fn same_groups(&self, input: &RenderFrame) -> bool {
        let instances = &input.meshes.source.instances;
        self.source.instances.len() == instances.len()
            && self.source.instances.iter().zip(instances).all(|(a, b)| {
                a.id == b.id && a.asset == b.asset
                    && a.attachment.is_some() == b.attachment.is_some()
                    && a.playback.is_some() == b.playback.is_some()
            })
            && self.groups.iter().all(|g| {
                let root = &instances[g.members[0].0];
                g.members.len() == self.packs[g.pack].source.len()
                    && g.draws.len() == g.members.len()
                    && g.members.iter().zip(&g.draws).all(|(&(i, _), &draw)| {
                        let part = &instances[i];
                        input.meshes.draws[draw].instance == part.id
                            && part.position == root.position
                            && part.rotation == root.rotation
                            && part.scale == root.scale
                    })
            })
    }

    pub fn prepare(&mut self, input: &RenderFrame, width: u32, height: u32) -> Result<bool> {
        let started = std::time::Instant::now();
        self.stats = Stats::default();
        self.far.clear();
        self.near.clear();
        self.clustered.clear();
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
        let moved = self.seen_generation != Some(input.meshes.generation);
        let changed = catalog_changed
            || !Arc::ptr_eq(&self.source.objects, &source.objects)
            || self.drawn != input.meshes.draws.len()
            || (moved && !self.same_groups(input));
        self.seen_generation = Some(input.meshes.generation);
        if changed {
            self.lod_source = Some(input.mesh_lods.clone());
            self.packs = input.mesh_lods.botanical.clone();
            self.source.clone_from(source);
            if catalog_changed {
                self.image_bounds = self.packs.iter().map(|p| {
                    // Corners are within 1.5R (two planar axes and 0.5R bias).
                    // Displacement is bounded by PLANT_MAX_BEND * (h + reach).
                    let wind = p.materials.iter().find_map(|m| m.plant_wind);
                    let bend = wind.map_or(0., |w| {
                        let arm = p.foliage.iter().flat_map(|f| f.placements.iter())
                            .map(|v| (v[0] - w.base[0]).hypot(v[2] - w.base[2]))
                            .fold(0.0_f32, f32::max);
                        // The local center can tilt into the world Y axis.
                        let height = Vec3::from(p.center).length() + w.base[1].abs() + 1.5 * p.radius;
                        0.60 * (height + arm)
                    });
                    1.5 * p.radius + bend
                }).collect();
                self.doc = source.clone();
                self.slots.clear();
                self.templates.clear();
                self.frame = None;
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
            self.drawn = input.meshes.draws.len();
            if source.objects.is_empty() {
                self.doc.objects = source.objects.clone();
            } else {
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
            }
            // Co-transforming parts share a tree decision. Explicit source ownership, not
            // spelling of instance names, discovers copied plants. Ambiguous same-pose
            // duplicates remain separate via per-part occurrence rank.
            // Population templates normally emit consecutive complete
            // copies. Prove the ordering before avoiding the general join.
            if !ordered_groups(input, &owners, &self.packs, &mut self.groups) {
                self.groups.clear();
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
            }
            self.prior.clear();
            self.prior.resize(self.groups.len(), 0);
        }
        let eye = Vec3::from(input.camera.position);
        let focal = height as f32 / (2. * (input.camera.fov_degrees.to_radians() * 0.5).tan());
        // At high pixel densities, keep the blend band at the same angular
        // size as 1080p up to 1440p. Bound any additional magnification so
        // larger views still resolve the full wood and leaf geometry.
        let blend_zoom = IMAGE_MAGNIFICATION * (height as f32 / 1080.).clamp(1., 4. / 3.);
        let forward = (Vec3::from(input.camera.target) - eye).normalize();
        let cone = (width as f32).hypot(height as f32) / (2. * focal);
        let plane_length = (1. + cone * cone).sqrt();
        // Plant detail follows distance only: no frame budget trades the
        // tree in front of the eye for the crowd behind it.
        let bias = 1f32;
        // Diagnostic: the plant's own leaves instead of copies.
        let copies = std::env::var_os("IGNIS_PLANT_LEAF_COPIES_OFF").is_none();
        let clusters = std::env::var_os("IGNIS_PLANT_CLUSTERS_OFF").is_none();
        self.stats.detail_bias = bias;
        let air = Air::of(&input.light);
        let atlas = self.packs.iter().find_map(|p| p.impostor.as_ref())
            .map(|i| (i.atlas_px(), i.mips));
        self.plan.clear();
        self.plan.resize(source.instances.len(), None);
        self.far.clear();
        self.near.clear();
        self.clustered.clear();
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
            // Project the bounding sphere as seen on axis, even at the edge of
            // the viewport. Camera rotation only affects visibility. A tree behind
            // the eye still casts the same shadow when the player turns around.
            let distance = center.distance(eye);
            let inside = distance <= radius * 1.5;
            let tangent = (distance * distance - radius * radius).max(1e-6).sqrt();
            let px = air.contrast(distance - radius) * 2. * radius * focal / tangent;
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
            let mut rank = th.iter().take_while(|t| px <= **t).count() as u8;
            let old = self.prior[gi];
            if (rank > old && old < 5 && px > th[old as usize] * 0.9)
                || (rank < old && old > 0 && px < th[(old - 1) as usize] * 1.1)
            {
                rank = old;
            }
            let image = p.impostor.as_ref().filter(|i| {
                complete && Some((i.atlas_px(), i.mips)) == atlas
            });
            let mut geometry = 1.0_f32;
            let mut shadow_image = 0.0_f32;
            if let Some(preview) = p.preview {
                rank = [0, 2, 3, 4, 5, 1][preview.min(5) as usize];
                if rank >= 4 && image.is_none() {
                    rank = 3;
                }
            } else if inside {
                // Keep the authored contact between the bark and its coating
                // at walk-up distance. Other ranks still use paired bakes.
                rank = if p.coating_part.is_some() {
                    0
                } else if near {
                    1
                } else {
                    2
                };
            } else if let Some(image) = image.filter(|_| {
                // A partial mesh must never be discarded under an image. Only
                // overlap if every part can apply the complementary mask.
                near && copies && clusters && !p.foliage.is_empty()
                    && g.members.iter().all(|&(_, part)| {
                        p.foliage_part == Some(part) || p.clustered.iter().any(|c| c.part == part)
                    })
            }) {
                // A continuous function of apparent size, with no timer or
                // history: reversing a step retraces exactly the same blend.
                // End before the camera can enter the crown, even at low resolution.
                let upper = (f32::from(image.frame_px) * blend_zoom)
                    .min(1.6 * focal * air.contrast(radius * 0.5));
                let t = ((px / upper.max(1e-6) - 0.66) / 0.34).clamp(0., 1.);
                geometry = t * t * (3. - 2. * t);
                // The light does not need a full-resolution forest behind
                // the eye. Keep contact shadows close, then transition both
                // casters in light space, independently of camera heading.
                if input.light.shadow.is_some() {
                    let t = ((distance / radius.max(1e-6) - 2.0) / 1.5).clamp(0., 1.);
                    shadow_image = (1. - geometry).max(t * t * (3. - 2. * t));
                }
                if geometry == 0. {
                    rank = if rank == 5 { 5 } else { 4 };
                } else if geometry < 1. {
                    rank = 1;
                    self.stats.transitioning += 1;
                } else {
                    rank = 1;
                }
            } else {
                if rank == 2 || rank == 3 {
                    rank = if image.is_some() && image_fits(p, px) { 4 } else { 1 };
                }
                if rank >= 4 && (image.is_none() || !image_fits(p, px)) {
                    rank = 3;
                }
                if rank == 3 && px > p.limits_px[1] * CARD_MAGNIFICATION {
                    rank = 2;
                }
            }
            if rank == 1 && !near {
                rank = 0;
            }
            if rank >= 4 {
                geometry = 0.;
                shadow_image = 1.;
            }
            // Only skip submission once the image alone carries the shadow.
            // The cone encloses all four corners with wind and card padding.
            // The LOD and the blend weight do not depend on this cull.
            if geometry > 0. && shadow_image == 1. {
                let delta = center - eye;
                let z = delta.dot(forward);
                let bound = 1.6 * radius;
                if z < -bound || delta.cross(forward).length() > z * cone + bound * plane_length {
                    for &(i, _) in &g.members {
                        plan[i] = Some(None);
                    }
                    self.stats.shadow_only += 1;
                }
            }
            // Up close the leaves are copies of the species' leaf geometry,
            // drawn by the plant foliage pass; the plant's own leaves hide.
            let draw_near = rank <= 1 && plan[g.members[0].0].is_none();
            let joint = if draw_near && p.rig.is_some() {
                input.meshes.contact.as_ref().and_then(|c| {
                    g.members.iter().find_map(|(i,_)| c.bends.addresses.get(&source.instances[*i].id).copied())
                }).unwrap_or(0)
            } else {0};
            if draw_near
                && copies
                && let Some(part) = p.foliage_part
                && let Some(&(leaf, _)) = g.members.iter().find(|(_, q)| *q == part)
            {
                plan[leaf] = Some(None);
                let c = source.instances[leaf].color;
                self.near.push(NearPlant {
                    position_scale: [root.position[0], root.position[1], root.position[2], root.scale],
                    rotation: root.rotation,
                    tint: [c[0], c[1], c[2], geometry],
                    pack: [g.pack as u32, 0, shadow_image.to_bits(), joint],
                });
                self.stats.foliage_plants += 1;
            }
            if draw_near && clusters && !p.clustered.is_empty() {
                for (k, c) in p.clustered.iter().enumerate() {
                    if let Some(&(member, _)) = g.members.iter().find(|(_, q)| *q == c.part) {
                        plan[member] = Some(None);
                        let t = source.instances[member].color;
                        self.clustered.push(NearPlant {
                            position_scale: [root.position[0], root.position[1], root.position[2], root.scale],
                            rotation: root.rotation,
                            tint: [t[0], t[1], t[2], geometry],
                            pack: [g.pack as u32, k as u32, shadow_image.to_bits(), joint],
                        });
                    }
                }
                self.stats.clustered_plants += 1;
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
                if matches!(plan[instance], Some(None)) {
                    continue;
                }
                plan[instance] = Some(asset.map(|i| (g.pack, i)));
                if let Some(a) = asset {
                    selected += p.assets[a].geometry.triangles.len();
                }
            }
            if rank >= 4 {
                selected = 2;
            }
            if selected >= p.source_triangles && rank != 1 {
                for &(i, _) in &g.members {
                    plan[i] = None;
                }
                continue;
            }
            if geometry < 1. {
                self.stats.image_max_px = self.stats.image_max_px.max(px);
            }
            if geometry < 1. || shadow_image > 0. {
                let bound = self.image_bounds[g.pack] * root.scale.abs() + 0.01;
                let delta = center - eye;
                let z = delta.dot(forward);
                let camera = geometry < 1. && z >= -bound
                    && delta.cross(forward).length() <= z * cone + bound * plane_length;
                // The light volume is an orthographic box of half-sizes
                // (extent, extent, 2*extent). Its sphere is camera independent.
                let caster = shadow_image > 0. && input.light.shadow.as_ref().is_some_and(|s| {
                    center.distance_squared(Vec3::from(s.center)) <= (2.45 * s.extent + bound).powi(2)
                });
                if camera || caster {
                    self.far.push(FarPlant {
                        position_scale: [root.position[0], root.position[1], root.position[2], root.scale],
                        rotation: root.rotation,
                        pack: [
                            g.pack as u32,
                            gi as u32,
                            if camera { geometry } else { 1. }.to_bits(),
                            if caster { shadow_image } else { 0. }.to_bits(),
                        ],
                    });
                }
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
        if self.stats.instances == 0 && self.near.is_empty() && self.clustered.is_empty() {
            return Ok(false);
        }
        // Only opaque depth-writing cutouts are in this list. Keep authoring
        // order within broad radial bands, but draw nearer bands first so
        // hidden crowns can fail depth before sampling the atlas. Using the
        // exponent and first mantissa bit avoids reordering on camera turns.
        self.far.sort_by_key(|plant| {
            let [x, y, z, _] = plant.position_scale;
            Vec3::new(x, y, z).distance_squared(eye).to_bits() >> 22
        });
        // Same choices as the frame already holds. Images turn to the camera
        // on the GPU, so a moving view rebuilds nothing here.
        let reuse = !changed && !moved && self.frame.is_some() && *plan == self.built;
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
                earthwork: Vec::new(),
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
        frame.meshes.follow_frame(&input.meshes);
        frame.camera = input.camera.clone();
        frame.earthwork.clone_from(&input.earthwork);
        frame.meshes.mist.inherit(&input.meshes.mist);
        frame.meshes.wind.clone_from(&input.meshes.wind);
        frame.light = input.light.clone();
        frame.clip = input.clip;
        frame.suppress_diagnostic_grid = input.suppress_diagnostic_grid;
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
        if self.templates.is_empty() {
            self.templates = frame.meshes.prepare_botanical_catalog(&self.doc, &input.meshes)?;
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
