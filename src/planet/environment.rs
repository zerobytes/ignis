//! Project-owned radial landmarks and the planet's frame for the world wind.
//! Static landmarks are visual resources, deliberately outside the
//! terrain-heightfield collider.
use super::{Pose, residency::Anchor, runtime};
use crate::{
    meshes,
    model::{Result, invalid},
};
use glam::{DQuat, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufReader, Read},
    path::{Component, Path},
    sync::Arc,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub habitat: Option<super::habitat::Region>,
    pub props: Vec<Prop>,
    pub wind: Option<Wind>,
    /// Surface presentation only. Does not create a water or gas source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_precipitation: Option<crate::weather::Precipitation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared_groundcover: Option<String>,
    /// Version 2: ecological populations grown from template props.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub populations: Vec<super::population::Population>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub render_package:Option<PlantPackage>,
    /// A template is not placed itself; populations grow copies of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub template: bool,
    pub scene: String,
    pub pose: Pose,
    pub clear_radius_meters: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_fit: Option<GroundFit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groundcover_blockers: Vec<GroundcoverBlocker>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantPackage {
    pub path:String,
    pub foliage_assets:Vec<String>,
}
/// Authoring-only solid/surface blockers, independent of gameplay collision.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundcoverBlocker {
    pub assets: Vec<String>,
    pub solid: bool,
    pub margin_meters: f32,
}
/// Deform only the lower portion of an individual prepared landmark. The
/// original material domain and the upper crown remain authored resources.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundFit {
    pub radius_meters: f64,
    pub fade_start_meters: f64,
    pub fade_end_meters: f64,
    pub burial_meters: f64,
}
#[derive(Serialize)]
struct Grounding {
    terrain_offset_range_meters: [f64; 2],
    fade_end_meters: f64,
    modified_vertices: usize,
}
/// Version 3: the field itself is the scene's world wind (`Scene::wind`);
/// the environment only places it on the planet and sets the grass response.
pub const VERSION: u16 = 3;
/// Where the world wind's field frame sits on this planet.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wind {
    /// The tangent frame whose local coordinates the world field uses.
    pub origin: Pose,
    /// Authored visual compliance of groundcover; not a tissue simulation.
    pub grass_response: f64,
}
pub(super) struct Landmark {
    pub(super) anchor: Anchor,
    pub(super) meshes: meshes::Document,
    /// The botanical recipe the resource was grown from, kept for preparation.
    recipe: Option<crate::botany::Recipe>,
    normals: Vec<Arc<Vec<[f32; 3]>>>,
    grounding: Option<Grounding>,
}
pub(crate) struct State {
    pub config: Config,
    pub(super) habitat: Option<super::habitat::Field>,
    pub(crate) wood: crate::botany::contact::wood::Forest,
    pub(super) landmarks: Vec<Landmark>,
    pub(super) groundcover: Option<Arc<super::groundcover::Baked>>,
    pub packages:Vec<Arc<crate::botany::representations::Pack>>,
    populations: Vec<(super::residency::Anchor, super::population::Grown)>,
    wind: Option<Anchor>,
}
/// The world wind's field frame seen from one anchor.
#[derive(Clone, Copy)]
pub(crate) struct WindFrame {
    /// Field coordinates of the anchor's origin.
    pub origin: DVec3,
    /// Anchor directions to field directions.
    pub rotation: DQuat,
    pub response: f64,
}
pub(super) fn file(root: &Path, relative: &str, limit: u64) -> Result<fs::File> {
    let path = Path::new(relative);
    if relative.is_empty()
        || relative.len() > 512
        || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid(
            "Environment resources require relative project paths",
        ));
    }
    let path = root
        .join(path)
        .canonicalize()
        .map_err(|e| invalid(e.to_string()))?;
    if !path.starts_with(root) {
        return Err(invalid("Environment resource escapes project"));
    }
    let f = fs::File::open(path).map_err(|e| invalid(e.to_string()))?;
    let m = f.metadata().map_err(|e| invalid(e.to_string()))?;
    if !m.is_file() || m.len() > limit {
        return Err(invalid("Environment resource exceeds input budget"));
    }
    Ok(f)
}
fn fit_ground(
    meshes: &mut meshes::Document,
    fit: &GroundFit,
    runtime: &runtime::Config,
    anchor: Anchor,
) -> Result<Grounding> {
    let values = [
        fit.radius_meters,
        fit.fade_start_meters,
        fit.fade_end_meters,
        fit.burial_meters,
    ];
    if values.iter().any(|v| !v.is_finite())
        || !(0.1..=2000.).contains(&fit.radius_meters)
        || fit.fade_start_meters < 0.
        || fit.fade_end_meters <= fit.fade_start_meters
        || fit.fade_end_meters > 10000.
        || !(0. ..=10.).contains(&fit.burial_meters)
    {
        return Err(invalid(
            "Invalid landmark ground-fitting support, fade or burial",
        ));
    }
    if meshes.assets.len() != meshes.instances.len()
        || meshes
            .assets
            .iter()
            .any(|a| meshes.instances.iter().filter(|i| i.asset == a.id).count() != 1)
        || meshes
            .instances
            .iter()
            .any(|i| i.position != [0.; 3] || i.rotation != [0., 0., 0., 1.] || i.scale != 1.)
    {
        return Err(invalid(
            "Ground fitting requires one identity instance per native asset",
        ));
    }
    let support = super::ground::Surface::new(runtime, anchor, fit.radius_meters)?;
    let max_shift = support
        .range
        .iter()
        .map(|h| (h - fit.burial_meters).abs())
        .fold(0., f64::max);
    // Smoothstep has maximum derivative1.5/span. A span>=2*max_shift
    // keeps the vertical Jacobian>=0.25; hills cannot fold the transition.
    let end = fit
        .fade_end_meters
        .max(fit.fade_start_meters + 2. * max_shift);
    // Reject insufficient support before touching any asset positions.
    if meshes
        .assets
        .iter()
        .flat_map(|a| &a.geometry.positions)
        .any(|p| {
            f64::from(p[1]) < end
                && f64::from(p[0]).abs().max(f64::from(p[2]).abs()) > fit.radius_meters
        })
    {
        return Err(invalid(
            "Expand landmark ground-fitting radius to cover its complete base",
        ));
    }
    let mut modified = 0;
    for asset in &mut meshes.assets {
        let geometry = Arc::make_mut(&mut asset.geometry);
        for p in &mut geometry.positions {
            if f64::from(p[1]) >= end {
                continue;
            }
            let t = ((f64::from(p[1]) - fit.fade_start_meters) / (end - fit.fade_start_meters))
                .clamp(0., 1.);
            let weight = 1. - t * t * (3. - 2. * t);
            let height = support.height(glam::DVec2::new(f64::from(p[0]), f64::from(p[2])))?;
            p[1] += (weight * (height - fit.burial_meters)) as f32;
            modified += 1;
        }
        geometry.validate()?;
    }
    Ok(Grounding {
        terrain_offset_range_meters: support.range,
        fade_end_meters: end,
        modified_vertices: modified,
    })
}
impl State {
    pub fn load(
        root: &Path,
        path: &str,
        world: &runtime::World,
        light: &crate::model::Light,
    ) -> Result<Arc<Self>> {
        Self::load_inner(root, path, &world.config, Some((world, light)))
    }
    pub(super) fn load_for_bake(
        root: &Path,
        path: &str,
        runtime: &runtime::Config,
    ) -> Result<Arc<Self>> {
        Self::load_inner(root, path, runtime, None)
    }
    fn load_inner(
        root: &Path,
        path: &str,
        runtime: &runtime::Config,
        inputs: Option<(&runtime::World, &crate::model::Light)>,
    ) -> Result<Arc<Self>> {
        let require_cache = inputs.is_some();
        let root = root.canonicalize().map_err(|e| invalid(e.to_string()))?;
        let raw: serde_json::Value =
            serde_json::from_reader(BufReader::new(file(&root, path, 65536)?))
                .map_err(|e| invalid(e.to_string()))?;
        if raw.pointer("/wind/field").is_some() {
            return Err(invalid(
                "Environment wind fields moved to the scene's world wind: put the field in the scene's wind document (Wind replace), drop wind.field here and set version 3",
            ));
        }
        let config: Config = serde_json::from_value(raw).map_err(|e| invalid(e.to_string()))?;
        if !(config.version == 1 && config.habitat.is_none() && config.wind.is_none() && config.populations.is_empty()
            || config.version == VERSION)
            || config.props.iter().filter(|p| !p.template).count() > 16
            || config.props.iter().filter(|p| p.template).count() > 64
            || config.populations.len() > super::population::MAX_POPULATIONS
        {
            return Err(invalid(
                "Environment requires version 3 (version 1 without wind or populations), at most 8 populations, 16 landmark resources and 64 population templates",
            ));
        }
        if let Some(event) = &config.visual_precipitation {
            if config.version != VERSION || config.wind.is_none() {
                return Err(invalid("Visual precipitation requires a version 3 environment with a wind frame"));
            }
            event.validate()?;
        }
        let templates: Vec<bool> = config.props.iter().map(|p| p.template).collect();
        for population in &config.populations {
            population.validate(&templates)?;
        }
        if config.props.iter().any(|p| p.template && (p.ground_fit.is_some() || !p.groundcover_blockers.is_empty())) {
            return Err(invalid("Template props cannot be ground-fitted or block groundcover"));
        }
        let habitat = if let Some(region) = &config.habitat {
            let anchor = region.validate(&runtime.document)?;
            inputs.map(|(world, light)| region.prepare(&root, anchor, world, light)).transpose()?
        } else {
            None
        };
        let wind = config
            .wind
            .as_ref()
            .map(|w| {
                if !w.grass_response.is_finite() || !(0. ..=1.).contains(&w.grass_response) {
                    return Err(invalid("Grass wind response requires0..1"));
                }
                Anchor::new(&runtime.document, w.origin)
            })
            .transpose()?;
        let mut landmarks = Vec::new();
        let mut packages=vec![];
        let mut stale=vec![];
        for (index, prop) in config.props.iter().enumerate() {
            // Ground the authored local zero on the same triangles as the KCC,
            // not on the analytically sampled, potentially finer heightfield.
            if !prop.clear_radius_meters.is_finite()
                || !(0. ..=1000.).contains(&prop.clear_radius_meters)
            {
                return Err(invalid("Landmark clearing radius requires0..1000m"));
            }
            let pose = runtime::ground_pose(runtime, prop.pose, [0., 0.])?;
            let anchor = Anchor::new(&runtime.document, pose)?;
            #[derive(Deserialize)]
            struct Resource {
                version: u32,
                meshes: meshes::Document,
                #[serde(default)]
                botany: Vec<crate::botany::Recipe>,
            }
            let resource: Resource = serde_json::from_reader(BufReader::with_capacity(
                1024 * 1024,
                file(&root, &prop.scene, 2 * 1024 * 1024 * 1024)?.take(2 * 1024 * 1024 * 1024 + 1),
            ))
            .map_err(|e| invalid(e.to_string()))?;
            if !(1..=crate::model::SCENE_VERSION).contains(&resource.version) {
                return Err(invalid("Unsupported landmark scene version"));
            }
            let mut meshes = resource.meshes;
            // The recipe regrows levels: always offline, and at runtime only for
            // a plant whose package is missing or no longer matches it.
            let recipe = (resource.botany.len() == 1)
                .then(|| resource.botany.into_iter().next())
                .flatten();
            meshes.validate()?;
            if meshes
                .assets
                .iter()
                .any(|a| a.rig.is_some() || !a.clips.is_empty())
                || meshes
                    .instances
                    .iter()
                    .any(|i| i.attachment.is_some() || i.playback.is_some())
            {
                return Err(invalid(
                    "Planet landmarks require static independent native meshes",
                ));
            }
            // Keep every material channel, rest coordinate and geometric moss
            // edge weight. Only resource names and rigid radial placement change.
            let prefix = format!("prop{index}_");
            for a in &mut meshes.assets {
                a.id = format!("{prefix}{}", a.id);
            }
            for i in &mut meshes.instances {
                i.id = format!("{prefix}{}", i.id);
                i.asset = format!("{prefix}{}", i.asset);
            }
            meshes.objects = Default::default();
            meshes.validate()?;
            let grounding = prop
                .ground_fit
                .as_ref()
                .map(|fit| fit_ground(&mut meshes, fit, runtime, anchor))
                .transpose()?;
            if require_cache && let Some(package)=&prop.render_package {
                let mut bytes=vec![];
                let cached = file(&root,&package.path,(crate::botany::representations::MAX_BYTES+32) as u64)
                    .and_then(|f| {
                        f.take((crate::botany::representations::MAX_BYTES+33) as u64)
                            .read_to_end(&mut bytes)
                            .map_err(|e| invalid(e.to_string()))?;
                        crate::botany::representations::Pack::decode(&bytes,&meshes)
                    })
                    // A package grown by an older generator no longer matches
                    // its recipe.
                    .and_then(|pack| match &recipe {
                        Some(r) if pack.recipe_hash != crate::botany::representations::recipe_hash(r)? => {
                            Err(invalid("Plant package grown by an older generator"))
                        }
                        _ => Ok(pack),
                    });
                match cached {
                    Ok(pack)=>packages.push(Arc::new(pack)),
                    // A plant carries its own images: a missing, older or
                    // mismatched package is regrown from it below.
                    Err(e)=>stale.push((index,e.message)),
                }
            }
            let normals = meshes
                .assets
                .iter()
                .map(|a| {
                    let mut n = vec![Vec3::ZERO; a.geometry.positions.len()];
                    crate::mesh_normals::accumulate(
                        &a.geometry.triangles,
                        &a.geometry.positions,
                        &mut n,
                    );
                    Arc::new(
                        n.into_iter()
                            .map(|v| v.try_normalize().unwrap_or(Vec3::Y).to_array())
                            .collect(),
                    )
                })
                .collect();
            landmarks.push(Landmark {
                anchor,
                meshes,
                recipe,
                normals,
                grounding,
            });
        }
        if !stale.is_empty() {
            packages.extend(regrow_packages(&root,&config,&landmarks,&stale,runtime)?);
        }
        let mut wood = crate::botany::contact::wood::Forest::default();
        if require_cache {
            // Keep only the axis index once the render package exists.
            for (index, landmark) in landmarks.iter_mut().enumerate() {
                if let Some(recipe) = landmark.recipe.take() {
                    let asset = format!("prop{index}_{}", recipe.parts()[0]);
                    if landmark.meshes.assets.iter().any(|a| a.id == asset) {
                        wood.insert(asset.clone(), &recipe)?;
                        if let Some(pack) = packages.iter_mut().find(|p| p.owns(&asset)) {
                            Arc::make_mut(pack).rig = wood.rig(&asset);
                        }
                    }
                }
            }
        }
        let blocked = config
            .props
            .iter()
            .any(|p| !p.groundcover_blockers.is_empty());
        let groundcover = if require_cache && blocked {
            let path = config.prepared_groundcover.as_deref().ok_or_else(|| {
                invalid("Prepare the environment groundcover mask before opening the scene")
            })?;
            let mut bytes = Vec::new();
            file(&root, path, super::groundcover::MAX_BYTES)
                .map_err(|e| invalid(format!("Prepare the scene groundcover mask: {}", e.message)))?
                .read_to_end(&mut bytes)
                .map_err(|e| invalid(format!("Prepare groundcover mask: {e}")))?;
            Some(Arc::new(super::groundcover::Baked::read(&bytes)?))
        } else {
            None
        };
        // Offline package preparation does not need the grown plants.
        let populations = if require_cache {
            config
                .populations
                .iter()
                .map(|p| super::population::grow(p, runtime, habitat.as_ref()))
                .collect::<Result<Vec<_>>>()?
        } else {
            vec![]
        };
        Ok(Arc::new(Self {
            config,
            habitat,
            wood,
            landmarks,
            wind,
            groundcover,
            packages,
            populations,
        }))
    }
    /// Largest grass bend the renderer can apply. The world wind may change
    /// after preparation, so this is the response's saturation, not a bound
    /// of today's field.
    pub(super) fn bend_bound(&self) -> f32 {
        match &self.config.wind {
            Some(w) if w.grass_response > 0. => crate::wind::grid::GRASS_BEND_LIMIT,
            _ => 0.,
        }
    }
    pub fn populations(&self) -> serde_json::Value {
        serde_json::json!(
            self.populations
                .iter()
                .map(|(_, g)| serde_json::json!({
                    "plants": g.plants.len(),
                    "candidate_sites": g.candidates,
                    "per_species": g.per_species,
                }))
                .collect::<Vec<_>>()
        )
    }
    pub fn grounding(&self) -> serde_json::Value {
        serde_json::json!(
            self.landmarks
                .iter()
                .map(|p| &p.grounding)
                .collect::<Vec<_>>()
        )
    }
    pub fn grass_coverage(&self, unit: DVec3) -> f32 {
        let suitability = match (&self.habitat, self.config.habitat.as_ref().and_then(|h| h.grass.as_ref())) {
            (Some(field), Some(profile)) => profile.fit(&field.sample(unit)) as f32,
            _ => 1.,
        };
        suitability * self.landmarks
            .iter()
            .zip(&self.config.props)
            .map(|(p, c)| {
                if c.clear_radius_meters == 0. {
                    1.
                } else {
                    let up = p.anchor.basis.y_axis;
                    let distance = p.anchor.radius * up.cross(unit).length().atan2(up.dot(unit));
                    let t = ((distance - c.clear_radius_meters) / 2.).clamp(0., 1.);
                    (t * t * (3. - 2. * t)) as f32
                }
            })
            .fold(1., f32::min)
            * self
                .config
                .populations
                .iter()
                .zip(&self.populations)
                .map(|(p, (anchor, _))| super::population::grass_light(p, *anchor, unit) as f32)
                .product::<f32>()
    }
    pub fn append_assets(
        &self,
        meshes: &mut meshes::Document,
        normals: &mut Vec<Arc<Vec<[f32; 3]>>>,
    ) {
        for p in &self.landmarks {
            meshes.assets.extend(p.meshes.assets.iter().cloned());
            normals.extend(p.normals.iter().cloned());
        }
    }
    // Refill the suffix after resident terrain. A rebase often changes
    // every transform while retaining thousands of instance strings.
    pub(super) fn refresh_instances(
        &self,
        current: Anchor,
        distance: f64,
        meshes: &mut meshes::Document,
        mut next: usize,
    ) {
        for (p, c) in self.landmarks.iter().zip(&self.config.props) {
            if c.template {
                continue;
            }
            let origin = p.anchor.origin_in(current);
            // Resources remain resident; only finite-horizon instances are emitted.
            if origin.length() > distance + 512. {
                continue;
            }
            let q = p.anchor.rotation_to(current).as_quat();
            for source in &p.meshes.instances {
                if next == meshes.instances.len() {
                    meshes.instances.push(source.clone());
                } else {
                    meshes.instances[next].clone_from(source);
                }
                let i = &mut meshes.instances[next];
                i.position = (origin.as_vec3() + q * Vec3::from(source.position)).to_array();
                i.rotation = (q * glam::Quat::from_array(source.rotation)).to_array();
                next += 1;
            }
        }
        for (index, (population, (_, grown))) in
            self.config.populations.iter().zip(&self.populations).enumerate()
        {
            let templates: Vec<&meshes::Document> = population
                .species
                .iter()
                .flat_map(|s| std::iter::once(s.prop).chain(s.variants.iter().copied()))
                .map(|prop| &self.landmarks[prop].meshes)
                .collect();
            super::population::append(
                index, population, grown, current, distance, &templates, meshes, &mut next,
            );
        }
        meshes.instances.truncate(next);
    }
    pub(crate) fn mist_anchor(&self) -> Option<Anchor> {
        self.wind
    }
    /// Only called while baking the coarse wind resistance of a mist bank.
    pub(crate) fn mist_trees(&self, origin: Anchor) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        self.populations.iter().flat_map(move |(_, grown)| {
            grown.plants.iter().map(move |tree| {
                (origin.project(tree.unit, tree.height).as_vec3(), tree.scale)
            })
        })
    }
    pub fn wind_frame(&self, anchor: Anchor) -> Option<WindFrame> {
        let origin = self.wind.as_ref()?;
        Some(WindFrame {
            origin: anchor.origin_in(*origin),
            rotation: anchor.rotation_to(*origin),
            response: self.config.wind.as_ref()?.grass_response,
        })
    }
}

/// Gust fronts across a stand of trees repeat every 64 of these, so the
/// travelled distance wraps and stays precise in f32.
const PLANT_GUST_METERS: f64 = 35.;
/// Drag (m²/s², v|v|) past which a crown streamlines: the force a plant
/// takes is d·k/(k+|d|), nearly v|v| in a breeze and levelling off in a
/// gale (`PLANT_DRAG_KNEE` in scene.wgsl).
const PLANT_DRAG_KNEE: f64 = 1200.;
/// Plant places wrap at this many metres: f32 keeps millimetres there.
const PLANT_PLACE_METERS: f64 = 16384.;
/// Cells per side of the plants' wind grid around the camera, and their
/// spacing in metres: the stand the eye can tell apart.
pub(crate) const PLANT_AIR_SIDE: usize = 16;
pub(crate) const PLANT_AIR_METERS: f64 = 24.;
/// Natural frequencies (Hz) the grid's springs are worked out at; a stem
/// between them blends the two.
pub(crate) const PLANT_AIR_HZ: [f64; 2] = [0.25, 0.8];
/// Damping ratio of the springs: a push carries a stem a little past its
/// new lean and a lull swings it back past rest.
const PLANT_DAMPING: f64 = 0.18;
/// Seconds the drag on the thin wood is smoothed over: shoots follow a
/// gust, not each eddy too small to move a limb.
const PLANT_DRAG_SECONDS: f64 = 0.3;
/// Longest step the springs integrate in one go, and the gap after which
/// they restart from the wind as it stands (a seek or a new scene).
const PLANT_STEP_SECONDS: f64 = 1. / 120.;
const PLANT_RESTART_SECONDS: f64 = 2.;
/// The world wind as plants read it in the scene shader. `head` holds the
/// mean wind ([x, z m/s, seconds, on]), steady: past the grid it drives
/// every plant at once, so the eddies at one point must not shake them all, the gust fronts used past
/// the grid ([direction x, z, travelled metres, 1 / wavelength]) and the
/// grid's place ([corner x, z, spacing, cells per side]) and the render
/// origin's place ([x, y, z, 0], wrapped every `PLANT_PLACE_METERS`). `cells` holds, per
/// grid cell (x fastest), the drag the world wind exerts across the ground,
/// v|v| smoothed a little, and that drag through a damped spring at each of
/// `PLANT_AIR_HZ`: [drag x, z, spring 0 x, z], [spring 1 x, z, 0, 0].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlantAir {
    pub head: [[f32; 4]; 4],
    pub cells: Vec<[f32; 4]>,
}
/// One ground cell's springs, kept from frame to frame while the cell is
/// near the camera: real springs integrate the drag over time, so eddies
/// faster than a stem's period barely move it.
#[derive(Clone, Copy, Debug)]
struct PlantCell {
    drag: glam::DVec2,
    springs: [(glam::DVec2, glam::DVec2); 2],
    seen: f64,
}
/// The plants' springs around the camera, carried across frames.
#[derive(Default, Debug)]
pub(crate) struct PlantAirState {
    time: Option<f64>,
    cells: std::collections::HashMap<(i64, i64), PlantCell>,
}
impl PlantAirState {
    /// Reconstruct the camera-local springs from the wind clock. An offline
    /// frame must not inherit the previous seek, camera or game viewport.
    /// Integrate only the recent restart interval, anchored to the shot time.
    pub(crate) fn for_shot(
        wind: &crate::wind::grid::Source,
        camera: glam::Vec3,
        elapsed: f64,
    ) -> Option<Arc<PlantAir>> {
        let mut state = Self::default();
        let history = elapsed.min(PLANT_RESTART_SECONDS);
        let mut source = wind.clone();
        let steps = (history * 60.).ceil() as u32;
        for i in (1..=steps).rev() {
            source.time = wind.time - history * f64::from(i) / f64::from(steps);
            state.step(&source, camera);
        }
        state.step(wind, camera)
    }


    pub(crate) fn step(&mut self, w: &crate::wind::grid::Source, camera: glam::Vec3) -> Option<std::sync::Arc<PlantAir>> {
        let local = w.rotation.inverse();
        let mean = local * w.field.mean_at(w.time);
        let flat = glam::DVec2::new(mean.x, mean.z);
        let speed = flat.length();
        let dir = if speed > 1e-3 { flat / speed } else { glam::DVec2::X };
        let travelled = (w.time * speed).rem_euclid(PLANT_GUST_METERS * 64.);
        let dt = self.time.map_or(f64::INFINITY, |t| w.time - t);
        if !(0. ..=PLANT_RESTART_SECONDS).contains(&dt) {
            self.cells.clear();
        }
        self.time = Some(w.time);
        // Plants are placed in world coordinates along the render axes: the
        // render point plus where the render origin sits in the field. A
        // render frame that travels with the eye then leaves every plant's
        // place, phase and air cell where they are. Wrapped for f32.
        let offset = local * w.origin;
        let wrapped = offset - (offset / PLANT_PLACE_METERS).round() * PLANT_PLACE_METERS;
        let shift = offset - wrapped;
        let eye = camera.as_dvec3() + offset;
        let half = PLANT_AIR_SIDE as f64 * 0.5;
        let first = glam::DVec2::new(
            (eye.x / PLANT_AIR_METERS).floor() - half,
            (eye.z / PLANT_AIR_METERS).floor() - half,
        );
        let snapshot = w.field.at_time(w.time);
        let height = eye.y;
        let steps = if dt.is_finite() { (dt / PLANT_STEP_SECONDS).ceil().max(1.) } else { 1. };
        let h = if dt.is_finite() { dt / steps } else { 0. };
        let smooth = if dt.is_finite() { 1. - (-dt / PLANT_DRAG_SECONDS).exp() } else { 1. };
        let mut cells = Vec::with_capacity(PLANT_AIR_SIDE * PLANT_AIR_SIDE * 2);
        for z in 0..PLANT_AIR_SIDE {
            for x in 0..PLANT_AIR_SIDE {
                let key = (first.x as i64 + x as i64, first.y as i64 + z as i64);
                let p = glam::DVec3::new((key.0 as f64 + 0.5) * PLANT_AIR_METERS, height, (key.1 as f64 + 0.5) * PLANT_AIR_METERS);
                let v = local * snapshot.sample(w.rotation * p);
                let flat = glam::DVec2::new(v.x, v.z);
                let drag = flat * flat.length();
                let drag = drag * (PLANT_DRAG_KNEE / (PLANT_DRAG_KNEE + drag.length()));
                let cell = self.cells.entry(key).or_insert(PlantCell { drag, springs: [(drag, glam::DVec2::ZERO); 2], seen: w.time });
                cell.seen = w.time;
                cell.drag += (drag - cell.drag) * smooth;
                for (hz, (x, v)) in PLANT_AIR_HZ.iter().zip(cell.springs.iter_mut()) {
                    let omega = std::f64::consts::TAU * hz;
                    for _ in 0..steps as u32 {
                        let a = (drag - *x) * (omega * omega) - *v * (2. * PLANT_DAMPING * omega);
                        *v += a * h;
                        *x += *v * h;
                    }
                }
                let [(slow, _), (fast, _)] = cell.springs;
                cells.push([cell.drag.x as f32, cell.drag.y as f32, slow.x as f32, slow.y as f32]);
                cells.push([fast.x as f32, fast.y as f32, 0., 0.]);
            }
        }
        let time = w.time;
        self.cells.retain(|_, c| time - c.seen < PLANT_RESTART_SECONDS);
        let corner = first * PLANT_AIR_METERS - glam::DVec2::new(shift.x, shift.z);
        Some(std::sync::Arc::new(PlantAir {
            head: [
                [mean.x as f32, mean.z as f32, w.time.rem_euclid(3600.) as f32, 1.],
                [dir.x as f32, dir.y as f32, travelled as f32, (1. / PLANT_GUST_METERS) as f32],
                [corner.x as f32, corner.y as f32, PLANT_AIR_METERS as f32, PLANT_AIR_SIDE as f32],
                [wrapped.x as f32, wrapped.y as f32, wrapped.z as f32, 0.],
            ],
            cells,
        }))
    }
}
/// Offline package preparation shares the exact grounding/renaming path used at
/// runtime. It does not rebake the source tree or alter its growth/collision.
pub(crate) fn prepare_plant_packages(root:&Path,path:&str,runtime:&runtime::Config)->Result<Vec<(String,crate::botany::representations::Pack)>> {
    let state=State::load_for_bake(root,path,runtime)?;let mut result=vec![];
    for (index,prop) in state.config.props.iter().enumerate(){
        if let Some(spec)=&prop.render_package {
            result.push((spec.path.clone(),landmark_package(&state.config,&state.landmarks,index,runtime)?));
        }
    }
    Ok(result)
}

/// Compile, in parallel, the packages that were missing or stale at load and
/// store them where the environment names them, so the next load reads them.
fn regrow_packages(
    root: &Path,
    config: &Config,
    landmarks: &[Landmark],
    stale: &[(usize, String)],
    runtime: &runtime::Config,
) -> Result<Vec<Arc<crate::botany::representations::Pack>>> {
    let started = std::time::Instant::now();
    let built = std::thread::scope(|scope| {
        let jobs = stale
            .iter()
            .map(|(index, _)| {
                scope.spawn(move || -> Result<(usize, crate::botany::representations::Pack)> {
                    Ok((*index, landmark_package(config, landmarks, *index, runtime)?))
                })
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .map(|j| j.join().unwrap_or_else(|_| Err(invalid("Plant package build panicked"))))
            .collect::<Result<Vec<_>>>()
    })?;
    let mut packs = vec![];
    for (index, pack) in built {
        let path = &config.props[index].render_package.as_ref().unwrap().path;
        let relative = Path::new(path);
        if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(invalid("Environment resources require relative project paths"));
        }
        let destination = root.join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|e| invalid(e.to_string()))?;
        }
        fs::write(&destination, pack.encode()?).map_err(|e| invalid(e.to_string()))?;
        packs.push(Arc::new(pack));
    }
    eprintln!(
        "Plant packages regrown: {} in {:.1} s ({})",
        stale.len(),
        started.elapsed().as_secs_f64(),
        stale.iter().map(|(i, why)| format!("prop{i}: {why}")).collect::<Vec<_>>().join("; ")
    );
    Ok(packs)
}

fn landmark_package(
    config: &Config,
    landmarks: &[Landmark],
    index: usize,
    runtime: &runtime::Config,
) -> Result<crate::botany::representations::Pack> {
    let (landmark, prop) = (&landmarks[index], &config.props[index]);
    let spec = prop.render_package.as_ref().ok_or_else(|| invalid("Prop has no render package"))?;
    let foliage = spec.foliage_assets.iter().map(|id| format!("prop{index}_{id}")).collect::<Vec<_>>();
    for id in &foliage {
        landmark.meshes.asset(id)?;
    }
    let prefix = format!("planet_prop{index}");
    match &landmark.recipe {
        Some(recipe) => generated_landmark(recipe, landmark, prop, runtime, &format!("prop{index}_"), &prefix),
        None => crate::botany::representations::compile_landmark(&prefix, &landmark.meshes, &foliage),
    }
}

/// A landmark grown from a botanical recipe gets the generator's own levels,
/// renamed and ground-fitted exactly like the resource it stands for.
fn generated_landmark(
    recipe: &crate::botany::Recipe,
    landmark: &Landmark,
    prop: &Prop,
    runtime: &runtime::Config,
    rename: &str,
    prefix: &str,
) -> Result<crate::botany::representations::Pack> {
    use crate::botany::{bake, moss_world, representations};
    let place = |doc: &mut meshes::Document| -> Result<()> {
        for a in &mut doc.assets {
            a.id = format!("{rename}{}", a.id);
        }
        for i in &mut doc.instances {
            i.id = format!("{rename}{}", i.id);
            i.asset = format!("{rename}{}", i.asset);
            i.position = [0.; 3];
            i.rotation = [0., 0., 0., 1.];
            i.scale = 1.;
        }
        doc.objects = Default::default();
        if let Some(fit) = &prop.ground_fit {
            fit_ground(doc, fit, runtime, landmark.anchor)?;
        }
        Ok(())
    };
    let mut full = bake::compile(recipe)?;
    place(&mut full.document)?;
    let moss = moss_world::prepared_layer(recipe).and_then(|(layer, placement)| {
        let id = format!("{rename}{}_moss_layer", recipe.prefix);
        let coat = landmark.meshes.asset(&id).ok()?;
        (!coat.geometry.triangles.is_empty()).then(|| (coat.clone(), layer, placement.scale))
    });
    let mut pack =
        representations::compile_placed(recipe, &landmark.meshes, &full, &place, Ok(moss))?;
    pack.reprefix(prefix);
    Ok(pack)
}
