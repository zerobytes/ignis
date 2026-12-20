//! Local fog preview. The selection is a UI preference. All optical inputs
//! come from the same session document used by gameplay and MCP.
use super::lighting::{color, percentage};
use super::*;
use crate::mist::{Climate, Document, Kind, MAX_BANKS, MAX_ZONES, Mode, Preset, Quality, Zone};

fn number(
    ui: &mut Ui,
    name: &str,
    value: &mut f32,
    min: f64,
    max: f64,
    scale: f64,
    unit: &str,
    digits: usize,
) {
    let mut v = f64::from(*value);
    if row_with_scale(ui, name, &mut v, min..=max, min..=scale, unit, digits) {
        *value = v as f32;
    }
}

fn fog(zone: &Zone) -> bool {
    zone.dense.is_none()
        && (zone.kind == Kind::Fog || zone.environmental())
        && matches!(zone.mode, Mode::Add | Mode::Replace)
}

fn sources(ui: &mut Ui, zone: &mut Zone, origin: [f32; 3]) {
    ui.checkbox(&mut zone.enabled, "Banco ativo");
    number(ui, "Densidade", &mut zone.density, 0., 16., 0.8, " /m", 4);
    color(ui, "Cor da neblina", &mut zone.color);
    let bottom = zone.center[1] - zone.size[1] * 0.5;
    let old_height = zone.size[1];
    number(ui, "Altura", &mut zone.size[1], 0.05, 100000., 40., " m", 2);
    if old_height != zone.size[1] {
        zone.center[1] = bottom + 0.5 * zone.size[1];
    }
    percentage(ui, "Variação de densidade", &mut zone.variation, 100.);
    number(
        ui,
        "Escala dos detalhes",
        &mut zone.scale_m,
        0.05,
        500.,
        40.,
        " m",
        2,
    );
    percentage(ui, "Influência do vento", &mut zone.wind, 400.);
    ui.collapsing("Posição e tamanho", |ui| {
        if ui.button("Centralizar aqui").clicked() {
            zone.center[0] = origin[0];
            zone.center[2] = origin[2];
        }
        hint(ui, "Posição fixa no espaço do vento, em metros.");
        ui.horizontal_wrapped(|ui| {
            for (coord, axis) in zone.center.iter_mut().zip(["X ", "Y ", "Z "]) {
                ui.add(
                    egui::DragValue::new(coord)
                        .speed(0.1)
                        .prefix(axis)
                        .range(-1e6..=1e6),
                );
            }
        });
        number(
            ui,
            "Largura",
            &mut zone.size[0],
            0.05,
            100000.,
            250.,
            " m",
            1,
        );
        number(
            ui,
            "Profundidade",
            &mut zone.size[2],
            0.05,
            100000.,
            250.,
            " m",
            1,
        );
        number(
            ui,
            "Suavidade das bordas",
            &mut zone.softness,
            0.001,
            1.,
            1.,
            "",
            3,
        );
        if let Some(bank) = &mut zone.bank {
            ui.checkbox(&mut bank.follow_ground, "Acompanhar o terreno");
            number(
                ui,
                "Margem de deslocamento",
                &mut bank.margin_m,
                0.1,
                512.,
                128.,
                " m",
                1,
            );
        }
    });
    if let Some(bank) = &mut zone.bank {
        ui.collapsing("Formação e movimento", |ui| {
            number(
                ui,
                "Tempo de reposição",
                &mut bank.refill_s,
                0.1,
                300.,
                30.,
                " s",
                1,
            );
            number(
                ui,
                "Tempo de dissipação",
                &mut bank.decay_s,
                0.1,
                300.,
                60.,
                " s",
                1,
            );
            percentage(ui, "Turbulência", &mut bank.turbulence, 100.);
            percentage(ui, "Coesão", &mut bank.cohesion, 100.);
            number(
                ui,
                "Assentamento",
                &mut bank.settling_mps,
                0.,
                10.,
                2.,
                " m/s",
                2,
            );
            hint(
                ui,
                "O vento vem da aba Vento. O transporte continua ao retomar o jogo.",
            );
        });
    }
}

fn optics(ui: &mut Ui, doc: &mut Document) {
    card(ui, |ui| {
        section(ui, "Luz e sombras");
        let mut lit = doc.sunlight.is_some();
        if ui
            .checkbox(&mut lit, "Iluminar a neblina com o sol")
            .changed()
        {
            doc.sunlight = lit.then(Default::default);
        }
        if let Some(s) = &mut doc.sunlight {
            percentage(ui, "Sombras da cena", &mut s.shadows, 100.);
            percentage(ui, "Autossombreamento", &mut s.self_shadow, 100.);
            percentage(ui, "Luz indireta", &mut s.indirect, 100.);
            percentage(ui, "Contraluz", &mut s.forward, 100.);
            hint(
                ui,
                "A intensidade do sol também depende de Clima → Luz e atmosfera.",
            );
        }
    });
    card(ui, |ui| {
        section(ui, "Estrutura dos bancos");
        let mut clouds = doc.clouds.is_some();
        if ui.checkbox(&mut clouds, "Bolsões e filamentos").changed() {
            doc.clouds = clouds.then(Default::default);
        }
        if let Some(c) = &mut doc.clouds {
            percentage(ui, "Agrupamento", &mut c.grouping, 100.);
            percentage(ui, "Porosidade", &mut c.porosity, 100.);
            percentage(ui, "Erosão", &mut c.erosion, 100.);
            percentage(ui, "Filamentos", &mut c.filaments, 100.);
            percentage(ui, "Contraste", &mut c.contrast, 100.);
        }
    });
}

fn formation(ui: &mut Ui, a: &mut Climate) {
    section(ui, "Formação automática");
    ui.checkbox(&mut a.enabled, "Condensar em áreas úmidas");
    if !a.enabled {
        return;
    }
    hint(
        ui,
        "Depende das fontes de umidade do ambiente e dos bancos de floresta ou água.",
    );
    number(
        ui,
        "Densidade ambiental",
        &mut a.density,
        0.,
        4.,
        0.8,
        " /m",
        4,
    );
    number(
        ui,
        "Altura ambiental",
        &mut a.height_m,
        0.1,
        150.,
        40.,
        " m",
        1,
    );
    color(ui, "Cor ambiental", &mut a.color);
    percentage(ui, "Umidade", &mut a.humidity, 100.);
    number(ui, "Resfriamento", &mut a.cooling_c, 0., 30., 30., " °C", 1);
    ui.collapsing("Água, solo e árvores", |ui| {
        percentage(ui, "Floresta", &mut a.forest, 400.);
        percentage(ui, "Água parada", &mut a.water, 400.);
        percentage(ui, "Rios", &mut a.rivers, 400.);
        percentage(ui, "Solo úmido", &mut a.soil, 400.);
        percentage(ui, "Respingos", &mut a.spray, 400.);
        percentage(ui, "Secagem pelo sol", &mut a.solar_drying, 100.);
        percentage(ui, "Secagem pelo vento", &mut a.wind_drying, 100.);
        percentage(ui, "Resposta ao vento", &mut a.wind, 400.);
    });
}

fn quality(ui: &mut Ui, doc: &mut Document) {
    section(ui, "Qualidade da neblina");
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut doc.quality, Quality::Low, "Leve");
        ui.selectable_value(&mut doc.quality, Quality::Balanced, "Equilibrada");
        ui.selectable_value(&mut doc.quality, Quality::High, "Alta");
    });
    number(
        ui,
        "Alcance ambiental",
        &mut doc.distance_m,
        4.,
        512.,
        512.,
        " m",
        0,
    );
    hint(
        ui,
        "Ajusta a área de umidade e autossombra. Os bancos continuam no mundo ao afastar a câmera.",
    );
    let mut adapt = doc.target_fps != 0;
    if ui
        .checkbox(&mut adapt, "Adaptar qualidade ao desempenho")
        .changed()
    {
        doc.target_fps = if adapt { 60 } else { 0 };
    }
    if adapt {
        let mut fps = f64::from(doc.target_fps);
        if row(ui, "Meta", &mut fps, 15. ..=240., " FPS", 0) {
            doc.target_fps = fps.round() as u16;
        }
    }
}

pub(super) fn show(
    panel: &mut Panel,
    ui: &mut Ui,
    game: &crate::engine::Engine,
    commands: &mut Vec<Command>,
) {
    let Some(origin) = game.mist_origin() else {
        hint(
            ui,
            "Use a câmera de superfície em um ambiente com referência de vento.",
        );
        return;
    };
    let current = game.live_mist();
    let mut doc = (**current).clone();
    let mut add = None;
    let mut restore = false;
    let banks = doc.zones.iter().filter(|z| z.bank.is_some()).count();
    let empty = doc.zones.is_empty() && !doc.automatic.enabled;
    card(ui, |ui| {
        section(ui, "Neblina volumétrica");
        let mut enabled = doc.enabled && !empty;
        if ui
            .checkbox(&mut enabled, "Exibir neblina e gases")
            .changed()
        {
            if empty && enabled {
                add = Some(Preset::MorningMist);
            }
            doc.enabled = enabled;
        }
        if empty {
            hint(
                ui,
                "Ative para criar neblina da manhã aqui ou escolha um modelo.",
            );
        } else if !doc.enabled {
            hint(
                ui,
                "Efeito oculto. Os ajustes desta sessão estão preservados.",
            );
        }
        if !empty {
            ui.checkbox(&mut doc.interactions, "Deslocar gás com os corpos");
            hint(ui, "Cria correntes e rastros ao caminhar. Ajuste visual desta sessão.");
        }
        ui.separator();
        ui.label(format!("Adicionar aqui   ·   {banks}/{MAX_BANKS} bancos"));
        ui.add_enabled_ui(banks < MAX_BANKS && doc.zones.len() < MAX_ZONES, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, preset) in [
                    ("Manhã", Preset::MorningMist),
                    ("Densa", Preset::DenseFog),
                    ("Floresta", Preset::ForestMist),
                    ("Água", Preset::WaterMist),
                ] {
                    if ui.button(label).clicked() {
                        add = Some(preset);
                    }
                }
            });
        });
        restore = ui.button("Restaurar neblina da cena").clicked();
    });
    let ids: Vec<_> = doc
        .zones
        .iter()
        .enumerate()
        .filter_map(|(i, z)| fog(z).then_some(i))
        .collect();
    if !ids.is_empty() {
        if !ids.contains(&panel.mist_zone) {
            panel.mist_zone = ids[0];
        }
        let mut remove = false;
        card(ui, |ui| {
            section(ui, "Banco selecionado");
            egui::ComboBox::from_id_salt("mist-zone")
                .selected_text(&doc.zones[panel.mist_zone].id)
                .show_ui(ui, |ui| {
                    for i in ids {
                        ui.selectable_value(&mut panel.mist_zone, i, &doc.zones[i].id);
                    }
                });
            let zone = &mut doc.zones[panel.mist_zone];
            if zone.environmental() && !doc.automatic.enabled {
                hint(
                    ui,
                    "Ative a formação automática para visualizar este banco.",
                );
            }
            ui.push_id(panel.mist_zone, |ui| sources(ui, zone, origin));
            remove = ui.button("Remover banco").clicked();
        });
        if remove {
            doc.zones.remove(panel.mist_zone);
        }
    }
    optics(ui, &mut doc);
    card(ui, |ui| formation(ui, &mut doc.automatic));
    card(ui, |ui| quality(ui, &mut doc));
    if restore {
        panel.mist_zone = 0;
        commands.push(Command::SetLiveMist { document: None });
    } else if let Some(preset) = add {
        panel.mist_zone = current.zones.len();
        commands.push(Command::AddLiveMist {
            preset,
            origin: Some(origin),
        });
    } else if doc != **current {
        commands.push(Command::SetLiveMist {
            document: Some(doc.into()),
        });
    }
}
