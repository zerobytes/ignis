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
    pub(super) fn wind(
        &mut self,
        ui: &mut Ui,
        game: &crate::engine::Engine,
        commands: &mut Vec<Command>,
    ) {
        let mut field = game.wind_target().clone();
        let mut speed = field.mean[0].hypot(field.mean[2]);
        if speed > 1e-8 {
            self.heading = heading(field.mean);
        }
        let old = (speed, self.heading);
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
            let speed_changed = row(
                ui,
                "Velocidade média",
                &mut speed,
                0.0..=Field::max_horizontal_mps(self.heading),
                " m/s",
                1,
            );
            let heading_changed = row(ui, "Direção", &mut self.heading, -180.0..=180., "°", 1);
            if (speed_changed || heading_changed) && old != (speed, self.heading) {
                edited = true;
                steer_mean(&mut field, self.heading, speed);
            }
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
        card(ui, |ui| {
            section(ui, "Campo de vento");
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
        // Continuous drags are instantaneous. Only a discrete preset starts a ramp.
        if edited && &field != game.wind_target() {
            commands.push(wind_command(Target::Field { field }, 0.));
        }
    }
}
