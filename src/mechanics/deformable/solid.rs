//! Small posed solids. Coordinates are metres in the moving support frame.
//! Positive rest tetrahedra supply lumped mass, bulk energy and the render boundary.
pub(super) mod plasticity;
use super::{
    Load, Material,
    contact::{Backing, Contact, Contacts},
};
use crate::model::{Result, invalid};
use glam::DVec3 as V;
use std::collections::{BTreeMap, BTreeSet};

const SUBSTEPS: usize = 4;
const H: f64 = 1. / (60 * SUBSTEPS) as f64;

#[derive(Default)]
pub(crate) struct Domain {
    pub points: Vec<V>,
    pub fixed: BTreeSet<usize>,
    pub cells: Vec<[usize; 4]>,
    pub probe: usize,
    /// Scale compliance on edges whose endpoints both belong to this group.
    pub layers: Vec<(std::ops::Range<usize>, f64)>,
    pub opposing: Vec<(usize, [usize; 3])>,
}

impl Domain {
    // Extrude a triangle to a prism. Sort the local indices so neighbours
    // choose the same diagonal even at the angular seam.
    pub fn prism(&mut self, mut base: [usize; 3], stride: usize) {
        base.sort_unstable();
        let [a, b, c] = base;
        let [d, e, f] = base.map(|i| i + stride);
        self.cells
            .extend([[a, b, c, f], [a, b, e, f], [a, d, e, f]]);
    }
}

struct Edge {
    i: usize,
    j: usize,
    length: f64,
    compliance_scale: f64,
    lambda: f64,
}
struct Cell {
    ids: [usize; 4],
    volume: f64,
    lambda: f64,
}

pub(crate) struct Solid {
    pub x: Vec<V>,
    pub rest: Vec<V>,
    pub probe: usize,
    pub faces: Vec<[u32; 3]>,
    pub(super) backing: Option<Backing>,
    pub(super) press: Option<super::press::Slider>,
    pub mass: f64,
    pub volume: f64,
    cells: Vec<Cell>,
    edges: Vec<Edge>,
    flow: Option<plasticity::Flow>,
    w: Vec<f64>,
    velocity: Vec<V>,
    old: Vec<V>,
    opposing: Vec<(usize, [usize; 3])>,
}

fn volume([a, b, c, d]: [V; 4]) -> f64 {
    (b - a).cross(c - a).dot(d - a) / 6.
}

pub(super) struct Recording<'a> {
    pub reaction_trace: bool,
    pub press_path: Option<&'a mut Vec<V>>,
    pub frames: Option<&'a mut Vec<Vec<V>>>,
}

pub(super) struct Response {
    pub contacts: Contacts,
    pub peak: f64,
    pub worst_volume_error: f64,
    pub minimum_cell: f64,
}

impl Solid {
    pub(super) fn new(
        domain: Domain,
        density: f64,
        plasticity: Option<plasticity::Plasticity>,
    ) -> Result<Self> {
        let Domain {
            points: x,
            fixed,
            cells: indices,
            probe,
            layers,
            opposing,
        } = domain;
        let n = x.len();
        if n > crate::meshes::MAX_BONES || probe >= n || fixed.contains(&probe) {
            return Err(invalid("Invalid solid sample or probe"));
        }
        let mut cells = Vec::new();
        let mut boundary = BTreeMap::new();
        let mut pairs = BTreeSet::new();
        let mut masses = vec![0.; n];
        let mut total = 0.;
        for mut ids in indices {
            if ids.iter().any(|&i| i >= n) {
                return Err(invalid("Solid cell references a missing point"));
            }
            let v = volume(ids.map(|i| x[i]));
            if !v.is_finite() || v.abs() < 1e-14 {
                return Err(invalid("Degenerate solid element in this pose"));
            }
            if v < 0. {
                ids.swap(1, 2);
            }
            let v = v.abs();
            total += v;
            for i in ids {
                masses[i] += density * v / 4.;
                for j in ids {
                    if i < j {
                        pairs.insert((i, j));
                    }
                }
            }
            let [a, b, c, d] = ids;
            for face in [[a, c, b], [a, b, d], [a, d, c], [b, c, d]] {
                let mut key = face;
                key.sort_unstable();
                if let Some(other) = boundary.remove(&key) {
                    let [u, v, w]: [usize; 3] = other;
                    if [[u, v, w], [v, w, u], [w, u, v]].contains(&face) {
                        return Err(invalid("Folded solid section. Check the rest geometry"));
                    }
                } else {
                    boundary.insert(key, face);
                }
            }
            cells.push(Cell {
                ids,
                volume: v,
                lambda: 0.,
            });
        }
        if masses.iter().any(|m| !m.is_finite() || *m <= 0.) {
            return Err(invalid("Every solid point needs positive mass"));
        }
        let w = masses
            .iter()
            .enumerate()
            .map(|(i, m)| if fixed.contains(&i) { 0. } else { 1. / m })
            .collect();
        let edges: Vec<_> = pairs
            .into_iter()
            .map(|(i, j)| Edge {
                i,
                j,
                length: x[i].distance(x[j]),
                compliance_scale: layers
                    .iter()
                    .find(|(nodes, _)| nodes.contains(&i) && nodes.contains(&j))
                    .map_or(1., |(_, scale)| *scale),
                lambda: 0.,
            })
            .collect();
        Ok(Self {
            rest: x.clone(),
            old: x.clone(),
            opposing,
            x,
            velocity: vec![V::ZERO; n],
            w,
            flow: plasticity
                .map(|law| plasticity::Flow::new(law, &edges))
                .transpose()?,
            edges,
            cells,
            probe,
            faces: boundary
                .into_values()
                .map(|face| face.map(|i| i as u32))
                .collect(),
            backing: None,
            press: None,
            mass: total * density,
            volume: total,
        })
    }

    pub(super) fn plasticity_reading(&self) -> Option<plasticity::Reading> {
        self.flow
            .as_ref()
            .map(|flow| flow.reading(&self.edges, &self.velocity))
    }

    pub fn has_wall_contact(&self) -> bool {
        !self.opposing.is_empty()
    }

    pub fn volumes(&self) -> (f64, f64) {
        self.cells.iter().fold((0., 1.), |(sum, min), c| {
            let v = volume(c.ids.map(|i| self.x[i]));
            (sum + v, min.min(v / c.volume))
        })
    }

    pub(super) fn advance(
        &mut self,
        phase: &Load,
        gravity: V,
        material: Material,
        recording: Recording<'_>,
    ) -> Result<Response> {
        let Recording {
            reaction_trace,
            mut press_path,
            mut frames,
        } = recording;
        let mut worst_volume_error = 0_f64;
        let mut minimum_cell = 1_f64;
        let initial = phase
            .sphere
            .as_ref()
            .map(|o| V::from(o.from_m))
            .or_else(|| self.press.as_ref().map(|s| s.center()));
        if let Some(center) = initial {
            for c in &self.cells {
                let tetra = c.ids.map(|i| self.x[i]);
                // All original tetrahedra have positive orientation. Replacing
                // one point at a time yields the four signed subvolumes.
                if (0..4).all(|i| {
                    let mut part = tetra;
                    part[i] = center;
                    volume(part) >= 0.
                }) {
                    return Err(invalid("Sphere centre starts inside solid"));
                }
            }
        }

        let mut contacts = Contacts::default();
        let contact_enabled =
            initial.is_some() || self.backing.is_some() || self.has_wall_contact();
        if initial.is_some() && reaction_trace {
            if self.press.is_some() {
                contacts
                    .reaction
                    .press_centers_m
                    .reserve_exact(phase.ticks as usize);
            }
            contacts
                .reaction
                .ticks_n
                .reserve_exact(phase.ticks as usize);
        }
        let mut peak = 0_f64;
        let force = V::from(phase.force_n);
        let accel = gravity - V::from(phase.support_m_s2);
        let drag = (-material.damping * H).exp();
        let alpha = 1. / (material.stiffness_n_m * H * H);
        let retain = 1. / (1. + material.support_s2 * H * H);
        let bulk = material.bulk_pa * H * H;
        let steps = phase.ticks as usize * SUBSTEPS;
        for step in 1..=steps {
            let sphere = if let Some(press) = self.press.as_mut() {
                press.predict(H, phase.drive_n, accel)?;
                Some((press.center(), press.radius))
            } else {
                phase.sphere.as_ref().map(|o| {
                    (
                        V::from(o.from_m).lerp(V::from(o.to_m), step as f64 / steps as f64),
                        o.radius_m,
                    )
                })
            };
            self.old.copy_from_slice(&self.x);
            for (i, p) in self.x.iter_mut().enumerate() {
                if self.w[i] == 0. {
                    continue;
                }
                let external = if i == self.probe {
                    force * self.w[i]
                } else {
                    V::ZERO
                };
                let predicted = *p + self.velocity[i] * (drag * H) + (accel + external) * (H * H);
                *p = self.rest[i] + (predicted - self.rest[i]) * retain;
            }
            for e in &mut self.edges {
                e.lambda = 0.;
            }
            for c in &mut self.cells {
                c.lambda = 0.;
            }
            for _ in 0..8 {
                for e in &mut self.edges {
                    let (i, j) = (e.i, e.j);
                    let delta = self.x[i] - self.x[j];
                    let l = delta.length();
                    if l < 1e-12 {
                        continue;
                    }
                    let alpha = alpha * e.compliance_scale;
                    let error = l - e.length;
                    // C = L0 (strain + gain * strain^3) in compression.
                    // Its derivative must scale both the mass term and the update.
                    let (constraint, slope) = if material.compression_gain > 0. && error < 0. {
                        let strain = error / e.length;
                        let extra = material.compression_gain * strain * strain;
                        (error * (1. + extra), 1. + 3. * extra)
                    } else {
                        (error, 1.)
                    };
                    let dl = (-constraint - alpha * e.lambda)
                        / ((self.w[i] + self.w[j]) * slope * slope + alpha);
                    e.lambda += dl;
                    let correction = delta * (dl * slope / l);
                    self.x[i] += self.w[i] * correction;
                    self.x[j] -= self.w[j] * correction;
                }
                for c in &mut self.cells {
                    let [a, b, cx, d] = c.ids.map(|i| self.x[i]);
                    let (u, v, t) = (b - a, cx - a, d - a);
                    let b = v.cross(t) / 6.;
                    let c_grad = t.cross(u) / 6.;
                    let d = u.cross(v) / 6.;
                    let gradients = [-b - c_grad - d, b, c_grad, d];
                    // E_bulk = K (V - V0)^2 / (2 V0).
                    let compliance = c.volume / bulk;
                    let mut denom = compliance;
                    for (i, g) in c.ids.into_iter().zip(gradients) {
                        denom += self.w[i] * g.length_squared();
                    }
                    let dl = (c.volume - u.dot(b) - compliance * c.lambda) / denom;
                    c.lambda += dl;
                    for (i, g) in c.ids.into_iter().zip(gradients) {
                        self.x[i] += g * (dl * self.w[i]);
                    }
                }
                if contact_enabled {
                    self.contact(sphere, false, &mut contacts)?;
                }
            }
            if contact_enabled {
                self.contact(sphere, true, &mut contacts)?;
            }
            if let Some(press) = self.press.as_mut() {
                press.finish(H);
            }
            if sphere.is_some() && step % SUBSTEPS == 0 {
                // Sum vector impulses over all sweeps and substeps, then
                // divide by one playback tick, not by the projection count.
                let force = contacts.sphere_correction / (H * H * SUBSTEPS as f64);
                contacts.sphere_correction = V::ZERO;
                contacts.reaction.last_tick_n = force;
                contacts.reaction.peak_tick_n = contacts.reaction.peak_tick_n.max(force.length());
                if let Some(press) = &self.press {
                    if let Some(path) = press_path.as_deref_mut() {
                        path.push(press.center());
                    }
                    if reaction_trace {
                        contacts.reaction.press_centers_m.push(press.center());
                    }
                }
                if reaction_trace {
                    contacts.reaction.ticks_n.push(force);
                }
            }
            for (i, p) in self.x.iter().enumerate() {
                self.velocity[i] = (*p - self.old[i]) / H;
                if !p.is_finite() || p.distance(self.rest[i]) > 0.25 {
                    return Err(invalid(
                        "Unstable solid motion. Reduce load or acceleration",
                    ));
                }
            }
            let (v, min) = self.volumes();
            worst_volume_error = worst_volume_error.max((v / self.volume - 1.).abs());
            minimum_cell = minimum_cell.min(min);
            if min < 0.05 {
                return Err(invalid("Solid element collapsed. Reduce loading"));
            }
            if let Some(flow) = &mut self.flow {
                flow.advance(&self.x, &mut self.edges);
            }
            peak = peak.max(self.x[self.probe].distance(self.rest[self.probe]));
            if step % SUBSTEPS == 0
                && let Some(out) = frames.as_deref_mut()
            {
                out.push(self.x.clone());
            }
        }
        Ok(Response {
            peak,
            contacts,
            worst_volume_error,
            minimum_cell,
        })
    }

    fn contact(
        &mut self,
        sphere: Option<(V, f64)>,
        measure: bool,
        stats: &mut Contacts,
    ) -> Result<()> {
        let mut pass = Contact {
            x: &mut self.x,
            w: &self.w,
            sphere_correction: &mut stats.sphere_correction,
            press: self.press.as_mut(),
        };
        if let Some((p, r)) = sphere {
            for face in &self.faces {
                let depth = pass.project(None, p, r, face.map(|i| i as usize), measure)?;
                if measure {
                    stats.residual = stats.residual.max(depth);
                } else if depth > 1e-9 {
                    stats.object += 1;
                }
            }
        }
        if let Some(plane) = self.backing {
            for (i, p) in pass.x.iter_mut().enumerate() {
                let depth = plane.offset_m - plane.normal.dot(*p);
                if depth > 0. && self.w[i] > 0. {
                    if measure {
                        stats.residual = stats.residual.max(depth);
                    } else {
                        *p += plane.normal * depth;
                        if depth > 1e-9 {
                            stats.backing += 1;
                        }
                    }
                }
            }
        }
        for &(i, face) in &self.opposing {
            let depth = pass.project(Some(i), pass.x[i], 0.0015, face, measure)?;
            if measure {
                stats.residual = stats.residual.max(depth);
            } else if depth > 1e-9 {
                stats.walls += 1;
            }
        }
        Ok(())
    }
}
