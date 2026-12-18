//! Editors for the shared world wind field, independent of how it is applied.
use crate::wind::{Field, Gust, Jet, Preset, Turbulence, Vortex};
use glam::DVec3;
pub(crate) fn preset_label(p: Preset) -> &'static str {
    match p {
        Preset::Calm => "Calmo",
        Preset::Breeze => "Brisa",
        Preset::Gale => "Ventania",
        Preset::Storm => "Tempestade",
        Preset::Whirlwind => "Redemoinho",
    }
}
pub(crate) fn number(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f64,
    speed: f64,
    range: std::ops::RangeInclusive<f64>,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(v)
                .speed(speed)
                .range(range)
                .clamp_existing_to_range(false),
        )
        .changed()
    })
    .inner
}
fn vector(ui: &mut egui::Ui, label: &str, v: &mut [f64; 3], speed: f64, limit: f64) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut changed = false;
        for x in v.iter_mut() {
            changed |= ui
                .add(
                    egui::DragValue::new(x)
                        .speed(speed)
                        .range(-limit..=limit)
                        .clamp_existing_to_range(false),
                )
                .changed();
        }
        changed
    })
    .inner
}
/// Heading on the ground plane, degrees from +X toward +Z.
pub(crate) fn heading(v: [f64; 3]) -> f64 {
    v[2].atan2(v[0]).to_degrees()
}
pub(crate) fn ground(degrees: f64) -> ([f64; 3], [f64; 3]) {
    let (s, c) = degrees.to_radians().sin_cos();
    ([c, 0., s], [-s, 0., c])
}
/// A current has a second perpendicular axis that controls its width.
/// Rebuild the orthonormal basis only after an explicit angle edit.
fn orientation(ui: &mut egui::Ui, axis: &mut [f64; 3], transverse: Option<&mut [f64; 3]>) -> bool {
    let mut yaw = heading(*axis);
    let mut pitch = axis[1].atan2(axis[0].hypot(axis[2])).to_degrees();
    let mut roll = 0.;
    let mut changed = number(ui, "Direção (°)", &mut yaw, 1., -180.0..=180.);
    changed |= number(ui, "Elevação (°)", &mut pitch, 1., -90.0..=90.);
    if let Some(width) = transverse.as_deref() {
        let side = DVec3::from(ground(heading(*axis)).1);
        let up = side.cross(DVec3::from(*axis));
        let w = DVec3::from(*width);
        roll = w.dot(up).atan2(w.dot(side)).to_degrees();
        changed |= number(ui, "Rotação da seção (°)", &mut roll, 1., -180.0..=180.);
    }
    if changed {
        let (forward, side) = ground(yaw);
        let (s, c) = pitch.to_radians().sin_cos();
        let direction = DVec3::from(forward) * c + DVec3::Y * s;
        *axis = direction.to_array();
        if let Some(width) = transverse {
            let side = DVec3::from(side);
            let (s, c) = roll.to_radians().sin_cos();
            *width = (side * c + side.cross(direction) * s).to_array();
        }
    }
    changed
}
/// Turning toward an axis can reduce the maximum attainable speed.
pub(crate) fn steer_mean(field: &mut Field, degrees: f64, speed: f64) {
    let ([x, _, z], _) = ground(degrees);
    let speed = speed.min(Field::max_horizontal_mps(degrees));
    let limit = Field::MAX_COMPONENT_MPS;
    field.mean = [
        (x * speed).clamp(-limit, limit),
        field.mean[1],
        (z * speed).clamp(-limit, limit),
    ];
}
pub(crate) fn field_controls(ui: &mut egui::Ui, f: &mut Field) -> bool {
    let mut changed = false;
    ui.collapsing("Corrente média (m/s)", |ui| {
        let mut speed = f.mean[0].hypot(f.mean[2]);
        let mut degrees = heading(f.mean);
        let magnitude = number(
            ui,
            "Horizontal (m/s)",
            &mut speed,
            0.1,
            0.0..=Field::max_horizontal_mps(degrees),
        );
        if number(ui, "Direção (°)", &mut degrees, 1., -180.0..=180.) || magnitude {
            steer_mean(f, degrees, speed);
            changed = true;
        }
        changed |= vector(ui, "XYZ", &mut f.mean, 0.1, Field::MAX_COMPONENT_MPS);
    });
    ui.collapsing(format!("Rajadas ({})", f.gusts.len()), |ui| {
        let mut remove = None;
        for (i, g) in f.gusts.iter_mut().enumerate() {
            ui.push_id(("gust", i), |ui| {
                changed |= vector(
                    ui,
                    "Amplitude",
                    &mut g.amplitude,
                    0.1,
                    Field::MAX_COMPONENT_MPS,
                );
                changed |= number(
                    ui,
                    "Período (s)",
                    &mut g.period_seconds,
                    0.1,
                    Gust::PERIOD_SECONDS,
                );
                changed |= number(
                    ui,
                    "Fase (rad)",
                    &mut g.phase_radians,
                    0.05,
                    -std::f64::consts::TAU..=std::f64::consts::TAU,
                );
                if ui.small_button("Remover rajada").clicked() {
                    remove = Some(i);
                }
                ui.separator();
            });
        }
        if let Some(i) = remove {
            f.gusts.remove(i);
            changed = true;
        }
        if f.gusts.len() < 16 && ui.button("Adicionar rajada").clicked() {
            f.gusts.push(Gust {
                amplitude: [1., 0., 0.],
                period_seconds: 6.,
                phase_radians: 0.,
            });
            changed = true;
        }
    });
    ui.collapsing("Turbulência", |ui| {
        let mut on = f.turbulence.is_some();
        if ui.checkbox(&mut on, "Ativa").changed() {
            f.turbulence = on.then_some(Turbulence {
                seed: 1,
                modes: 8,
                rms_speed: 0.5,
                min_wavelength: 4.,
                max_wavelength: 30.,
                advection: f.mean,
            });
            changed = true;
        }
        let mean = f.mean;
        if let Some(t) = &mut f.turbulence {
            ui.horizontal(|ui| {
                ui.label("Semente");
                changed |= ui.add(egui::DragValue::new(&mut t.seed)).changed();
                ui.label("Modos");
                changed |= ui
                    .add(egui::DragValue::new(&mut t.modes).range(1..=64))
                    .changed();
            });
            changed |= number(ui, "RMS (m/s)", &mut t.rms_speed, 0.05, 0.0..=100.);
            changed |= number(
                ui,
                "Onda mín. (m)",
                &mut t.min_wavelength,
                0.1,
                0.05..=t.max_wavelength,
            );
            let low = t.min_wavelength;
            changed |= number(ui, "Onda máx. (m)", &mut t.max_wavelength, 0.5, low..=1e6);
            changed |= vector(
                ui,
                "Advecção",
                &mut t.advection,
                0.1,
                Field::MAX_COMPONENT_MPS,
            );
            if ui.small_button("Advecção = corrente média").clicked() {
                t.advection = mean;
                changed = true;
            }
        }
    });
    ui.collapsing(format!("Correntes ({})", f.jets.len()), |ui| {
        let mut remove = None;
        for (i, j) in f.jets.iter_mut().enumerate() {
            ui.push_id(("jet", i), |ui| {
                changed |= vector(ui, "Origem", &mut j.origin, 0.1, 1e6);
                changed |= orientation(ui, &mut j.direction, Some(&mut j.transverse));
                changed |= number(ui, "Velocidade (m/s)", &mut j.speed, 0.1, -200.0..=200.);
                changed |= number(ui, "Largura (m)", &mut j.width, 0.1, 0.05..=1e6);
                if ui.small_button("Remover corrente").clicked() {
                    remove = Some(i);
                }
                ui.separator();
            });
        }
        if let Some(i) = remove {
            f.jets.remove(i);
            changed = true;
        }
        if f.jets.len() < 16 && ui.button("Adicionar corrente").clicked() {
            let (direction, transverse) = ground(0.);
            f.jets.push(Jet {
                origin: [0.; 3],
                direction,
                transverse,
                speed: 4.,
                width: 3.,
            });
            changed = true;
        }
    });
    ui.collapsing(format!("Vórtices ({})", f.vortices.len()), |ui| {
        let mut remove = None;
        for (i, v) in f.vortices.iter_mut().enumerate() {
            ui.push_id(("vortex", i), |ui| {
                changed |= vector(ui, "Centro", &mut v.center, 0.1, 1e6);
                changed |= orientation(ui, &mut v.axis, None);
                changed |= vector(
                    ui,
                    "Deslocamento (m/s)",
                    &mut v.velocity,
                    0.1,
                    Field::MAX_COMPONENT_MPS,
                );
                changed |= number(ui, "Raio (m)", &mut v.radius, 0.1, 0.05..=1e6);
                changed |= number(ui, "Meia altura (m)", &mut v.half_height, 0.1, 0.05..=1e6);
                changed |= number(
                    ui,
                    "Giro máx. (m/s)",
                    &mut v.peak_swirl_speed,
                    0.1,
                    -200.0..=200.,
                );
                changed |= number(
                    ui,
                    "Ascensão (m/s)",
                    &mut v.updraft_speed,
                    0.1,
                    -200.0..=200.,
                );
                changed |= number(ui, "Início (s)", &mut v.start_seconds, 0.1, 0.0..=1e9);
                let mut persistent = v.duration_seconds.is_none();
                if ui.checkbox(&mut persistent, "Persistente").changed() {
                    v.duration_seconds = (!persistent).then_some(10.);
                    changed = true;
                }
                if let Some(d) = &mut v.duration_seconds {
                    changed |= number(ui, "Duração (s)", d, 0.1, 0.1..=1e9);
                } else {
                    changed |= number(ui, "Entrada (s)", &mut v.fade_seconds, 0.05, 0.01..=1e6);
                }
                if ui.small_button("Remover vórtice").clicked() {
                    remove = Some(i);
                }
                ui.separator();
            });
        }
        if let Some(i) = remove {
            f.vortices.remove(i);
            changed = true;
        }
        if f.vortices.len() < 32 && ui.button("Adicionar vórtice").clicked() {
            f.vortices.push(Vortex {
                center: [0.; 3],
                axis: [0., 1., 0.],
                velocity: [0.; 3],
                radius: 5.,
                half_height: 8.,
                peak_swirl_speed: 6.,
                updraft_speed: 1.,
                start_seconds: 0.,
                duration_seconds: None,
                fade_seconds: 1.,
            });
            changed = true;
        }
    });
    changed
}
