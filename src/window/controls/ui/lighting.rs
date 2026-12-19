//! Gameplay controls share the same settings and readback as MCP.
use super::*;

fn percentage(ui: &mut Ui, label: &str, value: &mut f32, max: f64) {
    let mut v = f64::from(*value) * 100.;
    if row(ui, label, &mut v, 0. ..=max, " %", 1) {
        *value = (v * 0.01) as f32;
    }
}

fn color(ui: &mut Ui, label: &str, rgb: &mut [f32; 3]) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut draft = *rgb;
                if ui.color_edit_button_rgb(&mut draft).changed() {
                    *rgb = draft;
                }
            });
        });
    });
}

pub(super) fn show(ui: &mut Ui, game: &crate::engine::Engine, commands: &mut Vec<Command>) {
    let reading = game.weather_lighting();
    let mut settings = reading.settings;
    let mut restore = false;
    let atmosphere = reading.density_per_km.is_some();
    card(ui, |ui| {
        section(ui, "Luz e atmosfera");
        let mut auto = settings.cloud_cover.is_none();
        if ui
            .checkbox(&mut auto, "Cobertura automática pela precipitação")
            .changed()
        {
            settings.cloud_cover = (!auto).then_some(reading.cloud_cover);
        }
        if let Some(cover) = &mut settings.cloud_cover {
            percentage(ui, "Cobertura de nuvens", cover, 100.);
        } else {
            hint(
                ui,
                format!("Cobertura estimada · {:.0}%", reading.cloud_cover * 100.),
            );
        }
        percentage(
            ui,
            "Opacidade das nuvens",
            &mut settings.cloud_opacity,
            100.,
        );
        hint(
            ui,
            "Controla a luz difusa e o sol direto. Não desenha nuvens.",
        );
        ui.collapsing("Sol e densidade do ar", |ui| {
            percentage(ui, "Luz solar da cena", &mut settings.sunlight_gain, 100.);
            if let Some(density) = reading.density_per_km {
                percentage(
                    ui,
                    "Esmaecimento extra a 1 km",
                    &mut settings.extra_fade_1km,
                    99.9,
                );
                hint(
                    ui,
                    format!(
                        "Perda total de contraste a 1 km · {:.1}%",
                        -(-density).exp_m1() * 100.
                    ),
                );
            } else {
                hint(ui, "Ative a atmosfera da cena para ajustar o ar e o céu.");
            }
        });
        ui.collapsing("Cores do clima", |ui| {
            if atmosphere {
                color(ui, "Luz das nuvens", &mut settings.cloud_color);
            }
            let mut custom = settings.colors.is_some();
            if ui.checkbox(&mut custom, "Personalizar paleta").changed() {
                settings.colors = custom.then_some(reading.source);
            }
            if let Some(c) = &mut settings.colors {
                if atmosphere {
                    color(ui, "Ar no horizonte", &mut c.air);
                    color(ui, "Céu e luz difusa", &mut c.sky);
                    color(ui, "Brilho ao redor do sol", &mut c.glow);
                }
                color(ui, "Luz direta do sol", &mut c.sunlight);
                color(ui, "Chuva", &mut c.rain);
                color(ui, "Neve", &mut c.snow);
                hint(
                    ui,
                    "Zere a opacidade das nuvens para manter a paleta mesmo na chuva.",
                );
            }
        });
        restore = ui.button("Restaurar luz e cores").clicked();
    });
    if restore || settings != reading.settings {
        commands.push(Command::SetWeatherLighting {
            settings: (!restore).then_some(settings),
        });
    }
}
