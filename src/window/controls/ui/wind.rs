use super::*;
use crate::native_ui::wind::{field_controls, heading, preset_label, steer_mean};
use crate::wind::{Field, Operation, Preset, Target};

fn wind_command(target: Target, duration_seconds: f64) -> Command {
    Command::Wind {
        operation: Box::new(Operation::Control {
            target,
            duration_seconds,
        }),
    }
}

impl Panel {
    fn mean_controls(&mut self, ui: &mut Ui, field: &mut Field, show_direction: bool) -> bool {
        let mut speed = field.mean[0].hypot(field.mean[2]);
        if speed > 0. {
            self.heading = heading(field.mean);
        }
        let old = (speed, self.heading);
        let speed_changed = row_with_scale(
            ui,
            "Velocidade média",
            &mut speed,
            0.0..=Field::max_horizontal_mps(self.heading),
            0.0..=50.,
            " m/s",
            1,
        );
        let heading_changed =
            show_direction && row(ui, "Direção", &mut self.heading, -180.0..=180., "°", 1);
        if (speed_changed || heading_changed) && old != (speed, self.heading) {
            steer_mean(field, self.heading, speed);
            return true;
        }
        false
    }

    pub(super) fn quick_wind(
        &mut self,
        ui: &mut Ui,
        game: &crate::engine::Engine,
        commands: &mut Vec<Command>,
    ) {
        card(ui, |ui| {
            section(ui, "Vento");
            let mut field = game.wind_target().clone();
            if self.mean_controls(ui, &mut field, false) && &field != game.wind_target() {
                commands.push(wind_command(Target::Field { field }, 0.));
            }
            ui.horizontal(|ui| {
                if ui.button("Calmo").clicked() {
                    commands.push(wind_command(
                        Target::Preset {
                            preset: Preset::Calm,
                            heading_degrees: self.heading,
                        },
                        0.,
                    ));
                }
                if ui.button("Restaurar vento").clicked() {
                    commands.push(wind_command(Target::Scene, 0.));
                }
            });
            hint(
                ui,
                "A velocidade média mantém as rajadas. Calmo também as desliga.",
            );
        });
    }

    pub(super) fn wind(
        &mut self,
        ui: &mut Ui,
        game: &crate::engine::Engine,
        commands: &mut Vec<Command>,
    ) {
        let mut field = game.wind_target().clone();
        let mut edited = false;
        let (wind, now) = game.world_wind();
        let mean = wind.mean_at(now);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(58., 58.), egui::Sense::hover());
                let c = rect.center();
                let p = ui.painter();
                p.circle_stroke(c, 26., Stroke::new(1.0_f32, LINE));
                p.line_segment(
                    [c - vec2(26., 0.), c + vec2(26., 0.)],
                    Stroke::new(1.0_f32, LINE),
                );
                p.line_segment(
                    [c - vec2(0., 26.), c + vec2(0., 26.)],
                    Stroke::new(1.0_f32, LINE),
                );
                let dir = vec2(mean.x as f32, mean.z as f32).normalized();
                if dir.length_sq() > 0. {
                    p.arrow(c - dir * 15., dir * 35., Stroke::new(2.5_f32, BLUE));
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{:.1} m/s", mean.x.hypot(mean.z)))
                            .size(23.)
                            .strong()
                            .color(BLUE),
                    );
                    hint(ui, "Vento médio horizontal");
                });
            });
            ui.separator();
            edited |= self.mean_controls(ui, &mut field, true);
            hint(
                ui,
                "0° aponta para +X e 90° para +Z. Rajadas somam-se à média.",
            );
        });
        card(ui, |ui| {
            section(ui, "Perfis de vento");
            ui.horizontal_wrapped(|ui| {
                for preset in Preset::ALL {
                    if ui.button(preset_label(preset)).clicked() {
                        commands.push(wind_command(
                            Target::Preset {
                                preset,
                                heading_degrees: self.heading,
                            },
                            self.fade,
                        ));
                    }
                }
            });
            row(
                ui,
                "Transição dos perfis",
                &mut self.fade,
                0.0..=30.,
                " s",
                1,
            );
            if ui.button("Restaurar vento da cena").clicked() {
                commands.push(wind_command(Target::Scene, self.fade));
            }
        });
        refinement(ui, game, commands);
        card(ui, |ui| {
            ui.collapsing("Controles avançados", |ui| {
                edited |= field_controls(ui, &mut field);
                let mut arrows = game.debug_view.wind;
                if ui
                    .checkbox(&mut arrows, "Exibir vetores de vento")
                    .changed()
                {
                    commands.push(Command::SetDebugView {
                        npc_vision: None,
                        npc_hearing: None,
                        noise_events: None,
                        npc_routes: None,
                        wind: Some(arrows),
                    });
                }
            });
        });
        // Continuous drags are instantaneous. Only a discrete preset starts a ramp.
        if edited && &field != game.wind_target() {
            commands.push(wind_command(Target::Field { field }, 0.));
        }
    }
}

fn profile(ui: &mut Ui, p: &mut crate::wind::adaptive::Profile) {
    ui.checkbox(&mut p.interfere, "Desviar o ar");
    ui.checkbox(&mut p.refine, "Solicitar mais resolução");
    if p.refine {
        ui.horizontal_wrapped(|ui| {
            for cm in [10, 20, 50, 100] {
                ui.selectable_value(&mut p.spacing_m, cm as f32 / 100., format!("{cm} cm"));
            }
        });
    }
    ui.add(egui::Slider::new(&mut p.radius_m, 0.5..=8.).text("Alcance (m)"));
    ui.add(egui::Slider::new(&mut p.resistance, 0.0..=1.).text("Resistência"));
    ui.add(egui::Slider::new(&mut p.priority, 0..=255).text("Prioridade"));
}
fn refinement(ui: &mut Ui, game: &crate::engine::Engine, commands: &mut Vec<Command>) {
    let mut cfg = game.wind_refinement();
    let original = cfg.clone();
    let mut restore = false;
    card(ui, |ui| {
        section(ui, "Interferência no vento");
        ui.checkbox(&mut cfg.enabled, "Refinar o vento perto de objetos");
        if cfg.enabled {
            let (cells, limited, ms) = game.wind_refinement_stats();
            hint(
                ui,
                &format!(
                    "{cells} amostras · {limited} regiões limitadas · {ms:.2} ms por atualização"
                ),
            );
            ui.collapsing("Orçamento e persistência", |ui| {
                ui.add(egui::Slider::new(&mut cfg.budget, 512..=16384).text("Amostras"));
                ui.add(egui::Slider::new(&mut cfg.reach_m, 4.0..=96.).text("Distância (m)"));
                ui.add(egui::Slider::new(&mut cfg.persistence_s, 0.1..=6.).text("Memória (s)"));
                ui.horizontal_wrapped(|ui| {
                    for hz in [5, 10, 15, 20, 30] {
                        ui.selectable_value(&mut cfg.hz, hz, format!("{hz} Hz"));
                    }
                });
            });
            for (name, p) in [
                ("Personagem", &mut cfg.player),
                ("Outros corpos móveis", &mut cfg.dynamic),
                ("Árvores", &mut cfg.tree),
                ("Corpos fixos", &mut cfg.fixed),
            ] {
                ui.collapsing(name, |ui| profile(ui, p));
            }
            if let Some(id) = game.selected_id() {
                ui.collapsing(format!("Objeto · {id}"), |ui| {
                    if let Some(p) = cfg.objects.get_mut(id) {
                        profile(ui, p);
                        if ui.button("Usar perfil da categoria").clicked() {
                            cfg.objects.remove(id);
                        }
                    } else if ui.button("Personalizar interferência").clicked() {
                        cfg.objects.insert(id.to_owned(), cfg.dynamic);
                    }
                });
            }
        }
        restore = ui.button("Restaurar refinamento da cena").clicked();
    });
    if restore || cfg != original {
        commands.push(Command::Wind {
            operation: Box::new(Operation::SetRefinement {
                settings: (!restore).then(|| cfg.into()),
            }),
        });
    }
}
