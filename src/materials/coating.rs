//! Surface-bound layers. Propagation follows mesh edges, never Euclidean neighbours.
use super::{
    adaptive::Vertex,
    library::Preset,
    recipe::{Mapping, Procedural, Relief},
};
use crate::{
    meshes::Geometry,
    model::{Result, invalid},
};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BinaryHeap, sync::Arc};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub recess: i16,
    pub shelter: i16,
    pub upward: i16,
    pub ridge: i16,
    pub low: i16,
    pub spread_mm: u16,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            recess: 115,
            shelter: 120,
            upward: 8,
            ridge: -80,
            low: 0,
            spread_mm: 245,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Coating {
    pub program: Arc<Procedural>,
    #[serde(default)]
    pub rule: Rule,
    pub threshold: f32,
    pub softness: f32,
    pub breakup: f32,
    pub strength: f32,
}
impl Coating {
    pub fn preset(preset: Preset) -> Self {
        if preset == Preset::Moss {
            // The coating has its own colony-scale height field. Keep the
            // original continuous moss tile available to uncoated materials.
            static MOSS: std::sync::OnceLock<Coating> = std::sync::OnceLock::new();
            return MOSS
                .get_or_init(|| {
                    serde_json::from_str(include_str!("fissure-moss.coating.json"))
                        .expect("embedded fissure moss coating")
                })
                .clone();
        }
        let mut r = preset.recipe();
        r.mapping = Mapping::Mesh;
        r.relief = Relief::Bump;
        Self {
            program: Arc::new(Procedural::runtime(r)),
            rule: Rule::default(),
            threshold: 0.34,
            softness: 0.14,
            breakup: 0.38,
            strength: 1.,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let p = &self.program;
        let r = &p.recipe;
        if !r.coatings.is_empty()
            || r.adaptive.is_some()
            || r.mapping != Mapping::Mesh
            || r.unique_instances
            || p.fixed.is_some()
            || r.relief != Relief::Bump
        {
            return Err(invalid(
                "Coating requires an opaque runtime mesh bump recipe without nested coatings or instance variation",
            ));
        }
        p.validate()?;
        let g = self.rule;
        if ![g.recess, g.shelter, g.upward, g.ridge, g.low]
            .iter()
            .all(|x| (-300..=300).contains(x))
            || ![self.threshold, self.breakup, self.strength]
                .iter()
                .all(|x| (0. ..=1.).contains(x))
            || !(0.001..=1.).contains(&self.softness)
        {
            return Err(invalid(
                "Coating weights require -300..300, controls 0..1 and softness >=0.001",
            ));
        }
        Ok(())
    }
    pub fn coverage(&self, score: f32, height: f32) -> f32 {
        let x = score + (height - 0.5) * self.breakup;
        let t = ((x - self.threshold + self.softness) / (2. * self.softness)).clamp(0., 1.);
        self.strength * t * t * (3. - 2. * t) * (score / self.softness).clamp(0., 1.)
    }
}

pub(crate) fn scores(g: &Geometry, vertices: &[Vertex], rules: [Option<Rule>; 2]) -> Vec<[f32; 2]> {
    let mut result = vec![[0.; 2]; vertices.len()];
    let (lo, hi) = g
        .positions
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), p| {
            (l.min(p[1]), h.max(p[1]))
        });
    let mut adjacency = vec![Vec::new(); vertices.len()];
    if rules.iter().flatten().any(|r| r.spread_mm > 0) {
        for t in &g.triangles {
            for j in 0..3 {
                let i = t[j] as usize;
                let k = t[(j + 1) % 3] as usize;
                let length = Vec3::from(g.positions[i]).distance(Vec3::from(g.positions[k]));
                adjacency[i].push((k, length));
                adjacency[k].push((i, length));
            }
        }
    }
    for (slot, rule) in rules.into_iter().enumerate() {
        let Some(r) = rule else { continue };
        let mut heap = BinaryHeap::new();
        for (i, v) in vertices.iter().enumerate() {
            let bottom = (hi - g.positions[i][1]) / (hi - lo).max(1e-6);
            let score = (r.recess as f32 * v.concavity
                + r.shelter as f32 * v.shelter
                + r.upward as f32 * v.normal[1].max(0.)
                + r.ridge as f32 * v.convexity
                + r.low as f32 * bottom)
                * 0.01;
            let score = score.clamp(0., 1.);
            result[i][slot] = score;
            if score > 0. && r.spread_mm > 0 {
                heap.push((score.to_bits(), i));
            }
        }
        // Highest remaining influence first. Nonnegative f32 scores sort by bits.
        while let Some((bits, i)) = heap.pop() {
            let score = f32::from_bits(bits);
            if score < result[i][slot] {
                continue;
            }
            for &(k, d) in &adjacency[i] {
                let next = score - d * 1000. / r.spread_mm as f32;
                if next > result[k][slot] {
                    result[k][slot] = next;
                    heap.push((next.to_bits(), k));
                }
            }
        }
    }
    result
}

// Negative third component tags three UNORM8 channels, decoded before interpolation.
pub(crate) fn pack(m: [f32; 3], s: [f32; 2]) -> [f32; 3] {
    let q = |x: f32| (x.clamp(0., 1.) * 255.).round() as u32;
    [
        m[0],
        m[1],
        -1. - (q(m[2]) | q(s[0]) << 8 | q(s[1]) << 16) as f32,
    ]
}
pub(crate) fn unpack(m: [f32; 3]) -> ([f32; 3], [f32; 2]) {
    if m[2] >= 0. {
        return (m, [0.; 2]);
    }
    let b = (-1. - m[2]) as u32;
    (
        [m[0], m[1], (b & 255) as f32 / 255.],
        [((b >> 8) & 255) as f32 / 255., (b >> 16) as f32 / 255.],
    )
}
pub(crate) fn cluster(m: [f32; 3]) -> u32 {
    let (m, s) = unpack(m);
    let q = |x: f32, n: u32| (x.clamp(0., 1.) * n as f32).round() as u32;
    0x80000000
        | q(m[0], 63)
        | q(m[1], 63) << 6
        | q(m[2], 31) << 12
        | q(s[0], 127) << 17
        | q(s[1], 127) << 24
}

pub(crate) fn editor(ui: &mut egui::Ui, layers: &mut Vec<Coating>) {
    ui.label("Materiais por geometria");
    let mut remove = None;
    for (i, c) in layers.iter_mut().enumerate() {
        ui.push_id(("coating", i), |ui| {
            ui.collapsing(format!("Camada {}", i + 1), |ui| {
                let r = &mut c.rule;
                ui.label("Influência na distribuição (%)");
                for (label, value) in [
                    ("Fissuras", &mut r.recess),
                    ("Abrigo", &mut r.shelter),
                    ("Para cima", &mut r.upward),
                    ("Saliências", &mut r.ridge),
                    ("Regiões baixas", &mut r.low),
                ] {
                    ui.add(egui::Slider::new(value, -300..=300).text(label));
                }
                ui.add(
                    egui::Slider::new(&mut r.spread_mm, 0..=65535)
                        .logarithmic(true)
                        .text("Avanço (mm)"),
                );
                ui.add(egui::Slider::new(&mut c.threshold, 0. ..=1.).text("Limiar"));
                ui.add(egui::Slider::new(&mut c.softness, 0.001..=1.).text("Transição"));
                ui.add(egui::Slider::new(&mut c.breakup, 0. ..=1.).text("Irregularidade"));
                ui.add(egui::Slider::new(&mut c.strength, 0. ..=1.).text("Intensidade"));
                let program = &mut Arc::make_mut(&mut c.program).recipe;
                ui.horizontal(|ui| {
                    ui.label("Tamanho (m)");
                    for x in &mut program.tile_size {
                        ui.add(egui::DragValue::new(x).range(0.001..=10000.).speed(0.01));
                    }
                });
                ui.add(egui::Slider::new(&mut program.height_m, 0. ..=0.1).text("Relevo (m)"));
                if ui.button("Remover camada").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        layers.remove(i);
    }
    if layers.len() < 2 && ui.button("Musgo nas fissuras").clicked() {
        layers.push(Coating::preset(Preset::Moss));
    }
    if layers.len() < 2 {
        ui.menu_button("Adicionar outro material", |ui| {
            for p in Preset::ALL {
                if ui.button(p.label()).clicked() {
                    layers.push(Coating::preset(p));
                    ui.close();
                }
            }
        });
    }
}
