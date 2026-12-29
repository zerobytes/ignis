//! Opt-in fused cable anatomy. The scalar field is shared across organ collars.
//! This is a rest-shape compiler; strands are not independently simulated tissue.
use super::bake::{Frame, Pose};
use super::*;
use std::f64::consts::TAU;
mod knot_surface;
mod root_flow;
mod network;
pub use knot_surface::{KnotSurface, WoundGrowth};
pub use root_flow::RootFlow;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub enabled: bool,
    pub descendants: bool,
    pub strands: u8,
    pub spread: f64,
    pub strand_radius: f64,
    pub core_fill: f64,
    pub weave: f64,
    /// Metric pitch, rather than turns per organ (which would reset at forks).
    pub pitch_m: f64,
    pub fusion: f64,
    pub min_radius_m: f64,
    pub samples: u16,
    pub refinement: u8,
    pub surface_error_m: f64,
    pub surface_cell_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_flow: Option<RootFlow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knot_surface: Option<KnotSurface>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            enabled: true,
            descendants: true,
            strands: 7,
            spread: 0.66,
            strand_radius: 0.40,
            core_fill: 0.52,
            weave: 0.65,
            pitch_m: 32.,
            fusion: 0.24,
            min_radius_m: 0.4,
            samples: 64,
            refinement: 0,
            surface_error_m: 0.002,
            surface_cell_m: 0.16,
            root_flow: None,
            knot_surface: None,
        }
    }
}
impl Profile {
    pub fn required_version(&self) -> u16 {
        if self
            .knot_surface
            .as_ref()
            .is_some_and(|s| s.growth.is_some())
        {
            17
        } else if self.root_flow.is_some() || self.knot_surface.is_some() {
            15
        } else {
            14
        }
    }
    pub fn validate(&self) -> Result<()> {
        if let Some(f) = &self.root_flow {
            f.validate()?;
        }
        if let Some(k) = &self.knot_surface {
            k.validate()?;
        }
        if !(3..=16).contains(&self.strands)
            || !(16..=256).contains(&self.samples)
            || self.refinement > 2
            || ![
                self.spread,
                self.strand_radius,
                self.core_fill,
                self.weave,
                self.pitch_m,
                self.fusion,
                self.min_radius_m,
                self.surface_error_m,
                self.surface_cell_m,
            ]
            .iter()
            .all(|v| v.is_finite())
            || self.spread < 0.
            || self.strand_radius <= 0.
            || self.core_fill <= 0.
            || self.pitch_m <= 0.
            || self.fusion < 0.
            || self.min_radius_m <= 0.
            || self.surface_error_m <= 0.
            || self.surface_cell_m <= 0.
            || !(0. ..=1.).contains(&self.weave)
        {
            return Err(invalid("Invalid cable anatomy parameters/sampling budget"));
        }
        Ok(())
    }
}
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
#[derive(Clone, Copy)]
struct Hit {
    d: f64,
    g: DVec3,
    k: f64,
    active: f64,
    uv: [f32; 3],
    organ: usize,
    u: f64,
}
#[derive(Clone)]
struct Capsule {
    section: Option<Arc<network::Section>>,
    a: DVec3,
    ab: DVec3,
    inv: f64,
    r: f64,
    dr: f64,
    frame: Frame,
    arc: f64,
    length: f64,
    group: usize,
    k: f64,
    active: f64,
    dk: f64,
    da: f64,
    organ: usize,
    u: f64,
    du: f64,
}
impl Capsule {
    fn envelope(&self)->f64 {self.r.max(self.r+self.dr)*self.section.as_ref().map_or(1.,|s|s.envelope())}
    fn sample(&self, p: DVec3, flowing_grain: bool) -> Hit {
        let t = ((p - self.a).dot(self.ab) * self.inv).clamp(0., 1.);
        let v = p - self.a - self.ab * t;
        let length = v.length();
        let radial = v.try_normalize().unwrap_or(self.frame.n);
        let g = radial
            - if t > 0. && t < 1. {
                self.ab * (self.dr * self.inv)
            } else {
                DVec3::ZERO
            };
        let angle = radial.dot(self.frame.b()).atan2(radial.dot(self.frame.n));
        let (d,g)=self.section.as_ref().map_or((length-self.r-self.dr*t,g),|s|s.sample(self,p,t));
        Hit {
            d,
            g,
            k: self.k + self.dk * t,
            active: self.active + self.da * t,
            organ: self.organ,
            u: self.u + self.du * t,
            uv: if flowing_grain {
                // A Cartesian circular chart has no +/-pi texture seam.
                let r = self.r + self.dr * t;
                [
                    (angle.sin() * r) as f32,
                    (self.arc + self.length * t) as f32,
                    (angle.cos() * r) as f32,
                ]
            } else {
                [
                    (angle * (self.r + self.dr * t)) as f32,
                    (self.arc + self.length * t) as f32,
                    0.,
                ]
            },
        }
    }
}
struct Node {
    lo: DVec3,
    hi: DVec3,
    radius: f64,
    start: usize,
    end: usize,
    children: Option<[usize; 2]>,
}
impl Node {
    fn bound(&self, p: DVec3) -> f64 {
        (self.lo - p).max(p - self.hi).max(DVec3::ZERO).length() - self.radius
    }
}
/// Owned spatial field with BVH traversal and local component candidates.
struct Wound {
    frame: Frame,
    center: DVec3,
    size: DVec3,
    surface: Option<KnotSurface>,
    phase: f64,
    raised: f64,
}
pub(super) struct Skin {
    address: Option<String>,
    wounds: Vec<Wound>,
    capsules: Vec<Capsule>,
    nodes: Vec<Node>,
    margin: f64,
    error: f64,
    pub axes: Vec<bool>,
    cell: f64,
    lipschitz: f64,
    flowing_grain: bool,
}
impl Skin {
    pub(super) fn void_samples(&self,points:&[[f64;3]])->Vec<[f64;4]> {
        points.iter().map(|p|[p[0],p[1],p[2],self.sample(DVec3::from_array(*p)).d]).collect()
    }
    pub(super) fn material_segments(&self,poses:&[Pose],recipe:&Recipe,profile:&super::surface::Profile,clocks:&super::surface_clocks::Clocks)->Vec<crate::materials::anatomy::Segment> {
        self.capsules.iter().map(|c| {
            let p=&poses[c.organ];let start=c.a.as_vec3();let end=(c.a+c.ab).as_vec3();let t=(end-start).normalize();let original=c.frame.n.as_vec3();let n=(original-t*original.dot(t)).normalize();
            let (a,g0)=super::surface::clock(recipe,p.source,c.u,c.r,profile,clocks);
            let (b,g1)=super::surface::clock(recipe,p.source,c.u+c.du,c.r+c.dr,profile,clocks);
            crate::materials::anatomy::Segment{organ:recipe.source.organs[p.source].id.clone(),group:c.group as u32,a:c.a.as_vec3().to_array(),b:(c.a+c.ab).as_vec3().to_array(),normal:n.to_array(),radii:[c.r as f32,(c.r+c.dr) as f32],arc:[c.arc as f32,(c.arc+c.length) as f32],age:[a[0],b[0]],surface_age:[a[1],b[1]],growth:[g0,g1]}
        }).collect()
    }
    pub fn new(poses: &[Pose], recipe: &Recipe) -> Result<Option<Self>> {
        if recipe.settings.cable_network.is_none() && !recipe
            .edits
            .values()
            .any(|e| e.wood_bundle.as_ref().is_some_and(|p| p.enabled))
        {
            return Ok(None);
        }
        let mut profiles: Vec<Option<Profile>> = vec![None; poses.len()];
        let mut arcs = vec![0.; poses.len()];
        let mut phases = vec![0.; poses.len()];
        let tables: Vec<Vec<f64>> = poses
            .iter()
            .map(|p| {
                let mut arc = vec![0.];
                for pair in p.samples.windows(2) {
                    arc.push(arc.last().unwrap() + pair[0].p.distance(pair[1].p));
                }
                arc
            })
            .collect();
        let mut skin = Self {
            address: None,
            wounds: vec![],
            capsules: vec![],
            nodes: vec![],
            margin: 0.,
            error: f64::INFINITY,
            axes: vec![false; poses.len()],
            cell: f64::INFINITY,
            lipschitz: 2.,
            flowing_grain: recipe
                .edits
                .values()
                .filter_map(|e| e.wood_bundle.as_ref())
                .any(|p| p.enabled && p.knot_surface.as_ref().is_some_and(|s| s.growth.is_some())),
        };
        let network_graph=super::cable_network::generate(recipe,poses)?;
        let mut group = 0;
        for (i, pose) in poses.iter().enumerate() {
            if pose.width > 0. {
                continue;
            }
            let inherited = pose
                .parent
                .and_then(|p| profiles[p].clone())
                .filter(|p| p.descendants);
            let profile = recipe
                .edits
                .get(&recipe.source.organs[pose.source].id)
                .and_then(|e| e.wood_bundle.clone())
                .or(inherited);
            profiles[i] = profile.clone();
            if network_graph.as_ref().is_some_and(|g|g.covered.contains(&recipe.source.organs[pose.source].id)) {continue;}
            let profile = profile.filter(|p| p.enabled);
            if let Some(parent) = pose.parent {
                let table = &tables[parent];
                let x = pose.insertion * (table.len() - 1) as f64;
                let j = (x as usize).min(table.len() - 2);
                arcs[i] = arcs[parent] + table[j] + (table[j + 1] - table[j]) * (x - j as f64);
                let parent_frame = poses[parent].at(pose.insertion);
                let child = pose.at(0.);
                let n = super::bake::normal(child.t, parent_frame.n);
                phases[i] = phases[parent] + n.dot(child.b()).atan2(n.dot(child.n));
            }
            let max_radius = pose.radius_at(&recipe.source, 0.).0;
            let active = profile.as_ref().map_or(0., |p| {
                smooth((max_radius / pose.surface_scale - p.min_radius_m) / p.min_radius_m)
            });
            if active <= 0. {
                continue;
            }
            skin.axes[i] = true;
            let n = if active > 0. {
                profile.as_ref().unwrap().samples as usize
            } else {
                pose.samples.len() - 1
            };
            if let Some(p) = &profile
                && active > 0.
                && pose.length * 16. > p.pitch_m * pose.surface_scale * n as f64
            {
                return Err(invalid(
                    "Cable pitch is undersampled; increase curve samples or metric pitch",
                ));
            }
            if let Some(p) = &profile {
                skin.error = skin.error.min(p.surface_error_m * pose.surface_scale);
                skin.cell = skin.cell.min(
                    p.surface_cell_m * pose.surface_scale / 2_f64.powi(i32::from(p.refinement)),
                )
            }
            let root_cable =
                super::roots::system_for(&recipe.source, &recipe.source.organs[pose.source].id)
                    .is_some()
                    && profile.as_ref().is_some_and(|p| p.root_flow.is_some());
            let strand_count = if active > 0. && !root_cable {
                profile.as_ref().unwrap().strands as usize
            } else {
                0
            };
            // One connective core and actual independently curved cable volumes.
            for strand in 0..=strand_count {
                let mut previous: Option<(DVec3, f64, f64, Frame, f64, f64)> = None;
                let mut arc = arcs[i];
                for j in 0..=n {
                    let u = j as f64 / n as f64;
                    let f = pose.at(u);
                    if j > 0 {
                        arc += f.p.distance(pose.at((j - 1) as f64 / n as f64).p)
                    }
                    let r = pose.radius_at(&recipe.source, u).0;
                    let mut point = f.p;
                    let mut radius = r;
                    let mut blend = 0.;
                    let mut weight = 0.;
                    if let Some(p) = &profile {
                        weight = smooth((r / pose.surface_scale - p.min_radius_m) / p.min_radius_m);
                        blend = p.fusion * r * weight;
                        if strand == 0 {
                            if !root_cable {
                                radius = r * (1. - weight + weight * p.core_fill);
                            }
                        } else {
                            let seed = recipe.source.seed as f64 * 0.00013;
                            let phase = TAU * arc / (p.pitch_m * pose.surface_scale) + phases[i];
                            let offset = TAU * (strand - 1) as f64 / p.strands as f64;
                            let angle = offset
                                + phase
                                + p.weave * 0.5 * (phase * 1.7 + offset * 2. + seed).sin();
                            let distance = r
                                * p.spread
                                * weight
                                * (1. + p.weave * 0.14 * (phase * 2.3 + offset * 3.).cos());
                            point += (f.n * angle.cos() + f.b() * angle.sin()) * distance;
                            radius = r
                                * (1. - weight
                                    + weight
                                        * p.strand_radius
                                        * (1. + 0.08 * p.weave * (phase + offset).sin()));
                        }
                    }
                    if !point.is_finite()
                        || !radius.is_finite()
                        || point.abs().max_element() + radius > 10000.
                    {
                        return Err(invalid("Cable anatomy exceeds finite coordinate domain"));
                    }
                    if let Some((a, r0, arc0, frame, k0, w0)) = previous {
                        let r0: f64 = r0;
                        let ab: DVec3 = point - a;
                        let length = ab.length();
                        if length > 1e-9 {
                            skin.margin = skin.margin.max(blend.max(k0) * 2.);
                            skin.lipschitz = skin.lipschitz.max(
                                2. + (radius - r0).abs() / length
                                    + 4. * (blend - k0).abs() / length,
                            );
                            skin.capsules.push(Capsule {
                                section: None,
                                a,
                                ab,
                                inv: 1. / ab.length_squared(),
                                r: r0,
                                dr: radius - r0,
                                frame,
                                arc: arc0,
                                length,
                                group,
                                k: k0,
                                active: w0,
                                dk: blend - k0,
                                da: weight - w0,
                                organ: i,
                                u: (j - 1) as f64 / n as f64,
                                du: 1. / n as f64,
                            });
                        }
                    }
                    previous = Some((point, radius, arc, f, blend, weight));
                }
                group += 1;
            }
            if skin.capsules.len() > 262144 {
                return Err(invalid("Cable anatomy capsule sampling budget exceeded"));
            }
        }
        root_flow::route(&mut skin, poses, recipe, &profiles)?;
        if let (Some(graph),Some(cfg))=(&network_graph,&recipe.settings.cable_network) {
            network::append(&mut skin,graph,cfg,poses,recipe,group)?;
        }
        if skin.capsules.is_empty() {return Ok(None);}
        skin.tree(0, skin.capsules.len());
        if let Some(details) = &recipe.wood_details {
            for scar in &details.scars {
                if !scar.visible || scar.year > super::wood_details::age(recipe) {
                    continue;
                }
                let Some((pose_index, pose)) = poses
                    .iter()
                    .enumerate()
                    .find(|(_, p)| recipe.source.organs[p.source].id == scar.parent)
                else {
                    continue;
                };
                if network_graph.as_ref().is_some_and(|g|g.covered.contains(&scar.parent)) {continue;}
                let u = pose.offset(0., scar.distance_m * pose.surface_scale);
                let f = pose.at(u);
                let n = f.n * scar.angle.cos() + f.b() * scar.angle.sin();
                let r = pose.radius_at(&recipe.source, u).0;
                if !skin.active(f.p + n * r) {
                    continue;
                }
                let mut lo = 0.;
                let mut hi = r * 4.;
                if skin.sample(f.p + n * hi).d <= 0. {
                    return Err(invalid("Cable wound ray has no exterior bracket"));
                }
                for _ in 0..32 {
                    let m = (lo + hi) * 0.5;
                    if skin.sample(f.p + n * m).d < 0. {
                        lo = m
                    } else {
                        hi = m
                    }
                }
                let healing = (1.
                    - (super::wood_details::age(recipe) - scar.year) / scar.closing_years)
                    .clamp(0.05, 1.);
                let width = scar.radius_m * pose.surface_scale * healing;
                let depth = scar.depth_m * pose.surface_scale * healing;
                if depth <= 0. || width <= 0. {
                    continue;
                }
                let surface = profiles[pose_index]
                    .as_ref()
                    .and_then(|p| p.knot_surface.clone());
                let elongation = surface
                    .as_ref()
                    .and_then(|s| s.growth.as_ref())
                    .map_or(1., |g| g.elongation);
                if !elongation.is_finite()
                    || !(width * elongation).is_finite()
                    || width * elongation > 10000.
                {
                    return Err(invalid("Wound growth exceeds finite coordinate domain"));
                }
                let wound = Wound {
                    frame: Frame {
                        p: DVec3::ZERO,
                        t: f.t,
                        n,
                    },
                    center: f.p + n * hi,
                    size: DVec3::new(width * 1.3 * elongation, depth, width * 0.8),
                    surface,
                    phase: knot_surface::phase(
                        details.seed
                            ^ recipe.source.seed
                            ^ profiles[pose_index]
                                .as_ref()
                                .and_then(|p| p.knot_surface.as_ref())
                                .map_or(0, |p| p.seed),
                        &scar.id,
                    ),
                    raised: scar.raised_m * pose.surface_scale * healing,
                };
                if let Some(g) = wound.surface.as_ref().and_then(|s| s.growth.as_ref()) {
                    let reach =
                        (wound.raised + g.swelling * wound.size.z) * (1. + 0.3 * g.asymmetry) * 1.1
                            + g.cable_flow * wound.size.z;
                    if !reach.is_finite()
                        || reach > 10000.
                        || !(g.shoulder_width * wound.size.max_element()).is_finite()
                    {
                        return Err(invalid("Wound shoulder exceeds finite coordinate domain"));
                    }
                    skin.margin = skin.margin.max(reach);
                }
                skin.route_wound(&wound)?;
                skin.wounds.push(wound);
            }
        }
        Ok(Some(skin))
    }
    fn tree(&mut self, start: usize, end: usize) -> usize {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        let mut radius: f64 = 0.;
        for c in &self.capsules[start..end] {
            lo = lo.min(c.a).min(c.a + c.ab);
            hi = hi.max(c.a).max(c.a + c.ab);
            radius = radius.max(c.envelope());
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            radius,
            start,
            end,
            children: None,
        });
        if end - start > 8 {
            let axis = {
                let d = hi - lo;
                if d.x >= d.y && d.x >= d.z {
                    0
                } else if d.y >= d.z {
                    1
                } else {
                    2
                }
            };
            let mid = (start + end) / 2;
            self.capsules[start..end].select_nth_unstable_by(mid - start, |a, b| {
                (a.a + a.ab * 0.5)[axis].total_cmp(&(b.a + b.ab * 0.5)[axis])
            });
            let left = self.tree(start, mid);
            let right = self.tree(mid, end);
            self.nodes[index].children = Some([left, right]);
        }
        index
    }
    fn visit(&self, index: usize, p: DVec3, best: &mut f64, hits: &mut Vec<(usize, Hit)>) {
        let node = &self.nodes[index];
        if node.bound(p) > *best + self.margin {
            return;
        }
        if let Some([a, b]) = node.children {
            let (a, b) = if self.nodes[a].bound(p) < self.nodes[b].bound(p) {
                (a, b)
            } else {
                (b, a)
            };
            self.visit(a, p, best, hits);
            self.visit(b, p, best, hits);
        } else {
            for c in &self.capsules[node.start..node.end] {
                let hit = c.sample(p, self.flowing_grain);
                *best = best.min(hit.d);
                if hit.d > *best + self.margin {
                    continue;
                }
                if let Some((_, old)) = hits.iter_mut().find(|(g, _)| *g == c.group) {
                    if hit.d < old.d {
                        *old = hit
                    }
                } else {
                    hits.push((c.group, hit))
                }
            }
        }
    }
    fn sample(&self, p: DVec3) -> Hit {
        let mut hits = Vec::with_capacity(24);
        let mut best = f64::INFINITY;
        self.visit(0, p, &mut best, &mut hits);
        hits.retain(|(_, h)| h.d <= best + self.margin);
        hits.sort_unstable_by_key(|(g, _)| *g);
        let mut out = hits[0].1;
        for (_, h) in hits.into_iter().skip(1) {
            let k = out.k.min(h.k);
            if k <= 1e-12 {
                if h.d < out.d {
                    out = h
                }
                continue;
            }
            let t = (0.5 + 0.5 * (h.d - out.d) / k).clamp(0., 1.);
            let d = h.d * (1. - t) + out.d * t - k * t * (1. - t);
            let nearest = if out.d < h.d { out } else { h };
            out = Hit {
                d,
                g: h.g.lerp(out.g, t),
                k: nearest.k,
                active: h.active.max(out.active),
                uv: if self.flowing_grain {
                    // The same smooth union weights carry grain through fused
                    // cables instead of switching coordinates at ownership edges.
                    std::array::from_fn(|i| h.uv[i] * (1. - t) as f32 + out.uv[i] * t as f32)
                } else {
                    nearest.uv
                },
                organ: nearest.organ,
                u: nearest.u,
            };
        }
        for w in &self.wounds {
            out = w.apply(out, p);
        }

        out
    }
    pub(super) fn normal_at(&self,p:DVec3)->DVec3 {self.sample(p).g.normalize_or_zero()}
    pub fn active(&self, p: DVec3) -> bool {
        self.sample(p).active > 0.001
    }
}

pub fn editor(ui: &mut egui::Ui, edit: &mut OrganEdit) {
    ui.collapsing("Anatomia em feixes fundidos",|ui| {
        let mut enabled=edit.wood_bundle.is_some();
        if ui.checkbox(&mut enabled,"Configurar feixes neste eixo").changed() {edit.wood_bundle=enabled.then(Profile::default)}
        if let Some(p)=&mut edit.wood_bundle {
            ui.checkbox(&mut p.enabled,"Ativar anatomia");ui.checkbox(&mut p.descendants,"Propagar aos descendentes");
            ui.add(egui::Slider::new(&mut p.strands,3..=16).text("Feixes"));
            for (name,v) in [("Afastamento",&mut p.spread),("Raio de cada feixe",&mut p.strand_radius),("Tecido entre feixes",&mut p.core_fill),("Fusão suave",&mut p.fusion),("Passo (m)",&mut p.pitch_m),("Raio mínimo (m)",&mut p.min_radius_m),("Tolerância da pele (m)",&mut p.surface_error_m),("Célula da pele (m)",&mut p.surface_cell_m)] {ui.horizontal(|ui|{ui.label(name);ui.add(egui::DragValue::new(v).speed(0.02));});}
            ui.add(egui::Slider::new(&mut p.weave,0. ..=1.).text("Entrelaçamento"));
            ui.add(egui::Slider::new(&mut p.samples,16..=256).text("Amostras das curvas"));
            ui.add(egui::Slider::new(&mut p.refinement,0..=2).text("Refino da pele"));
            root_flow::editor(ui,p);
            knot_surface::editor(ui,p);
            ui.label("Os feixes determinam a seção externa dos eixos ativos. Espécies com outro tipo de tronco podem usar as seções convencionais. Coordenadas, amostragem e orçamento da malha são validados.");
        }
    });
}

pub(super) mod skin_mesh;
