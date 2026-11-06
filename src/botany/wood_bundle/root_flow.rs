//! Route a basal root as the continuation of one existing stem cable.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RootFlow {
    pub rise_ratio: f64,
    pub reach_ratio: f64,
    pub tension: f64,
}
impl Default for RootFlow {
    fn default() -> Self {
        Self {
            rise_ratio: 2.,
            reach_ratio: 2.,
            tension: 0.8,
        }
    }
}
impl RootFlow {
    pub fn validate(&self) -> Result<()> {
        if ![self.rise_ratio, self.reach_ratio, self.tension]
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
        {
            return Err(invalid(
                "Root cable flow requires positive finite rise/reach/tension",
            ));
        }
        Ok(())
    }
}
fn fraction(p: &Pose, distance: f64) -> f64 {
    let mut total = 0.;
    for pair in p.samples.windows(2) {
        total += pair[0].p.distance(pair[1].p)
    }
    // Smooth saturation follows the available axis length; no diameter cap.
    let target = total * (-(-distance / total).exp_m1());
    let mut arc = 0.;
    for (i, pair) in p.samples.windows(2).enumerate() {
        let span = pair[0].p.distance(pair[1].p);
        if arc + span >= target {
            return (i as f64 + (target - arc) / span) / (p.samples.len() - 1) as f64;
        }
        arc += span;
    }
    1.
}
fn at(c: &Capsule, t: f64) -> (DVec3, f64, f64, f64, f64) {
    (
        c.a + c.ab * t,
        c.r + c.dr * t,
        c.k + c.dk * t,
        c.active + c.da * t,
        c.arc + c.length * t,
    )
}
fn hermite(a: DVec3, b: DVec3, ta: DVec3, tb: DVec3, t: f64) -> DVec3 {
    a * (2. * t * t * t - 3. * t * t + 1.)
        + ta * (t * t * t - 2. * t * t + t)
        + b * (-2. * t * t * t + 3. * t * t)
        + tb * (t * t * t - t * t)
}
pub(super) fn route(
    skin: &mut Skin,
    poses: &[Pose],
    recipe: &Recipe,
    profiles: &[Option<Profile>],
) -> Result<()> {
    let mut used = BTreeSet::new();
    for (root, p) in poses.iter().enumerate() {
        if p.width > 0.
            || !skin.axes[root]
            || recipe.source.organs[p.source].connection != Connection::Basal
        {
            continue;
        }
        let Some(stem) = p.parent else { continue };
        let Some(flow) = profiles[stem].as_ref().and_then(|v| v.root_flow.as_ref()) else {
            continue;
        };
        if !skin.axes[stem] {
            continue;
        }
        let parent = &poses[stem];
        let radius = parent.radius_at(&recipe.source, 0.).0;
        let high = fraction(parent, flow.rise_ratio * radius);
        let reach = fraction(p, flow.reach_ratio * radius);
        let target = p.at(reach).p;
        let core = skin
            .capsules
            .iter()
            .filter(|c| c.organ == stem)
            .map(|c| c.group)
            .min()
            .ok_or_else(|| invalid("Missing stem cable core"))?;
        let candidate = skin
            .capsules
            .iter()
            .filter(|c| {
                c.organ == stem
                    && c.group != core
                    && !used.contains(&c.group)
                    && c.u <= high
                    && c.u + c.du >= high
            })
            .min_by(|a, b| {
                at(a, ((high - a.u) / a.du).clamp(0., 1.))
                    .0
                    .distance_squared(target)
                    .total_cmp(
                        &at(b, ((high - b.u) / b.du).clamp(0., 1.))
                            .0
                            .distance_squared(target),
                    )
            })
            .cloned()
            .ok_or_else(|| {
                invalid("Root flow needs one distinct stem cable per active primary root")
            })?;
        let t = ((high - candidate.u) / candidate.du).clamp(0., 1.);
        let (start, r0, k0, w0, arc0) = at(&candidate, t);
        let tangent = -candidate.ab.normalize();
        let end_frame = p.at(reach);
        let r1 = p.radius_at(&recipe.source, reach).0;
        let length = start.distance(target);
        let ta = tangent * (length * flow.tension);
        let tb = end_frame.t * (length * flow.tension);
        let start_slope = -candidate.dr / candidate.ab.length() * ta.length();
        let e = 0.0001;
        let low = (reach - e).max(0.);
        let high_u = (reach + e).min(1.);
        let end_slope = (p.radius_at(&recipe.source, high_u).0
            - p.radius_at(&recipe.source, low).0)
            / p.at(high_u).p.distance(p.at(low).p)
            * tb.length();
        let group = candidate.group;
        used.insert(group);
        // The lower stem cable and the old independent root bundle are replaced,
        // rather than covered by a third socket volume.
        skin.capsules
            .retain(|c| c.organ != root && !(c.group == group && c.u + c.du <= high));
        for c in skin
            .capsules
            .iter_mut()
            .filter(|c| c.group == group && c.u < high)
        {
            let q = ((high - c.u) / c.du).clamp(0., 1.);
            let end = at(c, 1.);
            let begin = at(c, q);
            c.a = begin.0;
            c.ab = end.0 - begin.0;
            if c.ab.length_squared() < 1e-18 {
                return Err(invalid("Root flow trim is below geometric precision"));
            }
            c.inv = 1. / c.ab.length_squared();
            c.r = begin.1;
            c.dr = end.1 - begin.1;
            c.k = begin.2;
            c.dk = end.2 - begin.2;
            c.active = begin.3;
            c.da = end.3 - begin.3;
            c.arc = begin.4;
            c.length = end.4 - begin.4;
            c.du = c.u + c.du - high;
            c.u = high;
        }
        let profile = profiles[root]
            .as_ref()
            .ok_or_else(|| invalid("Missing inherited root cable profile"))?;
        let n = usize::from(profile.samples);
        // The fusion width must match the attenuated root width at the join,
        // not only the nominal radius; a one-sample jump inflates the interval bound.
        let end_weight =
            smooth((r1 / p.surface_scale - profile.min_radius_m) / profile.min_radius_m);
        let end_blend = profile.fusion * r1 * end_weight;
        let mut previous = (start, r0, k0, w0, arc0, 0., candidate.frame);
        for j in 1..=2 * n {
            let s = j as f64 / n as f64;
            let (point, r, u, dir) = if j <= n {
                let point = hermite(start, target, ta, tb, s);
                let e = 1e-5;
                let dir = (hermite(start, target, ta, tb, (s + e).min(1.))
                    - hermite(start, target, ta, tb, (s - e).max(0.)))
                .normalize();
                (
                    point,
                    r0 * (2. * s * s * s - 3. * s * s + 1.)
                        + start_slope * (s * s * s - 2. * s * s + s)
                        + r1 * (-2. * s * s * s + 3. * s * s)
                        + end_slope * (s * s * s - s * s),
                    reach * s,
                    dir,
                )
            } else {
                let u = reach + (1. - reach) * (s - 1.);
                let f = p.at(u);
                (f.p, p.radius_at(&recipe.source, u).0, u, f.t)
            };
            let frame = Frame {
                p: point,
                t: -dir,
                n: super::super::bake::normal(dir, previous.6.n),
            };
            let weight =
                smooth((r / p.surface_scale - profile.min_radius_m) / profile.min_radius_m);
            let k = if j <= n {
                k0 + (end_blend - k0) * smooth(s)
            } else {
                profile.fusion * r * weight
            };
            let span = point.distance(previous.0);
            if !point.is_finite()
                || !r.is_finite()
                || r <= 0.
                || point.abs().max_element() + r > 10000.
                || span < 1e-10
            {
                return Err(invalid(
                    "Invalid root continuation curve; revise flow tension",
                ));
            }
            skin.lipschitz = skin
                .lipschitz
                .max(2. + (r - previous.1).abs() / span + 4. * (k - previous.2).abs() / span);
            skin.margin = skin.margin.max(2. * k.max(previous.2));
            skin.capsules.push(Capsule {
                section: None,
                a: previous.0,
                ab: point - previous.0,
                inv: 1. / span.powi(2),
                r: previous.1,
                dr: r - previous.1,
                frame: previous.6,
                arc: previous.4,
                length: -span,
                group,
                k: previous.2,
                active: previous.3,
                dk: k - previous.2,
                da: weight - previous.3,
                organ: root,
                u: previous.5,
                du: u - previous.5,
            });
            previous = (point, r, k, weight, previous.4 - span, u, frame);
        }
    }
    if skin.capsules.len() > 262144 {
        return Err(invalid("Root continuation sampling exceeds cable budget"));
    }
    Ok(())
}
pub(super) fn editor(ui: &mut egui::Ui, p: &mut Profile) {
    let mut enabled = p.root_flow.is_some();
    if ui
        .checkbox(&mut enabled, "Continuar feixes do tronco nas raízes")
        .changed()
    {
        p.root_flow = enabled.then(RootFlow::default)
    }
    if let Some(f) = &mut p.root_flow {
        for (name, v) in [
            ("Subida no tronco / raio", &mut f.rise_ratio),
            ("Alcance na raiz / raio", &mut f.reach_ratio),
            ("Curvatura da transição", &mut f.tension),
        ] {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.add(egui::DragValue::new(v).speed(0.02));
            });
        }
    }
}
