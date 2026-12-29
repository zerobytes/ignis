//! Gameplay controls share the same settings and readback as MCP.
use super::*;

pub(super) fn percentage(ui: &mut Ui, label: &str, value: &mut f32, max: f64) {
    let mut v = f64::from(*value) * 100.;
    if row(ui, label, &mut v, 0. ..=max, " %", 1) {
        *value = (v * 0.01) as f32;
    }
}

pub(super) fn color(ui: &mut Ui, label: &str, rgb: &mut [f32; 3]) {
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
    if game.overworld_active() {
        card(ui, |ui| crate::editor_ui::biome_controls(ui, game, commands));
    }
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
        let mut opacity = reading.cloud_opacity;
        percentage(ui, "Opacidade das nuvens", &mut opacity, 100.);
        if opacity != reading.cloud_opacity {
            settings.cloud_opacity = Some(opacity);
        }
        automatic(
            ui,
            "Opacidade automática",
            &mut settings.cloud_opacity,
            opacity,
        );
        hint(
            ui,
            "Controla a luz difusa e o sol direto. Não desenha nuvens.",
        );
        ui.collapsing("Sol e densidade do ar", |ui| {
            percentage(ui, "Luz solar da cena", &mut settings.sunlight_gain, 100.);
            if let Some(density) = reading.density_per_km {
                let mut extra = reading.extra_fade_1km;
                percentage(ui, "Esmaecimento extra a 1 km", &mut extra, 99.9);
                if extra != reading.extra_fade_1km {
                    settings.extra_fade_1km = Some(extra);
                }
                automatic(
                    ui,
                    "Esmaecimento automático pela tempestade",
                    &mut settings.extra_fade_1km,
                    extra,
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
                let mut cloud = reading.cloud_color;
                color(ui, "Luz das nuvens", &mut cloud);
                if cloud != reading.cloud_color {
                    settings.cloud_color = Some(cloud);
                }
                automatic(
                    ui,
                    "Cor automática pela chuva",
                    &mut settings.cloud_color,
                    cloud,
                );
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
        ui.collapsing("Resposta do clima", |ui| {
            hint(
                ui,
                format!(
                    "Chuva úmida · {:.0}%    Tempestade · {:.0}%    Vento médio · {:.1} m/s",
                    reading.wet_weight * 100.,
                    reading.storm_weight * 100.,
                    reading.conditions.wind_m_s
                ),
            );
            let response = &mut settings.response;
            color(ui, "Luz com chuva úmida", &mut response.wet_color);
            percentage(
                ui,
                "Opacidade com chuva úmida",
                &mut response.wet_opacity,
                100.,
            );
            percentage(
                ui,
                "Esmaecimento na tempestade",
                &mut response.storm_fade_1km,
                99.9,
            );
            hint(
                ui,
                "Os ajustes manuais têm prioridade sobre os automáticos.",
            );
            ui.collapsing("Condições de chuva úmida", |ui| {
                conditions(ui, &mut response.wet)
            });
            ui.collapsing("Condições de tempestade", |ui| {
                conditions(ui, &mut response.storm)
            });
        });
        restore = ui.button("Restaurar luz e cores").clicked();
    });
    card(ui, |ui| {
        section(ui, "Profundidade da chuva");
        let depth = &mut settings.rain_depth;
        let mut focus = f64::from(depth.focus_m);
        if row(ui, "Distância de foco", &mut focus, 2. ..=30., " m", 1) {
            depth.focus_m = focus as f32;
            depth.range_m = depth.range_m.max(2.25 * depth.focus_m);
        }
        percentage(ui, "Desfoque próximo", &mut depth.near_blur, 100.);
        percentage(ui, "Gotas na faixa de foco", &mut depth.focus_share, 100.);
        ui.collapsing("Alcance e transparência", |ui| {
            let mut far = f64::from(depth.range_m);
            let minimum = f64::from(depth.focus_m * 2.25);
            if row(ui, "Alcance da chuva", &mut far, minimum..=100., " m", 1) {
                depth.range_m = far as f32;
            }
            percentage(ui, "Opacidade da chuva", &mut depth.opacity, 100.);
            percentage(ui, "Recuo da faixa de foco", &mut depth.near_clearance, 100.);
            hint(ui, format!("Até {:.1} m só aparecem gotas da faixa mais dispersa.", depth.focus_m * depth.near_clearance));
            hint(ui, "Opacidade relativa em cada distância. As distâncias acompanham o foco e o alcance.");
            let f = depth.focus_m;
            let distances = [f/9., f/3., f*2./3., f*4./3., depth.range_m*2./3.];
            for (i,d) in distances.into_iter().enumerate() {
                ui.push_id(i, |ui| percentage(ui, &format!("A {d:.1} m"), &mut depth.opacity_curve[i], 100.));
            }
        });
        if ui.button("Restaurar profundidade").clicked() {
            *depth = game.default_weather_lighting().rain_depth;
        }
    });
    snowflakes(ui,game,&mut settings.snowflakes);
    if restore || settings != reading.settings {
        commands.push(Command::SetWeatherLighting {
            settings: (!restore).then_some(settings),
        });
    }
}

fn automatic<T: Copy>(ui: &mut Ui, label: &str, setting: &mut Option<T>, value: T) {
    let mut auto = setting.is_none();
    if ui.checkbox(&mut auto, label).changed() {
        *setting = (!auto).then_some(value);
    }
}

fn conditions(ui: &mut Ui, rule: &mut crate::weather::Rule) {
    hint(
        ui,
        "Defina os valores para 0% e 100% do efeito. Inverta os dois para diminuir o efeito quando o valor subir.",
    );
    for (label, pair, default, limit, scale) in [
        ("Chuva (mm/h)", &mut rule.rain_mm_h, [1., 24.], 1000., 1.),
        ("Umidade (%)", &mut rule.humidity, [0.7, 0.94], 100., 100.),
        ("Vento (m/s)", &mut rule.wind_m_s, [12., 24.], 10000., 1.),
    ] {
        ui.push_id(label, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut on = pair.is_some();
                if ui.checkbox(&mut on, label).changed() {
                    *pair = on.then_some(default);
                }
                if let Some(values) = pair {
                    for i in 0..2 {
                        let mut value = values[i] * scale;
                        if ui
                            .add(
                                egui::DragValue::new(&mut value)
                                    .range(0. ..=limit)
                                    .speed(0.1)
                                    .max_decimals(2),
                            )
                            .changed()
                            && value / scale != values[1 - i]
                        {
                            values[i] = value / scale;
                        }
                        if i == 0 {
                            ui.label("→");
                        }
                    }
                }
            })
        });
    }
}

fn snowflakes(ui: &mut Ui, game: &crate::engine::Engine, s: &mut crate::weather::Snowflakes) {
    fn slider(ui: &mut Ui, label: &str, v: &mut f32, limits: std::ops::RangeInclusive<f32>, unit: &str) {
        let mut edit = f64::from(*v);
        if row(ui, label, &mut edit, f64::from(*limits.start())..=f64::from(*limits.end()), unit, 2) {
            *v = edit as f32;
        }
    }
    card(ui, |ui| {
        section(ui, "Flocos de neve");
        ui.push_id("snowflakes", |ui| {
            percentage(ui, "Resposta ao vento", &mut s.wind_response, 100.);
            slider(ui, "Oscilação", &mut s.flutter_m, 0. ..=1., " m");
            slider(ui, "Rotação", &mut s.tumble_turns_s, 0. ..=4., " voltas/s");
            ui.collapsing("Tamanho e queda", |ui| {
                let [small, big] = &mut s.diameter_mm;
                slider(ui, "Diâmetro mínimo", small, 1. ..=*big, " mm");
                slider(ui, "Diâmetro máximo", big, *small..=80., " mm");
                slider(ui, "Predomínio de pequenos", &mut s.size_bias, 0.25..=5., "");
                let [slow, fast] = &mut s.terminal_m_s;
                slider(ui, "Queda mínima", slow, 0.05..=*fast, " m/s");
                slider(ui, "Queda máxima", fast, *slow..=6., " m/s");
                percentage(ui, "Variação de orientação", &mut s.orientation_spread, 100.);
            });
            ui.collapsing("Foco e transparência", |ui| {
                slider(ui, "Distância de foco", &mut s.focus_m, 3. ..=20., " m");
                percentage(ui, "Desfoque próximo", &mut s.near_blur, 100.);
                percentage(ui, "Opacidade", &mut s.opacity, 100.);
            });
            if ui.button("Restaurar flocos").clicked() {
                *s = game.default_weather_lighting().snowflakes;
            }
            hint(ui, "Chuva e neve compartilham o limite de partículas da distribuição.");
        });
    });
}
