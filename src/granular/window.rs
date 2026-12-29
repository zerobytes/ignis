use super::document as gd;
use super::solver::World;

const GRAVITY: f32 = 9.81;

/// Laboratory presets. The engine itself only sees the granular document.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum SizeProfile {
    Blocks,
    Gravel,
}
impl SizeProfile {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Blocos originais",
            Self::Gravel => "Brita 1 · ~18 mm",
        }
    }
    fn size(self) -> f32 {
        match self {
            Self::Blocks => 1.,
            Self::Gravel => 0.018,
        }
    }
}

/// The laboratory's tray, stone and three materials as a granular document.
fn preset(profile: SizeProfile, count: usize) -> Result<gd::Document> {
    let size = profile.size();
    let side = if profile == SizeProfile::Gravel || count > 4096 {
        32
    } else {
        8
    };
    let half_width = if side == 32 {
        side as f32 * 1.14 * 0.5 + 2.
    } else {
        7.5
    } * size;
    let pitch = 1.14 * size;
    let layers = count.div_ceil(side * side) as f32;
    let extent = (side as f32 + 0.5) * pitch;
    let bottom = 1.4 * size - pitch * 0.5;
    let top = bottom + (layers + 0.5) * pitch;
    let material = |id: &str, density, color, roughness, metallic| gd::Material {
        id: id.into(),
        tags: vec![],
        density,
        friction: 0.65,
        color,
        roughness,
        metallic,
        events: vec![],
        impact_speed: 1.,
        release_speed: 2.,
    };
    let document = gd::Document {
        version: gd::VERSION,
        capacity: gd::MAX_CAPACITY,
        templates: vec![gd::Template {
            id: "stone".into(),
            shape: gd::Shape::ChamferedBox {
                extents: [0.78, 0.49, 0.64],
                bevel: 0.075,
            },
            linear: Some([[1., 0.23, 0.07], [0., 1., 0.09], [0.08, 0., 1.]]),
            size,
        }],
        materials: vec![
            material("rock", 2600., [0.44, 0.43, 0.39], 0.9, 0.),
            material("copper_vein", 4000., [0.39, 0.24, 0.12], 0.58, 0.55),
            material("dark_rock", 3250., [0.17, 0.24, 0.26], 0.72, 0.),
        ],
        container: Some(gd::Container {
            min: [-half_width, 0., -half_width],
            max: [half_width, top.max(half_width), half_width],
            walls: true,
            visible: true,
            color: [0.16, 0.19, 0.18],
        }),
        generators: vec![gd::Generator {
            id: "pile".into(),
            template: "stone".into(),
            materials: [("rock", 0.7), ("copper_vein", 0.12), ("dark_rock", 0.18)]
                .map(|(material, weight)| gd::Weighted {
                    material: material.into(),
                    weight,
                })
                .into(),
            min: [-extent * 0.5, bottom, -extent * 0.5],
            max: [extent * 0.5, top, extent * 0.5],
            count: count as u32,
            seed: 7,
            spacing: 1.14,
            jitter: 0.02,
            random_rotation: true,
            on_start: true,
            anchored: false,
        }],
        // The laboratory has no scene colliders of its own to rest on.
        solver: gd::Solver {
            collide_scene: false,
            ..Default::default()
        },
        placements: Vec::new(),
    };
    document.validate(gd::SCENE_VERSION)?;
    Ok(document)
}
use crate::{
    editor_ui::Graphics,
    meshes,
    model::{Camera, RoomRecipe},
    render::Renderer,
    service::Service,
};
use anyhow::Result;
use egui::{Color32, RichText};
use glam::Vec3;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

pub fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut count = None;
    let mut profile = SizeProfile::Blocks;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stone-world" => {}
            "--root" => {
                anyhow::ensure!(args.next().is_some(), "--root requires a path");
            }
            "--stones" => {
                count = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--stones requires a count"))?
                        .parse()?,
                );
            }
            "--stone-size" => {
                profile = match args.next().as_deref() {
                    Some("blocks") => SizeProfile::Blocks,
                    Some("gravel") => SizeProfile::Gravel,
                    _ => anyhow::bail!("--stone-size requires blocks or gravel"),
                };
            }
            "--help" | "-h" => {
                println!(
                    "ignis --stone-world [--stones 1..20000] [--stone-size blocks|gravel]\nInteractive stone laboratory; Space pause, N step, R reset. Drag right to orbit, middle to pan, wheel to zoom. Left click removes a stone; choose Impulse to scatter neighbors."
                );
                return Ok(());
            }
            _ => anyhow::bail!("Unknown stone-world argument: {arg}"),
        }
    }
    let mut app = App {
        lab: Lab::new(
            count.unwrap_or(if profile == SizeProfile::Gravel {
                20_000
            } else {
                768
            }),
            profile,
        )?,
        window: None,
        surface: None,
        config: None,
        graphics: None,
        input: None,
        last: Instant::now(),
        next_redraw: Instant::now(),
        accumulator: 0.,
        error: None,
        minimized: false,
        clock_wall: 0.,
        clock_sim: 0.,
        clock_active: false,
        clock_generation: 0,
    };
    EventLoop::new()?.run_app(&mut app)?;
    if let Some(error) = app.error {
        anyhow::bail!(error);
    }
    Ok(())
}

struct Lab {
    world: World,
    preset: gd::Document,
    active: SizeProfile,
    document: meshes::Document,
    service: Service,
    count: usize,
    profile: SizeProfile,
    prioritize_physics: bool,
    dropped_wall_seconds: f64,
    steps_last_frame: usize,
    clock_generation: u64,
    paused: bool,
    impulse: bool,
    radius: f32,
    camera: Camera,
    hovered: Option<usize>,
    removed: usize,
    message: String,
    capture: bool,
    render_ms: f64,
    presentation_ms: f64,
    slow: bool,
    physical_rate: Option<f64>,
    active_wall_seconds: f64,
    active_sim_seconds: f64,
}

impl Lab {
    fn new(count: usize, profile: SizeProfile) -> Result<Self> {
        let preset = preset(profile, count)?;
        let world = World::new(&preset)?;
        let mut document = meshes::Document::default();
        for (i, roughness) in [0.9, 0.58, 0.72].into_iter().enumerate() {
            document.assets.push(meshes::Asset {
                id: format!("stone_{i}"),
                geometry: world.templates[0].geometry.clone(),
                shading: meshes::Shading::Flat,
                material: crate::materials::Material {
                    reflectance: Some(crate::materials::Reflectance {
                        roughness,
                        f0: 0.04,
                        metallic: if i == 1 { 0.55 } else { 0. },
                    }),
                    ..Default::default()
                },
                rig: None,
                clips: vec![],
            });
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let service = Service::new(&root, RoomRecipe::default().generate()?)?;
        let mut lab = Self {
            world,
            preset,
            active: profile,
            document,
            service,
            count,
            profile,
            prioritize_physics: false,
            dropped_wall_seconds: 0.,
            steps_last_frame: 0,
            clock_generation: 0,
            paused: true,
            impulse: false,
            radius: 0.,
            camera: Camera {
                position: [16., 14., 19.],
                target: [0., 3., 0.],
                fov_degrees: 48.,
            },
            hovered: None,
            removed: 0,
            message: "Pronto. Inicie para soltar as pedras.".into(),
            capture: false,
            render_ms: 0.,
            presentation_ms: 0.,
            slow: false,
            physical_rate: None,
            active_wall_seconds: 0.,
            active_sim_seconds: 0.,
        };
        lab.sync_document();
        lab.document.validate()?;
        lab.fit_camera();
        Ok(lab)
    }

    fn fit_camera(&mut self) {
        let top = self
            .world
            .stones
            .iter()
            .filter(|s| s.alive)
            .map(|s| s.position.y)
            .fold(1., f32::max);
        let target = Vec3::new(0., top * 0.45, 0.);
        let distance = (top * 1.7).max(self.half_width() * 3.2);
        self.camera.target = target.to_array();
        self.camera.position =
            (target + Vec3::new(0.6, 0.5, 0.72).normalize() * distance).to_array();
    }

    /// Tray half width in solver units.
    fn half_width(&self) -> f32 {
        self.world.walls().map_or(7.5, |w| w[1])
    }

    fn reset(&mut self) -> Result<()> {
        let friction = self.world.friction_scale;
        let iterations = self.world.iterations;
        let substeps = self.world.substeps;
        let workers = self.world.query_workers;
        self.preset = preset(self.profile, self.count)?;
        self.world = World::new(&self.preset)?;
        self.active = self.profile;
        self.world.friction_scale = friction;
        self.world.iterations = iterations;
        self.world.substeps = substeps;
        self.world.query_workers = workers;
        // A reset starts a new session. Point all material assets at its template.
        for asset in self.document.assets.iter_mut().take(3) {
            asset.geometry = self.world.templates[0].geometry.clone();
        }
        self.hovered = None;
        self.clock_generation += 1;
        self.removed = 0;
        self.radius = 0.;
        self.dropped_wall_seconds = 0.;
        self.steps_last_frame = 0;
        self.paused = true;
        self.physical_rate = None;
        self.active_wall_seconds = 0.;
        self.active_sim_seconds = 0.;
        self.fit_camera();
        self.message = "Nova pilha preparada; simulação pausada.".into();
        Ok(())
    }

    fn step(&mut self) {
        if let Err(error) = self.world.step() {
            self.paused = true;
            self.message = error.to_string();
            eprintln!("Stone world: {error}");
        }
    }

    fn sync_document(&mut self) {
        self.document.instances.clear();
        // Group by material to preserve sharing/batching without copying vertices.
        for material in 0..3 {
            for s in self
                .world
                .stones
                .iter()
                .filter(|s| s.alive && s.material as usize == material)
            {
                let tint = 0.88 + (s.id.wrapping_mul(17) % 31) as f32 * 0.007;
                let base = [[0.44, 0.43, 0.39], [0.39, 0.24, 0.12], [0.17, 0.24, 0.26]][material];
                self.document.instances.push(meshes::Instance {
                    id: format!("stone_{}", s.id),
                    asset: format!("stone_{material}"),
                    position: s.position.to_array(),
                    rotation: s.rotation.to_array(),
                    scale: 1.,
                    color: base.map(|c| c * tint),
                    playback: None,
                    attachment: None,
                });
            }
        }
    }

    fn ui(&mut self, graphics: &mut Graphics, raw: egui::RawInput) -> egui::FullOutput {
        graphics.build_custom(raw, |ctx, texture| {
            egui::TopBottomPanel::top("stone_header").show(ctx, |ui| {
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("IGNIS").size(20.).strong().color(Color32::from_rgb(242,151,88)));
                    ui.separator();
                    ui.heading("Mundo de pedras");
                    ui.label("Laboratório interativo");
                });
                ui.add_space(6.);
            });
            egui::SidePanel::left("stone_controls").exact_width(275.).show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().slider_width = 110.;
                egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(12.);
                ui.heading("A pilha");
                ui.horizontal(|ui| {
                    if ui.button(if self.paused { "▶ Iniciar" } else { "Ⅱ Pausar" }).clicked() { self.paused = !self.paused; }
                    if ui.add_enabled(self.paused, egui::Button::new("Um passo")).clicked() { self.step(); }
                });
                ui.add_space(8.);
                egui::ComboBox::from_id_salt("stone_count").selected_text(format!("{} pedras", self.count)).show_ui(ui, |ui| {
                    for n in [128,256,768,1536,3072,10_000,20_000] { ui.selectable_value(&mut self.count,n,format!("{n} pedras")); }
                });
                egui::ComboBox::from_id_salt("stone_size").selected_text(self.profile.label()).show_ui(ui, |ui| {
                    for p in [SizeProfile::Blocks,SizeProfile::Gravel] { ui.selectable_value(&mut self.profile,p,p.label()); }
                });
                if ui.button("Brita 1 · 20 mil pedras").clicked() {
                    self.profile = SizeProfile::Gravel;
                    self.count = 20_000;
                    if let Err(e) = self.reset() { self.message = e.to_string(); }
                }
                ui.small("Quantidade e tamanho são aplicados ao reiniciar.");
                if ui.button("Reiniciar pilha").clicked() && let Err(e) = self.reset() { self.message = e.to_string(); }
                if ui.add_enabled(self.world.alive() < self.world.capacity, egui::Button::new("Soltar mais 64 pedras")).clicked() {
                    let generator = self.preset.generators[0].clone();
                    self.world.spawn(&self.preset, &generator, 64, true); self.hovered = None; self.paused = false;
                }
                if ui.button("Enquadrar pilha").clicked() { self.fit_camera(); }
                ui.separator();
                ui.heading("Interagir");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.impulse,false,"Retirar");
                    ui.selectable_value(&mut self.impulse,true,"Impulso");
                });
                ui.label("Raio da retirada (m)");
                ui.add(egui::Slider::new(&mut self.radius,0. ..=if self.active == SizeProfile::Gravel {8.*self.world.unit_m} else {2.}).fixed_decimals(3));
                ui.small("Raio zero retira somente a pedra apontada.");
                ui.add_space(8.);
                ui.label("Clique esquerdo: usar ferramenta\nArraste direito: girar câmera\nArraste central: deslocar câmera\nRoda: aproximar / afastar\nEspaço: pausar · N: passo · R: reiniciar");
                ui.separator();
                ui.collapsing("Simulação", |ui| {
                    ui.add(egui::Slider::new(&mut self.world.friction_scale,0. ..=2.).text("Atrito (×)"));
                    ui.add(egui::Slider::new(&mut self.world.iterations,2..=12).text("Iterações"));
                    ui.add(egui::Slider::new(&mut self.world.substeps,1..=6).text("Subpassos"));
                    let worker_limit = self.world.query_worker_limit();
                    ui.label("Threads de consulta");
                    ui.add(egui::Slider::new(&mut self.world.query_workers,1..=worker_limit));
                    ui.small("Menos resolução reduz custo e estabilidade. Todas as pedras participam; sem repouso automático.");
                });
                ui.separator();
                ui.checkbox(&mut self.prioritize_physics,"Priorizar física").on_hover_text("Permite até 8 passos e 50 ms de trabalho entre imagens, em vez de 4 passos e 20 ms. Um passo em curso termina inteiro. Não aumenta o passo físico nem garante tempo real quando a CPU está saturada.");
                ui.small(if self.prioritize_physics {"Mais passos entre imagens; a resposta visual pode ficar mais lenta."} else {"Limite de trabalho entre imagens preserva a resposta dos controles."});
                ui.label(format!("Tamanho ativo: {}",self.active.label()));
                ui.small(format!("Bandeja: {:.3} × {:.3} m",self.half_width()*2.*self.world.unit_m,self.half_width()*2.*self.world.unit_m));
                if self.active == SizeProfile::Gravel {ui.small("Escala listrada na borda: 10 cm (10 divisões).");}
                ui.small(format!("Passo fixo: {:.3} ms",self.world.step_seconds*1000.));
                ui.label(format!("{} presentes · {} retiradas",self.world.alive(),self.removed));
                ui.label(format!("{} em movimento",self.world.stats.moving));
                ui.label(format!("Tempo simulado: {:.2} s",self.world.stats.simulated_seconds));
                ui.label(format!("Gravidade: {GRAVITY:.2} m/s²"));
                ui.label(if self.paused { "Ritmo físico: pausado".into() } else {
                    self.physical_rate.map_or_else(||"Ritmo físico: medindo…".into(),|r|format!("Ritmo físico: {:.0}% do tempo real",r*100.))
                });
                ui.label(format!("Física: {:.2} ms / passo",self.world.stats.milliseconds));
                ui.label(format!("Render CPU: {:.2} ms",self.render_ms));
                ui.label(format!("Apresentação: {:.1} ms",self.presentation_ms));
                ui.small(format!("{} passos / imagem · {:.2} s de atraso descartado",self.steps_last_frame,self.dropped_wall_seconds));
                ui.small(format!("{} avaliações de pares / passo\n{} correções de contato / passo", self.world.stats.candidates,self.world.stats.contacts));
                ui.small(format!("{} reconstruções de contatos / passo", self.world.stats.contact_refreshes));
                ui.small(format!("Consultas em até {} threads",self.world.stats.workers.max(1)));
                ui.small(format!("Busca: {:.2} ms · Convexos: {:.2} ms",self.world.stats.broadphase_ms,self.world.stats.narrowphase_ms));
                if self.slow { ui.colored_label(Color32::from_rgb(247,180,95),"Simulação abaixo do tempo real"); }
                if let Some(i) = self.hovered {
                    let s = &self.world.stones[i];
                    ui.label(format!("Pedra #{} · {}",s.id,["Rocha","Veio de cobre","Rocha escura"][s.material as usize]));
                }
                ui.add_space(8.);
                if ui.button("Salvar captura").clicked() { self.capture = true; }
                ui.small(&self.message);
                ui.separator();
                ui.small("Protótipo local: contatos convexos, gravidade e atrito. Grama, árvores, coesão, salvamento do mundo e integração de gameplay ainda pendentes.");
                });
            });
            let view = egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let size = ui.available_size();
                ui.add(egui::Image::new((texture,size)).sense(egui::Sense::click_and_drag()))
            }).inner;
            if view.hovered() || view.dragged() {
                let delta = ctx.input(|i| i.pointer.delta());
                let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
                let orbit = view.dragged_by(egui::PointerButton::Secondary);
                let pan = view.dragged_by(egui::PointerButton::Middle);
                if orbit || pan || scroll != 0. {
                    self.camera = crate::editor_ui::navigate_camera(&self.camera,if orbit || pan {delta} else {egui::Vec2::ZERO},scroll,pan);
                }
                self.hovered = ctx.pointer_hover_pos().and_then(|p| {
                    let r = view.rect;
                    let eye = Vec3::from(self.camera.position);
                    let forward = (Vec3::from(self.camera.target)-eye).normalize();
                    let right = forward.cross(Vec3::Y).normalize();
                    let up = right.cross(forward);
                    let tangent = (self.camera.fov_degrees.to_radians()*0.5).tan();
                    let direction = (forward + right*((p.x-r.left())/r.width()*2.-1.)*tangent*r.aspect_ratio()
                        + up*(1.-(p.y-r.top())/r.height()*2.)*tangent).normalize();
                    self.world.pick(eye,direction).map(|(i,_)|i)
                });
                if view.clicked_by(egui::PointerButton::Primary) && let Some(index) = self.hovered {
                    if self.impulse {
                        let unit = self.world.unit_m;
                        self.world.impulse(self.world.stones[index].position * unit, 3. * unit, 6. * unit.sqrt(), 0.6);
                        self.message = if self.paused { "Impulso aplicado. Inicie para continuar." } else { "Impulso aplicado à pilha." }.into();
                    } else {
                        let removed = self.world.remove(index,self.radius,None);
                        self.removed += removed;
                        self.message = format!("{removed} pedra(s) retirada(s).");
                        self.hovered = None;
                    }
                }
            } else { self.hovered = None; }
            Some(view.rect)
        })
    }

    fn update_frame(&mut self, graphics: &mut Graphics) {
        if graphics.custom_frame_mut().is_none() {
            graphics.update_custom_scene(&self.service);
        }
        self.sync_document();
        let frame = graphics.custom_frame_mut().unwrap();
        frame.boxes.clear();
        frame.boxes.push(crate::render::RenderBox {
            geometry: crate::geometry::Geometry::Box,
            position: [0., -0.2, 0.],
            size: [self.half_width() * 2., 0.4, self.half_width() * 2.],
            color: [0.16, 0.19, 0.18],
        });
        if self.active == SizeProfile::Gravel {
            let cm = 0.01 / self.world.unit_m;
            for i in 0..10 {
                frame.boxes.push(crate::render::RenderBox {
                    geometry: crate::geometry::Geometry::Box,
                    position: [(i as f32 - 4.5) * cm, 0.015, self.half_width() - 0.6],
                    size: [cm, 0.03, 0.35],
                    color: if i % 2 == 0 {
                        [0.85, 0.82, 0.72]
                    } else {
                        [0.03, 0.04, 0.04]
                    },
                });
            }
        }
        frame.player_primitives.clear();
        frame.vision_guides.clear();
        frame.hearing_guides.clear();
        frame.noise_guides.clear();
        frame.route_guides.clear();
        frame.suppress_diagnostic_grid = true;
        frame.camera = self.camera.clone();
        frame.light.direction = [-0.5, -1., -0.4];
        frame.light.ambient = 0.36;
        frame.light.atmosphere = None;
        frame.light.shadow = Some(crate::model::DirectionalShadow {
            center: [0., 2., 0.],
            extent: self.half_width() * 2.4,
            resolution: 1024,
            bias: 0.0015,
            receiver_plane_bias: true,
            caster_padding_meters: 0.,
            edge_fade_meters: 0.,
        });
        frame.selection_mesh = self
            .hovered
            .map(|i| format!("stone_{}", self.world.stones[i].id));
        frame.meshes.update(&self.document, 0);
    }

    fn save_capture(&mut self, graphics: &mut Graphics) -> Result<()> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/stone-world");
        std::fs::create_dir_all(&root)?;
        let selection = graphics.custom_frame_mut().unwrap().selection_mesh.take();
        let png = graphics.capture_custom_scene(1280, 900);
        graphics.custom_frame_mut().unwrap().selection_mesh = selection;
        std::fs::write(root.join("current.png"), png?)?;
        let stats = &self.world.stats;
        let snapshot: Vec<_> = self.world.stones.iter().filter(|s|s.alive).map(|s|serde_json::json!({
            "id":s.id,"position":(s.position*self.world.unit_m).to_array(),"rotation":s.rotation.to_array(),"material":s.material,
        })).collect();
        std::fs::write(
            root.join("current.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "stones":snapshot,"removed":self.removed,"simulated_seconds":stats.simulated_seconds,
                "physics_ms_last_step":stats.milliseconds,"candidate_pair_evaluations_last_step":stats.candidates,
                "contact_corrections_last_step":stats.contacts,"maximum_transient_penetration_last_step":stats.maximum_penetration*self.world.unit_m,
                "iterations":self.world.iterations,"substeps":self.world.substeps,"friction_scale":self.world.friction_scale,
                "gravity_m_s2":GRAVITY,"physical_rate_recent":self.physical_rate,
                "active_wall_seconds":self.active_wall_seconds,"active_sim_seconds":self.active_sim_seconds,
                "contact_refreshes_last_step":stats.contact_refreshes,
                "query_workers_requested":self.world.query_workers,"query_workers_last_step":stats.workers,
                "broadphase_ms_last_step":stats.broadphase_ms,"narrowphase_ms_last_step":stats.narrowphase_ms,
                "size_profile":self.active.label(),"positions_unit":"meters",
                "geometry_meters":self.world.templates[0].geometry.positions.iter().map(|&p|(Vec3::from(p)*self.world.unit_m).to_array()).collect::<Vec<_>>(),
                "meters_per_render_unit":self.world.unit_m,"tray_width_m":self.half_width()*2.*self.world.unit_m,
                "fixed_tick_seconds":self.world.step_seconds,"prioritize_physics":self.prioritize_physics,
                "dropped_wall_seconds":self.dropped_wall_seconds,"steps_last_frame":self.steps_last_frame,
                "camera_render_units":self.camera,"scope":"manual session snapshot, not a replay or acceptance test",
            }))?,
        )?;
        self.message = "Captura atual em artifacts/stone-world/current.png".into();
        Ok(())
    }
}

struct App {
    lab: Lab,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    graphics: Option<Graphics>,
    input: Option<egui_winit::State>,
    last: Instant,
    next_redraw: Instant,
    accumulator: f32,
    error: Option<String>,
    minimized: bool,
    clock_wall: f64,
    clock_sim: f64,
    clock_active: bool,
    clock_generation: u64,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let result = (|| -> Result<()> {
            let window = Arc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_title("Ignis · Mundo de pedras — ritmo físico")
                        .with_inner_size(winit::dpi::LogicalSize::new(1280., 850.)),
                )?,
            );
            let instance = wgpu::Instance::new(&Default::default());
            let surface = instance.create_surface(window.clone())?;
            let renderer = pollster::block_on(Renderer::new(&instance, Some(&surface)))?;
            let size = window.inner_size();
            let mut config = surface
                .get_default_config(&renderer.adapter, size.width.max(1), size.height.max(1))
                .ok_or_else(|| anyhow::anyhow!("Unsupported stone-world surface"))?;
            config.format = renderer.format;
            config.present_mode = wgpu::PresentMode::AutoVsync;
            surface.configure(&renderer.device, &config);
            let graphics = Graphics::new(renderer);
            self.input = Some(egui_winit::State::new(
                graphics.context.clone(),
                egui::ViewportId::ROOT,
                window.as_ref(),
                Some(window.scale_factor() as f32),
                window.theme(),
                None,
            ));
            self.graphics = Some(graphics);
            self.surface = Some(surface);
            self.config = Some(config);
            self.window = Some(window);
            self.last = Instant::now();
            Ok(())
        })();
        if let Err(e) = result {
            self.error = Some(e.to_string());
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(window) = &self.window else {
            return;
        };
        let response = self.input.as_mut().unwrap().on_window_event(window, &event);
        if response.repaint && !matches!(&event, WindowEvent::RedrawRequested) {
            window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Occluded(value) => {
                self.minimized = value;
                self.last = Instant::now();
                self.clock_active = false;
                self.accumulator = 0.;
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if !self.minimized {
                    let c = self.config.as_mut().unwrap();
                    c.width = size.width;
                    c.height = size.height;
                    self.surface
                        .as_ref()
                        .unwrap()
                        .configure(&self.graphics.as_ref().unwrap().renderer.device, c);
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if !response.consumed && event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Space) => self.lab.paused = !self.lab.paused,
                    PhysicalKey::Code(KeyCode::KeyN) if self.lab.paused => self.lab.step(),
                    PhysicalKey::Code(KeyCode::KeyR) => {
                        if let Err(e) = self.lab.reset() {
                            self.lab.message = e.to_string();
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested if !self.minimized => {
                let result = (|| -> Result<()> {
                    let now = Instant::now();
                    let elapsed = now.duration_since(self.last).as_secs_f32();
                    self.last = now;
                    self.lab.presentation_ms = f64::from(elapsed) * 1000.;
                    let active_elapsed = if self.clock_active
                        && self.clock_generation == self.lab.clock_generation
                    {
                        elapsed
                    } else {
                        self.accumulator = 0.;
                        self.clock_wall = 0.;
                        self.clock_sim = 0.;
                        0.
                    };
                    self.clock_active = !self.lab.paused;
                    self.clock_generation = self.lab.clock_generation;
                    if !self.lab.paused {
                        let before = self.lab.world.stats.simulated_seconds;
                        let tick = self.lab.world.step_seconds;
                        self.lab.dropped_wall_seconds += f64::from((active_elapsed - 0.1).max(0.));
                        self.accumulator += active_elapsed.min(0.1);
                        let start = Instant::now();
                        let mut steps = 0;
                        let max_steps = if self.lab.prioritize_physics { 8 } else { 4 };
                        let budget = Duration::from_millis(if self.lab.prioritize_physics {
                            50
                        } else {
                            20
                        });
                        while self.accumulator >= tick && steps < max_steps && !self.lab.paused {
                            self.lab.step();
                            self.accumulator -= tick;
                            steps += 1;
                            if start.elapsed() > budget {
                                break;
                            }
                        }
                        self.lab.steps_last_frame = steps;
                        self.lab.slow = self.accumulator >= tick;
                        // Never enlarge the physical timestep to catch up with the wall clock.
                        self.lab.dropped_wall_seconds +=
                            f64::from((self.accumulator - tick).max(0.));
                        self.accumulator = self.accumulator.min(tick);
                        let advanced = self.lab.world.stats.simulated_seconds - before;
                        self.clock_wall += f64::from(active_elapsed);
                        self.clock_sim += advanced;
                        self.lab.active_wall_seconds += f64::from(active_elapsed);
                        self.lab.active_sim_seconds += advanced;
                        if self.clock_wall >= 1. {
                            self.lab.physical_rate = Some(self.clock_sim / self.clock_wall);
                            self.clock_wall = 0.;
                            self.clock_sim = 0.;
                        }
                    } else {
                        self.accumulator = 0.;
                        self.lab.slow = false;
                        self.clock_wall = 0.;
                        self.clock_sim = 0.;
                        self.lab.physical_rate = None;
                    }
                    let graphics = self.graphics.as_mut().unwrap();
                    let raw = self.input.as_mut().unwrap().take_egui_input(window);
                    let out = self.lab.ui(graphics, raw);
                    self.input
                        .as_mut()
                        .unwrap()
                        .handle_platform_output(window, out.platform_output.clone());
                    self.lab.update_frame(graphics);
                    let surface = self.surface.as_ref().unwrap();
                    let target = match surface.get_current_texture() {
                        Ok(t) => t,
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            surface.configure(
                                &graphics.renderer.device,
                                self.config.as_ref().unwrap(),
                            );
                            return Ok(());
                        }
                        Err(wgpu::SurfaceError::Timeout) => return Ok(()),
                        Err(e) => return Err(e.into()),
                    };
                    let start = Instant::now();
                    let size = window.inner_size();
                    graphics.paint(
                        out,
                        &target.texture.create_view(&Default::default()),
                        size.width,
                        size.height,
                    )?;
                    self.lab.render_ms = start.elapsed().as_secs_f64() * 1000.;
                    target.present();
                    if self.lab.capture {
                        self.lab.capture = false;
                        if let Err(e) = self.lab.save_capture(graphics) {
                            self.lab.message = e.to_string();
                        }
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    self.error = Some(e.to_string());
                    el.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.minimized {
            el.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        if now >= self.next_redraw {
            self.next_redraw = now + Duration::from_millis(if self.lab.paused { 80 } else { 8 });
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_redraw));
    }
}
