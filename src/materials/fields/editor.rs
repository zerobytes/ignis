use super::{Graph, Node::*, Pattern, Signal::*};
use egui::{ComboBox, DragValue, Ui};
use std::sync::Arc;
fn output(ui: &mut Ui, label: &str, dst: &mut Option<u8>, n: u8) {
    ComboBox::from_label(label)
        .selected_text(dst.map_or("Padrão".into(), |i| format!("Nó {i}")))
        .show_ui(ui, |ui| {
            ui.selectable_value(dst, None, "Padrão");
            for i in 0..n {
                ui.selectable_value(dst, Some(i), format!("Nó {i}"));
            }
        });
}
pub(crate) fn editor(ui: &mut Ui, fields: &mut Option<Arc<Graph>>) {
    ui.collapsing("Campos de superfície e volume", |ui| {
        let mut enabled = fields.is_some();
        if ui.checkbox(&mut enabled, "Usar grafo").changed() {
            *fields = enabled.then(Default::default);
        }
        let Some(graph) = fields else {
            return;
        };
        let g = Arc::make_mut(graph);
        ui.checkbox(
            &mut g.source_domain,
            "Coordenadas 3D da fonte (sem realinhar)",
        );
        if g.nodes.is_empty() && ui.button("Criar grafo de depósitos em fendas").clicked() {
            *g = Graph {
                volume: g.volume,
                source_domain: g.source_domain,
                ..Graph::deposits()
            };
        }
        ui.small(
            "As setas apontam para nós anteriores. Aplique o material para ver a saída na malha.",
        );
        let n = g.nodes.len() as u8;
        for (i, node) in g.nodes.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let name = format!("{node:?}");
                        ui.strong(format!("{i}  {}", name.split_whitespace().next().unwrap()));
                        if ui
                            .selectable_label(g.preview == Some(i as u8), "Ver")
                            .clicked()
                        {
                            g.preview = if g.preview == Some(i as u8) {
                                None
                            } else {
                                Some(i as u8)
                            };
                        }
                    });
                    let prior = |ui: &mut Ui, a: &mut u8| {
                        ui.add(
                            DragValue::new(a)
                                .prefix("← ")
                                .range(0..=i.saturating_sub(1) as u8),
                        );
                    };
                    ui.horizontal_wrapped(|ui| match node {
                        Source { signal } => {
                            ComboBox::from_id_salt("signal")
                                .selected_text(format!("{signal:?}"))
                                .show_ui(ui, |ui| {
                                    for v in [
                                        Concavity,
                                        Convexity,
                                        Curvature,
                                        Thickness,
                                        ThicknessHit,
                                        Shelter,
                                        Dirt,
                                        Wear,
                                        Distortion,
                                        AreaRatio,
                                        ProjectionLoss,
                                        NormalX,
                                        NormalY,
                                        NormalZ,
                                        TangentX,
                                        TangentY,
                                        TangentZ,
                                        RelativeX,
                                        RelativeY,
                                        RelativeZ,
                                        Axis,
                                    ] {
                                        ui.selectable_value(signal, v, format!("{v:?}"));
                                    }
                                });
                        }
                        Input {
                            channel,
                            default_milli,
                        } => {
                            ui.add(DragValue::new(channel).prefix("Canal "));
                            ui.add(DragValue::new(default_milli).suffix(" ‰"));
                        }
                        Noise { scale_mm, seed } => {
                            ui.add(DragValue::new(scale_mm).range(1..=65535).suffix(" mm"));
                            ui.add(DragValue::new(seed).prefix("Seed "));
                        }
                        Add { a, b }
                        | Subtract { a, b }
                        | Multiply { a, b }
                        | Min { a, b }
                        | Max { a, b } => {
                            prior(ui, a);
                            prior(ui, b);
                        }
                        Power { a, percent } => {
                            prior(ui, a);
                            ui.add(DragValue::new(percent).range(1..=1000).suffix("%"));
                        }
                        Ramp {
                            a,
                            low_milli,
                            high_milli,
                        } => {
                            prior(ui, a);
                            ui.add(
                                DragValue::new(low_milli)
                                    .range(i16::MIN..=*high_milli - 1)
                                    .suffix(" ‰"),
                            );
                            ui.add(
                                DragValue::new(high_milli)
                                    .range(*low_milli + 1..=i16::MAX)
                                    .suffix(" ‰"),
                            );
                        }
                        Curve { a, points } => {
                            prior(ui, a);
                            for x in points {
                                ui.add(DragValue::new(x).range(0..=100));
                            }
                        }
                        Diffuse { a, passes } | Dilate { a, passes } | Erode { a, passes } => {
                            prior(ui, a);
                            ui.add(DragValue::new(passes).range(1..=64).suffix(" passos"));
                        }
                        Distance {
                            a,
                            threshold,
                            radius_mm,
                        } => {
                            prior(ui, a);
                            ui.add(DragValue::new(threshold).range(0..=100).suffix("%"));
                            ui.add(DragValue::new(radius_mm).range(1..=65535).suffix(" mm"));
                        }
                        Spread { a, radius_mm } => {
                            prior(ui, a);
                            ui.add(DragValue::new(radius_mm).range(1..=65535).suffix(" mm"));
                        }
                        Normalize { a } | Gradient { a } | Invert { a } => prior(ui, a),
                    });
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            if n < 32 {
                ui.menu_button("+ Nó", |ui| {
                    let a = n.saturating_sub(1);
                    let b = a.saturating_sub(1);
                    for node in [
                        Source { signal: Concavity },
                        Noise {
                            scale_mm: 500,
                            seed: 5,
                        },
                        Input {
                            channel: 0,
                            default_milli: 1000,
                        },
                        Add { a, b },
                        Subtract { a, b },
                        Multiply { a, b },
                        Min { a, b },
                        Max { a, b },
                        Normalize { a },
                        Gradient { a },
                        Invert { a },
                        Power { a, percent: 200 },
                        Ramp {
                            a,
                            low_milli: 100,
                            high_milli: 500,
                        },
                        Curve {
                            a,
                            points: [0, 25, 50, 75, 100],
                        },
                        Diffuse { a, passes: 4 },
                        Dilate { a, passes: 1 },
                        Erode { a, passes: 1 },
                        Distance {
                            a,
                            threshold: 50,
                            radius_mm: 500,
                        },
                        Spread { a, radius_mm: 500 },
                    ] {
                        if n == 0 && !matches!(node, Source { .. } | Noise { .. } | Input { .. }) {
                            break;
                        }
                        if ui
                            .button(format!("{node:?}").split_whitespace().next().unwrap())
                            .clicked()
                        {
                            g.nodes.push(node);
                            ui.close();
                            break;
                        }
                    }
                });
            }
            if n > 0 && ui.button("Remover último").clicked() {
                g.nodes.pop();
            }
        });
        let n = g.nodes.len() as u8;
        for (label, dst) in [
            ("Inspecionar", &mut g.preview),
            ("Sujeira", &mut g.dirt),
            ("Desgaste", &mut g.wear),
            ("Projeção", &mut g.stretch),
        ] {
            if dst.is_some_and(|i| i >= n) {
                *dst = None;
            }
            output(ui, label, dst, n);
        }
        for (i, dst) in g.coatings.iter_mut().enumerate() {
            if dst.is_some_and(|i| i >= n) {
                *dst = None;
            }
            output(ui, ["Camada A", "Camada B"][i], dst, n);
        }
        let mut volume = g.volume.is_some();
        if ui.checkbox(&mut volume, "Padrão volumétrico").changed() {
            g.volume = volume.then(Default::default);
        }
        if let Some(v) = &mut g.volume {
            ComboBox::from_label("Padrão")
                .selected_text(format!("{:?}", v.pattern))
                .show_ui(ui, |ui| {
                    for p in [
                        Pattern::Veins,
                        Pattern::Rings,
                        Pattern::Strata,
                        Pattern::Grain,
                    ] {
                        ui.selectable_value(&mut v.pattern, p, format!("{p:?}"));
                    }
                });
            ui.horizontal_wrapped(|ui| {
                ui.label("Eixo");
                for x in &mut v.axis {
                    ui.add(DragValue::new(x));
                }
                ui.add(
                    DragValue::new(&mut v.period_mm)
                        .range(1..=65535)
                        .suffix(" mm"),
                );
                ui.add(DragValue::new(&mut v.seed).prefix("Seed "));
            });
            ui.horizontal(|ui| {
                ui.label("RGB linear (%)");
                for x in &mut v.color {
                    ui.add(DragValue::new(x).range(0..=100));
                }
            });
            for (label, value, min, max) in [
                ("Distorção", &mut v.warp, 0, 255),
                ("Largura", &mut v.width, 1, 100),
                ("Força", &mut v.strength, 0, 100),
                ("Rugosidade", &mut v.roughness, 20, 100),
                ("Altura", &mut v.height, 0, 100),
                ("Oclusão indireta", &mut v.ao, 0, 100),
            ] {
                ui.add(egui::Slider::new(value, min..=max).text(label));
            }
            let labels = [
                "Uniforme",
                "Sujeira",
                "Desgaste",
                "Projeção",
                "Camada A",
                "Camada B",
            ];
            ComboBox::from_label("Máscara do volume")
                .selected_text(labels[v.mask.map_or(0, |i| i as usize + 1)])
                .show_ui(ui, |ui| {
                    for (i, l) in labels.into_iter().enumerate() {
                        ui.selectable_value(&mut v.mask, (i as u8).checked_sub(1), l);
                    }
                });
        }
        if let Err(e) = g.validate() {
            ui.colored_label(egui::Color32::YELLOW, e.to_string());
        }
    });
}
