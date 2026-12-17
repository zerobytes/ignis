//! The programs panel: author abilities, sources, statuses, fields, items
//! and cues entry by entry, and try them on an actor. Every change goes
//! through the same `programs` operations MCP clients use.
use super::*;
use crate::programs::{Collection, Operation as Op};

#[derive(Default)]
pub(super) struct State {
    collection: usize,
    selected: Option<String>,
    revision: Option<u64>,
    draft: String,
    error: String,
    actor: String,
    /// The draft is a new entry ("Novo"), not the selected one.
    new: bool,
    /// Edit the draft as JSON text instead of the field-by-field form.
    json: bool,
}

fn send(commands: &mut Vec<Command>, operation: Op) {
    commands.push(Command::Programs {
        operation: Box::new(operation),
    });
}

fn name(c: Collection) -> &'static str {
    match c {
        Collection::Programs => "Programas",
        Collection::Grants => "Concessões",
        Collection::Sources => "Fontes",
        Collection::Patches => "Patches",
        Collection::Statuses => "Status",
        Collection::Loadouts => "Equipamento",
        Collection::Controls => "Controles",
        Collection::Fields => "Campos",
        Collection::Items => "Itens",
        Collection::Inventories => "Inventários",
        Collection::Structures => "Estruturas",
        Collection::Cues => "Deixas",
    }
}

/// A starting entry for "Novo".
fn template(c: Collection) -> serde_json::Value {
    match c {
        Collection::Programs => serde_json::json!({"id": "novo", "range": 10,
            "stages": [{"id": "s", "select": {"kind": "target"}, "effects": []}]}),
        Collection::Grants => serde_json::json!({"entity": "", "programs": []}),
        Collection::Sources => serde_json::json!({"id": "novo", "kind": "item", "programs": []}),
        Collection::Patches => serde_json::json!({"id": "novo", "program": "", "ops": []}),
        Collection::Statuses => serde_json::json!({"id": "novo", "duration_ticks": 60}),
        Collection::Loadouts => serde_json::json!({"entity": "", "slots": {}}),
        Collection::Controls => serde_json::json!({"entity": "", "slots": []}),
        Collection::Fields => serde_json::json!({"id": "novo", "tags": [], "radius": 1.5}),
        Collection::Items => serde_json::json!({"id": "novo", "stack": 1}),
        Collection::Inventories => serde_json::json!({"entity": "", "capacity": 16, "items": []}),
        Collection::Structures => serde_json::json!({"id": "novo", "template": "", "cost": []}),
        Collection::Cues => {
            serde_json::json!({"id": "novo", "on": {"event": "delivered"}, "animation": "novo"})
        }
    }
}

pub(super) fn properties(
    ui: &mut egui::Ui,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Programas");
        ui.label("Habilidades, fontes, status, campos, itens e deixas · o mesmo documento do MCP");
        let doc = &service.engine.scene.programs;
        ui.small(format!(
            "Versão {} · {} programas · {} status · {} fontes · {} itens · {} deixas",
            doc.version,
            doc.programs.len(),
            doc.statuses.len(),
            doc.sources.len(),
            doc.items.len(),
            doc.cues.len()
        ));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (i, c) in Collection::ALL.iter().enumerate() {
                let n = c.entries(doc).len();
                if ui
                    .selectable_label(state.collection == i, format!("{} ({n})", name(*c)))
                    .clicked()
                {
                    state.collection = i;
                    state.selected = c
                        .entries(doc)
                        .first()
                        .and_then(|e| e.get(c.key()).and_then(|k| k.as_str()).map(str::to_owned));
                    state.revision = None;
                }
            }
        });
        let c = Collection::ALL[state.collection.min(Collection::ALL.len() - 1)];
        let entries = c.entries(doc);
        let key_of = |e: &serde_json::Value| {
            e.get(c.key())
                .and_then(|k| k.as_str())
                .unwrap_or("?")
                .to_owned()
        };
        ui.horizontal_wrapped(|ui| {
            for e in &entries {
                let k = key_of(e);
                if ui
                    .selectable_label(state.selected.as_deref() == Some(k.as_str()), &k)
                    .clicked()
                {
                    state.selected = Some(k);
                    state.revision = None;
                }
            }
        });
        if state.revision != Some(service.engine.revision) {
            state.revision = Some(service.engine.revision);
            if state.selected.is_none() && !state.new {
                state.selected = entries.first().map(key_of);
            }
            let current = state
                .selected
                .as_ref()
                .and_then(|k| entries.iter().find(|e| key_of(e) == *k));
            state.draft =
                serde_json::to_string_pretty(&current.cloned().unwrap_or_else(|| template(c)))
                    .unwrap_or_default();
            state.error.clear();
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut state.json, false, "Formulário");
            ui.selectable_value(&mut state.json, true, "JSON");
        });
        egui::ScrollArea::vertical()
            .id_salt("programs_draft")
            .max_height(420.)
            .show(ui, |ui| {
                if state.json {
                    ui.add(
                        egui::TextEdit::multiline(&mut state.draft)
                            .code_editor()
                            .desired_rows(14)
                            .desired_width(f32::INFINITY),
                    );
                    return;
                }
                // Field by field, from the same schema MCP validates against.
                match serde_json::from_str::<serde_json::Value>(&state.draft) {
                    Ok(mut value) => {
                        let root = super::authoring_ui::programs_schema();
                        let entry = &root["properties"][c.field()]["items"];
                        ui.push_id(("programs_form", c.field()), |ui| {
                            super::authoring_ui::form(ui, &mut value, entry, root, service, 0);
                        });
                        if let Ok(text) = serde_json::to_string_pretty(&value)
                            && text != state.draft
                        {
                            state.draft = text;
                        }
                    }
                    Err(e) => {
                        ui.colored_label(
                            egui::Color32::LIGHT_RED,
                            format!("O rascunho não é JSON válido ({e}); corrija na aba JSON."),
                        );
                    }
                }
            });
        let paused = !service.engine.playing;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(paused, egui::Button::new("Aplicar"))
                .clicked()
            {
                let checked = serde_json::from_str::<serde_json::Value>(&state.draft)
                    .map_err(|e| e.to_string())
                    .and_then(|v| {
                        let mut d = c
                            .edited(doc, Some(v.clone()), None)
                            .map_err(|e| e.message)?;
                        let mut probe = service.engine.scene.clone();
                        d.version = d.version.max(crate::programs::VERSION);
                        probe.programs = std::sync::Arc::new(d);
                        probe.validate().map_err(|e| e.message)?;
                        Ok(v)
                    });
                match checked {
                    Ok(value) => {
                        state.new = false;
                        state.selected = value
                            .get(c.key())
                            .and_then(|k| k.as_str())
                            .map(str::to_owned);
                        state.error.clear();
                        send(
                            commands,
                            Op::Put {
                                collection: c,
                                value,
                            },
                        );
                    }
                    Err(e) => state.error = e,
                }
            }
            if ui.button("Novo").clicked() {
                state.selected = None;
                state.new = true;
                state.draft = serde_json::to_string_pretty(&template(c)).unwrap_or_default();
                state.error.clear();
            }
            if let Some(k) = state.selected.clone()
                && ui
                    .add_enabled(paused, egui::Button::new("Remover"))
                    .clicked()
            {
                send(
                    commands,
                    Op::Remove {
                        collection: c,
                        id: k,
                    },
                );
                state.selected = None;
            }
            if ui.button("Descartar rascunho").clicked() {
                state.revision = None;
            }
        });
        if !paused {
            ui.small("Pause a cena para editar.");
        }
        if !state.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &state.error);
        }
        ui.separator();
        try_out(ui, service, state, commands);
    });
}

/// Pick an actor, see its HUD read and activate what it may use.
fn try_out(ui: &mut egui::Ui, service: &Service, state: &mut State, commands: &mut Vec<Command>) {
    ui.heading("Testar");
    let sim = &service.engine.simulation;
    let actors: Vec<&str> = service
        .engine
        .scene
        .entities
        .iter()
        .filter(|e| sim.actor_slot_by_id(&e.id).is_some())
        .map(|e| e.id.as_str())
        .collect();
    if actors.is_empty() {
        ui.label("A cena não tem atores.");
        return;
    }
    if !actors.contains(&state.actor.as_str()) {
        state.actor = actors[0].to_owned();
    }
    egui::ComboBox::from_label("Ator")
        .selected_text(&state.actor)
        .show_ui(ui, |ui| {
            for a in &actors {
                ui.selectable_value(&mut state.actor, (*a).to_owned(), *a);
            }
        });
    let actor = state.actor.clone();
    // The loaded game UI document drawn over the viewport as this actor's HUD.
    let mut shown = service.hud_actor.as_deref() == Some(actor.as_str());
    if ui
        .checkbox(&mut shown, "HUD da UI de jogo na viewport")
        .on_hover_text("Desenha o documento de UI carregado com as ligações hud.* deste ator")
        .changed()
    {
        commands.push(Command::Ui {
            operation: Box::new(crate::game_ui::Operation::Hud {
                actor: shown.then(|| actor.clone()),
            }),
            expected_ui_revision: None,
        });
    }
    let target = service
        .engine
        .selected_id()
        .filter(|t| *t != actor && sim.actor_slot_by_id(t).is_some())
        .map(str::to_owned);
    ui.small(match &target {
        Some(t) => format!("Alvo: {t} (a seleção da cena)"),
        None => "Sem alvo: selecione outro ator na cena para mirar nele".into(),
    });
    let hud = sim.hud(&actor);
    for b in hud["bars"].as_array().into_iter().flatten() {
        let level = b["level"].as_f64().unwrap_or(0.);
        let cap = b["capacity"].as_f64().unwrap_or(1.).max(1.);
        ui.add(egui::ProgressBar::new((level / cap) as f32).text(format!(
            "{} {level}/{cap}",
            b["bar"].as_str().unwrap_or("?")
        )));
    }
    let from = sim.entity_position(&actor).unwrap_or_default();
    let at = target.as_deref().and_then(|t| sim.entity_position(t));
    let direction = at.map_or(glam::Vec3::Z, |p| (p - from).normalize_or(glam::Vec3::Z));
    let point = at.unwrap_or(from + direction * 5.);
    for p in hud["programs"].as_array().into_iter().flatten() {
        let program = p["program"].as_str().unwrap_or("?").to_owned();
        let left = p["cooldown_left"].as_u64().unwrap_or(0);
        ui.horizontal(|ui| {
            if ui.button("Ativar").clicked() {
                send(
                    commands,
                    Op::Activate {
                        actor: actor.clone(),
                        program: program.clone(),
                        target: target.clone(),
                        point: Some(point.to_array()),
                        direction: Some(direction.to_array()),
                        aim: None,
                        view: None,
                        pointer: None,
                        seen_tick: None,
                    },
                );
            }
            ui.label(&program);
            if left > 0 {
                ui.small(format!("recarga {:.1} s", left as f32 / 60.));
            }
            if let Some(n) = p["charges"].as_u64() {
                ui.small(format!("{n} cargas"));
            }
            if let Some(b) = p["blocked"].as_str() {
                ui.small(format!("bloqueado: {b}"));
            }
        });
    }
    for s in hud["statuses"].as_array().into_iter().flatten() {
        ui.small(format!(
            "{} ×{} · {:.1} s",
            s["status"].as_str().unwrap_or("?"),
            s["stacks"],
            s["left"].as_u64().unwrap_or(0) as f32 / 60.
        ));
    }
    let stacks = hud["inventory"]["stacks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !stacks.is_empty() {
        ui.small(
            stacks
                .iter()
                .map(|s| format!("{} ×{}", s["item"].as_str().unwrap_or("?"), s["count"]))
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    ui.collapsing("Últimos eventos", |ui| {
        for e in sim
            .programs
            .events
            .iter()
            .rev()
            .filter(|e| e.actor == actor || e.targets.contains(&actor))
            .take(10)
        {
            ui.small(format!(
                "t{} {:?} {} {}",
                e.tick,
                e.kind,
                e.program,
                e.reason.as_deref().or(e.stage.as_deref()).unwrap_or("")
            ));
        }
    });
    if !service.engine.playing {
        ui.small("A ativação entra no próximo tick: execute a cena para ver o resultado.");
    }
}
