//! Camera blocking, shot monitor and timeline. Authoring leaves via Director commands.
use super::*;
use crate::director::{Curve, Key, Operation as Op, Rig, Sequence, Track, put};
use egui::{Align2, FontId, Stroke};

pub(super) struct State {
    path: String,
    last_saved: Option<String>,
    output: String,
    width: u32,
    height: u32,
    selected: String,
    last_cut: Option<String>,
    curve: Curve,
}
impl Default for State {
    fn default() -> Self {
        Self {
            path: "film.ignis-director".into(),
            last_saved: None,
            output: "film.mp4".into(),
            width: 1280,
            height: 720,
            selected: String::new(),
            last_cut: None,
            curve: Curve::Smooth,
        }
    }
}
pub(super) fn send(s: &Service, out: &mut Vec<Command>, operation: Op) {
    out.push(Command::Director {
        operation: Box::new(operation),
        expected_director_revision: Some(s.director.revision),
    });
}
pub(super) fn shortcuts(ctx: &egui::Context, s: &Service, state: &State, out: &mut Vec<Command>) {
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
        send(
            s,
            out,
            Op::Save {
                path: state.path.clone(),
            },
        );
    }
    if ctx.input_mut(|i| {
        i.consume_key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Z,
        )
    }) {
        send(s, out, Op::Redo);
    } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
        send(s, out, Op::Undo);
    }
}
#[allow(clippy::too_many_arguments)]
fn channel<T: Copy>(
    ui: &mut egui::Ui,
    name: &str,
    track: &mut Track<T>,
    frame: u32,
    curve: Curve,
    mut value: T,
    required: bool,
    draw: impl FnOnce(&mut egui::Ui, &mut T) -> bool,
) -> bool {
    let mut changed = false;
    ui.push_id(name, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_width(245.);
            let index = track.binary_search_by_key(&frame, |k| k.frame);
            ui.label(name);
            if ui
                .small_button(if index.is_ok() {
                    "Atualizar"
                } else {
                    "+ Chave"
                })
                .on_hover_text("Gravar chave com a interpolação escolhida")
                .clicked()
            {
                put(
                    track,
                    Key {
                        frame,
                        value,
                        curve,
                    },
                );
                changed = true;
            }
            if let Ok(i) = index {
                ui.small(format!("{:?}", track[i].curve));
                if (!required || track.len() > 1)
                    && ui
                        .small_button("−")
                        .on_hover_text("Remover chave")
                        .clicked()
                {
                    track.remove(i);
                    changed = true;
                }
            }
        });
        if draw(ui, &mut value) {
            put(
                track,
                Key {
                    frame,
                    value,
                    curve,
                },
            );
            changed = true;
        }
    });
    changed
}

fn xyz(ui: &mut egui::Ui, v: &mut [f32; 3]) -> bool {
    ui.horizontal(|ui| {
        let mut changed = false;
        for (n, x) in ["X", "Y", "Z"].iter().zip(v) {
            changed |= ui
                .add(egui::DragValue::new(x).speed(0.025).prefix(format!("{n} ")))
                .changed();
        }
        changed
    })
    .inner
}

fn inspector(ui: &mut egui::Ui, s: &Service, st: &mut State, out: &mut Vec<Command>, frame: u32) {
    let d = &s.director;
    ui.horizontal(|ui| {
        ui.strong("IGNIS DIRECTOR");
        if ui.button("Fechar").clicked() {
            send(s, out, Op::Open { open: false });
        }
    });
    ui.add_space(6.);
    if d.saved != st.last_saved {
        if let Some(path) = &d.saved {
            st.path = path.clone();
        }
        st.last_saved = d.saved.clone();
    }
    if !s.film_available() {
        ui.label("Pause a cena offline e saia da vista orbital para filmar.");
    }
    if s.director.stage.is_some() && ui.button("Voltar à vista da cena").clicked() {
        send(s, out, Op::Stage { camera: None });
    }
    ui.text_edit_singleline(&mut st.path);
    ui.horizontal(|ui| {
        if ui.button("Nova").clicked() {
            send(s, out, Op::New);
        }
        if ui.button("Abrir").clicked() {
            send(
                s,
                out,
                Op::Load {
                    path: st.path.clone(),
                },
            );
        }
        if ui
            .add_enabled(d.sequence.is_some(), egui::Button::new("Salvar"))
            .clicked()
        {
            send(
                s,
                out,
                Op::Save {
                    path: st.path.clone(),
                },
            );
        }
    });
    let Ok(seq) = d.sequence() else {
        ui.label("Crie uma sequência com a câmera da vista ou abra um arquivo .ignis-director.");
        return;
    };
    if let Some(path) = &d.saved {
        ui.small(format!("Salva em {path}"));
    } else {
        ui.colored_label(EMBER, "Sequência não salva · ⌘S");
    }
    ui.separator();
    let mut next = seq.clone();
    let mut changed = ui.text_edit_singleline(&mut next.name).changed();
    ui.horizontal(|ui| {
        changed |= ui
            .add(
                egui::DragValue::new(&mut next.frames)
                    .range(1..=21600)
                    .suffix(" quadros"),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut next.fps)
                    .range(1..=120)
                    .suffix(" fps"),
            )
            .changed();
    });
    changed |= ui
        .checkbox(&mut next.animate_wind, "Animar vento na filmagem")
        .on_hover_text("Usa o tempo da sequência para o vento visual. A física continua pausada.")
        .changed();
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Câmeras");
        if ui.small_button("+ Da vista").clicked() {
            let id = (1..)
                .map(|i| format!("CAM {i:02}"))
                .find(|id| !seq.cameras.iter().any(|c| c.id == *id))
                .unwrap();
            st.selected = id.clone();
            send(
                s,
                out,
                Op::PutCamera {
                    camera: Rig::new(id, &s.film_camera()),
                },
            );
        }
    });
    if !seq.cameras.iter().any(|c| c.id == st.selected) {
        st.selected = seq.active(frame).id.clone();
    }
    ui.horizontal_wrapped(|ui| {
        for c in &seq.cameras {
            ui.selectable_value(&mut st.selected, c.id.clone(), &c.id);
        }
    });
    let Some(rig) = next.cameras.iter_mut().find(|r| r.id == st.selected) else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        if ui.button("Cortar aqui").clicked() {
            send(
                s,
                out,
                Op::Cut {
                    frame,
                    camera: rig.id.clone(),
                },
            );
        }
        if frame > 0
            && seq.cuts.iter().any(|c| c.frame == frame)
            && ui.button("Tirar corte").clicked()
        {
            next.cuts.retain(|c| c.frame != frame);
            changed = true;
        }
        if !seq.cuts.iter().any(|c| c.camera == rig.id) && ui.button("Excluir câmera").clicked() {
            let mut candidate = seq.clone();
            candidate.cameras.retain(|c| c.id != rig.id);
            send(
                s,
                out,
                Op::Replace {
                    sequence: Box::new(candidate),
                },
            );
        }
    });
    ui.horizontal(|ui| {
        ui.label("Curva");
        egui::ComboBox::from_id_salt("curve")
            .selected_text(format!("{:?}", st.curve))
            .show_ui(ui, |ui| {
                for c in [Curve::Hold, Curve::Linear, Curve::Smooth, Curve::Cubic] {
                    ui.selectable_value(&mut st.curve, c, format!("{c:?}"));
                }
            });
    });
    if ui
        .add_enabled(
            !s.film_preview(),
            egui::Button::new("Gravar posição, alvo e lente da vista"),
        )
        .clicked()
    {
        rig.record(frame, &s.film_camera(), st.curve);
        changed = true;
    }
    let cam = rig.at(frame);
    changed |= channel(
        ui,
        "Posição",
        &mut rig.position,
        frame,
        st.curve,
        cam.position,
        true,
        xyz,
    );
    changed |= channel(
        ui,
        "Alvo",
        &mut rig.target,
        frame,
        st.curve,
        cam.target,
        true,
        xyz,
    );
    changed |= channel(
        ui,
        "Campo de visão",
        &mut rig.fov_degrees,
        frame,
        st.curve,
        cam.fov_degrees,
        true,
        |ui, v| {
            ui.add(egui::Slider::new(v, 10.0..=120.0).suffix("°"))
                .changed()
        },
    );
    ui.separator();
    ui.collapsing("Iluminação da sequência", |ui| {
        let l = &mut next.light;
        let light = l.at(frame, &s.engine.surface_light());
        changed |= channel(
            ui,
            "Direção",
            &mut l.direction,
            frame,
            st.curve,
            light.direction,
            false,
            xyz,
        );
        changed |= channel(
            ui,
            "Cor linear",
            &mut l.direct_color,
            frame,
            st.curve,
            light.direct_color,
            false,
            |ui, v| ui.color_edit_button_rgb(v).changed(),
        );
        changed |= channel(
            ui,
            "Intensidade",
            &mut l.direct_intensity,
            frame,
            st.curve,
            light.direct_intensity,
            false,
            |ui, v| ui.add(egui::Slider::new(v, 0.0..=4.)).changed(),
        );
        changed |= channel(
            ui,
            "Ambiente",
            &mut l.ambient,
            frame,
            st.curve,
            light.ambient,
            false,
            |ui, v| ui.add(egui::Slider::new(v, 0.0..=1.)).changed(),
        );
    });
    if changed {
        send(
            s,
            out,
            Op::Replace {
                sequence: Box::new(next),
            },
        );
    }
    ui.separator();
    ui.strong("Render offline");
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut st.width).range(64..=2048));
        ui.label("×");
        ui.add(egui::DragValue::new(&mut st.height).range(64..=2048));
    });
    ui.text_edit_singleline(&mut st.output);
    ui.small(
        "Novo .mp4 ou pasta sem extensão para PNGs. A exportação ocupa o editor até terminar.",
    );
    if ui
        .button(format!(
            "Exportar · {:.2} s",
            seq.frames as f64 / seq.fps as f64
        ))
        .clicked()
    {
        send(
            s,
            out,
            Op::Export {
                path: st.output.clone(),
                width: st.width,
                height: st.height,
                start: None,
                end: None,
            },
        );
    }
}

fn timeline(
    ui: &mut egui::Ui,
    s: &Service,
    seq: &Sequence,
    st: &State,
    out: &mut Vec<Command>,
    frame: u32,
) {
    let playing = s.director.play.is_some();
    let preview = s.film_preview();
    let active = seq.active(frame);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(if playing { "Pausa" } else { "▶ Loop" })
            .clicked()
        {
            send(s, out, Op::Play { playing: !playing });
        }
        for (label, n) in [
            ("Início", 0),
            ("−1", frame.saturating_sub(1)),
            ("+1", (frame + 1).min(seq.frames - 1)),
            ("Fim", seq.frames - 1),
        ] {
            if ui.button(label).clicked() {
                send(s, out, Op::Seek { frame: n, preview });
            }
        }
        let mut n = frame;
        if ui
            .add(egui::DragValue::new(&mut n).range(0..=seq.frames - 1))
            .changed()
        {
            send(s, out, Op::Seek { frame: n, preview });
        }
        ui.monospace(format!(
            "/ {}   {:02}:{:02}:{:02}",
            seq.frames - 1,
            frame / seq.fps / 60,
            frame / seq.fps % 60,
            frame % seq.fps
        ));
        if ui.selectable_label(preview, "Monitor").clicked() && !preview {
            send(
                s,
                out,
                Op::Seek {
                    frame,
                    preview: !preview,
                },
            );
        }
        if ui.selectable_label(!preview, "Trajetórias").clicked() && preview {
            send(
                s,
                out,
                Op::Seek {
                    frame,
                    preview: !preview,
                },
            );
        }
        ui.colored_label(EMBER, format!("No ar · {}", active.id));
        if ui
            .add_enabled(!s.director.undo.is_empty(), egui::Button::new("Desfazer"))
            .clicked()
        {
            send(s, out, Op::Undo);
        }
        if ui
            .add_enabled(!s.director.redo.is_empty(), egui::Button::new("Refazer"))
            .clicked()
        {
            send(s, out, Op::Redo);
        }
    });
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 112.),
        egui::Sense::click_and_drag(),
    );
    let p = ui.painter_at(rect);
    let left = rect.left() + 104.;
    let width = (rect.right() - left).max(1.);
    let x = |f: u32| left + width * f as f32 / seq.frames as f32;
    let y = |lane: u32| rect.top() + lane as f32 * 21.;
    let selected = seq
        .cameras
        .iter()
        .find(|c| c.id == st.selected)
        .unwrap_or(active);
    for (lane, label) in ["Cortes", "Posição", "Alvo", "Lente", "Luz"]
        .into_iter()
        .enumerate()
    {
        let top = y(lane as u32);
        p.text(
            Pos2::new(rect.left() + 5., top + 10.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.),
            design_ui::MUTED,
        );
        p.rect_filled(
            Rect::from_min_max(Pos2::new(left, top), Pos2::new(rect.right(), top + 19.)),
            2.,
            PANEL,
        );
    }
    let stride =
        seq.fps * ((seq.frames as f32 * 58. / width / seq.fps as f32).ceil() as u32).max(1);
    for f in (0..seq.frames).step_by(stride as usize) {
        p.vline(x(f), y(1)..=y(5), Stroke::new(1.0_f32, LINE));
        p.text(
            Pos2::new(x(f) + 3., y(4) + 9.),
            Align2::LEFT_CENTER,
            format!("{}s", f / seq.fps),
            FontId::monospace(10.),
            design_ui::MUTED,
        );
    }
    for (i, cut) in seq.cuts.iter().enumerate() {
        let end = seq.cuts.get(i + 1).map_or(seq.frames, |c| c.frame);
        let area = Rect::from_min_max(Pos2::new(x(cut.frame), y(0)), Pos2::new(x(end), y(0) + 19.));
        p.rect_filled(
            area,
            2.,
            if (cut.frame..end).contains(&frame) {
                Color32::from_rgb(132, 75, 43)
            } else {
                Color32::from_rgb(49, 74, 89)
            },
        );
        p.vline(area.left(), area.y_range(), Stroke::new(1.0_f32, BG));
        p.with_clip_rect(area).text(
            area.center(),
            Align2::CENTER_CENTER,
            &cut.camera,
            FontId::monospace(12.),
            Color32::WHITE,
        );
    }
    let mark = |f, lane| {
        let center = Pos2::new(x(f), y(lane) + 9.);
        p.add(egui::Shape::convex_polygon(
            vec![
                center + Vec2::new(0., -5.),
                center + Vec2::new(5., 0.),
                center + Vec2::new(0., 5.),
                center + Vec2::new(-5., 0.),
            ],
            EMBER,
            Stroke::NONE,
        ));
    };
    for k in &selected.position {
        mark(k.frame, 1);
    }
    for k in &selected.target {
        mark(k.frame, 2);
    }
    for k in &selected.fov_degrees {
        mark(k.frame, 3);
    }
    for k in seq.light.direction.iter().chain(&seq.light.direct_color) {
        mark(k.frame, 4);
    }
    for k in seq.light.direct_intensity.iter().chain(&seq.light.ambient) {
        mark(k.frame, 4);
    }
    p.vline(
        x(frame),
        rect.y_range(),
        Stroke::new(1.5_f32, Color32::WHITE),
    );
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
        && pos.x >= left
    {
        let frame = (((pos.x - left) / width * seq.frames as f32) as u32).min(seq.frames - 1);
        send(s, out, Op::Seek { frame, preview });
    }
}

pub(super) fn studio(
    ctx: &egui::Context,
    s: &Service,
    st: &mut State,
    out: &mut Vec<Command>,
    texture: egui::TextureId,
    viewport: &mut Option<Rect>,
    frame: u32,
) {
    if let Ok(seq) = s.director.sequence() {
        let active = &seq.active(frame).id;
        if s.film_preview() && st.last_cut.as_ref() != Some(active) {
            st.selected = active.clone();
        }
        st.last_cut = s.film_preview().then(|| active.clone());
        egui::TopBottomPanel::bottom("director_timeline")
            .exact_height(158.)
            .show(ctx, |ui| timeline(ui, s, seq, st, out, frame));
    }
    egui::SidePanel::right("director_controls")
        .default_width(312.)
        .min_width(275.)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| inspector(ui, s, st, out, frame));
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let bounds = ui.max_rect();
            if !bounds.is_positive() {
                return;
            }
            let preview = s.film_preview();
            let rect = if preview {
                let scale =
                    (bounds.width() / st.width as f32).min(bounds.height() / st.height as f32);
                Rect::from_center_size(
                    bounds.center(),
                    Vec2::new(st.width as f32, st.height as f32) * scale,
                )
            } else {
                bounds
            };
            *viewport = Some(rect);
            ui.painter().image(
                texture,
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
            if preview {
                return;
            }
            let camera = &s.film_camera();
            let response = ui.interact(
                rect,
                egui::Id::new("director_stage"),
                egui::Sense::click_and_drag(),
            );
            let scroll = if response.hovered() {
                ui.input(|i| i.smooth_scroll_delta.y)
            } else {
                0.
            };
            if response.dragged() || scroll != 0. {
                let pan = response.dragged_by(egui::PointerButton::Middle)
                    || ui.input(|i| i.modifiers.shift);
                let delta = if response.dragged() {
                    ui.input(|i| i.pointer.delta())
                } else {
                    Vec2::ZERO
                };
                send(
                    s,
                    out,
                    Op::Stage {
                        camera: Some(navigate_camera(camera, delta, scroll, pan)),
                    },
                );
            }
            let painter = ui.painter_at(rect);
            painter.text(
                rect.left_top() + Vec2::splat(14.),
                Align2::LEFT_TOP,
                "Arraste para orbitar   ·   Shift para mover   ·   Arraste uma chave para reposicionar",
                FontId::proportional(13.),
                Color32::WHITE,
            );
            let Ok(seq) = s.director.sequence() else {
                return;
            };
            let Ok(projection) = crate::mesh_screen::Projection::with_clip(
                camera,
                rect.width() as u32,
                rect.height() as u32,
                s.engine.surface_clip(),
            ) else {
                return;
            };
            let project = |p: [f32; 3]| {
                projection
                    .project(p.into())
                    .map(|v| rect.min + Vec2::new(v.x, v.y))
            };
            for rig in &seq.cameras {
                let color = if rig.id == st.selected {
                    EMBER
                } else {
                    Color32::LIGHT_BLUE
                };
                for pair in rig.position.windows(2) {
                    if pair[0].curve == Curve::Hold {
                        continue;
                    }
                    let steps = (pair[1].frame - pair[0].frame).min(24);
                    let mut last = project(pair[0].value);
                    for i in 1..=steps {
                        let f = pair[0].frame + (pair[1].frame - pair[0].frame) * i / steps;
                        let next = project(crate::director::sample(&rig.position, f));
                        if let (Some(a), Some(b)) = (last, next) {
                            painter.line_segment([a, b], Stroke::new(2.0_f32, color));
                        }
                        last = next;
                    }
                }
                for (i,k) in rig.position.iter().enumerate() {
                    let Some(p) = project(k.value) else {continue};
                    if !rect.contains(p) {continue;}
                    painter.circle_filled(p, 4., color);
                    let handle = ui.interact(
                        Rect::from_center_size(p,Vec2::splat(16.)).intersect(rect),
                        egui::Id::new(("director_key",s.director.revision,&rig.id,k.frame)),
                        egui::Sense::click_and_drag(),
                    ).on_hover_cursor(egui::CursorIcon::Grab);
                    if handle.clicked(){
                        st.selected=rig.id.clone();
                        send(s,out,Op::Seek{frame:k.frame,preview:false});
                    }
                    if (handle.dragged()||handle.drag_stopped())
                        && let Some(point)=handle.interact_pointer_pos(){
                        let delta=point-p;
                        painter.line_segment([p,point],Stroke::new(1.5_f32,EMBER));
                        painter.circle_filled(point,6.,EMBER);
                        if handle.drag_stopped() {
                            // Unproject on the plane through the key normal to the editor view.
                            use glam::Vec3;
                            let eye=Vec3::from(camera.position);
                            let forward=(Vec3::from(camera.target)-eye).normalize();
                            let right=forward.cross(Vec3::Y).normalize();
                            let up=right.cross(forward);
                            let origin=Vec3::from(k.value);
                            let depth=(origin-eye).dot(forward);
                            let scale=2.*depth*(camera.fov_degrees.to_radians()*0.5).tan()/rect.height();
                            let mut updated=rig.clone();
                            updated.position[i].value=(origin+scale*(right*delta.x-up*delta.y)).to_array();
                            st.selected=rig.id.clone();
                            send(s,out,Op::PutCamera{camera:updated});
                        }
                    }
                }
                let pose = rig.at(frame);
                if let Some(p) = project(pose.position) {
                    painter.circle_stroke(p, 7., Stroke::new(2.0_f32, color));
                    painter.text(
                        p + Vec2::splat(8.),
                        Align2::LEFT_TOP,
                        &rig.id,
                        FontId::monospace(14.),
                        color,
                    );
                    if let Some(t) = project(pose.target) {
                        painter.line_segment([p, t], Stroke::new(1.0_f32, color));
                    }
                }
            }
        });
}
