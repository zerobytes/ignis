//! The earthwork window: the scene's earthwork document edited as a form
//! built from its schema, actions composed the same way, and the runtime
//! state. Every change goes through the `earthwork` command MCP clients send
//! (`replace`, `act`, `bake`).
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    /// Draft document, seeded from the scene when the window opens.
    draft: Option<Value>,
    /// Draft action list for `act`.
    actions: Option<Value>,
}

fn example() -> Value {
    json!({
        "materials": [
            {"id": "topsoil", "color": [0.1, 0.065, 0.035], "density": 1400, "repose_degrees": 38, "hardness": 0.1,
             "surface": {"grain": 0.6, "size_m": 0.35, "stones": 0.08}},
            {"id": "clay", "color": [0.36, 0.17, 0.08], "density": 1800, "repose_degrees": 50, "hardness": 0.3,
             "surface": {"grain": 0.45, "size_m": 0.8, "stones": 0.02}},
            {"id": "rock", "color": [0.14, 0.135, 0.13], "density": 2650, "repose_degrees": 90, "hardness": 0.9,
             "surface": {"grain": 0.5, "size_m": 1.5}}
        ],
        "sites": [{"id": "site", "origin": [-16.0, 0.0, -16.0], "cell_size": 0.5, "cells": [64, 64], "layers": [
            {"material": "rock", "thickness": 3.0},
            {"material": "clay", "thickness": 1.5},
            {"material": "topsoil", "thickness": 0.6}
        ]}]
    })
}

fn example_action() -> Value {
    json!([{"action": "dig", "shape": {"kind": "sphere", "centre": [0.0, 5.0, 0.0], "radius": 2.0}, "strength": 0.5}])
}

fn earthwork(operation: crate::earthwork::Operation) -> Command {
    Command::Earthwork {
        operation: Box::new(operation),
    }
}

pub(super) fn show(
    ctx: &egui::Context,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    if !state.open {
        state.draft = None;
        state.actions = None;
        return;
    }
    let scene = &service.engine.scene;
    let draft = state.draft.get_or_insert_with(|| {
        if scene.earthwork.is_empty() {
            Value::Null
        } else {
            serde_json::to_value(&*scene.earthwork).unwrap_or(Value::Null)
        }
    });
    let actions = state.actions.get_or_insert_with(example_action);
    let paused = !service.engine.playing;
    let mut open = true;
    egui::Window::new("Terreno escavável")
        .open(&mut open)
        .default_size([520., 640.])
        .show(ctx, |ui| {
            ui.label("Colunas de material que ferramentas cavam, despejam, empurram e nivelam; água rasa, erosão e ferramentas presas a corpos.");
            let view = service.engine.simulation.inspect_earthwork();
            if !scene.earthwork.is_empty() {
                let stock = &view["inventory"];
                let water = &stock["water"];
                let litres = |key: &str| 1000. * water[key].as_f64().unwrap_or_default();
                egui::CollapsingHeader::new(format!("Estoque total  ·  {:.3} kg secos  ·  {:.3} L de água",
                        stock["dry_mass_kg"].as_f64().unwrap_or_default(), litres("total_m3")))
                    .id_salt("earthwork_inventory")
                    .show(ui, |ui| {
                        ui.small(format!("Água em litros  ·  superfície {:.3}  ·  grãos livres {:.3}  ·  poros dos grãos {:.3}  ·  poros nas ferramentas {:.3}",
                            litres("surface_m3"), litres("grains_m3"), litres("pore_m3"), litres("tools_pore_m3")));
                        for (id, material) in stock["materials"].as_object().into_iter().flatten() {
                            let amount = |key: &str| material[key].as_f64().unwrap_or_default();
                            ui.small(format!("{id}  ·  {:.3} kg secos  ·  em m³ no solo {:.6}, em ferramentas {:.6}, em grãos {:.6}, em suspensão {:.6}",
                                amount("dry_mass_kg"), amount("ground_m3"), amount("tools_m3"),
                                amount("grains_m3"), amount("suspended_m3")));
                        }
                        ui.small("Pedras rígidas entram no estoque quando o solo as absorve. Grãos carregados contam uma vez.");
                    });
            }
            for (index,site) in view["sites"].as_array().into_iter().flatten().enumerate() {
                let water = &site["water"];
                let mut line = format!(
                    "{}: {} colunas assentando, {} pedaços alterados",
                    site["id"].as_str().unwrap_or("?"),
                    site["settling_columns"],
                    site["changed_chunks"],
                );
                if site["water_mode"] == "visual" {
                    line += ", água apenas visual";
                }
                if !water.is_null() {
                    line += &format!(", água {:.1} m³", water["volume_m3"].as_f64().unwrap_or(0.));
                    if let Some(e) = water.get("erosion").filter(|e| !e.is_null()) {
                        line += &format!(
                            ", erosão {:.2} m³ desgastados / {:.2} depositados",
                            e["eroded_m3"].as_f64().unwrap_or(0.),
                            e["deposited_m3"].as_f64().unwrap_or(0.)
                        );
                    }
                }
                ui.small(line);
                if let Some(report) = site.get("weather").filter(|v| !v.is_null()) {
                    let l = |k: &str| report[k].as_f64().unwrap_or_default() * 1000.;
                    ui.small(format!("Chuva {:.2} L  ·  neve atual {:.2} L equivalentes  ·  degelo {:.2} L",
                        l("rain_m3"), l("snow_swe_m3"), l("melted_m3")));
                    ui.small(format!("Copas {:.2} L  ·  solo {:.2} L  ·  entregue à água {:.2} L  ·  saldo {:.6} L",
                        l("canopy_m3"), l("soil_m3"), l("to_water_m3"), l("residual_m3")));
                }
                if !water.is_null() {
                    if let Some(grid) = service.engine.simulation.earthwork.grids.get(index) {
                        ui.push_id(("water_gauge",index), |ui| {
                            ui.collapsing("Medir vazão", |ui| {
                                use crate::earthwork::water::{Axis,rates};
                                let id = ui.id().with("section");
                                let mut section = ui.data_mut(|data| data.get_temp::<(bool,usize,usize,usize)>(id))
                                    .unwrap_or((true,grid.nz/2,0,grid.nx));
                                ui.horizontal(|ui| {
                                    ui.selectable_value(&mut section.0,false,"+X");
                                    ui.selectable_value(&mut section.0,true,"+Z");
                                    let (w,n) = if section.0 {(grid.nz,grid.nx)} else {(grid.nx,grid.nz)};
                                    section.1=section.1.min(w);
                                    section.2=section.2.min(n-1);
                                    section.3=section.3.clamp(section.2+1,n);
                                    ui.label("Face");
                                    ui.add(egui::DragValue::new(&mut section.1).range(0..=w));
                                    ui.label("De");
                                    ui.add(egui::DragValue::new(&mut section.2).range(0..=n-1));
                                    ui.label("Até (excl.)");
                                    ui.add(egui::DragValue::new(&mut section.3).range(section.2+1..=n));
                                });
                                ui.data_mut(|data|data.insert_temp(id,section));
                                let axis = if section.0 {Axis::Z} else {Axis::X};
                                if let Ok((a,b))=rates(grid,axis,section.1,section.2,section.3) {
                                    ui.label(format!("Vazão líquida {:+.3} m³/s",a-b));
                                }
                            });
                        });
                    }
                    ui.small(format!("Deslocamento {:.2} L  ·  cálculo {:.2} ms  ·  campos {:.1} KiB",
                        water["displaced_m3"].as_f64().unwrap_or_default()*1000.,
                        water["last_step_ms"].as_f64().unwrap_or_default(),
                        site["water_field_bytes"].as_f64().unwrap_or_default()/1024.));
                    if let Some(b) = water.get("last_balance").filter(|v| !v.is_null()) {
                        let l = |k: &str| b[k].as_f64().unwrap_or_default()*1000.;
                        ui.small(format!("Último passo (L)  ·  entrada {:.3}  ·  dreno {:.3}  ·  bordas {:.3}  ·  evaporação {:.4}  ·  resíduo {:+.5}",
                            l("sources_m3"),l("drains_m3"),l("boundary_m3"),l("evaporation_m3"),l("residual_m3")));
                    }
                }
                if let Some(volumes) = site["volumes_m3"].as_object() {
                    let parts: Vec<String> = volumes
                        .iter()
                        .map(|(m, v)| format!("{m} {:.0}", v.as_f64().unwrap_or(0.)))
                        .collect();
                    ui.small(format!("Volumes (m³): {}", parts.join(", ")));
                }
            }
            for tool in view["tools"].as_array().into_iter().flatten() {
                let load: f64 = tool["load_m3"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter_map(|(_, v)| v.as_f64())
                    .sum();
                ui.small(format!(
                    "Ferramenta {} em {}: {}, carga {load:.2} m³",
                    tool["id"].as_str().unwrap_or("?"),
                    tool["body"].as_str().unwrap_or("?"),
                    if tool["attached"].as_bool() == Some(true) {
                        "presa"
                    } else {
                        "sem corpo"
                    },
                ));
            }
            ui.separator();
            if !draft.is_null() {
                ui.collapsing("Clima · chuva e neve", |ui| {
                    ui.small("Ajuste o evento e use Aplicar (regenera) abaixo. O relógio começa no início da cena.");
                    let mut enabled = !draft["weather"].is_null();
                    if ui.checkbox(&mut enabled, "Ativar precipitação").changed() {
                        if enabled {
                            draft["weather"] = json!(crate::earthwork::weather::Weather {
                                visual_only: draft["water"].is_null() || draft["water"]["visual_only"] == true,
                                ..Default::default()
                            });
                        } else if let Some(obj) = draft.as_object_mut() {
                            obj.remove("weather");
                        }
                    }
                    if let Some(weather) = draft.get_mut("weather").and_then(Value::as_object_mut) {
                        for (key, label, default, limits) in [
                            ("intensity_mm_h", "mm/h", 12., 0.0..=1000.),
                            ("duration_s", "Duração (s)", 1800., 0.01..=86400.),
                            ("air_c", "Ar (°C)", 12., -100.0..=100.),
                            ("surface_offset_c", "Diferença no solo (°C)", 0., -100.0..=100.),
                            ("humidity", "Umidade relativa", 0.85, 0.0..=1.),
                        ] {
                            let mut value = weather.get(key).and_then(Value::as_f64).unwrap_or(default);
                            if ui.add(egui::Slider::new(&mut value, limits).text(label)).changed() {
                                weather.insert(key.into(), json!(value));
                            }
                        }
                        for (key, label) in [("visual_only", "Apenas visual"), ("drive_mist", "Usar o clima na neblina")] {
                            let mut v = weather.get(key).and_then(Value::as_bool).unwrap_or_default();
                            if ui.checkbox(&mut v, label).changed() {
                                weather.insert(key.into(), json!(v));
                            }
                        }
                    }
                });
            }
            ui.heading("Documento");
            if draft.is_null() {
                ui.label("A cena não tem terreno escavável.");
                if ui.button("Adicionar um terreno de exemplo").clicked() {
                    *draft = example();
                }
            } else {
                let schema =
                    serde_json::to_value(schemars::schema_for!(crate::earthwork::Document))
                        .unwrap_or_default();
                egui::ScrollArea::vertical()
                    .id_salt("earthwork_document")
                    .max_height(260.)
                    .show(ui, |ui| {
                        ui.push_id("earthwork_form", |ui| {
                            super::authoring_ui::form(ui, draft, &schema, &schema, service, 0);
                        });
                    });
                let parsed = serde_json::from_value::<crate::earthwork::Document>(draft.clone());
                if let Err(e) = &parsed {
                    ui.colored_label(egui::Color32::LIGHT_RED, e.to_string());
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(parsed.is_ok() && paused, egui::Button::new("Aplicar (regenera)"))
                        .on_disabled_hover_text("Pause a cena e corrija o documento")
                        .clicked()
                        && let Ok(document) = parsed
                    {
                        commands.push(earthwork(crate::earthwork::Operation::Replace {
                            document: std::sync::Arc::new(document),
                        }));
                    }
                    if ui
                        .add_enabled(paused && !scene.earthwork.is_empty(), egui::Button::new("Gravar na cena"))
                        .on_hover_text("Guarda no documento o chão e a água como estão agora")
                        .clicked()
                    {
                        commands.push(earthwork(crate::earthwork::Operation::Bake));
                    }
                    if ui
                        .add_enabled(paused && !scene.earthwork.is_empty(), egui::Button::new("Remover"))
                        .clicked()
                    {
                        commands.push(earthwork(crate::earthwork::Operation::Replace {
                            document: Default::default(),
                        }));
                        *draft = Value::Null;
                    }
                });
            }
            if scene.earthwork.is_empty() {
                return;
            }
            ui.separator();
            ui.heading("Ações");
            ui.small("Pausado, a ação assenta e fica na cena (desfazer funciona); rodando, muda só o chão em execução.");
            let schema = serde_json::to_value(schemars::schema_for!(Vec<crate::earthwork::Action>))
                .unwrap_or_default();
            egui::ScrollArea::vertical()
                .id_salt("earthwork_actions")
                .max_height(200.)
                .show(ui, |ui| {
                    ui.push_id("earthwork_actions_form", |ui| {
                        super::authoring_ui::form(ui, actions, &schema, &schema, service, 0);
                    });
                });
            let parsed = serde_json::from_value::<Vec<crate::earthwork::Action>>(actions.clone());
            if let Err(e) = &parsed {
                ui.colored_label(egui::Color32::LIGHT_RED, e.to_string());
            }
            if ui
                .add_enabled(
                    parsed.as_ref().is_ok_and(|a| !a.is_empty()),
                    egui::Button::new("Aplicar ações"),
                )
                .clicked()
                && let Ok(list) = parsed
            {
                commands.push(earthwork(crate::earthwork::Operation::Act { actions: list }));
            }
        });
    if !open {
        state.open = false;
    }
}
