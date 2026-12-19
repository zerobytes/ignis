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
pub(super) fn show(
    ui: &mut Ui,
    game: &crate::engine::Engine,
    s: &mut Surfaces,
    commands: &mut Vec<Command>,
) {
    card(ui, |ui| {
        section(ui, "Superfícies e poças");
        ui.checkbox(&mut s.enabled, "Molhamento pela chuva");
        if !s.enabled {
            return;
        }
        if let Some(w) = game.surface_wetness([0.; 3]) {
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
            if let Some(h) = w.hydraulics {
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
                    "A água escoa pelo relevo. A primeira camada de 1 mm fica retida.",
                );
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
            number(
                ui,
                "Chuva anterior à cena",
                &mut s.pre_rain_s,
                Surfaces::LEAD,
                " s",
                0,
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Secar agora").clicked() {
                commands.push(Command::PrimeSurfaceWetness { seconds: 0. });
            }
            if ui.button("Aplicar chuva anterior").clicked() {
                commands.push(Command::PrimeSurfaceWetness {
                    seconds: s.pre_rain_s,
                });
            }
        });
        hint(
            ui,
            "Desative a precipitação para observar a secagem gradual.",
        );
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
