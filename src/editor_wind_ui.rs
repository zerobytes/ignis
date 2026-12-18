//! Vento panel. Every change leaves through `Command::Wind` (presets and
//! `set_field` keep the bodies), so MCP clients can do all of it too.
use super::*;
use crate::wind::{Document, Field, Operation as Op, Preset, Target};
use crate::native_ui::wind::{field_controls, number, preset_label};

#[path = "editor_mist_ui.rs"]
mod mist_ui;

pub(super) struct State {
    mist: crate::mist::Document,
    revision: Option<u64>,
    draft: String,
    error: String,
    path: String,
    heading_degrees: f64,
    duration: f64,
    gameplay: bool,
    dragging: Option<Field>,
    /// Hair wind response being edited, per groom asset.
    hair: std::collections::BTreeMap<String, f32>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            mist: Default::default(),
            revision: None,
            draft: String::new(),
            error: String::new(),
            path: "assets/wind/environment.ignis-wind".into(),
            heading_degrees: 0.,
            duration: 1.,
            gameplay: false,
            dragging: None,
            hair: Default::default(),
        }
    }
}
fn send(commands: &mut Vec<Command>, operation: Op) {
    commands.push(Command::Wind {
        operation: Box::new(operation),
    });
}
/// Opt-in wind of each groom: the same `creature groom` that grew it, with
/// a new `wind_response` (the strands are regrown from the recipe).
fn hair_controls(
    ui: &mut egui::Ui,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
    paused: bool,
) {
    let grooms = &service.engine.scene.grooms;
    if grooms.is_empty() {
        return;
    }
    ui.collapsing(format!("Cabelo ({})", grooms.len()), |ui| {
        ui.small("Resposta ao vento por segundo; 0 ignora o vento.");
        for r in grooms {
            let draft = state
                .hair
                .entry(r.asset.clone())
                .or_insert(r.groom.wind_response);
            ui.horizontal(|ui| {
                ui.label(&r.asset);
                ui.add(egui::DragValue::new(draft).speed(0.5).range(0.0..=120.));
                let changed = *draft != r.groom.wind_response;
                if ui
                    .add_enabled(paused && changed, egui::Button::new("Aplicar"))
                    .clicked()
                {
                    let mut groom = r.groom.clone();
                    groom.wind_response = *draft;
                    commands.push(Command::Creature {
                        operation: Box::new(crate::creature::Operation::Groom {
                            body: r.body.clone(),
                            asset: r.asset.clone(),
                            groom: Box::new(groom),
                        }),
                    });
                }
            });
        }
    });
}
/// Sample emitters for trying gameplay wind: on the selected entity, or at
/// the scene origin. Each goes out as `Wind emit` (recorded, works playing).
fn emitter_controls(ui: &mut egui::Ui, service: &Service, commands: &mut Vec<Command>) {
    use crate::wind::emitters::{Anchor, Emitter, GroundSpread, PulseForm, Shape};
    ui.collapsing("Fontes de vento (gameplay)", |ui| {
        let selected = service.engine.selected_id().map(str::to_owned);
        ui.label(match &selected {
            Some(id) => format!("Novas fontes presas a {id}"),
            None => "Novas fontes na origem da cena (selecione uma entidade para prender)".into(),
        });
        let anchor = |direction: [f64; 3], offset: [f64; 3]| match &selected {
            Some(entity) => Anchor::Entity {
                entity: entity.clone(),
                socket: None,
                offset,
                direction,
            },
            None => Anchor::Point {
                position: [offset[0], offset[1] + 1., offset[2]],
                direction,
            },
        };
        let samples: [(&str, Emitter); 5] = [
            (
                "Soprador",
                Emitter {
                    id: "editor.blower".into(),
                    shape: Shape::Jet {
                        speed: 25.,
                        nozzle_radius: 0.05,
                        spread_degrees: 8.,
                        range: 6.,
                        radial_falloff: 2.,
                        axial_falloff: 1.,
                        ground: None,
                    },
                    anchor: anchor([0., -0.3, -0.954], [0., 0., -0.5]),
                    duration_seconds: None,
                    fade_seconds: 0.2,
                },
            ),
            (
                "Nave (downwash)",
                Emitter {
                    id: "editor.downwash".into(),
                    shape: Shape::Jet {
                        speed: 18.,
                        nozzle_radius: 2.,
                        spread_degrees: 12.,
                        range: 20.,
                        radial_falloff: 1.5,
                        axial_falloff: 0.5,
                        ground: Some(GroundSpread {
                            reach: 18.,
                            thickness: 0.8,
                        }),
                    },
                    anchor: anchor([0., -1., 0.], [0., 4., 0.]),
                    duration_seconds: None,
                    fade_seconds: 0.5,
                },
            ),
            (
                "Esteira",
                Emitter {
                    id: "editor.wake".into(),
                    shape: Shape::Wake {
                        length: 12.,
                        radius: 3.,
                        drag: 0.5,
                        push: 0.4,
                    },
                    anchor: anchor([0., 0., -1.], [0., 0., 0.]),
                    duration_seconds: None,
                    fade_seconds: 0.3,
                },
            ),
            (
                "Pulso",
                Emitter {
                    id: "editor.pulse".into(),
                    shape: Shape::Pulse {
                        peak_speed: 30.,
                        front_speed: 25.,
                        thickness: 1.5,
                        reach: 20.,
                        form: PulseForm::Sphere,
                    },
                    anchor: anchor([0., 1., 0.], [0., 0., 0.]),
                    duration_seconds: None,
                    fade_seconds: 0.05,
                },
            ),
            (
                "Anel de fumaça",
                Emitter {
                    id: "editor.ring".into(),
                    shape: Shape::Ring {
                        ring_radius: 0.8,
                        core_radius: 0.4,
                        peak_speed: 6.,
                        travel_speed: 2.5,
                    },
                    anchor: anchor([0., 0., -1.], [0., 0.5, -1.]),
                    duration_seconds: Some(5.),
                    fade_seconds: 0.3,
                },
            ),
        ];
        ui.horizontal_wrapped(|ui| {
            for (label, emitter) in samples {
                if ui.button(label).clicked() {
                    send(commands, Op::Emit { emitter });
                }
            }
        });
        let live = service.engine.simulation.wind.emitters.live.clone();
        for l in &live {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} · {}{}",
                    l.emitter.id,
                    match l.emitter.shape {
                        Shape::Jet { .. } => "jato",
                        Shape::Pulse { .. } => "pulso",
                        Shape::Ring { .. } => "anel",
                        Shape::Wake { .. } => "esteira",
                    },
                    if l.stop_tick.is_some() { " (parando)" } else { "" }
                ));
                if l.stop_tick.is_none() && ui.small_button("Parar").clicked() {
                    send(
                        commands,
                        Op::Stop {
                            id: Some(l.emitter.id.clone()),
                        },
                    );
                }
            });
        }
        if !live.is_empty() && ui.button("Parar todas").clicked() {
            send(commands, Op::Stop { id: None });
        }
        ui.small("Somadas ao vento natural: folhas, partículas, cabelo e grama reagem sem configuração extra.");
    });
}

pub(super) fn properties(
    ui: &mut egui::Ui,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Vento");
        ui.label("O vento do mundo: um dado que cada objeto decide usar · metros e segundos");
        let paused = !service.engine.playing;
        if state.revision != Some(service.engine.revision) {
            state.revision = Some(service.engine.revision);
            state.draft =
                serde_json::to_string_pretty(&service.engine.scene.wind).unwrap_or_default();
            state.error.clear();
            state.hair.clear();
            state.dragging = None;
            state.mist = (*service.engine.scene.mist).clone();
        }
        mist_ui::panel(ui, service, state, commands, paused);
        if !paused || service.network_active() {
            state.gameplay = true;
        } else if ui.checkbox(&mut state.gameplay, "Controlar durante o jogo").changed() {
            state.dragging = None;
        }
        let live = state.gameplay;
        let duration_seconds = if live {
            ui.label("Vento de gameplay · a cena permanece salva como está");
            number(ui, "Transição (s)", &mut state.duration, 0.05, 0.0..=1e9);
            let (wind, now) = service.engine.world_wind();
            let mean = wind.mean_at(now);
            ui.label(format!("Média atual · {:.2}, {:.2}, {:.2} m/s", mean.x, mean.y, mean.z));
            if let Some(last) = wind.history().0.last()
                && now < last.start() + last.duration_seconds
            {
                ui.add(egui::ProgressBar::new(last.weight(now) as f32).show_percentage());
            }
            if ui.button("Voltar ao vento da cena").clicked() {
                send(commands, Op::Control { target: Target::Scene, duration_seconds: state.duration });
            }
            state.duration
        } else {
            ui.label("Editando o vento da cena");
            0.
        };
        ui.horizontal_wrapped(|ui| {
            for preset in Preset::ALL {
                if ui.button(preset_label(preset)).clicked() {
                    let heading_degrees = state.heading_degrees;
                    send(commands, if live {
                        Op::Control { target: Target::Preset { preset, heading_degrees }, duration_seconds }
                    } else {
                        Op::Preset { preset, heading_degrees }
                    });
                }
            }
        });
        number(ui, "Direção do preset (°)", &mut state.heading_degrees, 1., -180.0..=180.);
        let pending = state.dragging.take();
        let mut field = pending.clone().unwrap_or_else(|| if live {
            service.engine.wind_target().clone()
        } else {
            service.engine.scene.wind.field.clone()
        });
        if field_controls(ui, &mut field) || pending.is_some() {
            // One ramp per gesture, even when the slider spans many frames.
            if live && duration_seconds > 0. && ui.input(|i| i.pointer.primary_down()) {
                state.dragging = Some(field);
            } else {
                match field.validate() {
                    Ok(()) => {
                        state.error.clear();
                        send(commands, if live {
                            Op::Control { target: Target::Field { field }, duration_seconds }
                        } else {
                            Op::SetField { field }
                        });
                    }
                    Err(e) => state.error = e.message,
                }
            }
        }
        hair_controls(ui, service, state, commands, paused);
        emitter_controls(ui, service, commands);
        let mut arrows = service.engine.debug_view.wind;
        if ui.checkbox(&mut arrows, "Setas de vento no viewport").changed() {
            commands.push(Command::SetDebugView {
                npc_vision: None,
                npc_hearing: None,
                noise_events: None,
                npc_routes: None,
                wind: Some(arrows),
            });
        }
        let wind = &service.engine.scene.wind;
        let (active, seconds) = service.engine.world_wind();
        let terms = active.sample_work_at(seconds);
        ui.label(format!(
            "{} termos por amostra · {} corpos · {} avaliações ponderadas/tick",
            terms,
            wind.bodies.len(),
            service.engine.simulation.wind.samples_per_substep * usize::from(wind.substeps) * terms
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Reiniciar").clicked() {
                commands.push(Command::Reset);
            }
            if ui.button(if paused { "Executar" } else { "Pausar" }).clicked() {
                commands.push(if paused { Command::Play } else { Command::Pause });
            }
        });
        ui.collapsing("Avançado: documento JSON (campo e superfícies aerodinâmicas)", |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut state.draft)
                    .code_editor()
                    .desired_rows(22)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(paused, egui::Button::new("Aplicar")).clicked() {
                    match serde_json::from_str::<Document>(&state.draft)
                        .map_err(|e| e.to_string())
                        .and_then(|d| d.validate().map(|()| d).map_err(|e| e.message))
                    {
                        Ok(document) => send(
                            commands,
                            Op::Replace {
                                document: std::sync::Arc::new(document),
                            },
                        ),
                        Err(e) => state.error = e,
                    }
                }
                if ui.button("Descartar rascunho").clicked() {
                    state.revision = None;
                }
            });
        });
        ui.text_edit_singleline(&mut state.path);
        ui.horizontal(|ui| {
            if ui.button("Salvar fonte").clicked() {
                send(commands, Op::Save { path: state.path.clone() });
            }
            if ui.button("Carregar fonte").clicked() {
                send(commands, Op::Load { path: state.path.clone() });
            }
        });
        if !state.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &state.error);
        }
        ui.small("Superfícies rígidas com força e torque. Colisão por envoltória convexa; sem simulação de esteiras do ar.");
    });
}
