//! The performance window: measures the open scene and shows the prediction
//! table for known machines. Both buttons send the commands MCP clients
//! send (`benchmark`, `predict_performance`); results come back through the
//! service's latest report and prediction.
use super::*;

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    report: String,
    resolution: usize,
    fps: usize,
}

const RESOLUTIONS: [(&str, [u32; 2]); 3] = [
    ("1080p", [1920, 1080]),
    ("1440p", [2560, 1440]),
    ("4K", [3840, 2160]),
];
const FPS: [f32; 3] = [60., 30., 120.];

pub(super) fn show(
    ctx: &egui::Context,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    if !state.open {
        return;
    }
    if let Some(report) = &service.performance.report
        && (state.report.is_empty() || state.report.starts_with("artifacts/benchmarks/"))
        && state.report != *report
    {
        state.report = report.clone();
    }
    let mut open = true;
    egui::Window::new("Desempenho")
        .open(&mut open)
        .default_size([760., 520.])
        .show(ctx, |ui| {
            ui.label("Mede a cena aberta nesta máquina e prevê o desempenho em consoles, PCs, Steam Deck e outros Macs.");
            if ui
                .button("Medir cena aberta")
                .on_hover_text("Benchmark com as opções padrão: 4 poses, 960x540 e 1920x1080, 24 quadros. O editor para por alguns segundos.")
                .clicked()
            {
                commands.push(Command::Benchmark {
                    settings: Box::default(),
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Relatório");
                ui.add(egui::TextEdit::singleline(&mut state.report).desired_width(420.));
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("Resolução")
                    .selected_text(RESOLUTIONS[state.resolution].0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in RESOLUTIONS.iter().enumerate() {
                            ui.selectable_value(&mut state.resolution, i, *name);
                        }
                    });
                egui::ComboBox::from_label("Meta")
                    .selected_text(format!("{} FPS", FPS[state.fps]))
                    .show_ui(ui, |ui| {
                        for (i, fps) in FPS.iter().enumerate() {
                            ui.selectable_value(&mut state.fps, i, format!("{fps} FPS"));
                        }
                    });
                if ui
                    .add_enabled(!state.report.trim().is_empty(), egui::Button::new("Prever"))
                    .clicked()
                {
                    commands.push(Command::PredictPerformance {
                        report: state.report.trim().to_string(),
                        targets: Vec::new(),
                        resolution: Some(RESOLUTIONS[state.resolution].1),
                        target_fps: Some(FPS[state.fps]),
                        host: None,
                        output: None,
                    });
                }
            });
            let Some(prediction) = &service.performance.prediction else {
                ui.label("Nenhuma previsão ainda.");
                return;
            };
            ui.separator();
            ui.label(format!(
                "Cena {} medida em {} · {}x{} · meta {} FPS",
                prediction["scene"].as_str().unwrap_or("?"),
                prediction["host"]["name"].as_str().unwrap_or("?"),
                prediction["resolution"][0],
                prediction["resolution"][1],
                prediction["target_fps"],
            ));
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("performance prediction")
                    .striped(true)
                    .num_columns(7)
                    .show(ui, |ui| {
                        for title in ["Máquina", "GPU ms", "CPU ms", "FPS (faixa)", "Limite", "Gargalo", "Folga 16,6 ms"] {
                            ui.strong(title);
                        }
                        ui.end_row();
                        let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.);
                        for p in prediction["predictions"].as_array().into_iter().flatten() {
                            ui.label(p["name"].as_str().unwrap_or("?"));
                            ui.label(format!("{:.2}", n(&p["gpu_ms"])));
                            ui.label(format!("{:.2}", n(&p["cpu_ms"])));
                            ui.label(format!(
                                "{:.0} ({:.0}–{:.0})",
                                n(&p["fps"]),
                                n(&p["fps_range"][0]),
                                n(&p["fps_range"][1])
                            ));
                            ui.label(if p["bound"] == "gpu" { "GPU" } else { "CPU" });
                            ui.label(p["bottleneck"].as_str().unwrap_or("-"));
                            let headroom = n(&p["headroom_16_6_ms"]);
                            let color = if headroom >= 0. { egui::Color32::from_rgb(110, 190, 120) } else { egui::Color32::from_rgb(220, 110, 90) };
                            ui.colored_label(color, format!("{headroom:+.2}"));
                            ui.end_row();
                        }
                    });
                for note in prediction["notes"].as_array().into_iter().flatten() {
                    ui.small(note.as_str().unwrap_or_default());
                }
            });
        });
    if !open {
        state.open = false;
    }
}
