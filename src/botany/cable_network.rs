//! Source-owned structural cord network. Directed dependencies can form
//! undirected loops: a cord splits, goes around a void and joins again.
//! Flux is a radius-allocation proxy, not a vascular/physiological simulation.
use super::bake::{Frame, Pose};
use super::*;
use std::f64::consts::{PI, TAU};

pub const SCENE_VERSION: u32 = 125;
pub const ANALYTIC_CROWN_SCENE_VERSION: u32 = 135;
pub const MAX_NODES: usize = 8192;
pub const MAX_EDGES: usize = 16384;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrunkQuality {
    #[default]
    Economy,
    Intermediate,
    Aaa,
}

impl TrunkQuality {
    fn economy(&self) -> bool { *self == Self::Economy }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    /// Local rest mesh refinement. Economy preserves the original lattice.
    #[serde(default, skip_serializing_if = "TrunkQuality::economy")]
    pub trunk_quality: TrunkQuality,
    /// Flute and bark displacement as a fraction of local radius.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub trunk_relief: f64,
    /// Keep volumetric root/stem cords and mesh the crown with continuous native
    /// collars, so fine branches are not discarded by the extraction lattice.
    #[serde(default, skip_serializing_if = "is_false")]
    pub analytic_crown: bool,
    /// Extra radius at a stem-to-crown collar, relative to the branch radius.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub branch_flare: f64,
    /// Sew the volume to the first ring of each primary branch.
    #[serde(default, skip_serializing_if = "is_false")]
    pub continuous_collars: bool,
    pub stem: String,
    pub seed: u64,
    /// Radius of a unit-flow cord, relative to the current stem base radius.
    pub cord_radius: f64,
    pub spread: f64,
    pub inner_fraction: f64,
    pub inner_spread: f64,
    pub weave_turns: f64,
    pub tissue: f64,
    /// Optional intentional uniform swelling; zero does not create bellies.
    pub swelling: f64,
    pub root_warp: f64,
    pub wavelength_m: f64,
    pub root_flattening: f64,
    pub root_fluting: f64,
    pub cord_fluting: f64,
    pub root_sink: f64,
    pub min_crown_radius: f64,
    pub split_events: u8,
    pub split_gap: f64,
    pub split_span: f64,
    pub split_fraction: f64,
    pub stem_steps: u16,
    pub samples_per_edge: u16,
    pub cell_m: f64,
    pub error_m: f64,
}
impl Default for Network {
    fn default() -> Self {
        Self {
            trunk_quality: TrunkQuality::Economy,
            trunk_relief: 0.,
            analytic_crown: false,
            branch_flare: 0.,
            continuous_collars: false,
            stem: "trunk".into(),
            seed: 321,
            cord_radius: 0.24,
            spread: 0.76,
            inner_fraction: 0.33,
            inner_spread: 0.44,
            weave_turns: 0.20,
            tissue: 0.10,
            swelling: 0.,
            root_warp: 0.65,
            wavelength_m: 8.,
            root_flattening: 0.70,
            root_fluting: 0.14,
            cord_fluting: 0.07,
            root_sink: 0.2,
            min_crown_radius: 0.05,
            split_events: 2,
            split_gap: 0.65,
            split_span: 0.18,
            split_fraction: 0.5,
            stem_steps: 16,
            samples_per_edge: 8,
            cell_m: 0.22,
            error_m: 0.002,
        }
    }
}
impl Network {
    pub fn validate(&self, source: &Source) -> Result<()> {
        if !source
            .organs
            .iter()
            .any(|o| o.id == self.stem && matches!(o.shape, Shape::Axis { .. }))
            || !finite(&[
                self.cord_radius,
                self.spread,
                self.inner_fraction,
                self.inner_spread,
                self.weave_turns,
                self.tissue,
                self.swelling,
                self.root_warp,
                self.wavelength_m,
                self.root_flattening,
                self.root_fluting,
                self.cord_fluting,
                self.root_sink,
                self.min_crown_radius,
                self.split_gap,
                self.split_span,
                self.split_fraction,
                self.cell_m,
                self.error_m,
            ])
            || !(0. ..=1.).contains(&self.branch_flare)
            || (self.branch_flare > 0. && !self.analytic_crown)
            || (self.continuous_collars && self.branch_flare == 0.)
            || self.cord_radius <= 0.
            || self.spread <= 0.
            || self.inner_spread <= 0.
            || !(0. ..1.).contains(&self.inner_fraction)
            || self.weave_turns.abs() > 2.
            || !(0. ..=0.5).contains(&self.tissue)
            || self.swelling < 0.
            || self.root_warp < 0.
            || self.wavelength_m <= 0.
            || self.root_sink < 0.
            || self.min_crown_radius <= 0.
            || !(0.3..=1.).contains(&self.root_flattening)
            || !(0. ..=0.25).contains(&self.root_fluting)
            || !(0. ..=0.25).contains(&self.cord_fluting)
            || self.split_events > 6
            || self.split_gap < 0.
            || !(0.03..=0.4).contains(&self.split_span)
            || !(0. ..1.).contains(&self.split_fraction)
            || self.split_fraction == 0.
            || !(4..=64).contains(&self.stem_steps)
            || !(4..=64).contains(&self.samples_per_edge)
            || !(0.0..=0.14).contains(&self.trunk_relief)
            || self.cell_m <= 0.
            || self.error_m <= 0.
        {
            return Err(invalid(
                "Invalid structural cable network source, dimensions or sampling",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Node {
    pub id: String,
    pub source: String,
    pub u: f64,
    pub position: [f64; 3],
    pub tangent: [f64; 3],
    pub normal: [f64; 3],
    pub radius_scale: f64,
    pub root_weight: f64,
    pub arc_m: f64,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Edge {
    pub id: String,
    pub from: usize,
    pub to: usize,
    pub flow: f64,
    pub group: String,
    pub source: String,
    pub u: [f64; 2],
}
#[derive(Clone, Debug, Serialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub covered: BTreeSet<String>,
    pub radius_m: f64,
    pub scale: f64,
}
pub(crate) fn random(seed: u64, id: &str) -> f64 {
    let mut h = id
        .bytes()
        .fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(1099511628211));
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^= h >> 31;
    (h >> 11) as f64 / (1u64 << 53) as f64
}
fn frame(t: DVec3, n: DVec3, p: DVec3) -> Frame {
    let t = t.normalize();
    Frame {
        p,
        t,
        n: bake::normal(t, n),
    }
}
struct Build<'a> {
    recipe: &'a Recipe,
    config: &'a Network,
    poses: &'a [Pose],
    by_id: BTreeMap<String, usize>,
    children: BTreeMap<String, Vec<String>>,
    graph: Graph,
    stem: usize,
    crown_roots: BTreeMap<String, usize>,
}
impl Build<'_> {
    fn node(&mut self, id: String, source: &str, u: f64, f: Frame, scale: f64, root: f64) -> usize {
        let index = self.graph.nodes.len();
        self.graph.nodes.push(Node {
            id,
            source: source.into(),
            u,
            position: f.p.to_array(),
            tangent: f.t.to_array(),
            normal: f.n.to_array(),
            radius_scale: scale,
            root_weight: root,
            arc_m: 0.,
        });
        index
    }
    fn edge(&mut self, a: usize, b: usize, flow: f64, group: &str, source: &str, u: [f64; 2]) {
        let id = format!("{}>{}", self.graph.nodes[a].id, self.graph.nodes[b].id);
        self.graph.edges.push(Edge {
            id,
            from: a,
            to: b,
            flow,
            group: group.into(),
            source: source.into(),
            u,
        });
    }
    fn root_warp(&self, p: DVec3) -> DVec3 {
        let origin = self.poses[self.stem].at(0.).p;
        let d = p - origin;
        let r = d.x.hypot(d.z);
        let radius = self.graph.radius_m;
        let gate = (r / (r + radius * 2.)).powi(2);
        let k = TAU / (self.config.wavelength_m * self.graph.scale);
        let phase = TAU * random(self.config.seed, "root-warp");
        p + DVec3::new(
            (k * (p.x + 0.37 * p.z) + phase).sin(),
            0.,
            (k * (p.z - 0.29 * p.x) - phase).sin(),
        ) * (self.config.root_warp * radius * gate)
            - DVec3::Y * (self.config.root_sink * radius * gate)
    }
    fn root_frame(&self, p: &Pose, u: f64) -> Frame {
        let f = p.at(u);
        let e = self.config.error_m * self.graph.scale;
        let t = -(self.root_warp(f.p + f.t * e) - self.root_warp(f.p - f.t * e)).normalize();
        frame(t, f.n, self.root_warp(f.p))
    }
    fn root(&mut self, id: &str, start: usize, flow: f64, group: &str) -> Result<()> {
        let Some(&pi) = self.by_id.get(id) else {
            return Ok(());
        };
        let steps = (self.poses[pi].length / (self.config.wavelength_m * self.graph.scale * 0.25))
            .ceil()
            .max(5.) as usize;
        if steps > 64 || self.graph.nodes.len() + steps > MAX_NODES {
            return Err(invalid(
                "Structural root deformation exceeds its guide budget; increase wavelength",
            ));
        }
        self.graph.covered.insert(id.into());
        let kids = self.children.get(id).cloned().unwrap_or_default();
        let kids: Vec<_> = kids
            .into_iter()
            .filter(|s| self.by_id.contains_key(s))
            .collect();
        let mut last = start;
        let mut last_u = 0.;
        for j in 0..steps {
            let u = (j + 1) as f64 / steps as f64;
            let taper = if kids.is_empty() {
                let t = ((u - 0.6_f64) / 0.4).max(0.);
                1. - 0.92 * t * t * (3. - 2. * t)
            } else {
                1.
            };
            let f = self.root_frame(&self.poses[pi], u);
            let next = self.node(format!("{id}/cord/{j}"), id, u, f, taper, 1.);
            self.edge(next, last, flow, group, id, [u, last_u]);
            last = next;
            last_u = u;
        }
        if !kids.is_empty() {
            let areas: Vec<_> = kids
                .iter()
                .map(|s| self.poses[self.by_id[s]].radius.powi(2))
                .collect();
            let total: f64 = areas.iter().sum();
            for (child, area) in kids.iter().zip(areas) {
                self.root(child, last, flow * area / total, child)?;
            }
        }
        Ok(())
    }
    fn stem_frame(
        &self,
        s: f64,
        end_u: f64,
        angle0: f64,
        angle1: f64,
        ring: f64,
        hand: f64,
    ) -> Frame {
        let p = &self.poses[self.stem];
        let position = |v: f64| {
            let f = p.at(v * end_u);
            let angle = angle0
                + (angle1 - angle0) * v * v * (3. - 2. * v)
                + hand * self.config.weave_turns * TAU * (PI * v).sin().powi(2);
            let r = p.radius_at(&self.recipe.source, v * end_u).0 * ring;
            f.p + (f.n * angle.cos() + f.b() * angle.sin()) * r
        };
        let e = 0.0001;
        let t = position((s + e).min(1.)) - position((s - e).max(0.));
        frame(t, p.at(s * end_u).n, position(s))
    }
    fn stem_node(
        &mut self,
        id: String,
        s: f64,
        end_u: f64,
        angles: [f64; 2],
        packing: [f64; 2],
    ) -> usize {
        let f = self.stem_frame(s, end_u, angles[0], angles[1], packing[0], packing[1]);
        let shape = 1. + self.config.swelling * (PI * s).sin().powi(2);
        let stem_id = self.config.stem.clone();
        self.node(id, &stem_id, s * end_u, f, shape, 0.)
    }
    fn route(&mut self, root: &str, branch: &str, index: usize, route_count: usize) -> Result<()> {
        let stem_id = self.config.stem.clone();
        let poses = self.poses;
        let stem = &poses[self.stem];
        let base = stem.at(0.);
        let root_source = self
            .recipe
            .source
            .organs
            .iter()
            .find(|o| o.id == root)
            .ok_or_else(|| invalid("Missing root route"))?;
        let outward =
            DVec3::from_array(root_source.path[1]) - DVec3::from_array(root_source.path[0]);
        let angle0 = outward.dot(base.b()).atan2(outward.dot(base.n));
        let branch_source = self
            .recipe
            .source
            .organs
            .iter()
            .find(|o| o.id == branch)
            .ok_or_else(|| invalid("Missing branch route"))?;
        let end_u = branch_source.insertion;
        let bf = stem.at(end_u);
        let out = DVec3::from_array(*branch_source.path.last().unwrap())
            - DVec3::from_array(branch_source.path[0]);
        let mut angle1 = out.dot(bf.b()).atan2(out.dot(bf.n));
        while angle1 - angle0 > PI {
            angle1 -= TAU;
        }
        while angle1 - angle0 < -PI {
            angle1 += TAU;
        }
        let inner = index % 3 == 2
            && (index as f64 / (route_count as f64)) < self.config.inner_fraction * 3.;
        let ring = if inner {
            self.config.inner_spread
        } else {
            self.config.spread
        };
        let hand = if index.is_multiple_of(2) { 1. } else { -1. };
        let prefix = format!("route:{root}");
        let start = self.stem_node(
            format!("{prefix}/base"),
            0.,
            end_u,
            [angle0, angle1],
            [ring, hand],
        );
        self.root(root, start, 1., root)?;
        let mut last = start;
        let mut last_u = 0.;
        let axial_length = stem.at(end_u).p.distance(stem.at(0.).p);
        // Short windows are filled by their own end caps. Admit split/rejoin
        // events by physical length; never carve a void to force a graph loop.
        let minimum_span = self.graph.radius_m * (3.5 + self.config.split_gap);
        let events = (self.config.split_events as usize)
            .min((0.8 * axial_length / minimum_span).floor() as usize);
        let mut cuts: Vec<(f64, Option<usize>)> = (1..=self.config.stem_steps)
            .map(|i| (i as f64 / self.config.stem_steps as f64, None))
            .collect();
        for event in 0..events {
            let center = (event as f64 + 0.5) / events as f64
                + (random(self.config.seed, &format!("{root}/event/{event}")) - 0.5) * 0.04
                    / events as f64;
            let half = self
                .config
                .split_span
                .max(minimum_span / axial_length)
                .min(0.8 / events as f64)
                * 0.5;
            let (a, b) = (center - half, center + half);
            cuts.retain(|(u, _)| *u < a || *u > b);
            cuts.push((a, None));
            cuts.push((b, Some(event)));
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (step, (s, event)) in cuts.into_iter().enumerate() {
            let node = self.stem_node(
                format!("{prefix}/stem/{step}"),
                s,
                end_u,
                [angle0, angle1],
                [ring, hand],
            );
            if let Some(event) = event {
                let mid = (last_u + s) * 0.5;
                let f = self.stem_frame(mid, end_u, angle0, angle1, ring, hand);
                let center = stem.at(mid * end_u).p;
                let radial = (f.p - center).normalize();
                let width = (f.p - center).length();
                let q = self.config.split_fraction;
                let separation =
                    self.graph.radius_m * (q.sqrt() + (1. - q).sqrt() + self.config.split_gap);
                if separation >= width * 1.9 {
                    return Err(invalid(
                        "Split opening exceeds the available cord envelope; reduce gap/radius or increase spread",
                    ));
                }
                let offset = (separation / (2. * width)).asin();
                let t = stem.at(mid * end_u).t;
                let side = t.cross(radial).normalize();
                for (side_index, sign, flow) in [(0, -1., q), (1, 1., 1. - q)] {
                    let p = center + (radial * offset.cos() + side * (sign * offset.sin())) * width;
                    let mid_node = self.node(
                        format!("{prefix}/split/{event}/{side_index}"),
                        &stem_id,
                        mid * end_u,
                        frame(f.t, f.n, p),
                        1.,
                        0.,
                    );
                    let group = if side_index == 0 {
                        root.into()
                    } else {
                        format!("{root}/split/{event}")
                    };
                    self.edge(
                        last,
                        mid_node,
                        flow,
                        &group,
                        &stem_id,
                        [last_u * end_u, mid * end_u],
                    );
                    self.edge(
                        mid_node,
                        node,
                        flow,
                        &group,
                        &stem_id,
                        [mid * end_u, s * end_u],
                    );
                }
            } else {
                self.edge(last, node, 1., root, &stem_id, [last_u * end_u, s * end_u]);
            }
            last = node;
            last_u = s;
        }
        // A pruned/not-yet-born branch leaves a capped stem cord; it does not
        // reassign another root's identity to a different crown branch.
        if let Some(&node) = self.crown_roots.get(branch) {
            self.edge(last, node, 1., root, branch, [0., self.graph.nodes[node].u]);
        }
        Ok(())
    }
    fn crown(&mut self, id: &str, start: usize, flow: f64, start_u: f64, scale: f64) -> Result<()> {
        if self.graph.nodes.len() + 70 > MAX_NODES {
            return Err(invalid("Structural crown graph exceeds node budget"));
        }
        let pi = self.by_id[id];
        let poses = self.poses;
        let p = &poses[pi];
        self.graph.covered.insert(id.into());
        let threshold = self.config.min_crown_radius
            * self.poses[self.stem].radius_at(&self.recipe.source, 0.).0;
        let children: Vec<_> = self
            .children
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let &i = self.by_id.get(s)?;
                let q = &poses[i];
                (q.radius_at(&self.recipe.source, 0.).0 >= threshold).then_some((
                    s.clone(),
                    q.insertion,
                    q.radius.powi(2),
                ))
            })
            .collect();
        let terminal_fork = children.iter().any(|(_, u, _)| *u >= 1. - 1e-8);
        let total: f64 = children.iter().map(|(_, _, w)| w).sum::<f64>()
            + if terminal_fork {
                0.
            } else {
                p.radius_at(&self.recipe.source, 1.).0.powi(2)
            };
        let mut cuts = vec![start_u, 1.];
        cuts.extend(
            [0.18, 0.4, 0.65, 0.85]
                .into_iter()
                .filter(|u| *u > start_u + 1e-7),
        );
        cuts.extend(children.iter().map(|(_, u, _)| u.max(start_u)));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
        let mut previous = start;
        let mut previous_u = start_u;
        let mut remaining = flow;
        for (j, u) in cuts.into_iter().enumerate() {
            if u > start_u + 1e-8 {
                let f = p.at(u);
                let taper = if children.is_empty() {
                    let x = ((u - 0.6_f64) / 0.4).max(0.);
                    1. - 0.7 * x * x * (3. - 2. * x)
                } else {
                    1.
                };
                let node = self.node(format!("crown:{id}/{j}"), id, u, f, scale * taper, 0.);
                self.edge(
                    previous,
                    node,
                    remaining,
                    &format!("crown:{id}"),
                    id,
                    [previous_u, u],
                );
                previous = node;
                previous_u = u;
            }
            for (child, at, weight) in &children {
                if (at.max(start_u) - u).abs() < 1e-8 {
                    let allocation = flow * weight / total;
                    self.crown(child, previous, allocation, 0., scale)?;
                    remaining -= allocation;
                }
            }
            if remaining < flow * 1e-12 {
                break;
            }
        }
        Ok(())
    }
}
pub fn generate(recipe: &Recipe, poses: &[Pose]) -> Result<Option<Graph>> {
    let Some(cfg) = &recipe.settings.cable_network else {
        return Ok(None);
    };
    cfg.validate(&recipe.source)?;
    let by_id: BTreeMap<_, _> = poses
        .iter()
        .enumerate()
        .filter(|(_, p)| p.width == 0.)
        .map(|(i, p)| (recipe.source.organs[p.source].id.clone(), i))
        .collect();
    let Some(&stem) = by_id.get(&cfg.stem) else {
        return Err(invalid(
            "Cable network stem is absent from the current growth/pruning state",
        ));
    };
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for o in &recipe.source.organs {
        if let Some(parent) = &o.parent {
            children
                .entry(parent.clone())
                .or_default()
                .push(o.id.clone());
        }
    }
    for ids in children.values_mut() {
        ids.sort();
    }
    let roots: Vec<_> = recipe
        .source
        .organs
        .iter()
        .filter(|o| o.parent.as_deref() == Some(&cfg.stem) && o.connection == Connection::Basal)
        .map(|o| o.id.clone())
        .collect();
    let branches: Vec<_> = recipe
        .source
        .organs
        .iter()
        .filter(|o| {
            o.parent.as_deref() == Some(&cfg.stem)
                && o.connection != Connection::Basal
                && matches!(o.shape, Shape::Axis { .. })
        })
        .collect();
    if roots.is_empty() || branches.is_empty() {
        return Err(invalid(
            "Structural cable networks require source root axes and first-level crown axes",
        ));
    }
    if roots.len() < branches.len() {
        return Err(invalid(
            "Network needs at least as many source roots as first-level crown supports",
        ));
    }
    let mut quotas = vec![1usize; branches.len()];
    for _ in branches.len()..roots.len() {
        let slot = (0..branches.len())
            .max_by(|&a, &b| {
                let weight = |i: usize| match branches[i].shape {
                    Shape::Axis { radius, .. } => radius * radius / quotas[i] as f64,
                    _ => 0.,
                };
                weight(a)
                    .total_cmp(&weight(b))
                    .then(branches[b].id.cmp(&branches[a].id))
            })
            .unwrap();
        quotas[slot] += 1;
    }
    let mut targets = vec![];
    for root in &roots {
        let r = recipe.source.organs.iter().find(|o| o.id == *root).unwrap();
        let dir = (DVec3::from_array(r.path[1]) - DVec3::from_array(r.path[0])).normalize();
        let slot = (0..branches.len())
            .filter(|&i| quotas[i] > 0)
            .min_by(|&a, &b| {
                let angle = |i: usize| {
                    let o = branches[i];
                    let d =
                        DVec3::from_array(*o.path.last().unwrap()) - DVec3::from_array(o.path[0]);
                    -DVec3::new(d.x, 0., d.z)
                        .try_normalize()
                        .unwrap_or(DVec3::X)
                        .dot(
                            DVec3::new(dir.x, 0., dir.z)
                                .try_normalize()
                                .unwrap_or(DVec3::X),
                        )
                };
                angle(a)
                    .total_cmp(&angle(b))
                    .then(branches[a].id.cmp(&branches[b].id))
            })
            .unwrap();
        quotas[slot] -= 1;
        targets.push(branches[slot].id.clone());
    }
    let radius = poses[stem].radius_at(&recipe.source, 0.).0 * cfg.cord_radius;
    let mut build = Build {
        recipe,
        config: cfg,
        poses,
        by_id,
        children,
        stem,
        crown_roots: BTreeMap::new(),
        graph: Graph {
            nodes: vec![],
            edges: vec![],
            covered: BTreeSet::from([cfg.stem.clone()]),
            radius_m: radius,
            // Metric authoring resolution follows only the explicit uniform
            // scale. Radial age must not silently shrink the whole field grid.
            scale: recipe.settings.scale,
        },
    };
    for branch in &branches {
        if let Some(&i) = build.by_id.get(&branch.id) {
            let p = &poses[i];
            let count = targets.iter().filter(|s| **s == branch.id).count();
            let u = crown_entry(p, &poses[stem], &recipe.source);
            let f = p.at(u);
            let scale = p.radius_at(&recipe.source, u).0 / (radius * (count as f64).sqrt());
            let node = build.node(
                format!("crown:{}/entry", branch.id),
                &branch.id,
                u,
                f,
                scale * (1. + cfg.branch_flare),
                0.,
            );
            build.crown_roots.insert(branch.id.clone(), node);
        }
    }
    for (i, (root, branch)) in roots.iter().zip(&targets).enumerate() {
        build.route(root, branch, i, roots.len())?;
    }
    for branch in &branches {
        if let Some(&node) = build.crown_roots.get(&branch.id) {
            let flow = targets.iter().filter(|s| **s == branch.id).count() as f64;
            let mut start = node;
            let u = build.graph.nodes[node].u;
            let scale = build.graph.nodes[node].radius_scale / (1. + cfg.branch_flare);
            if cfg.branch_flare > 0. {
                // Continue the merged stem cords along the actual branch. The
                // field narrows inside the analytic sweep before it ends.
                let p = &poses[build.by_id[&branch.id]];
                let reach = collar_length(p, &recipe.source, u, cfg);
                let mut previous = u;
                for j in 1..=4 {
                    let t = j as f64 / 4.;
                    let at = p.offset(u, reach * t);
                    let r = p.radius_at(&recipe.source, at).0;
                    let gain = 1. + cfg.branch_flare * (1. - t).powi(2)
                        - if cfg.continuous_collars { 0. } else { 0.45 * t.powi(4) };
                    let next = build.node(
                        format!("crown:{}/collar/{j}", branch.id),
                        &branch.id, at, p.at(at), gain * r / (radius * flow.sqrt()), 0.,
                    );
                    build.edge(start, next, flow, &format!("collar:{}", branch.id),
                               &branch.id, [previous, at]);
                    previous = at;
                    start = next;
                }
            }
            build.crown(&branch.id, start, flow, build.graph.nodes[start].u, scale)?;
        }
    }
    let mut graph = build.graph;
    graph.validate()?;
    graph.set_arcs()?;
    Ok(Some(graph))
}
pub(super) fn collar_length(p: &Pose, source: &Source, u: f64, cfg: &Network) -> f64 {
    let base = if cfg.continuous_collars { 5. } else { 3. };
    (p.radius_at(source, u).0 * (base + 3. * cfg.branch_flare)).min(p.length * 0.28)
}

pub(super) fn crown_entry(p: &Pose, stem: &Pose, source: &Source) -> f64 {
    p.offset(0., stem.radius_at(source, p.insertion).0 * 0.65).min(0.65)
}

impl Graph {
    pub fn validate(&self) -> Result<()> {
        if self.nodes.len() > MAX_NODES
            || self.edges.len() > MAX_EDGES
            || self.nodes.is_empty()
            || self.radius_m <= 0.
            || !self.radius_m.is_finite()
        {
            return Err(invalid(
                "Structural network graph exceeds its finite topology budget",
            ));
        }
        let mut ids = BTreeSet::new();
        for node in &self.nodes {
            if !ids.insert(&node.id)
                || !finite(&node.position)
                || !finite(&node.tangent)
                || !finite(&node.normal)
                || !node.radius_scale.is_finite()
                || node.radius_scale <= 0.
                || !(0. ..=1.).contains(&node.root_weight)
                || DVec3::from_array(node.position).abs().max_element() > 10000.
            {
                return Err(invalid("Invalid structural network node/identity"));
            }
        }
        let mut incoming = vec![0.; self.nodes.len()];
        let mut outgoing = incoming.clone();
        let mut edge_ids = BTreeSet::new();
        for edge in &self.edges {
            if edge.from >= self.nodes.len()
                || edge.to >= self.nodes.len()
                || edge.from == edge.to
                || !edge.flow.is_finite()
                || edge.flow <= 0.
                || !edge_ids.insert(&edge.id)
                || DVec3::from_array(self.nodes[edge.from].position)
                    .distance_squared(DVec3::from_array(self.nodes[edge.to].position))
                    < 1e-12
            {
                return Err(invalid("Invalid structural network edge/flow"));
            }
            outgoing[edge.from] += edge.flow;
            incoming[edge.to] += edge.flow;
        }
        if incoming
            .iter()
            .zip(outgoing)
            .any(|(a, b)| *a > 0. && b > 0. && (a - b).abs() > 1e-9 * a.max(b))
        {
            return Err(invalid("Structural cord split/merge flow is not conserved"));
        }
        Ok(())
    }
    fn set_arcs(&mut self) -> Result<()> {
        let mut counts = vec![0; self.nodes.len()];
        let mut children = vec![vec![]; self.nodes.len()];
        for e in &self.edges {
            counts[e.to] += 1;
            children[e.from].push(e.to);
        }
        let mut ready: BTreeSet<_> = counts
            .iter()
            .enumerate()
            .filter(|(_, n)| **n == 0)
            .map(|(i, _)| i)
            .collect();
        let mut visited = 0;
        while let Some(i) = ready.pop_first() {
            visited += 1;
            for &j in &children[i] {
                let arc = self.nodes[i].arc_m
                    + DVec3::from_array(self.nodes[i].position)
                        .distance(DVec3::from_array(self.nodes[j].position));
                self.nodes[j].arc_m = self.nodes[j].arc_m.max(arc);
                counts[j] -= 1;
                if counts[j] == 0 {
                    ready.insert(j);
                }
            }
        }
        if visited != self.nodes.len() {
            return Err(invalid(
                "Directed structural dependencies must be acyclic; split/rejoin loops are supported",
            ));
        }
        Ok(())
    }
    pub fn diamond_centers(&self) -> Vec<[f64; 3]> {
        let mut outgoing = vec![vec![]; self.nodes.len()];
        for e in &self.edges {
            outgoing[e.from].push(e.to);
        }
        outgoing
            .iter()
            .filter_map(|kids| {
                if kids.len() != 2 || !kids.iter().all(|&i| self.nodes[i].id.contains("/split/")) {
                    return None;
                }
                Some(
                    ((DVec3::from_array(self.nodes[kids[0]].position)
                        + DVec3::from_array(self.nodes[kids[1]].position))
                        * 0.5)
                        .to_array(),
                )
            })
            .collect()
    }
    pub fn summary(&self) -> serde_json::Value {
        let mut ins = vec![0usize; self.nodes.len()];
        let mut outs = ins.clone();
        for e in &self.edges {
            ins[e.to] += 1;
            outs[e.from] += 1;
        }
        let mut components: Vec<_> = (0..self.nodes.len()).collect();
        fn find(parents: &mut [usize], i: usize) -> usize {
            if parents[i] != i {
                parents[i] = find(parents, parents[i]);
            }
            parents[i]
        }
        for e in &self.edges {
            let a = find(&mut components, e.from);
            let b = find(&mut components, e.to);
            components[a] = b;
        }
        let count = (0..components.len())
            .map(|i| find(&mut components, i))
            .collect::<BTreeSet<_>>()
            .len();
        serde_json::json!({"nodes":self.nodes.len(),"edges":self.edges.len(),"components":count,"independent_reconnections":self.edges.len()+count-self.nodes.len(),"split_nodes":outs.iter().filter(|v|**v>1).count(),"merge_nodes":ins.iter().filter(|v|**v>1).count(),"unit_cord_radius_m":self.radius_m,"covered_organs":self.covered,"flow_radius_law":"r = unit_radius * node_scale * sqrt(edge_flow)","central_core":false,"carved_openings":false})
    }
}

pub fn inspect(recipe: &Recipe, include_graph: bool) -> Result<serde_json::Value> {
    let poses = bake::poses(recipe)?;
    let graph = generate(recipe, &poses)?
        .ok_or_else(|| invalid("No structural cord network configured"))?;
    let skin = wood_bundle::Skin::new(&poses, recipe)?
        .ok_or_else(|| invalid("Missing structural skin"))?;
    let samples = skin.void_samples(&graph.diamond_centers());
    let data = if include_graph {
        Some(serde_json::to_value(&graph).map_err(|e| invalid(e.to_string()))?)
    } else {
        None
    };
    Ok(
        serde_json::json!({"summary":graph.summary(),"graph":data,"opening_samples":samples,"sampled_positive_space":samples.iter().filter(|v|v[3]>0.).count(),"world_changed":false}),
    )
}
pub fn editor(ui: &mut egui::Ui, cfg: &mut Network) {
    ui.horizontal(|ui| {
        ui.label("Eixo central");
        ui.text_edit_singleline(&mut cfg.stem);
    });
    ui.add(egui::DragValue::new(&mut cfg.seed).prefix("Semente "));
    ui.horizontal(|ui| {
        ui.label("Tronco");
        ui.selectable_value(&mut cfg.trunk_quality, TrunkQuality::Economy, "Econômico");
        ui.selectable_value(&mut cfg.trunk_quality, TrunkQuality::Intermediate, "Intermediário");
        ui.selectable_value(&mut cfg.trunk_quality, TrunkQuality::Aaa, "AAA");
    });
    ui.add(egui::Slider::new(&mut cfg.trunk_relief, 0.0..=0.14).text("Relevo do tronco"));
    if cfg.analytic_crown {
        ui.checkbox(&mut cfg.continuous_collars, "Costurar a superfície dos galhos");
        ui.add(egui::DragValue::new(&mut cfg.branch_flare).range(0. ..=1.)
            .speed(0.01).prefix("Alargamento da base dos galhos "));
    }
    for (name, value) in [
        ("Raio do cordão / raio do tronco", &mut cfg.cord_radius),
        ("Afastamento externo", &mut cfg.spread),
        ("Fração interna", &mut cfg.inner_fraction),
        ("Afastamento interno", &mut cfg.inner_spread),
        ("Voltas de entrelaçamento", &mut cfg.weave_turns),
        ("Tecido de união", &mut cfg.tissue),
        ("Inchaço proposital", &mut cfg.swelling),
        ("Meandro das raízes", &mut cfg.root_warp),
        ("Escala da deformação (m)", &mut cfg.wavelength_m),
        ("Achatamento da raiz", &mut cfg.root_flattening),
        ("Lobulação das raízes", &mut cfg.root_fluting),
        ("Lobulação dos cordões", &mut cfg.cord_fluting),
        ("Assentamento das raízes", &mut cfg.root_sink),
        ("Abertura entre bifurcações", &mut cfg.split_gap),
        ("Extensão da bifurcação", &mut cfg.split_span),
        ("Divisão de área", &mut cfg.split_fraction),
        ("Célula da pele (m)", &mut cfg.cell_m),
        ("Tolerância (m)", &mut cfg.error_m),
    ] {
        ui.horizontal(|ui| {
            ui.label(name);
            ui.add(egui::DragValue::new(value).speed(0.01));
        });
    }
    ui.add(
        egui::DragValue::new(&mut cfg.split_events)
            .prefix("Máximo de bifurcações e reencontros por cordão "),
    );
    ui.add(egui::DragValue::new(&mut cfg.stem_steps).prefix("Guias do tronco "));
    ui.add(egui::DragValue::new(&mut cfg.samples_per_edge).prefix("Amostras por trecho "));
    ui.add(
        egui::DragValue::new(&mut cfg.min_crown_radius)
            .speed(0.001)
            .prefix("Raio mínimo de suporte / tronco "),
    );
}
