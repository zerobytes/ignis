use super::*;
use crate::player_view::Mode;

pub(super) fn show(ui: &mut Ui, game: &crate::engine::Engine, commands: &mut Vec<Command>) {
    if let Some(world) = &game.simulation.planet {
        let actor = &world.config.actor;
        let mut emitter = game.simulation.contact_emitter(actor);
        card(ui, |ui| {
            section(ui, "Força de contato da entidade");
            let mut solid = emitter.collides();
            let enabled = ui
                .checkbox(&mut emitter.enabled, "Exercer força ao encostar")
                .changed();
            let strength = ui
                .add(egui::Slider::new(&mut emitter.strength, 0.0..=4.0).text("Intensidade"))
                .changed();
            let collision = ui.checkbox(&mut solid, "Corpo sólido para contato").changed();
            if enabled || strength || collision {
                emitter.collides = Some(solid);
                commands.push(Command::Components {
                    operation: Box::new(crate::components::Operation::Set {
                        entity: actor.clone(),
                        component: crate::contact_force::NAME.into(),
                        value: serde_json::json!(emitter),
                    }),
                });
            }
            hint(
                ui,
                "Vale para todos os sistemas que consultam a força desta entidade.",
            );
        });
        let mut settings = world
            .contact
            .as_ref()
            .map(|c| c.settings)
            .unwrap_or_default();
        card(ui, |ui| {
            section(ui, "Contato com a vegetação");
            let grass = ui.checkbox(&mut settings.grass, "Dobrar a grama").changed();
            let branches = ui
                .checkbox(&mut settings.branches, "Deslocar galhos")
                .changed();
            let wood = ui
                .checkbox(&mut settings.solid_wood, "Colidir com troncos e galhos")
                .changed();
            let body = ui
                .checkbox(&mut settings.articulated, "Usar corpo articulado")
                .changed();
            if grass || branches || wood || body {
                commands.push(Command::SetPlantContact {
                    grass: settings.grass,
                    branches: settings.branches,
                    solid_wood: settings.solid_wood,
                    articulated: settings.articulated,
                });
            }
            hint(
                ui,
                "Caminhe com WASD. Em terceira pessoa, observe o contato do corpo com a vegetação.",
            );
        });
    }
    if let Some(mut view) = game.player_view_config() {
        card(ui, |ui| {
            section(ui, "Câmera do jogador");
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui
                    .selectable_value(&mut view.mode, Mode::FirstPerson, "1ª pessoa")
                    .changed();
                changed |= ui
                    .selectable_value(&mut view.mode, Mode::ThirdPerson, "3ª pessoa")
                    .changed();
            });
            ui.spacing_mut().slider_width = ui.available_width() - 100.;
            ui.label("Campo de visão");
            changed |= ui
                .add(egui::Slider::new(&mut view.fov_degrees, 10.0..=120.).suffix("°"))
                .changed();
            ui.label("Inclinação");
            changed |= ui
                .add(egui::Slider::new(&mut view.pitch_degrees, -85.0..=85.).suffix("°"))
                .changed();
            if view.mode == Mode::ThirdPerson {
                ui.label("Distância");
                changed |= ui
                    .add(
                        egui::Slider::new(&mut view.third_person.distance_meters, 0.25..=100.)
                            .logarithmic(true)
                            .suffix(" m"),
                    )
                    .changed();
            }
            if changed {
                commands.push(Command::SetPlayerView { view: Some(view) });
            }
        });
    }
    card(ui, |ui| {
        section(ui, "Simulação");
        ui.label(format!("Tick {}   ·   60 Hz", game.simulation.tick));
        if ui
            .add_enabled(!game.playing, Button::new("Avançar um tick"))
            .clicked()
        {
            commands.push(Command::Step { ticks: 1 });
        }
        hint(
            ui,
            "Pause para examinar um instante. Trocar de janela mantém o jogo em execução.",
        );
    });
}
