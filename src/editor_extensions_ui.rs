//! The Extensions panel: registered extensions with their versions, the
//! scene's recorded versions and every piece they add, plus the engine's own
//! pieces. Commands run from a form built from their schema, through the
//! same `extension {name, params}` command MCP clients use.
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    /// The command whose form is open, with its draft parameters.
    command: Option<(String, Value)>,
}

fn list(ui: &mut egui::Ui, pieces: &serde_json::Map<String, Value>) {
    for (kind, entries) in pieces {
        if kind == "commands" {
            continue;
        }
        let entries = entries.as_array().map(Vec::as_slice).unwrap_or_default();
        ui.collapsing(format!("{} ({})", title(kind), entries.len()), |ui| {
            for e in entries {
                match e {
                    Value::String(name) => {
                        ui.label(name);
                    }
                    _ => {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(e["name"].as_str().unwrap_or("?"));
                            if let Some(phase) = e["phase"].as_str() {
                                ui.small(format!("fase {phase}"));
                            }
                            if let Some(d) = e["description"].as_str().filter(|d| !d.is_empty()) {
                                ui.small(d);
                            }
                        });
                    }
                }
            }
        });
    }
}

fn title(kind: &str) -> String {
    match kind {
        "systems" => "Sistemas".into(),
        "components" => "Componentes".into(),
        k => k.replace('.', " · "),
    }
}

fn commands_list(ui: &mut egui::Ui, pieces: &serde_json::Map<String, Value>, state: &mut State) {
    let Some(entries) = pieces.get("commands").and_then(Value::as_array) else {
        return;
    };
    ui.collapsing(format!("Comandos ({})", entries.len()), |ui| {
        for e in entries {
            let name = e["name"].as_str().unwrap_or("?");
            ui.horizontal_wrapped(|ui| {
                ui.strong(name);
                if e["recorded"].as_bool() == Some(true) {
                    ui.small("gravado no replay");
                }
                if ui.small_button("Executar…").clicked() {
                    state.command = Some((name.to_owned(), json!({})));
                }
            });
            if let Some(d) = e["description"].as_str() {
                ui.small(d);
            }
        }
    });
}

pub(super) fn show(
    ctx: &egui::Context,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    if !state.open {
        return;
    }
    let view = crate::extensions::inspect(&service.engine.scene);
    let mut open = true;
    egui::Window::new("Extensões")
        .open(&mut open)
        .default_size([560., 620.])
        .show(ctx, |ui| {
            ui.label("O que as extensões registram: a mesma leitura de ignis.extensions no MCP.");
            let scene = &view["scene"];
            ui.small(format!("Versões gravadas na cena: {}", scene["extensions"]));
            if let Some(missing) = scene["missing"].as_array().filter(|m| !m.is_empty()) {
                ui.colored_label(
                    egui::Color32::LIGHT_RED,
                    format!("A cena usa extensões não registradas: {missing:?}"),
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("extensions")
                .max_height(380.)
                .show(ui, |ui| {
                    for e in view["extensions"].as_array().into_iter().flatten() {
                        let name = e["name"].as_str().unwrap_or("?");
                        let recorded = e["scene_version"]
                            .as_u64()
                            .map_or("não gravada".into(), |v| format!("cena v{v}"));
                        let used = if e["used"].as_bool() == Some(true) {
                            "usada na cena"
                        } else {
                            "não usada"
                        };
                        ui.push_id(name, |ui| {
                            egui::CollapsingHeader::new(format!(
                                "{name} · v{} · {recorded} · {used}",
                                e["version"]
                            ))
                            .default_open(true)
                            .show(ui, |ui| {
                                if let Some(p) = e["pieces"].as_object() {
                                    commands_list(ui, p, state);
                                    list(ui, p);
                                }
                            });
                        });
                    }
                    if let Some(p) = view["engine"].as_object() {
                        ui.push_id("engine", |ui| {
                            egui::CollapsingHeader::new(
                                "Motor (peças nativas e sem extensão declarada)",
                            )
                            .show(ui, |ui| {
                                commands_list(ui, p, state);
                                list(ui, p);
                            });
                        });
                    }
                });
            let mut close = false;
            if let Some((name, params)) = &mut state.command {
                ui.separator();
                ui.heading(name.as_str());
                let schema = crate::extensions::registry()
                    .get(name)
                    .map(|k| k.schema())
                    .unwrap_or_else(|_| json!({"type": "object"}));
                ui.push_id(("extension_form", name.as_str()), |ui| {
                    super::authoring_ui::form(ui, params, &schema, &schema, service, 0);
                });
                ui.horizontal(|ui| {
                    if ui.button("Executar").clicked() {
                        commands.push(Command::Extension {
                            name: name.clone(),
                            params: params.clone(),
                        });
                    }
                    if ui.button("Fechar").clicked() {
                        close = true;
                    }
                });
            }
            if close {
                state.command = None;
            }
        });
    if !open {
        state.open = false;
    }
}
