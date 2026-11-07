//! Convert the structural multigraph into the shared implicit skin. Every
//! junction has one position/frame, including split-and-rejoin junctions.
use super::*;
use crate::botany::cable_network::{Graph, Network};

#[derive(Clone, Copy)]
pub(super) struct Section {
    tangent: [DVec3; 2],
    normal: [DVec3; 2],
    axes: [f64; 2],
    delta_axes: [f64; 2],
    amplitude: f64,
    delta_amplitude: f64,
    phase: f64,
    wavelength: f64,
}
impl Section {
    pub(super) fn sample(&self, c: &Capsule, p: DVec3, t: f64) -> (f64, DVec3) {
        let tangent = self.tangent[0].lerp(self.tangent[1], t).normalize();
        let n = bake::normal(tangent, self.normal[0].lerp(self.normal[1], t));
        let b = tangent.cross(n);
        let v = p - c.a - c.ab * t;
        let x = v.dot(n);
        let y = v.dot(b);
        let z = v.dot(tangent);
        let a = self.axes[0] + self.delta_axes[0] * t;
        let d = self.axes[1] + self.delta_axes[1] * t;
        let mapped = (x * x / (a * a) + y * y / (d * d) + z * z)
            .sqrt()
            .max(1e-12);
        let theta = y.atan2(x);
        let phase = TAU * (c.arc + c.length * t) / self.wavelength + self.phase;
        let amplitude = self.amplitude + self.delta_amplitude * t;
        let wave = (3. * theta + phase).cos() + 0.4 * (5. * theta - phase * 1.3).cos();
        let radius = c.r + c.dr * t;
        let polar = x * x + y * y;
        let denominator = (polar + z * z + radius * radius * 0.0625).max(1e-16);
        let cap_mask = polar / denominator;
        let modulation = 1. + amplitude * wave * cap_mask;
        let factor = a.min(d).min(1.);
        let mut g = (n * (x / (a * a)) + b * (y / (d * d)) + tangent * z) / mapped;
        let polar_g = (n * x + b * y) * 2.;
        let mut denominator_g = polar_g + tangent * (2. * z);
        if t > 0. && t < 1. {
            denominator_g += tangent * (radius * c.dr * 0.125 / c.ab.length());
        }
        let mask_g = (polar_g * denominator - denominator_g * polar) / (denominator * denominator);
        g -= mask_g * (radius * amplitude * wave);
        if polar > 1e-16 {
            let dt = (b * x - n * y) / polar;
            let angular = amplitude
                * (-3. * (3. * theta + phase).sin() - 2. * (5. * theta - phase * 1.3).sin())
                * cap_mask;
            g -= dt * (radius * angular);
        }
        if t > 0. && t < 1. {
            let length = c.ab.length();
            let longitudinal = self.delta_amplitude / length * wave
                + amplitude
                    * (-(3. * theta + phase).sin() + 0.52 * (5. * theta - phase * 1.3).sin())
                    * TAU
                    * c.length
                    / (length * self.wavelength);
            g -= tangent * ((c.dr / length) * modulation + radius * longitudinal);
            g -= tangent
                * ((x * x * self.delta_axes[0] / a.powi(3)
                    + y * y * self.delta_axes[1] / d.powi(3))
                    / (mapped * length));
        }
        ((mapped - radius * modulation) * factor, g * factor)
    }
}

fn hermite(a: DVec3, b: DVec3, ta: DVec3, tb: DVec3, u: f64) -> DVec3 {
    a * (2. * u.powi(3) - 3. * u * u + 1.)
        + ta * (u.powi(3) - 2. * u * u + u)
        + b * (-2. * u.powi(3) + 3. * u * u)
        + tb * (u.powi(3) - u * u)
}
pub(super) fn append(
    skin: &mut Skin,
    graph: &Graph,
    cfg: &Network,
    poses: &[Pose],
    recipe: &Recipe,
    group_start: usize,
) -> Result<()> {
    let map: BTreeMap<_, _> = poses
        .iter()
        .enumerate()
        .map(|(i, p)| (recipe.source.organs[p.source].id.as_str(), i))
        .collect();
    for id in &graph.covered {
        if cfg.analytic_crown && graph.nodes.iter().any(|n| n.source == *id && n.id.starts_with("crown:")) {
            continue;
        }
        if let Some(&i) = map.get(id.as_str()) {
            skin.axes[i] = true;
        }
    }
    skin.cell = skin.cell.min(cfg.cell_m * graph.scale);
    skin.error = skin.error.min(cfg.error_m * graph.scale);
    if cfg.wavelength_m * graph.scale < skin.cell * 4. {
        return Err(invalid(
            "Structural section wavelength is below the extraction resolution",
        ));
    }
    skin.flowing_grain = true;
    let bytes = serde_json::to_vec(cfg).map_err(|e| invalid(e.to_string()))?;
    skin.address = Some(crate::character_editor::sha256(&bytes));
    let groups: BTreeSet<_> = graph.edges.iter().map(|e| e.group.as_str()).collect();
    let groups: BTreeMap<_, _> = groups
        .into_iter()
        .enumerate()
        .map(|(i, k)| (k, group_start + i))
        .collect();
    if skin.capsules.len() + graph.edges.len() * usize::from(cfg.samples_per_edge) > 262144 {
        return Err(invalid(
            "Structural cord sampling exceeds the combined capsule budget",
        ));
    }
    for edge in &graph.edges {
        if cfg.analytic_crown && edge.group.starts_with("crown:") {
            continue;
        }
        let a = &graph.nodes[edge.from];
        let b = &graph.nodes[edge.to];
        let pa = DVec3::from_array(a.position);
        let pb = DVec3::from_array(b.position);
        let chord = pa.distance(pb);
        let ta = DVec3::from_array(a.tangent) * chord;
        let tb = DVec3::from_array(b.tangent) * chord;
        let n = usize::from(cfg.samples_per_edge);
        let owner = map[edge.source.as_str()];
        let r = graph.radius_m * edge.flow.sqrt();
        let evaluate = |u: f64| {
            let t = u * u * (3. - 2. * u);
            let point = hermite(pa, pb, ta, tb, u);
            let e = 0.00001;
            let tangent = (hermite(pa, pb, ta, tb, (u + e).min(1.))
                - hermite(pa, pb, ta, tb, (u - e).max(0.)))
            .normalize();
            let normal = bake::normal(
                tangent,
                DVec3::from_array(a.normal).lerp(DVec3::from_array(b.normal), t),
            );
            let root = a.root_weight + (b.root_weight - a.root_weight) * t;
            let flat = 1. + (cfg.root_flattening - 1.) * root;
            let amplitude = cfg.cord_fluting + (cfg.root_fluting - cfg.cord_fluting) * root;
            let radius = r * (a.radius_scale + (b.radius_scale - a.radius_scale) * t);
            (
                Frame {
                    p: point,
                    t: tangent,
                    n: normal,
                },
                radius,
                [flat, 1. / flat],
                amplitude,
            )
        };
        let mut previous = evaluate(0.);
        for j in 1..=n {
            let u = j as f64 / n as f64;
            let current = evaluate(u);
            let ab = current.0.p - previous.0.p;
            let length = ab.length();
            if length < 1e-9 {
                return Err(invalid("Structural cord curve has a collapsed interval"));
            }
            let radius = previous.1;
            let dr = current.1 - radius;
            if !radius.is_finite()
                || radius <= 0.
                || !current.0.p.is_finite()
                || current.0.p.abs().max_element()
                    + current.1 / cfg.root_flattening
                        * (1. + 1.4 * cfg.root_fluting.max(cfg.cord_fluting))
                    > 10000.
            {
                return Err(invalid(
                    "Structural cord exceeds the finite geometric domain",
                ));
            }
            let k = cfg.tissue * radius;
            let dk = cfg.tissue * dr;
            skin.margin = skin.margin.max(k.max(k + dk) * 2.);
            let inverse_flat = 1. / cfg.root_flattening;
            skin.lipschitz = skin.lipschitz.max(
                inverse_flat
                    + 6. * cfg.root_fluting.max(cfg.cord_fluting)
                    + radius * TAU / (cfg.wavelength_m * graph.scale)
                        * cfg.root_fluting.max(cfg.cord_fluting)
                        * 1.52
                    + dr.abs() / length
                    + 4. * dk.abs() / length
                    + 0.5,
            );
            let start = (j - 1) as f64 / n as f64;
            let arc = a.arc_m + (b.arc_m - a.arc_m) * start;
            let arc_length = (b.arc_m - a.arc_m) / n as f64;
            let frame = Frame {
                p: previous.0.p,
                t: ab.normalize(),
                n: bake::normal(ab.normalize(), previous.0.n),
            };
            skin.capsules.push(Capsule {
                a: previous.0.p,
                ab,
                inv: 1. / ab.length_squared(),
                r: radius,
                dr,
                frame,
                arc,
                length: arc_length,
                group: groups[edge.group.as_str()],
                k,
                active: 1.,
                dk,
                da: 0.,
                organ: owner,
                u: edge.u[0] + (edge.u[1] - edge.u[0]) * start,
                du: (edge.u[1] - edge.u[0]) / n as f64,
                section: Some(Arc::new(Section {
                    tangent: [previous.0.t, current.0.t],
                    normal: [previous.0.n, current.0.n],
                    axes: previous.2,
                    delta_axes: [current.2[0] - previous.2[0], current.2[1] - previous.2[1]],
                    amplitude: previous.3,
                    delta_amplitude: current.3 - previous.3,
                    phase: TAU * crate::botany::cable_network::random(cfg.seed, &edge.group),
                    wavelength: cfg.wavelength_m * graph.scale,
                })),
            });
            previous = current;
        }
    }
    Ok(())
}
impl Section {
    pub(super) fn envelope(&self) -> f64 {
        self.axes[0]
            .max(self.axes[1])
            .max(self.axes[0] + self.delta_axes[0])
            .max(self.axes[1] + self.delta_axes[1])
            .max(1.)
            * (1. + 1.4 * self.amplitude.max(self.amplitude + self.delta_amplitude))
    }
}
