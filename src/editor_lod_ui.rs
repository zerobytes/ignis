//! The simulation level of detail window: the scene's bands edited as a form
//! built from the document schema, applied with the same `set_simulation_lod`
//! scene edit MCP clients send, and this tick's state as `ignis.simulation_lod`
//! reports it.
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    /// Draft document, seeded from the scene when the window opens.
    draft: Option<Value>,
}

fn example() -> Value {
    json!({"chunk_meters": 32.0, "players": true, "bands": [
        {"within_meters": 48.0, "think_every_ticks": 1, "movement": true},
        {"within_meters": 128.0, "think_every_ticks": 4, "movement": true},
        {"within_meters": 256.0, "think_every_ticks": 15, "movement": true}]})
}

pub(super) fn show(
    ctx: &egui::Context,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    if !state.open {
        state.draft = None;
        return;
    }
    let scene = &service.engine.scene;
    let draft = state.draft.get_or_insert_with(|| {
        scene
            .simulation_lod
            .as_ref()
            .and_then(|d| serde_json::to_value(d).ok())
            .unwrap_or(Value::Null)
    });
    let mut open = true;
    egui::Window::new("Nível de detalhe da simulação")
        .open(&mut open)
        .default_size([460., 540.])
        .show(ctx, |ui| {
            ui.label(
                "NPCs longe dos observadores pensam menos vezes; chunks sem ninguém perto dormem.",
            );
            let view = service
                .engine
                .simulation
                .lod
                .inspect(scene.simulation_lod.as_ref(), false);
            if view["active"].as_bool() == Some(true) {
                ui.small(format!(
                    "Tick {}: {} de {} NPCs pensam, {} dormem; chunks acordados {}, dormindo {}",
                    service.engine.simulation.tick,
                    view["thinking"],
                    view["npcs_total"],
                    view["asleep"],
                    view["chunks"]["awake"],
                    view["chunks"]["asleep"],
                ));
                for (i, b) in view["bands"].as_array().into_iter().flatten().enumerate() {
                    ui.small(format!(
                        "Faixa {i}: {} NPCs, {} pensando neste tick",
                        b["npcs"], b["thinking"]
                    ));
                }
            } else if scene.simulation_lod.is_some() {
                ui.small("Sem observadores neste tick: tudo roda completo.");
            }
            ui.separator();
            if draft.is_null() {
                ui.label("A cena roda todos os NPCs em todos os ticks.");
                if ui.button("Adicionar nível de detalhe").clicked() {
                    *draft = example();
                }
                return;
            }
            let schema =
                serde_json::to_value(schemars::schema_for!(crate::simulation_lod::Document))
                    .unwrap_or_default();
            egui::ScrollArea::vertical()
                .max_height(300.)
                .show(ui, |ui| {
                    ui.push_id("simulation_lod_form", |ui| {
                        super::authoring_ui::form(ui, draft, &schema, &schema, service, 0);
                    });
                });
            let parsed = serde_json::from_value::<crate::simulation_lod::Document>(draft.clone());
            if let Err(e) = &parsed {
                ui.colored_label(egui::Color32::LIGHT_RED, e.to_string());
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(parsed.is_ok(), egui::Button::new("Aplicar"))
                    .clicked()
                    && let Ok(document) = parsed
                {
                    commands.push(Command::EditScene {
                        edits: vec![crate::engine::SceneEdit::SetSimulationLod {
                            document: Some(document),
                        }],
                    });
                }
                if ui.button("Remover").clicked() {
                    commands.push(Command::EditScene {
                        edits: vec![crate::engine::SceneEdit::SetSimulationLod { document: None }],
                    });
                    *draft = Value::Null;
                }
            });
        });
    if !open {
        state.open = false;
    }
}
