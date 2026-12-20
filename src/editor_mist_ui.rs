//! Draft separately so dragging a slider doesn't reset the simulation on every event.
use super::*;
use crate::mist::{Climate, Kind, MAX_ZONES, Mode, Quality, Shape, Zone};

fn scalar(ui: &mut egui::Ui, label: &str, x: &mut f32, max: f32) {
    ui.add(egui::Slider::new(x, 0. ..=max).text(label));
}
fn xyz(ui: &mut egui::Ui, label: &str, p: &mut [f32; 3], bounds: std::ops::RangeInclusive<f32>) {
    ui.label(label);
    ui.horizontal_wrapped(|ui| {
        for (x, axis) in p.iter_mut().zip(["X ", "Y ", "Z "]) {
            ui.add(
                egui::DragValue::new(x)
                    .speed(0.05)
                    .range(bounds.clone())
                    .prefix(axis),
            );
        }
    });
}
fn color(ui: &mut egui::Ui, c: &mut [f32; 3]) {
    ui.horizontal(|ui| {
        ui.color_edit_button_rgb(c);
        ui.label("Cor da dispersão");
    });
}
fn climate(ui: &mut egui::Ui, a: &mut Climate) {
    ui.checkbox(&mut a.enabled, "Formação automática");
    ui.collapsing("Água, floresta e clima", |ui| {
        ui.label("Fontes de umidade");
        scalar(ui, "Água parada", &mut a.water, 4.);
        scalar(ui, "Correntes e rios", &mut a.rivers, 4.);
        scalar(ui, "Respingos", &mut a.spray, 4.);
        scalar(ui, "Solo úmido", &mut a.soil, 4.);
        scalar(ui, "Floresta", &mut a.forest, 4.);
        ui.add(egui::Slider::new(&mut a.canopy_radius_m, 0.5..=100.).text("Raio da copa (m)"));
        ui.collapsing("Árvores importadas", |ui| {
            ui.label("IDs dos assets cuja implantação indica uma copa.");
            let mut remove = None;
            for (i, id) in a.canopy_assets.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("−").clicked() {
                        remove = Some(i);
                    }
                    ui.text_edit_singleline(id);
                });
            }
            if let Some(i) = remove {
                a.canopy_assets.remove(i);
            }
            if ui.small_button("+ Asset").clicked() {
                a.canopy_assets.push(String::new());
            }
        });
        ui.separator();
        scalar(ui, "Umidade relativa", &mut a.humidity, 1.);
        ui.add(egui::Slider::new(&mut a.temperature_c, -60. ..=65.).text("Ar (°C)"));
        scalar(ui, "Resfriamento (°C)", &mut a.cooling_c, 30.);
        scalar(ui, "Sol", &mut a.solar_drying, 1.);
        scalar(ui, "Altitude (°C/km)", &mut a.lapse_c_km, 15.);
        scalar(ui, "Dispersão pelo vento", &mut a.wind_drying, 1.);
        scalar(ui, "Arraste", &mut a.wind, 4.);
        color(ui, &mut a.color);
        scalar(ui, "Densidade (1/m)", &mut a.density, 4.);
        ui.add(
            egui::Slider::new(&mut a.height_m, 0.1..=150.)
                .logarithmic(true)
                .text("Altura (m)"),
        );
        scalar(ui, "Variação", &mut a.variation, 1.);
        ui.add(
            egui::Slider::new(&mut a.scale_m, 0.1..=500.)
                .logarithmic(true)
                .text("Escala (m)"),
        );
    });
}
fn zone(ui: &mut egui::Ui, z: &mut Zone) {
    ui.checkbox(&mut z.enabled, "Ativo");
    ui.text_edit_singleline(&mut z.id);
    ui.collapsing("Tags de contato", |ui| {
        let mut remove = None;
        for (i, tag) in z.tags.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("−").clicked() {
                    remove = Some(i);
                }
                ui.text_edit_singleline(tag);
            });
        }
        if let Some(i) = remove {
            z.tags.remove(i);
        }
        if z.tags.len() < 16 && ui.small_button("+ Tag").clicked() {
            z.tags.push(String::new());
        }
    });
    if z.environmental() {
        ui.label("Depende da formação automática e do clima.");
    }
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut z.shape, Shape::Box, "Caixa");
        ui.selectable_value(&mut z.shape, Shape::Ellipsoid, "Elipsoide");
    });
    xyz(ui, "Centro (m)", &mut z.center, -1e6..=1e6);
    xyz(ui, "Dimensões (m)", &mut z.size, 0.05..=1e5);
    ui.add(
        egui::DragValue::new(&mut z.yaw_degrees)
            .speed(1.)
            .suffix("° de rotação"),
    );
    ui.add(egui::Slider::new(&mut z.softness, 0.001..=1.).text("Borda suave"));
    ui.horizontal_wrapped(|ui| {
        for (m, name) in [
            (Mode::Add, "Somar"),
            (Mode::Replace, "Substituir"),
            (Mode::Multiply, "Multiplicar"),
            (Mode::Limit, "Limitar"),
            (Mode::Tint, "Tingir"),
            (Mode::Exclude, "Excluir"),
        ] {
            ui.selectable_value(&mut z.mode, m, name);
        }
    });
    let emit = matches!(z.mode, Mode::Add | Mode::Replace);
    if !emit {
        z.release = false;
        z.bank = None;
        z.dense = None;
    }
    if !matches!(z.mode, Mode::Exclude | Mode::Tint) {
        ui.add(
            egui::Slider::new(&mut z.density, 0. ..=16.)
                .logarithmic(true)
                .smallest_positive(0.001)
                .text(if z.mode == Mode::Multiply {
                    "Fator"
                } else {
                    "Densidade (1/m)"
                }),
        );
    }
    if emit || z.mode == Mode::Tint {
        color(ui, &mut z.color);
        scalar(ui, "Dispersão da luz", &mut z.scattering, 1.);
    }
    if emit {
        scalar(ui, "Irregularidade", &mut z.variation, 1.);
        ui.add(
            egui::Slider::new(&mut z.scale_m, 0.05..=500.)
                .logarithmic(true)
                .text("Escala (m)"),
        );
        scalar(ui, "Influência do vento", &mut z.wind, 4.);
        let mut moving = z.bank.is_some();
        if ui
            .checkbox(&mut moving, "Banco transportado pelo vento")
            .changed()
        {
            z.bank = moving.then(crate::mist::Bank::default);
            z.release = false;
            if !moving {
                z.dense = None;
            }
        }
        let environmental = z.environmental();
        if let Some(b) = z.bank.as_mut() {
            ui.checkbox(&mut b.follow_ground, "Altura relativa ao terreno");
            if z.mode == Mode::Add && !environmental {
                let mut dense = z.dense.is_some();
                if ui
                    .checkbox(&mut dense, "Gás pesado em escoamento")
                    .changed()
                {
                    z.dense = dense.then(Default::default);
                }
                if let Some(d) = &mut z.dense {
                    z.size[2] = z.size[0];
                    z.yaw_degrees = 0.;
                    ui.label("Fonte circular. A margem define até onde o gás pode escoar.");
                    ui.add(
                        egui::Slider::new(&mut d.initial_m, 0.0..=z.size[1])
                            .text("Camada inicial (m)"),
                    );
                    ui.add(
                        egui::Slider::new(&mut d.rate_m3_s, 0.0..=1000.)
                            .logarithmic(true)
                            .text("Vazão (m³/s)"),
                    );
                    ui.add(
                        egui::Slider::new(&mut d.relative_density, 1.001..=100.)
                            .logarithmic(true)
                            .text("Densidade relativa ao ar"),
                    );
                    ui.add(
                        egui::Slider::new(&mut d.recovery_s, 0.0..=86400.)
                            .logarithmic(true)
                            .text("Reposição da camada (s, 0 desliga)"),
                    );
                    scalar(ui, "Atrito", &mut d.friction, 50.);
                    scalar(ui, "Difusão", &mut d.diffusion, 2.);
                    let mut id = d.feed_from.clone().unwrap_or_default();
                    ui.label("Pluma de origem (ID opcional)");
                    if ui.text_edit_singleline(&mut id).changed() {
                        d.feed_from = (!id.trim().is_empty()).then_some(id);
                    }
                }
            } else {
                z.dense = None;
            }

            ui.collapsing("Formação e movimento", |ui| {
                for (name, x, max) in [
                    ("Reposição (s)", &mut b.refill_s, 300.),
                    ("Dissipação (s)", &mut b.decay_s, 300.),
                    ("Margem para deslocamento (m)", &mut b.margin_m, 512.),
                ] {
                    ui.add(egui::Slider::new(x, 0.1..=max).logarithmic(true).text(name));
                }
                scalar(ui, "Coesão", &mut b.cohesion, 1.);
                scalar(ui, "Turbulência", &mut b.turbulence, 1.);
                scalar(ui, "Assentamento (m/s)", &mut b.settling_mps, 10.);
                ui.add(egui::Slider::new(&mut z.rise_mps, -50. ..=50.).text("Subida (m/s)"));
            });
        } else {
            ui.checkbox(&mut z.release, "Deixar a pluma sair da região");
        }
        ui.collapsing("Transporte", |ui| {
            xyz(ui, "Velocidade extra (m/s)", &mut z.drift, -100. ..=100.);
            if z.release {
                ui.add(egui::Slider::new(&mut z.rise_mps, -50. ..=50.).text("Subida (m/s)"));
                scalar(ui, "Resfriamento (1/s)", &mut z.cooling, 10.);
                scalar(ui, "Expansão (m/s)", &mut z.spread, 5.);
                ui.add(egui::Slider::new(&mut z.lifetime_s, 0.1..=60.).text("Vida (s)"));
            }
        });
    }
    ui.collapsing("Horário e repetição", |ui| {
        ui.label("O zero em duração mantém a fonte ativa. Período zero desliga a repetição.");
        for (name, x) in [
            ("Início", &mut z.start_s),
            ("Duração", &mut z.duration_s),
            ("Transição", &mut z.fade_s),
            ("Período", &mut z.period_s),
        ] {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.add(
                    egui::DragValue::new(x)
                        .speed(0.1)
                        .range(0. ..=1e8)
                        .suffix(" s"),
                );
            });
        }
    });
}
pub(super) fn panel(
    ui: &mut egui::Ui,
    service: &crate::service::Service,
    state: &mut State,
    commands: &mut Vec<Command>,
    paused: bool,
) {
    ui.collapsing("Neblina, vapor e fumaça", |ui| {
        let doc = &mut state.mist;
        ui.checkbox(&mut doc.enabled, "Volumes atmosféricos");
        ui.checkbox(&mut doc.interactions, "Interação com corpos e esteiras");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut doc.quality, Quality::Low, "Leve");
            ui.selectable_value(&mut doc.quality, Quality::Balanced, "Equilibrada");
            ui.selectable_value(&mut doc.quality, Quality::High, "Alta");
        });
        ui.add(
            egui::Slider::new(&mut doc.distance_m, 4. ..=512.)
                .logarithmic(true)
                .text("Alcance ambiental (m)"),
        );
        ui.horizontal_wrapped(|ui| {
            let mut adapt = doc.target_fps != 0;
            if ui.checkbox(&mut adapt, "Qualidade adaptativa").changed() {
                doc.target_fps = if adapt { 60 } else { 0 };
            }
            if adapt {
                ui.add(
                    egui::DragValue::new(&mut doc.target_fps)
                        .range(15..=240)
                        .suffix(" FPS"),
                );
            }
        });
        climate(ui, &mut doc.automatic);
        let mut clouds = doc.clouds.is_some();
        if ui
            .checkbox(&mut clouds, "Detalhes de nuvem nos bancos")
            .changed()
        {
            doc.clouds = clouds.then(crate::mist::Clouds::default);
        }
        if let Some(c) = &mut doc.clouds {
            ui.collapsing("Estrutura das nuvens", |ui| {
                scalar(ui, "Agrupamento", &mut c.grouping, 1.);
                scalar(ui, "Porosidade", &mut c.porosity, 1.);
                scalar(ui, "Erosão", &mut c.erosion, 1.);
                scalar(ui, "Filamentos", &mut c.filaments, 1.);
                scalar(ui, "Contraste", &mut c.contrast, 1.);
            });
        }
        let mut lit = doc.sunlight.is_some();
        if ui.checkbox(&mut lit, "Luz solar na neblina").changed() {
            doc.sunlight = lit.then(crate::mist::Sunlight::default);
        }
        if let Some(s) = &mut doc.sunlight {
            ui.collapsing("Iluminação da neblina", |ui| {
                scalar(ui, "Sombras da cena", &mut s.shadows, 1.);
                scalar(ui, "Autossombreamento dos bancos", &mut s.self_shadow, 1.);
                scalar(ui, "Luz indireta", &mut s.indirect, 1.);
                scalar(ui, "Contraluz", &mut s.forward, 1.);
            });
        }
        ui.collapsing("Obstáculos para bancos de neblina", |ui| {
            let mut remove = None;
            for (i, b) in doc.barriers.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    xyz(
                        ui,
                        "Centro no espaço do vento (m)",
                        &mut b.center,
                        -1e6..=1e6,
                    );
                    xyz(ui, "Dimensões (m)", &mut b.size, 0.05..=1e5);
                    scalar(ui, "Resistência", &mut b.resistance, 1.);
                    if ui.small_button("Remover obstáculo").clicked() {
                        remove = Some(i);
                    }
                    ui.separator();
                });
            }
            if let Some(i) = remove {
                doc.barriers.remove(i);
            }
            if doc.barriers.len() < 128 && ui.small_button("+ Obstáculo").clicked() {
                doc.barriers.push(crate::mist::Barrier {
                    center: [0., 1., 0.],
                    size: [2.; 3],
                    resistance: 1.,
                });
            }
        });
        ui.separator();
        ui.label("Regiões em ordem de aplicação");
        let mut action = None;
        for (i, z) in doc.zones.iter_mut().enumerate() {
            ui.push_id(("mist", i), |ui| {
                ui.collapsing(format!("{} · {}", i + 1, z.id), |ui| {
                    zone(ui, z);
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Subir").clicked() {
                            action = Some((i, -1));
                        }
                        if ui.small_button("Descer").clicked() {
                            action = Some((i, 1));
                        }
                        if ui.small_button("Remover").clicked() {
                            action = Some((i, 0));
                        }
                    });
                });
            });
        }
        if let Some((i, d)) = action {
            if d == 0 {
                doc.zones.remove(i);
            } else if let Some(j) = i.checked_add_signed(d)
                && j < doc.zones.len()
            {
                doc.zones.swap(i, j);
            }
        }
        if doc.zones.len() < MAX_ZONES {
            let origin = service
                .editor
                .current()
                .camera
                .as_ref()
                .unwrap_or(&service.engine.scene.camera)
                .target;
            ui.menu_button("+ Modelo de gás no alvo", |ui| {
                use crate::mist::Preset::*;
                ui.label(
                    "Bancos ativam nuvens e luz. Gases pesados também ativam interação com corpos.",
                );
                for (kind, name) in [
                    (ForestMist, "Neblina de floresta (clima)"),
                    (MorningMist, "Neblina matinal"),
                    (DenseFog, "Nevoeiro denso"),
                    (WaterMist, "Névoa sobre água (clima)"),
                    (HeavyGas, "Gás pesado"),
                    (FallingSmoke, "Fumaça descendente"),
                    (Smoke, "Fumaça"),
                    (Steam, "Vapor"),
                    (Dust, "Poeira"),
                ] {
                    match doc.with_preset(kind, origin) {
                        Ok(next) => {
                            if ui.button(name).clicked() {
                                *doc = next;
                                ui.close();
                                break;
                            }
                        }
                        Err(e) => {
                            ui.add_enabled(false, egui::Button::new(name))
                                .on_disabled_hover_text(e.message);
                        }
                    }
                }
            });
            ui.menu_button("+ Região no alvo da câmera", |ui| {
                for (kind, name) in [
                    (Kind::Fog, "Neblina"),
                    (Kind::Steam, "Vapor"),
                    (Kind::Smoke, "Fumaça"),
                    (Kind::Dust, "Poeira"),
                    (Kind::Custom, "Personalizada"),
                    (Kind::Water, "Água (clima)"),
                    (Kind::Wetland, "Solo úmido (clima)"),
                    (Kind::Forest, "Floresta (clima)"),
                ] {
                    if ui.button(name).clicked() {
                        let mut z = Zone::preset(kind);
                        z.center = origin;
                        z.id = (1..)
                            .map(|n| format!("{name} {n}"))
                            .find(|id| !doc.zones.iter().any(|v| v.id == *id))
                            .unwrap();
                        if z.environmental() {
                            doc.automatic.enabled = true;
                        }
                        doc.zones.push(z);
                        ui.close();
                    }
                }
            });
        }
        if !paused {
            ui.label("Pause para aplicar.");
        }
        let valid = doc.validate();
        if let Err(e) = &valid {
            ui.colored_label(egui::Color32::LIGHT_RED, &e.message);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    paused && valid.is_ok() && *doc != *service.engine.scene.mist,
                    egui::Button::new("Aplicar atmosfera"),
                )
                .clicked()
            {
                send(
                    commands,
                    Op::SetMist {
                        document: std::sync::Arc::new(doc.clone()),
                    },
                );
            }
            if ui.button("Descartar").clicked() {
                *doc = (*service.engine.scene.mist).clone();
            }
        });
    });
}
