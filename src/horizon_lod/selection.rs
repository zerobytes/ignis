use super::*;
use crate::render::RenderFrame;
#[derive(Default, Serialize)]
pub struct Stats {
    pub enabled: bool,
    pub selected_instances: usize,
    pub source_triangles: usize,
    pub selected_triangles: usize,
    pub per_level: [usize; 3],
    pub preview_level: Option<usize>,
    pub cpu_prepare_ms: f64,
    pub appearance_is_approximate: bool,
}
#[derive(Default)]
pub(crate) struct State {
    pack: Option<Arc<Pack>>,
    assets: Vec<Asset>,
    doc: meshes::Document,
    ready: Vec<(Entry, Vec<usize>)>,
    templates: Vec<crate::distant::selection::Draw>,
    pub frame: Option<Box<RenderFrame>>,
    pub stats: Stats,
}
impl State {
    pub fn prepare(&mut self, source: &RenderFrame, height: u32) -> Result<bool> {
        let started = std::time::Instant::now();
        self.stats = Stats {
            appearance_is_approximate: true,
            preview_level: source.mesh_lods.preview_level,
            ..Default::default()
        };
        let Some(pack) = source.mesh_lods.generic.as_ref() else {
            return Ok(false);
        };
        if !source.mesh_lod_settings.enabled
            || source.mesh_lod_settings.error_px <= 0.
            || source.planet_air.is_some()
            || source.selection.is_some()
            || source.selection_mesh.is_some()
            || !source.meshes.generic_lod_compatible()
            || !source.particles.samples.is_empty()
        {
            return Ok(false);
        }
        let input = &source.meshes.source;
        let changed = self.pack.as_ref().is_none_or(|p| !Arc::ptr_eq(p, pack))
            || self.assets.len() != input.assets.len()
            || self.assets.iter().zip(&input.assets).any(|(a, b)| {
                a.id != b.id
                    || !Arc::ptr_eq(&a.geometry, &b.geometry)
                    || a.material != b.material
                    || a.shading != b.shading
            });
        if changed {
            self.pack = Some(pack.clone());
            self.assets = input.assets.clone();
            self.doc = input.clone();
            self.ready.clear();
            self.templates.clear();
            self.frame = None;
            for e in &pack.entries {
                let Some(a) = input.assets.iter().find(|a| a.id == e.source) else {
                    continue;
                };
                // A native plant tier changes the geometry identity/digest before this stage.
                // Explicit supplied IGL1 packs are also authoritative over generated fallback.
                if source.mesh_lods.packs.iter().any(|p| p.asset == e.source)
                    || crate::distant::digest(a) != e.hash
                {
                    continue;
                }
                let mut slots = vec![];
                for l in &e.levels {
                    slots.push(self.doc.assets.len());
                    self.doc.assets.push(l.asset.clone());
                }
                self.ready.push((e.clone(), slots));
            }
        }
        if self.ready.is_empty() {
            return Ok(false);
        }
        self.doc.instances.clone_from(&input.instances);
        self.doc.objects = input.objects.clone();
        let eye = Vec3::from(source.camera.position);
        let forward = (Vec3::from(source.camera.target) - eye).normalize();
        let focal = height as f32 / (2. * (source.camera.fov_degrees.to_radians() * 0.5).tan());
        for i in &mut self.doc.instances {
            let Some((e, slots)) = self.ready.iter().find(|(e, _)| e.source == i.asset) else {
                continue;
            };
            if source.mesh_lods.external_sources.contains_key(&i.asset)
                || i.attachment.is_some()
                || i.playback.is_some()
            {
                continue;
            }
            let center = glam::Quat::from_array(i.rotation) * (Vec3::from(e.center) * i.scale)
                + Vec3::from(i.position);
            let radius = e.radius * i.scale.abs();
            let delta = center - eye;
            let depth = delta.dot(forward);
            if depth <= radius + 0.05 {
                continue;
            }
            let projected = 2. * radius * focal / (depth - radius)
                * (1. + delta.cross(forward).length() / depth);
            let scale = (source.mesh_lod_settings.error_px / 0.25).clamp(0., 4.);
            let choice = if let Some(level) = source.mesh_lods.preview_level {
                e.levels.get(level).map(|l| (level, l))
            } else {
                e.levels
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| projected <= l.diameter_px * scale)
                    .min_by_key(|(_, l)| l.asset.geometry.triangles.len())
            };
            if let Some((level, l)) = choice {
                i.asset = self.doc.assets[slots[level]].id.clone();
                self.stats.selected_instances += 1;
                self.stats.source_triangles += e.triangles;
                self.stats.selected_triangles += l.asset.geometry.triangles.len();
                if level < 3 {
                    self.stats.per_level[level] += 1;
                }
            }
        }
        if self.stats.selected_instances == 0 {
            return Ok(false);
        }
        let frame = self.frame.get_or_insert_with(|| {
            Box::new(RenderFrame {
                clip: source.clip,
                planet_air: None,
                suppress_diagnostic_grid: source.suppress_diagnostic_grid,
                meshes: Default::default(),
                particles: Default::default(),
                earthwork: Vec::new(),
                distant_meshes: source.distant_meshes.clone(),
                mesh_lods: source.mesh_lods.clone(),
                mesh_lod_settings: source.mesh_lod_settings,
                camera: source.camera.clone(),
                light: source.light.clone(),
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
        frame.meshes.follow_frame(&source.meshes);
        frame.camera = source.camera.clone();
        frame.earthwork.clone_from(&source.earthwork);
        frame.meshes.mist.inherit(&source.meshes.mist);
        frame.meshes.wind.clone_from(&source.meshes.wind);
        frame.clip = source.clip;
        frame.light = source.light.clone();
        frame.suppress_diagnostic_grid = source.suppress_diagnostic_grid;
        frame.distant_meshes = source.distant_meshes.clone();
        frame.mesh_lods = source.mesh_lods.clone();
        frame.mesh_lod_settings = source.mesh_lod_settings;
        frame.boxes.clone_from(&source.boxes);
        frame
            .player_primitives
            .clone_from(&source.player_primitives);
        frame.vision_guides.clone_from(&source.vision_guides);
        frame.hearing_guides.clone_from(&source.hearing_guides);
        frame.noise_guides.clone_from(&source.noise_guides);
        frame.route_guides.clone_from(&source.route_guides);
        frame.truncated_navigation_paths = source.truncated_navigation_paths;
        if self.templates.is_empty() {
            self.templates = frame.meshes.prepare_proxy_catalog(&self.doc)?;
            let normals = self
                .ready
                .iter()
                .flat_map(|(e, slots)| {
                    e.levels
                        .iter()
                        .zip(slots)
                        .map(|(l, s)| (*s, l.normals.clone()))
                })
                .collect::<Vec<_>>();
            frame.meshes.apply_proxy_normals(&normals)?;
        }
        frame
            .meshes
            .set_proxy_instances(&self.doc, &self.templates)?;
        self.stats.enabled = true;
        self.stats.cpu_prepare_ms = started.elapsed().as_secs_f64() * 1000.;
        Ok(true)
    }
}
