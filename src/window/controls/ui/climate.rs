use super::*;
use crate::weather::{Control, Precipitation};

pub(super) fn show(
    panel: &mut Panel,
    ui: &mut Ui,
    game: &crate::engine::Engine,
    commands: &mut Vec<Command>,
) {
    if !game.simulation.planet.as_ref().is_some_and(|w| {
        w.environment
            .as_ref()
            .is_some_and(|e| e.config.wind.is_some())
    }) {
        lighting::show(ui, game, commands);
        ui.label("Abra uma superfície planetária com vento para controlar a precipitação.");
        return;
    }
    let now = game.simulation.tick;
    let reading = game.planet_precipitation();
    let mut settings = reading.map_or_else(
        || Control {
            enabled: false,
            event: Precipitation::default(),
        },
        |r| r.settings,
    );
    let original = settings;
    let event = &mut settings.event;
    let mut restore = false;
    card(ui, |ui| {
        let active = reading.is_some_and(|r| r.active);
        let snow = reading.map_or(0., |r| r.snow_fraction);
        let title = if !settings.enabled {
            "Sem precipitação"
        } else if now as f64 / 60. < event.start_s {
            "Agendada"
        } else if now as f64 / 60. >= event.start_s + event.duration_s {
            "Encerrada"
        } else if !active {
            "Sem precipitação"
        } else if snow == 1. {
            "Neve"
        } else if snow == 0. {
            "Chuva"
        } else {
            "Chuva e neve"
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(53., 55.), egui::Sense::hover());
            let p = ui.painter();
            let c = rect.center();
            let color = if active { BLUE } else { MUTED };
            for (x, y, r) in [(-13., -1., 9.), (0., -7., 14.), (13., -2., 10.)] {
                p.circle_filled(c + vec2(x, y), r, color);
            }
            p.rect_filled(
                egui::Rect::from_center_size(c + vec2(0., 3.), vec2(28., 10.)),
                0.,
                color,
            );
            if active {
                for i in 0..3 {
                    let v = c + vec2((i - 1) as f32 * 13., 16.);
                    if snow > i as f64 / 3. {
                        p.circle_filled(v, 2.7, Color32::WHITE);
                    } else {
                        p.line_segment(
                            [v + vec2(1., -3.), v + vec2(-2., 5.)],
                            Stroke::new(2.0_f32, BLUE),
                        );
                    }
                }
            }
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(22.).strong());
                if let Some(r) = reading {
                    hint(
                        ui,
                        format!(
                            "{:.1} °C no local    ·    {:.0}% de umidade",
                            r.local_air_c,
                            event.humidity * 100.
                        ),
                    );
                } else {
                    hint(ui, "Ative a precipitação para começar.");
                }
            });
        });
        if let Some(r) = reading.filter(|r| r.active) {
            let width = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(width, 5.), egui::Sense::hover());
            ui.painter().rect_filled(rect, 2., BLUE);
            if snow > 0. {
                let mut right = rect;
                right.min.x = rect.right() - width * snow as f32;
                ui.painter().rect_filled(right, 2., Color32::WHITE);
            }
            hint(
                ui,
                format!(
                    "Chuva {:.0}%   ·   Neve {:.0}%   ·   Vento local {:.1} m/s",
                    (1. - snow) * 100.,
                    snow * 100.,
                    r.wind_m_s[0].hypot(r.wind_m_s[2])
                ),
            );
        }
    });
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section(ui, "Precipitação");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut settings.enabled, "Ativa");
            });
        });
        row_with_scale(
            ui,
            "Intensidade",
            &mut event.intensity_mm_h,
            Precipitation::INTENSITY_MM_H,
            0.0..=Precipitation::FULL_DENSITY_MM_H,
            " mm/h",
            1,
        );
        row(
            ui,
            "Temperatura de referência",
            &mut event.air_c,
            Precipitation::AIR_C,
            " °C",
            1,
        );
        let mut humidity = event.humidity * 100.;
        if row(
            ui,
            "Umidade relativa",
            &mut humidity,
            Precipitation::HUMIDITY.start() * 100. ..=Precipitation::HUMIDITY.end() * 100.,
            " %",
            1,
        ) {
            event.humidity = humidity / 100.;
        }
        let mut haze = event.humidity_haze_1km * 100.;
        if row(
            ui,
            "Esmaecimento máximo a 1 km",
            &mut haze,
            0. ..=Precipitation::HUMIDITY_HAZE_1KM.end() * 100.,
            " %",
            1,
        ) {
            event.humidity_haze_1km = haze / 100.;
        }
        hint(ui, "O máximo vale a 100% de umidade, mesmo sem chuva.");
        if reading.is_some() || *event != original.event {
            hint(
                ui,
                format!(
                    "Perda extra de contraste agora · {:.1}% a 100 m · {:.1}% a 1 km",
                    event.humidity_fade(100.) * 100.,
                    event.humidity_fade(1000.) * 100.
                ),
            );
        }
        ui.horizontal_wrapped(|ui| {
            for (label, temp) in [("Chuva", 12.), ("Neve", -6.)] {
                if ui.button(label).clicked() {
                    settings.enabled = true;
                    let lapse = reading.map_or(0., |r| r.settings.event.air_c - r.local_air_c);
                    event.air_c = (temp + lapse)
                        .clamp(*Precipitation::AIR_C.start(), *Precipitation::AIR_C.end());
                    if event.intensity_mm_h == 0. {
                        event.intensity_mm_h = Precipitation::default().intensity_mm_h;
                    }
                    if event.particles == 0 {
                        event.particles = Precipitation::default().particles;
                    }
                    if !event.active(now as f64 / 60.) {
                        event.start_s = (now as f64 / 60.).min(*Precipitation::START_S.end());
                    }
                }
            }
            if ui.button("Restaurar clima").clicked() {
                restore = true;
            }
        });
        hint(
            ui,
            "A fase depende do ar e da altitude. Os atalhos ajustam a temperatura de referência.",
        );
    });
    lighting::show(ui, game, commands);
    wet::show(ui, game, &mut event.surfaces, commands);
    panel.quick_wind(ui, game, commands);
    card(ui, |ui| {
        section(ui, "Distribuição");
        ui.horizontal(|ui| {
            ui.label("Limite de partículas");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::DragValue::new(&mut event.particles)
                        .speed(10)
                        .range(0..=Precipitation::MAX_PARTICLES),
                );
            });
        });
        ui.spacing_mut().slider_width = ui.available_width();
        ui.add(
            egui::Slider::new(&mut event.particles, 0..=Precipitation::MAX_PARTICLES)
                .show_value(false),
        );
        let samples = if settings.enabled && event.active(now as f64 / 60.) {
            event.sample_count()
        } else {
            0
        };
        hint(
            ui,
            format!(
                "{samples} amostras antes do recorte. A densidade atinge o limite em {} mm/h.",
                Precipitation::FULL_DENSITY_MM_H
            ),
        );
        ui.collapsing("Altitude e vento", |ui| {
            crate::native_ui::wind::number(
                ui,
                "Referência (m)",
                &mut event.reference_y_m,
                1.,
                Precipitation::REFERENCE_Y_M,
            );
            row(
                ui,
                "Resfriamento por km",
                &mut event.cooling_c_per_km,
                Precipitation::COOLING_C_PER_KM,
                " °C",
                1,
            );
            row(
                ui,
                "Altura da amostra de vento",
                &mut event.fall_height_m,
                Precipitation::FALL_HEIGHT_M,
                " m",
                1,
            );
        });
        ui.collapsing("Horário do evento", |ui| {
            crate::native_ui::wind::number(
                ui,
                "Início (s)",
                &mut event.start_s,
                0.1,
                Precipitation::START_S,
            );
            crate::native_ui::wind::number(
                ui,
                "Duração (s)",
                &mut event.duration_s,
                0.1,
                Precipitation::DURATION_S,
            );
            if ui
                .add_enabled(
                    Precipitation::START_S.contains(&(now as f64 / 60.)),
                    Button::new("Iniciar agora"),
                )
                .clicked()
            {
                settings.enabled = true;
                event.start_s = now as f64 / 60.;
            }
        });
    });
    hint(ui, "As superfícies habilitadas recebem chuva, acumulam neve e respondem ao degelo.");
    if restore {
        commands.push(Command::SetWeatherLighting { settings: None });
    }
    if restore || original != settings {
        commands.push(Command::SetPlanetPrecipitation {
            settings: (!restore).then_some(settings),
        });
    }
}
