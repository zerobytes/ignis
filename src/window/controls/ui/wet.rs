//! Edits the event's shared surface settings. Only the simulation advances water.
use super::*;
use crate::{
    materials::wet::Response,
    weather::surface::{PuddleModel, Surfaces},
};

fn number(
    ui: &mut Ui,
    label: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
    decimals: usize,
) {
    let mut value = f64::from(*v);
    if row(
        ui,
        label,
        &mut value,
        f64::from(*range.start())..=f64::from(*range.end()),
        unit,
        decimals,
    ) {
        *v = value as f32;
    }
}
fn fraction(ui: &mut Ui, label: &str, v: &mut f32) {
    let mut value = f64::from(*v) * 100.;
    if row(ui, label, &mut value, 0. ..=100., " %", 1) {
        *v = (value / 100.) as f32;
    }
}
fn profile(ui: &mut Ui, r: &mut Response) {
    number(
        ui,
        "Retenção",
        &mut r.capacity_mm,
        Response::CAPACITY,
        " mm",
        3,
    );
    number(
        ui,
        "Secagem de referência",
        &mut r.dry_seconds,
        Response::DRY,
        " s",
        0,
    );
    fraction(ui, "Chuva captada", &mut r.capture);
    fraction(ui, "Escurecimento", &mut r.darkening);
    fraction(ui, "Rugosidade molhada", &mut r.roughness);
    fraction(ui, "Reflexo do céu", &mut r.sheen);
}
fn duration_label(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (m, s) {
        (0, 0) => format!("{h} h"),
        (_, 0) => format!("{h} h {m:02} min"),
        _ => format!("{h} h {m:02} min {s:02} s"),
    }
}

fn accumulation(ui: &mut Ui, active: bool, total: f64, commands: &mut Vec<Command>) {
    // Only the interval is a panel preference. The simulation owns the total.
    let id = ui.make_persistent_id("precipitation_interval_s");
    let interval = ui.data(|data| data.get_temp::<u32>(id)).unwrap_or(36_000);
    let (mut h, mut m, mut s) = (interval / 3600, interval / 60 % 60, interval % 60);
    ui.separator();
    section(ui, "Acumular precipitação");
    ui.horizontal_wrapped(|ui| {
        ui.label("Por clique");
        ui.add(egui::DragValue::new(&mut h).range(0..=24).suffix(" h"));
        if h == 24 {
            (m, s) = (0, 0);
        }
        ui.add_enabled(
            h < 24,
            egui::DragValue::new(&mut m).range(0..=59).suffix(" min"),
        );
        ui.add_enabled(
            h < 24,
            egui::DragValue::new(&mut s).range(0..=59).suffix(" s"),
        );
    });
    let seconds = h * 3600 + m * 60 + s;
    ui.data_mut(|data| data.insert_temp(id, seconds));
    ui.horizontal_wrapped(|ui| {
        let label = format!("Acumular +{}", duration_label(seconds.into()));
        if ui
            .add_enabled(active && seconds > 0, Button::new(label))
            .clicked()
        {
            commands.push(Command::AccumulateSurfacePrecipitation {
                seconds: seconds as f32,
            });
        }
        if ui.button("Limpar água e neve").clicked() {
            commands.push(Command::PrimeSurfaceWetness { seconds: 0. });
        }
    });
    hint(
        ui,
        format!(
            "Total adicionado manualmente · {}",
            duration_label(total.round() as u64)
        ),
    );
    if !active {
        hint(
            ui,
            "Ative a chuva ou a neve com intensidade acima de zero para acumular.",
        );
    } else {
        hint(
            ui,
            "Cada clique soma chuva ou neve nas condições atuais sem avançar o relógio do jogo.",
        );
    }
}

pub(super) fn show(
    ui: &mut Ui,
    game: &crate::engine::Engine,
    s: &mut Surfaces,
    commands: &mut Vec<Command>,
) {
    card(ui, |ui| {
        section(ui, "Superfícies e poças");
        if let Some(r) = game.planet_hydrography() {
            ui.collapsing("Rios e lagos da região", |ui| {
                hint(ui, format!("{} nascentes · {} confluências · {} lagos",
                    r["spring_count"], r["confluences"], r["lake_count"]));
                hint(ui, format!("{:.2} km de cursos · grade de {:.1} m",
                    r["channel_length_m"].as_f64().unwrap_or_default() / 1000.,
                    r["sample_m"].as_f64().unwrap_or_default()));
                if r["outlets"] == "receiving_lakes" {
                    hint(ui, "Somente cursos que chegam a lagos da região");
                }
                if let Some(lakes) = r["lakes"].as_array() {
                    for lake in lakes {
                        let xz = &lake["deepest_xz_m"];
                        hint(ui, format!("Lago · {:.2} ha · X {:.0} Z {:.0} · entradas de rio {}",
                            lake["area_m2"].as_f64().unwrap_or_default() / 10000.,
                            xz[0].as_f64().unwrap_or_default(), xz[1].as_f64().unwrap_or_default(),
                            lake["inlet_count"]));
                    }
                }
                if let Some(bend) = r["meander"].as_f64().filter(|x| *x > 0.) {
                    hint(ui, format!("Meandros · amplitude de referência {bend:.2} × largura do canal"));
                }
                if let Some(range) = r["channel_form"]["bank_width_range_m"].as_array() {
                    hint(ui, format!("Largura entre margens · {:.1} a {:.1} m",
                        range[0].as_f64().unwrap_or_default(), range[1].as_f64().unwrap_or_default()));
                    hint(ui, format!("Escavação estimada · {:.0} m³ de solo e {:.0} m³ de rocha",
                        r["channel_form"]["excavated_soil_m3"].as_f64().unwrap_or_default(),
                        r["channel_form"]["excavated_rock_m3"].as_f64().unwrap_or_default()));
                    if let Some(deposits) = r["channel_form"]["sediment_m3"].as_f64() {
                        hint(ui, format!("Depósitos estimados · {deposits:.0} m³ · {} amostras com rocha aparente",
                            r["channel_form"]["visible_rock_samples"]));
                    }
                }
                if let Some(target) = r["bank_target_m"].as_f64() {
                    hint(ui, format!("Espaçamento alvo nas margens · {target:.2} m"));
                }
                if let Some(decay) = r["current_decay_m"].as_f64() {
                    hint(ui, format!("Atenuação da corrente · {decay:.1} m · pico regional {:.2} m/s",
                        r["peak_channel_speed_m_s"].as_f64().unwrap_or_default()));
                }
                hint(ui, "A receita do terreno define os leitos e o nível permanente. A chuva acrescenta água sobre eles.");
            });
        }
        ui.checkbox(&mut s.enabled, "Receber chuva e neve");
        if !s.enabled {
            return;
        }
        let reading = game.surface_wetness([0.; 3]);
        let total = reading.as_ref().map_or(0., |w| w.added_precipitation_s);
        if let Some(w) = reading {
            hint(
                ui,
                format!(
                    "Solo {:.0}% · Casca {:.0}% · Pedra {:.0}%",
                    w.soil * 100.,
                    w.bark * 100.,
                    w.stone * 100.
                ),
            );
            hint(
                ui,
                format!(
                    "Folha {:.0}% · Grama {:.0}% · Exposição {:.0}%",
                    w.leaf * 100.,
                    w.grass * 100.,
                    w.exposure * 100.
                ),
            );
            hint(ui, format!("Lâmina local · {:.2} mm", w.puddle_mm));
            if w.snow_balance.ground_l + w.snow_balance.canopy_l > 0. {
                hint(
                    ui,
                    format!(
                        "Neve local · {:.1} mm no solo · {:.1} mm na copa",
                        w.snow_depth_m * 1000.,
                        w.canopy_snow_depth_m * 1000.
                    ),
                );
                hint(
                    ui,
                    format!(
                        "Água na neve em 24 × 24 m · {:.1} L no solo · {:.1} L nas copas",
                        w.snow_balance.ground_l, w.snow_balance.canopy_l
                    ),
                );
            }
            if let Some(h) = w.hydraulics {
                hint(
                    ui,
                    format!(
                        "Solo · {:.1} mm armazenados · {:.1}% de saturação",
                        h.soil_mm,
                        h.soil_saturation * 100.
                    ),
                );
                hint(
                    ui,
                    format!("Chuva retida na copa · {:.2} mm", h.intercepted_mm),
                );
                hint(ui, format!("Água em 24 × 24 m · {:.1} L", h.volume_l));
                hint(
                    ui,
                    format!(
                        "Fluxo local · {:.3} m/s   Deslocado · {:.3} L",
                        glam::Vec3::from(h.velocity_m_s).length(),
                        h.displaced_l
                    ),
                );
            }
            if let Some([x, _, z]) = w.deepest {
                hint(ui, format!("Maior acúmulo a {:.1} m daqui", x.hypot(z)));
            }
        }
        let active = game.planet_precipitation().is_some_and(|r| {
            r.settings.enabled
                && r.settings
                    .event
                    .intensity_at(game.simulation.tick as f64 / 60.)
                    > 0.
        });
        accumulation(ui, active, total, commands);
        ui.collapsing("Neve acumulada e degelo", |ui| {
            let snow = &mut s.snow;
            row(
                ui,
                "Densidade",
                &mut snow.density_kg_m3,
                20. ..=917.,
                " kg/m³",
                0,
            );
            row(
                ui,
                "Cobertura de cor",
                &mut snow.full_cover_mm,
                1. ..=1000.,
                " mm",
                1,
            );
            hint(ui, "A cor satura nessa espessura. A neve continua subindo e encobre a grama pela altura de cada folha.");
            row(
                ui,
                "Capacidade da copa",
                &mut snow.canopy_capacity_mm,
                0. ..=100.,
                " mm",
                2,
            );
            hint(
                ui,
                "A capacidade é medida em água equivalente. O excesso cai no solo.",
            );
            row(
                ui,
                "Relevo máximo nos galhos",
                &mut snow.branch_relief_mm,
                0. ..=100.,
                " mm",
                1,
            );
            hint(ui, "Limita a espessura visível sobre a madeira. Em zero, mantém só a cor e preserva a neve retida.");
            row(
                ui,
                "Superfície acima do ar",
                &mut snow.surface_offset_c,
                -100. ..=100.,
                " °C",
                1,
            );
            row(
                ui,
                "Degelo por grau",
                &mut snow.melt_mm_h_per_c,
                0. ..=100.,
                " mm/h",
                2,
            );
            hint(
                ui,
                "Acima de 0 °C a neve libera água mesmo com a precipitação desligada.",
            );
        });
        ui.checkbox(&mut s.puddles, "Poças nas depressões");
        if s.puddles {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut s.puddle_model, PuddleModel::Visual, "Visual");
                ui.selectable_value(
                    &mut s.puddle_model,
                    PuddleModel::Earthwork,
                    "Fluidos · Earthwork",
                );
            });
            if s.puddle_model == PuddleModel::Earthwork {
                hint(
                    ui,
                    "A água escoa entre regiões. O primeiro milímetro permanece no relevo e pode infiltrar ou evaporar.",
                );
                ui.collapsing("Ondas e luz na água", |ui| {
                    let w = &mut s.waves;
                    let mut local = w.resolution != 0;
                    if ui.checkbox(&mut local, "Simular marolas locais").changed() {
                        w.resolution = if local { 481 } else { 0 };
                    }
                    if local {
                        let mut res = f64::from(w.resolution);
                        if row(ui, "Amostras por lado", &mut res, 8. ..=481., "", 0) {
                            w.resolution = res.round() as u32;
                        }
                        number(ui, "Espaçamento", &mut w.cell_m, 0.01875..=1., " m", 5);
                        ui.label(format!("Área local de {:.2} m de lado", w.cell_m * (w.resolution - 1) as f32));
                        number(ui, "Amortecimento", &mut w.damping_per_s, 0.1..=12., " /s", 1);
                    }
                    number(ui, "Deslocamento pelo jogador", &mut w.contact, 0. ..=2., "×", 2);
                    number(ui, "Ondulações do vento", &mut w.wind, 0. ..=2., "×", 2);
                    number(ui, "Cáusticas no fundo", &mut w.caustics, 0. ..=2., "×", 2);
                    hint(ui, "Menos amostras reduzem o custo. Mudar a grade reinicia as marolas locais e preserva a água acumulada.");
                });
                ui.collapsing("Aparência da água", |ui| {
                    let optics = &mut s.water_optics;
                    lighting::color(ui, "Cor em profundidade", &mut optics.color);
                    number(ui, "Clareza", &mut optics.clarity_m, 0.05..=100., " m", 2);
                    number(ui, "Transição da margem", &mut optics.shore_depth_m, 0. ..=2., " m", 2);
                    hint(ui, "Na água rasa, o reflexo cresce até esta profundidade. Zero desativa a transição. Diminua a clareza para simular água turva.");
                    number(ui, "Refração", &mut optics.refraction, 0. ..=2., "×", 2);
                    number(ui, "Ondulações da mistura", &mut optics.mixing_strength, 0. ..=1., "×", 2);
                    let mut steps = f64::from(optics.reflection_steps);
                    if row(ui, "Passos do reflexo", &mut steps, 0. ..=24., "", 0) {
                        optics.reflection_steps = steps.round() as u32;
                    }
                    hint(ui, "Mais passos melhoram o reflexo da margem e custam mais GPU. Zero mantém apenas o reflexo do céu e do ambiente.");
                });
                ui.collapsing("Armazenamento no solo e nas copas",|ui|{
                    row(ui,"Capacidade do solo",&mut s.soil_storage.capacity_mm,0. ..=1000.," mm",1);
                    row(ui,"Infiltração máxima",&mut s.soil_storage.infiltration_mm_h,0. ..=1000.," mm/h",2);
                    row(ui,"Retorno à superfície",&mut s.soil_storage.seepage_mm_h,0. ..=1000.," mm/h",2);
                    row(ui,"Capacidade da copa",&mut s.canopy_storage_mm,0. ..=1000.," mm",2);
                    row(ui,"Gotejamento",&mut s.canopy_drip_mm_h,0. ..=1000.," mm/h",2);
                    hint(ui,"Capacidade zero torna o solo impermeável. A água das poças também pode infiltrar até o solo saturar.");
                });
                number(
                    ui,
                    "Evaporação de referência",
                    &mut s.evaporation_mm_h,
                    0. ..=1000.,
                    " mm/h",
                    1,
                );
            }
        }
        fraction(ui, "Respingos e ondas", &mut s.impacts);
        ui.collapsing("Acúmulo e cobertura", |ui| {
            fraction(ui, "Interceptação das copas", &mut s.interception);
            if s.puddle_model == PuddleModel::Visual {
                number(
                    ui,
                    "Capacidade das poças",
                    &mut s.puddle_capacity_mm,
                    Surfaces::POOL,
                    " mm",
                    1,
                );
                number(
                    ui,
                    "Tempo de drenagem",
                    &mut s.drain_seconds,
                    Surfaces::DRAIN,
                    " s",
                    0,
                );
            }
        });
        ui.collapsing("Resposta dos materiais", |ui| {
            let p = &mut s.profiles;
            for (label, r) in [
                ("Solo", &mut p.soil),
                ("Casca e madeira", &mut p.bark),
                ("Folhas", &mut p.leaf),
                ("Grama", &mut p.grass),
                ("Pedra", &mut p.stone),
            ] {
                ui.collapsing(label, |ui| profile(ui, r));
            }
        });
    });
}
