//! Always read current gameplay values. Outside a gesture the panel retains
//! only interface preferences, never a second editable copy of the scene.
mod climate;
mod lighting;
mod mist;
mod online;
mod scene;
mod wet;
mod wind;
use crate::{engine::Command, service::Service};
use egui::{Button, Color32, Context, FontId, Frame, RichText, Stroke, Ui, vec2};

const BG: Color32 = Color32::from_rgb(23, 25, 29);
const SURFACE: Color32 = Color32::from_rgb(34, 37, 43);
const LINE: Color32 = Color32::from_rgb(58, 63, 72);
const MUTED: Color32 = Color32::from_rgb(165, 174, 188);
const AMBER: Color32 = Color32::from_rgb(255, 173, 109);
const BLUE: Color32 = Color32::from_rgb(140, 210, 245);
const GREEN: Color32 = Color32::from_rgb(131, 219, 174);

pub(super) fn configure(ctx: &Context) {
    let mut style = egui::Style {
        visuals: egui::Visuals::dark(),
        animation_time: 0.,
        ..Default::default()
    };
    style.visuals.panel_fill = BG;
    style.visuals.extreme_bg_color = BG;
    style.visuals.override_text_color = Some(Color32::from_rgb(235, 238, 244));
    style.visuals.selection.bg_fill = Color32::from_rgb(157, 94, 53);
    style.visuals.selection.stroke = Stroke::new(1.5_f32, AMBER);
    style.visuals.slider_trailing_fill = true;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(48, 53, 62);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(61, 67, 79);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, Color32::from_gray(219));
    style.spacing.item_spacing = vec2(8., 7.);
    style.spacing.button_padding = vec2(9., 5.);
    style.spacing.interact_size.y = 26.;
    style.drag_value_text_style = egui::TextStyle::Monospace;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.5));
    ctx.set_style(style);
}

#[derive(Default, PartialEq, Copy, Clone)]
enum Tab {
    #[default]
    Climate,
    Mist,
    Wind,
    Scene,
    Online,
}

#[derive(Default)]
pub(super) struct Panel {
    tab: Tab,
    online: online::Online,
    error: Option<String>,
    fade: f64,
    heading: f64,
    mist_zone: usize,
}

fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(SURFACE)
        .corner_radius(10)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui);
        });
}

fn hint(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(12.).color(MUTED));
}

fn section(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).strong().size(15.));
}

fn row(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &str,
    decimals: usize,
) -> bool {
    row_with_scale(ui, label, v, range.clone(), range, unit, decimals)
}

fn row_with_scale(
    ui: &mut Ui,
    label: &str,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    scale: std::ops::RangeInclusive<f64>,
    unit: &str,
    decimals: usize,
) -> bool {
    ui.push_id(label, |ui| {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= ui
                    .add(
                        egui::DragValue::new(v)
                            .suffix(unit)
                            .range(range.clone())
                            .clamp_existing_to_range(false)
                            .speed(10f64.powi(-(decimals as i32)))
                            .fixed_decimals(decimals),
                    )
                    .changed();
            });
        });
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().interact_size.y = 16.;
        ui.spacing_mut().item_spacing.y = 2.;
        changed |= ui
            .add(
                egui::Slider::new(v, scale)
                    .show_value(false)
                    .clamping(egui::SliderClamping::Edits)
                    .fixed_decimals(decimals),
            )
            .changed();
        changed
    })
    .inner
}

impl Panel {
    pub(super) fn show(&mut self, ctx: &Context, service: &mut Service) {
        let game = &service.engine;
        let mut commands = Vec::new();
        egui::TopBottomPanel::top("live-header")
            .frame(Frame::new().fill(BG).inner_margin(15))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let live = game.playing;
                    let color = if live { GREEN } else { AMBER };
                    let (rect, _) = ui.allocate_exact_size(vec2(9., 9.), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4., color);
                    ui.label(
                        RichText::new(if live { "AO VIVO" } else { "PAUSADO" })
                            .size(11.)
                            .strong()
                            .color(color),
                    );
                    if let Some(fps) = service.viewport_performance.sample.fps {
                        ui.label(
                            RichText::new(format!("{fps:.1} FPS"))
                                .monospace()
                                .color(if fps < 25. { AMBER } else { MUTED }),
                        );
                    }
                    let t = game.simulation.tick / 60;
                    ui.label(
                        RichText::new(format!("{:02}:{:02}", t / 60, t % 60))
                            .monospace()
                            .color(MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !service.room_active()
                            && ui.button(if live { "Pausar" } else { "Retomar" }).clicked()
                        {
                            commands.push(if live { Command::Pause } else { Command::Play });
                        }
                    });
                });
                ui.label(RichText::new(&game.scene.name).size(21.).strong());
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.spacing_mut().button_padding.x = 4.;
                    let width = (ui.available_width() - 20.) / 5.;
                    for (tab, title) in [
                        (Tab::Climate, "Clima"),
                        (Tab::Mist, "Neblina"),
                        (Tab::Wind, "Vento"),
                        (Tab::Scene, "Cena"),
                        (Tab::Online, "Online"),
                    ] {
                        let selected = self.tab == tab;
                        let button =
                            Button::new(RichText::new(title).strong().color(if selected {
                                BG
                            } else {
                                Color32::WHITE
                            }))
                            .fill(if selected { AMBER } else { SURFACE })
                            .corner_radius(7);
                        if ui.add_sized([width, 31.], button).clicked() {
                            self.tab = tab;
                            self.error = None;
                        }
                    }
                });
            });
        egui::TopBottomPanel::bottom("live-footer")
            .frame(Frame::new().fill(BG).inner_margin(12))
            .show(ctx, |ui| {
                if let Some(error) = &self.error {
                    ui.colored_label(AMBER, error);
                }
                hint(ui, "Ajustes da sessão    ·    F6 abre e fecha o painel");
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(ctx, |ui| {
                if self.tab == Tab::Online {
                    egui::ScrollArea::vertical()
                        .show(ui, |ui| self.online.show(ui, service, &mut commands));
                    return;
                }
                if service.network_active() || service.room_active() {
                    ui.label("Controles disponíveis em uma sessão local.");
                    commands.clear();
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("controls", self.tab as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.tab {
                            Tab::Online => unreachable!(),
                            Tab::Climate => climate::show(self, ui, game, &mut commands),
                            Tab::Mist => mist::show(self, ui, game, &mut commands),
                            Tab::Wind => self.wind(ui, game, &mut commands),
                            Tab::Scene => scene::show(ui, game, &mut commands),
                        }
                        ui.add_space(8.);
                    });
            });
        for cmd in commands {
            self.error = service.execute(cmd.into()).err().map(|e| e.message);
            if self.error.is_some() {
                break;
            }
        }
    }
}
