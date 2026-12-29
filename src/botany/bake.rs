//! Native spline/frame compiler; stable material addresses precede triangles.
use super::*;
mod collar;
mod trunk;
mod moss_growth;
mod moss_layer;
mod moss_habitat;
use glam::{DMat3, DQuat};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub p: DVec3,
    pub t: DVec3,
    pub n: DVec3,
}
impl Frame {
    pub fn b(self) -> DVec3 {
        self.t.cross(self.n)
    }
    pub fn vector(self, v: DVec3) -> DVec3 {
        self.t * v.x + self.n * v.y + self.b() * v.z
    }
    pub fn local(self, v: DVec3) -> DVec3 {
        DVec3::new(v.dot(self.t), v.dot(self.n), v.dot(self.b()))
    }
}
#[derive(Clone, Debug)]
pub struct Pose {
    pub source: usize,
    pub parent: Option<usize>,
    pub insertion: f64,
    pub samples: Vec<Frame>,
    pub length: f64,
    pub radius: f64,
    pub radius_profile: Vec<[f64; 2]>,
    pub width: f64,
    pub flare: f64,
    pub stiffness: f64,
    pub section: Option<Arc<super::root_sections::Section>>,
    pub wood_surface: Option<Arc<super::wood_surface::Surface>>,
    pub surface_scale: f64,
    pub flutes: Option<Arc<super::root_sections::Flutes>>,
    pub patches: Vec<super::wood_details::Patch>,
}
impl Pose {
    pub fn at(&self, u: f64) -> Frame {
        let x = u.clamp(0., 1.) * (self.samples.len() - 1) as f64;
        let i = (x as usize).min(self.samples.len() - 2);
        let f = x - i as f64;
        let a = self.samples[i];
        let b = self.samples[i + 1];
        let t = a.t.lerp(b.t, f).normalize();
        let n = normal(t, a.n.lerp(b.n, f));
        Frame {
            p: a.p.lerp(b.p, f),
            t,
            n,
        }
    }
    /// Convert a metric collar offset into the actual spline sample parameter.
    /// Control-point parameter speed is generally nonuniform.
    pub(super) fn offset(&self, u: f64, distance: f64) -> f64 {
        let mut lengths = Vec::with_capacity(self.samples.len());
        lengths.push(0.);
        for pair in self.samples.windows(2) {
            lengths.push(lengths.last().unwrap() + pair[0].p.distance(pair[1].p));
        }
        let x = u * (lengths.len() - 1) as f64;
        let i = (x as usize).min(lengths.len() - 2);
        let target = lengths[i] + (lengths[i + 1] - lengths[i]) * (x - i as f64) + distance;
        if target <= 0. {
            return 0.;
        }
        if target >= *lengths.last().unwrap() {
            return 1.;
        }
        let j = lengths.partition_point(|v| *v < target).saturating_sub(1);
        (j as f64 + (target - lengths[j]) / (lengths[j + 1] - lengths[j]))
            / (lengths.len() - 1) as f64
    }
    pub fn radius_at(&self, source: &Source, u: f64) -> (f64, f64) {
        match source.organs[self.source].shape {
            Shape::Axis {
                tip_ratio,
                ellipticity,
                ..
            } => {
                let taper = if self.radius_profile.is_empty() {
                    tip_ratio
                        + (1. - tip_ratio) * (1. - u).powf(source.organs[self.source].taper_power)
                } else {
                    let i = self
                        .radius_profile
                        .partition_point(|k| k[0] < u)
                        .saturating_sub(1)
                        .min(self.radius_profile.len() - 2);
                    let [a, b] = [self.radius_profile[i], self.radius_profile[i + 1]];
                    let t = ((u - a[0]) / (b[0] - a[0])).clamp(0., 1.);
                    a[1] + (b[1] - a[1]) * t * t * (3. - 2. * t)
                };
                let r = self.radius * taper;
                let r = r * (1. + self.flare * (1. - u).powi(6));
                (r, r * ellipticity)
            }
            Shape::Blade { .. } => (self.width / 2., self.radius),
        }
    }
}
#[derive(Clone, Debug)]
pub struct Vertex {
    pub organ: usize,
    pub u: f64,
    pub local: DVec3,
    pub key: String,
}
#[derive(Clone)]
pub struct Compiled {
    pub moss_layer: Option<moss_layer::Derived>,
    pub document: meshes::Document,
    pub poses: Vec<Pose>,
    pub vertices: [Vec<Vertex>; 2],
    pub triangles_by_organ: [Vec<usize>; 2],
    pub joints: usize,
}
pub fn normal(t: DVec3, n: DVec3) -> DVec3 {
    let v = n - t * n.dot(t);
    if v.length_squared() > 1e-20 {
        v.normalize()
    } else {
        let a = if t.x.abs() < 0.7 { DVec3::X } else { DVec3::Z };
        (a - t * a.dot(t)).normalize()
    }
}
pub(super) fn curve(points: &[DVec3], u: f64) -> (DVec3, DVec3) {
    let x = u.clamp(0., 1.) * (points.len() - 1) as f64;
    let i = (x as usize).min(points.len() - 2);
    let t = x - i as f64;
    let a = points[i];
    let c = points[i + 1];
    let m0 = if i == 0 {
        c - a
    } else {
        (c - points[i - 1]) * 0.5
    };
    let m1 = if i + 2 == points.len() {
        c - a
    } else {
        (points[i + 2] - a) * 0.5
    };
    let p = a * (2. * t * t * t - 3. * t * t + 1.)
        + m0 * (t * t * t - 2. * t * t + t)
        + c * (-2. * t * t * t + 3. * t * t)
        + m1 * (t * t * t - t * t);
    let d = a * (6. * t * t - 6. * t)
        + m0 * (3. * t * t - 4. * t + 1.)
        + c * (-6. * t * t + 6. * t)
        + m1 * (3. * t * t - 2. * t);
    (p, d.normalize_or_zero())
}
pub(super) fn frames(points: &[DVec3], n: DVec3, steps: usize, twist: f64) -> Result<Vec<Frame>> {
    let mut out: Vec<Frame> = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let (p, t) = curve(points, i as f64 / steps as f64);
        if !p.is_finite() || !t.is_normalized() {
            return Err(invalid("Botanical curve cusp or nonfinite position"));
        }
        let n = if let Some(last) = out.last() {
            let rotation = DQuat::from_rotation_arc(last.t, t);
            let moved = normal(t, rotation * last.n);
            DQuat::from_axis_angle(t, twist * p.distance(last.p)) * moved
        } else {
            normal(t, n)
        };
        out.push(Frame { p, t, n });
    }
    Ok(out)
}
fn hash(seed: u64, id: &str) -> f64 {
    let mut value = seed ^ 0xcbf29ce484222325;
    for b in id.bytes() {
        value ^= b as u64;
        value = value.wrapping_mul(0x100000001b3);
    }
    (value >> 11) as f64 / (1u64 << 53) as f64
}
pub fn poses(recipe: &Recipe) -> Result<Vec<Pose>> {
    poses_impl(recipe, true)
}
pub(crate) fn history_poses(recipe: &Recipe) -> Result<Vec<Pose>> {
    poses_impl(recipe, false)
}
fn poses_impl(recipe: &Recipe, detailed_surfaces: bool) -> Result<Vec<Pose>> {
    recipe.validate()?;
    let s = &recipe.settings;
    let steps = s.axis_samples as usize;
    let development = super::development::state(recipe)?;
    let profile = recipe.source.development.as_ref();
    let mut depths: Vec<u32> = Vec::new();
    let mut frond_scales: Vec<f64> = Vec::new();
    let scale = DVec3::new(s.scale * s.crown_width, s.scale, s.scale * s.crown_width);
    let mut result: Vec<Pose> = Vec::new();
    let mut lookup: BTreeMap<String, usize> = BTreeMap::new();
    let mut raw: BTreeMap<String, Vec<Frame>> = BTreeMap::new();
    for (source, o) in recipe.source.organs.iter().enumerate() {
        if recipe.pruned.contains(&o.id)
            || super::wood_details::lost(recipe, &o.id)
            || o.parent.as_ref().is_some_and(|p| !lookup.contains_key(p))
        {
            continue;
        }
        let mut expansion = 1.;
        if let (Some(profile), Some(age)) = (profile, development) {
            let Some(g) = profile.expansion(o.life.as_ref(), age.physiological_years) else {
                continue;
            };
            expansion = g;
        }
        if matches!(o.shape, Shape::Blade { .. })
            && hash(recipe.source.seed, &o.id)
                >= s.leaf_density * development.map_or(1., |a| a.foliage_survival)
        {
            continue;
        }
        let seasonal_scale = if matches!(o.shape, Shape::Blade {..}) {s.phenology.as_ref().map_or(1.,|b|b.scale(&o.id))}else{1.};
        if seasonal_scale <= 1e-6 {continue;}
        let edit = recipe.edits.get(&o.id).cloned().unwrap_or_default();
        let points: Vec<_> = o
            .path
            .iter()
            .map(|p| DVec3::from_array(*p) * scale)
            .collect();
        let initial = frames(&points, DVec3::from_array(o.normal), steps, o.twist)?;
        let mut transform = DMat3::IDENTITY;
        let mut origin = initial[0].p;
        let parent = o.parent.as_ref().map(|p| lookup[p]);
        if let Some(parent) = parent {
            let parent_id = o.parent.as_ref().unwrap();
            let old = &raw[parent_id];
            let x = o.insertion * steps as f64;
            let i = (x as usize).min(steps - 1);
            let f = x - i as f64;
            let t = old[i].t.lerp(old[i + 1].t, f).normalize();
            let n = normal(t, old[i].n.lerp(old[i + 1].n, f));
            let old_frame = Frame {
                p: old[i].p.lerp(old[i + 1].p, f),
                t,
                n,
            };
            let new = result[parent].at(o.insertion);
            transform = DMat3::from_cols(new.t, new.n, new.b())
                * DMat3::from_cols(old_frame.t, old_frame.n, old_frame.b()).transpose();
            if o.connection == Connection::Basal {
                transform = DMat3::IDENTITY;
            }
            origin = if edit.snap_to_parent {
                new.p
            } else {
                new.p + transform * (origin - old_frame.p)
            };
            if !edit.snap_to_parent && matches!(o.shape, Shape::Blade { .. }) {
                let direction = transform * initial[0].t;
                let radial = direction - new.t * direction.dot(new.t);
                if radial.length_squared() > 1e-12 {
                    origin += radial.normalize()
                        * result[parent].radius_at(&recipe.source, o.insertion).0;
                }
            }
        }
        let depth = parent.map_or(0, |p| depths[p] + 1);
        let role = o
            .life
            .as_ref()
            .map_or(super::development::Role::Axis, |l| l.role);
        let inherited_frond_scale = parent.map_or(1., |p| frond_scales[p]);
        let frond_scale = if role == super::development::Role::Frond {
            let stage = o.life.as_ref().map_or(1., |life| life.growth_stage);
            inherited_frond_scale * (1. - s.frond_growth_variation * (1. - stage))
        } else {
            inherited_frond_scale
        };
        let mut age_scale = DVec3::ONE;
        let mut radial = 1.;
        let mut flare = 0.;
        let mut stiffness = 1.;
        let mut palm_radial = None;
        let root = super::roots::system_for(&recipe.source, &o.id).is_some();
        let crown = recipe.source.root_systems.iter().find(|r| r.stem == o.id);
        if let (Some(profile), Some(age)) = (profile, development) {
            age_scale = if matches!(o.shape, Shape::Blade { .. })
                || role == super::development::Role::Frond
            {
                DVec3::splat(age.leaf * expansion)
            } else {
                let power = profile.branch_length_decay.powi(depth as i32);
                DVec3::new(
                    age.crown.powf(power),
                    age.height.powf(power),
                    age.crown.powf(power),
                ) * expansion
            };
            if root {
                age_scale = DVec3::splat(age.crown * expansion);
            }
            if profile.model == super::development::Model::Palm && parent.is_none() {
                let local = (age.physiological_years
                    - o.life.as_ref().map_or(0., |l| l.born_years))
                .max(0.25);
                let local = profile.evaluate(local, 1.)?;
                age_scale = DVec3::new(age.crown, local.height, age.crown);
                palm_radial = Some(local.radial);
            }
            if parent.is_none() {
                origin *= DVec3::new(age.crown, 1., age.crown);
            }
            radial = if matches!(o.shape, Shape::Blade { .. }) {
                1.
            } else if role == super::development::Role::Frond {
                age.leaf * expansion
            } else {
                age.radial.powf(if age.radial < 1. {
                    1.
                } else {
                    profile.branch_thickening_decay.powi(depth as i32)
                })
            };
            if let Some(value) = palm_radial {
                radial = value;
            }
            if role == super::development::Role::AerialRoot {
                radial *= expansion;
            }
            if parent.is_none()
                && crown.is_none()
                && profile.model == super::development::Model::Woody
            {
                flare = profile.basal_flare * age.maturity;
            }
            stiffness = if matches!(o.shape, Shape::Blade { .. }) {
                1.
            } else {
                age.stiffness
            };
        }
        age_scale *= seasonal_scale;
        // One similarity scale for the whole frond and all its descendants.
        // Parent frames carry the attachment; local geometry uses this same scale.
        if frond_scale != 1. {
            age_scale *= frond_scale;
            radial *= frond_scale;
        }
        let rotation = DQuat::from_scaled_axis(DVec3::from_array(edit.rotation));
        let factor = edit.length
            * if matches!(o.shape, Shape::Blade { .. }) {
                s.leaf_length
            } else {
                1.
            };
        let mut final_points: Vec<_> = points
            .iter()
            .map(|p| {
                origin
                    + transform * (rotation * ((*p - points[0]) * age_scale) * factor)
                    + DVec3::from_array(edit.offset)
            })
            .collect();
        if development.is_some() && role == super::development::Role::AerialRoot {
            let ground = points.last().unwrap().y + edit.offset[1];
            let target = origin.y + (ground - origin.y) * expansion;
            let correction = target - final_points.last().unwrap().y;
            let count = final_points.len() - 1;
            for (i, p) in final_points.iter_mut().enumerate() {
                let u = i as f64 / count as f64;
                p.y += correction * u * u * (3. - 2. * u);
            }
        }
        if let Some(crown) = crown {
            let Shape::Axis { radius, .. } = o.shape else {
                unreachable!()
            };
            let lift = radius * crown.settings.neck_height * s.scale * age_scale.y;
            let base = final_points[0];
            let mut raised = Vec::new();
            raised.push(base);
            raised.extend(final_points.into_iter().map(|p| p + DVec3::Y * lift));
            let mut distances = vec![0.];
            for pair in raised.windows(2) {
                distances.push(distances.last().unwrap() + pair[0].distance(pair[1]));
            }
            let length = *distances.last().unwrap();
            let count = ((length / (lift / 4.).min(length / 32.)).ceil() as usize).clamp(16, 128);
            final_points = (0..=count)
                .map(|k| {
                    let d = length * k as f64 / count as f64;
                    let i = distances
                        .partition_point(|v| *v < d)
                        .saturating_sub(1)
                        .min(raised.len() - 2);
                    raised[i].lerp(
                        raised[i + 1],
                        (d - distances[i]) / (distances[i + 1] - distances[i]),
                    )
                })
                .collect();
        }
        super::wood_details::bend(
            recipe,
            o,
            &mut final_points,
            transform * (rotation * initial[0].n),
        );
        let steps = edit
            .wood_surface
            .as_ref()
            .map_or(steps, |s| s.samples as usize);
        let samples = frames(
            &final_points,
            transform * (rotation * initial[0].n),
            steps,
            o.twist,
        )?;
        let samples =
            super::deformation::apply(samples, &edit.deformation, recipe.source.seed, &o.id)?;
        let length = samples
            .windows(2)
            .map(|v| v[0].p.distance(v[1].p))
            .sum::<f64>();
        let (radius, width) = match o.shape {
            Shape::Axis { radius, .. } => (radius * s.scale * s.radius * edit.radius * radial, 0.),
            Shape::Blade {
                width, thickness, ..
            } => (
                thickness * s.scale * edit.radius * frond_scale * seasonal_scale / 2.,
                width
                    * s.scale
                    * s.leaf_width
                    * seasonal_scale
                    * frond_scale
                    * edit.width
                    * development.map_or(1., |a| a.leaf * expansion),
            ),
        };
        depths.push(depth);
        frond_scales.push(frond_scale);
        raw.insert(o.id.clone(), initial);
        lookup.insert(o.id.clone(), result.len());
        let section = super::roots::system_for(&recipe.source, &o.id).and_then(|system| {
            system.settings.buttress.as_ref().map(|form| {
                let stem = &result[lookup[&system.stem]];
                Arc::new(super::root_sections::Section {
                    form: form.clone(),
                    base: stem.samples[0].p,
                    stem_radius: stem.radius,
                    variation: 1.
                        + system.settings.irregularity
                            * (2. * hash(recipe.source.seed, &o.id) - 1.),
                })
            })
        });
        result.push(Pose {
            source,
            parent,
            insertion: o.insertion,
            samples,
            length,
            radius,
            radius_profile: edit.radius_profile.clone(),
            width,
            flare,
            stiffness,
            section,
            wood_surface: if !detailed_surfaces {
                None
            } else if recipe
                .living
                .as_ref()
                .is_some_and(|p| (6..=8).contains(&p.definition.version))
                && o.id == "stem"
            {
                let r = match o.shape {
                    Shape::Axis { radius, .. } => radius,
                    _ => unreachable!(),
                };
                let base = super::growth::sequoia_realistic::bole(r, recipe.source.seed);
                Some(Arc::new(
                    if let Some(profile) = recipe
                        .living
                        .as_ref()
                        .and_then(|p| p.definition.wood_volume.as_ref())
                    {
                        profile.apply(&base, r, recipe.source.seed)?
                    } else {
                        base
                    },
                ))
            } else {
                edit.wood_surface.clone().map(Arc::new)
            },
            surface_scale: match o.shape {
                Shape::Axis { radius: r, .. } => radius / r,
                _ => 1.,
            },
            flutes: None,
            patches: vec![],
        });
        if detailed_surfaces {
            super::wood_details::attach(recipe, result.last_mut().unwrap())?;
        }
    }
    let mut tree = Vec::with_capacity(result.len());
    for (i, p) in result.iter().enumerate() {
        tree.push(p.parent.map_or(i, |parent| tree[parent]));
    }
    for system in &recipe.source.root_systems {
        let Some(form) = system.settings.buttress.as_ref().filter(|f| f.fluting > 0.) else {
            continue;
        };
        let Some(stem) = result
            .iter()
            .position(|p| recipe.source.organs[p.source].id == system.stem)
        else {
            continue;
        };
        let angles = result
            .iter()
            .filter(|p| {
                p.parent == Some(stem)
                    && recipe.source.organs[p.source].connection == Connection::Basal
            })
            .map(|p| p.samples[0].t.z.atan2(p.samples[0].t.x))
            .collect();
        let field = Arc::new(super::root_sections::Flutes {
            form: form.clone(),
            base: result[stem].samples[0].p,
            radius: result[stem].radius,
            angles,
        });
        for (i, p) in result.iter_mut().enumerate() {
            if tree[i] == stem {
                p.flutes = Some(field.clone());
            }
        }
    }
    if result.is_empty() {
        return Err(invalid("Recipe excludes every botanical root"));
    }
    Ok(result)
}
struct PalmateContour {
    knots: Vec<(f64, f64)>,
    rounding: f64,
    valley_rounding: f64,
    extent: f64,
}
impl PalmateContour {
    fn new(outline: &Outline) -> Self {
        let Outline::Palmate {
            tips,
            spread,
            depth,
            rounding,
            valley_rounding,
            lengths,
        } = outline
        else {
            unreachable!()
        };
        let count = *tips as usize;
        let angles: Vec<_> = (0..count)
            .map(|i| -spread + 2. * spread * i as f64 / (count - 1) as f64)
            .collect();
        let h = 0.3;
        let mut knots = vec![(-PI, h), ((-PI + angles[0]) / 2., h * (1. - depth))];
        for i in 0..count {
            if i > 0 {
                knots.push((
                    (angles[i - 1] + angles[i]) / 2.,
                    lengths[i - 1].min(lengths[i]) * (1. - depth),
                ));
            }
            knots.push((angles[i], lengths[i]));
        }
        knots.push(((PI + angles[count - 1]) / 2., h * (1. - depth)));
        knots.push((PI, h));
        let mut result = Self {
            knots,
            rounding: *rounding,
            valley_rounding: *valley_rounding,
            extent: 1.,
        };
        result.extent = (0..=256)
            .map(|i| {
                let a = -PI + TAU * i as f64 / 256.;
                (a.sin() * result.radial(a)).abs()
            })
            .fold(0., f64::max);
        result
    }
    fn radial(&self, theta: f64) -> f64 {
        let (a, c) = self
            .knots
            .windows(2)
            .find(|k| theta <= k[1].0)
            .map(|k| (k[0], k[1]))
            .unwrap_or((
                self.knots[self.knots.len() - 2],
                self.knots[self.knots.len() - 1],
            ));
        let t = ((theta - a.0) / (c.0 - a.0)).clamp(0., 1.);
        let rise = |x: f64| {
            let n = x.powf(self.valley_rounding);
            n / (n + (1. - x).powf(self.rounding))
        };
        if c.1 >= a.1 {
            a.1 + (c.1 - a.1) * rise(t)
        } else {
            c.1 + (a.1 - c.1) * rise(1. - t)
        }
    }
    fn point(&self, r: f64, v: f64) -> (f64, f64) {
        let theta = PI * v;
        let radius = r * self.radial(theta);
        (
            theta.sin() * radius / (2. * self.extent),
            (0.3 + theta.cos() * radius) / 1.3,
        )
    }
}
fn blade_point(
    pose: &Pose,
    organ: &Organ,
    u: f64,
    v: f64,
    contour: Option<&PalmateContour>,
    surface: Option<&super::blade_surface::Surface>,
) -> (DVec3, f64) {
    let Shape::Blade {
        outline,
        fold,
        cup,
        width,
        ..
    } = &organ.shape
    else {
        unreachable!()
    };
    let (x, y) = match outline {
        Outline::Strip {
            base_power: a,
            tip_power: c,
        } => {
            let maximum = (a / (a + c)).powf(*a) * (c / (a + c)).powf(*c);
            (v * 0.5 * u.powf(*a) * (1. - u).powf(*c) / maximum, u)
        }
        Outline::Palmate { .. } => contour.unwrap().point(u, v),
        // A needle shoot's outline is its silhouette band, for bounds only.
        Outline::Needles { .. } => (v * 0.5, u),
    };
    let along = y.clamp(0., 1.);
    let f = pose.at(along);
    let x = x * pose.width * surface.map_or(1., |s| s.half_width(along, v));
    let relief = surface.map_or(0., |s| s.relief(along, v) * pose.width / width);
    (
        f.p + f.t * ((y - along) * pose.length)
            + f.n * x
            + f.b() * (fold * x.abs() + cup * x * x / pose.width + relief),
        along,
    )
}

struct Builder {
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    vertices: Vec<Vertex>,
    owners: Vec<usize>,
    keys: BTreeMap<String, u32>,
    flow_coordinates: BTreeMap<u32, [f32; 3]>,
}
impl Builder {
    fn new() -> Self {
        Self {
            positions: vec![],
            triangles: vec![],
            vertices: vec![],
            owners: vec![],
            keys: BTreeMap::new(),
            flow_coordinates: BTreeMap::new(),
        }
    }
    fn vertex(
        &mut self,
        organ: usize,
        pose: &Pose,
        u: f64,
        point: DVec3,
        key: String,
        recipe: &Recipe,
    ) -> Result<u32> {
        if let Some(index) = self.keys.get(&key) {
            return Ok(*index);
        }
        if self.positions.len() >= MAX_VERTICES
            || !point.is_finite()
            || point.abs().max_element() > 10000.
        {
            return Err(invalid("Botanical vertex budget/coordinates exceeded"));
        }
        let f = pose.at(u);
        let delta = recipe
            .manual
            .get(&key)
            .map(|v| f.vector(DVec3::from_array(*v)))
            .unwrap_or(DVec3::ZERO);
        let p = point + delta;
        let index = self.positions.len() as u32;
        self.positions.push(p.as_vec3().to_array());
        self.vertices.push(Vertex {
            organ,
            u,
            local: f.local(p - f.p),
            key: key.clone(),
        });
        self.keys.insert(key, index);
        Ok(index)
    }
    fn face(&mut self, a: u32, c: u32, d: u32, owner: usize) -> Result<()> {
        if self.triangles.len() >= MAX_TRIANGLES {
            return Err(invalid("Botanical triangle budget exceeded"));
        }
        let p = DVec3::from_array(self.positions[a as usize].map(f64::from));
        let q = DVec3::from_array(self.positions[c as usize].map(f64::from));
        let r = DVec3::from_array(self.positions[d as usize].map(f64::from));
        if (q - p).cross(r - p).length_squared() > 1e-24 {
            self.triangles.push([a, c, d]);
            self.owners.push(owner);
        }
        Ok(())
    }
}
fn surface_address(p: &Pose, recipe: &Recipe, u: f64, j: usize) -> String {
    let id = &recipe.source.organs[p.source].id;
    if let Some(key) = super::wood_details::feature_address(p, id, u, j) {
        return key;
    }
    if super::root_sections::shaped(p) {
        address(
            &format!("{id}:wall-v1:{}", super::root_sections::sides(p, recipe)),
            u,
            j,
        )
    } else {
        address(id, u, j)
    }
}
fn address(id: &str, u: f64, j: usize) -> String {
    format!("{id}@{:016x}/{j}", u.to_bits())
}
struct Joint {
    parent: usize,
    child: usize,
    lo: f64,
    hi: f64,
    start: f64,
    terminal: bool,
    peer: Option<(usize, f64)>,
    mesh: Option<crate::mesh_organic::MultiJunction>,
    basal: bool,
    root_ports: Vec<(usize, f64)>,
}
impl Joint {
    fn incoming(&self, organ: usize) -> Option<f64> {
        if self.basal {
            return if organ == self.parent {
                Some(self.lo)
            } else {
                self.root_ports
                    .iter()
                    .find(|(i, _)| *i == organ)
                    .map(|(_, u)| *u)
            };
        }
        if self.child == organ {
            Some(self.start)
        } else {
            self.peer.filter(|(i, _)| *i == organ).map(|(_, u)| u)
        }
    }
}
fn junctions(poses: &[Pose], recipe: &Recipe, skin: Option<&super::wood_bundle::Skin>) -> Result<Vec<Joint>> {
    let mut result: Vec<Joint> = vec![];
    for (child, p) in poses.iter().enumerate() {
        let Some(parent) = p.parent else {
            continue;
        };
        if skin.is_some_and(|s| s.axes[parent] || s.axes[child]) {continue;}
        if p.width > 0.
            || poses[parent].width > 0.
            || recipe.source.organs[p.source].connection != Connection::Graft
        {
            continue;
        }
        let parent_pose = &poses[parent];
        let r = parent_pose
            .radius_at(&recipe.source, p.insertion)
            .0
            .max(p.radius);
        let mut accepted = None;
        let mut reason = "Collar windows overlap a root or another branch".to_string();
        // Preserve existing valid joints, then search metric offsets on nonuniform curves.
        let legacy = [1.8, 2.5, 3.5, 5., 7.].into_iter().map(|f| (f, false, 1.));
        let metric = [1.8, 2.5, 3.5, 5., 7., 10., 14., 20., 28.]
            .into_iter()
            .flat_map(|f| {
                [0.6, 0.8, 1., 1.3, 1.7, 2.3]
                    .into_iter()
                    .map(move |ratio| (f, true, ratio))
            });
        for (factor, metric, child_ratio) in legacy.chain(metric) {
            let distance = r * factor;
            let lo = if metric {
                parent_pose.offset(p.insertion, -distance)
            } else {
                p.insertion - distance / parent_pose.length
            };
            let hi = if metric {
                parent_pose.offset(p.insertion, distance)
            } else {
                p.insertion + distance / parent_pose.length
            };
            let start = if metric {
                p.offset(0., distance * child_ratio)
            } else {
                distance / p.length
            };
            if lo <= 0.
                || hi >= 1.
                || start >= 0.8
                || result
                    .iter()
                    .any(|j| j.parent == parent && lo < j.hi && hi > j.lo)
                || result
                    .iter()
                    .any(|j| j.incoming(parent).is_some_and(|u| lo < u))
            {
                continue;
            }
            reason.clear();
            let collars = std::array::from_fn(|k| {
                let (pose, u, sign) = if k == 0 {
                    (parent_pose, lo, -1.)
                } else if k == 1 {
                    (parent_pose, hi, 1.)
                } else {
                    (p, start, 1.)
                };
                let f = pose.at(u);
                let (a, b) = pose.radius_at(&recipe.source, u);
                if (a - b).abs() > 1e-8 {
                    reason = "Continuous native junctions require circular woody sections".into();
                }
                crate::mesh_organic::Collar {
                    id: format!("port{k}"),
                    center: f.p.as_vec3().to_array(),
                    normal: (f.t * sign).as_vec3().to_array(),
                    radial: f.n.as_vec3().to_array(),
                    radius: a as f32,
                    samples: super::root_sections::sides(pose, recipe) as u8,
                }
            });
            if !reason.is_empty() {
                break;
            }
            match super::junction_flow::build(
                &collars,
                crate::mesh_organic::Options {
                    refinement_levels: super::junction_quality::level(
                        recipe,
                        [parent_pose.source, p.source],
                        1,
                    ),
                    relaxation_steps: 2,
                    ..Default::default()
                },
                parent_pose.at(p.insertion).p,
                super::junction_flow::strength(recipe, [parent_pose.source, p.source]),
            ) {
                Ok(mesh) => {
                    accepted = Some(Joint {
                        parent,
                        child,
                        lo,
                        hi,
                        start,
                        terminal: false,
                        peer: None,
                        mesh: Some(mesh.into()),
                        basal: false,
                        root_ports: vec![],
                    });
                    break;
                }
                Err(e) => reason = e.message,
            }
        }
        result.push(accepted.ok_or_else(||invalid(format!("Cannot fit continuous junction at {}: {}. Increase branch spacing/angle or reduce radii",recipe.source.organs[p.source].id,reason)))?);
    }
    // An ended parent has one incoming collar and two outgoing collars, rather
    // than the two parent collars of a lateral graft. A pruned sibling leaves
    // a two-port continuation; no intersecting/capped tubes are substituted.
    let mut forks: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, p) in poses.iter().enumerate() {
        if recipe.source.organs[p.source].connection == Connection::Fork {
            if skin.is_some_and(|s|s.axes[i] || s.axes[p.parent.unwrap()]) {continue;}
            forks.entry(p.parent.unwrap()).or_default().push(i);
        }
    }
    for (parent, children) in forks {
        let parent_pose = &poses[parent];
        let child = children[0];
        let peer = children.get(1).copied();
        let r = parent_pose
            .radius_at(&recipe.source, 1.)
            .0
            .max(poses[child].radius)
            .max(peer.map_or(0., |i| poses[i].radius));
        let mut accepted = None;
        let mut reason = "Insufficient space between neighboring collars".to_string();
        'search: for factor in [1.5, 2., 2.8, 4., 6., 9., 13.] {
            for ratio in [0.7, 1., 1.5, 2., 3.] {
                let lo = parent_pose.offset(1., -r * factor);
                let start = poses[child].offset(0., r * factor * ratio);
                let peer_start = peer.map(|i| poses[i].offset(0., r * factor * ratio));
                if lo <= 0.
                    || start >= 0.8
                    || peer_start.is_some_and(|u| u >= 0.8)
                    || result.iter().any(|j| j.parent == child && start >= j.lo)
                    || peer
                        .zip(peer_start)
                        .is_some_and(|(i, u)| result.iter().any(|j| j.parent == i && u >= j.lo))
                    || result.iter().any(|j| j.parent == parent && lo < j.hi)
                    || result
                        .iter()
                        .any(|j| j.incoming(parent).is_some_and(|u| lo <= u))
                {
                    continue;
                }
                let mut mesh = None;
                if let Some(other) = peer {
                    let ports = [
                        (parent, lo, -1.),
                        (child, start, 1.),
                        (other, peer_start.unwrap(), 1.),
                    ];
                    let mut circular = true;
                    let collars = std::array::from_fn(|k| {
                        let (i, u, sign) = ports[k];
                        let p = &poses[i];
                        let f = p.at(u);
                        let (a, b) = p.radius_at(&recipe.source, u);
                        circular &= (a - b).abs() < 1e-8;
                        crate::mesh_organic::Collar {
                            id: format!("port{k}"),
                            center: f.p.as_vec3().to_array(),
                            normal: (f.t * sign).as_vec3().to_array(),
                            radial: f.n.as_vec3().to_array(),
                            radius: a as f32,
                            samples: super::root_sections::sides(p, recipe) as u8,
                        }
                    });
                    if !circular {
                        return Err(invalid("Terminal forks require circular woody sections"));
                    }
                    match super::junction_flow::build(
                        &collars,
                        crate::mesh_organic::Options {
                            refinement_levels: super::junction_quality::level(
                                recipe,
                                [parent_pose.source, poses[child].source, poses[other].source],
                                1,
                            ),
                            relaxation_steps: 2,
                            ..Default::default()
                        },
                        parent_pose.at(1.).p,
                        super::junction_flow::strength(
                            recipe,
                            [parent_pose.source, poses[child].source, poses[other].source],
                        ),
                    ) {
                        Ok(m) => mesh = Some(m.into()),
                        Err(e) => {
                            reason = e.message;
                            continue;
                        }
                    }
                }
                accepted = Some(Joint {
                    parent,
                    child,
                    lo,
                    hi: 1.,
                    start,
                    terminal: true,
                    peer: peer.zip(peer_start),
                    mesh,
                    basal: false,
                    root_ports: vec![],
                });
                break 'search;
            }
        }
        result.push(accepted.ok_or_else(|| {
            invalid(format!(
                "Cannot fit terminal fork at {}: {reason}",
                recipe.source.organs[parent_pose.source].id
            ))
        })?);
    }
    for system in &recipe.source.root_systems {
        let Some(parent) = poses
            .iter()
            .position(|p| recipe.source.organs[p.source].id == system.stem)
        else {
            continue;
        };
        if skin.is_some_and(|s|s.axes[parent]) {continue;}
        let roots: Vec<_> = poses
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.parent == Some(parent)
                    && recipe.source.organs[p.source].connection == Connection::Basal
            })
            .map(|(i, _)| i)
            .collect();
        if roots.is_empty() {
            continue;
        }
        if super::root_sections::sides(&poses[parent], recipe)
            + roots
                .iter()
                .map(|i| super::root_sections::sides(&poses[*i], recipe))
                .sum::<usize>()
            > 160
        {
            return Err(invalid(
                "Root crown exceeds160 collar samples; lower sides or root count",
            ));
        }
        let p = &poses[parent];
        let r = p.radius;
        let mut accepted = None;
        let mut reason = "Insufficient crown collar spacing".to_string();
        let Shape::Axis {
            radius: source_radius,
            ..
        } = recipe.source.organs[p.source].shape
        else {
            unreachable!()
        };
        let height = super::development::state(recipe)?.map_or(1., |s| s.height);
        let preferred =
            source_radius * system.settings.neck_height * recipe.settings.scale * height / r;
        let preferred = preferred.max(
            system
                .settings
                .buttress
                .as_ref()
                .map_or(0., |f| f.height * 1.15),
        );
        let organic = recipe.source.version >= 7 && system.settings.buttress.is_some();
        let mut organic_reason = None;
        let mut quality = 0.;
        let mut heights = [
            preferred * 0.9,
            preferred * 0.75,
            preferred,
            0.7,
            1.,
            1.3,
            1.6,
            2.,
            2.5,
            3.,
        ]
        .to_vec();
        if organic {
            heights.extend([preferred * 1.15, preferred * 1.35, 4., 5., 6.]);
        }
        'crown: for up in heights {
            let u = p.offset(0., r * up);
            if u >= 0.8 || result.iter().any(|j| j.parent == parent && u >= j.lo) {
                continue;
            }
            for out in [1.15, 1.3, 1.6, 2., 2.5, 3., 3.8, 5., 7.] {
                let ports: Vec<_> = roots
                    .iter()
                    .map(|&i| (i, poses[i].offset(0., r * out)))
                    .collect();
                if ports
                    .iter()
                    .any(|(i, u)| *u >= 0.8 || result.iter().any(|j| j.parent == *i && *u >= j.lo))
                {
                    continue;
                }
                let mut collars = vec![];
                for (k, (i, v)) in std::iter::once((parent, u))
                    .chain(ports.iter().copied())
                    .enumerate()
                {
                    let q = &poses[i];
                    let f = q.at(v);
                    let (a, b) = q.radius_at(&recipe.source, v);
                    if (a - b).abs() > 1e-8 {
                        return Err(invalid("Basal crown requires circular root collars"));
                    }
                    collars.push(crate::mesh_organic::Collar {
                        id: format!("root{k}"),
                        center: f.p.as_vec3().to_array(),
                        normal: f.t.as_vec3().to_array(),
                        radial: f.n.as_vec3().to_array(),
                        radius: a as f32,
                        samples: super::root_sections::sides(q, recipe) as u8,
                    });
                }
                match crate::mesh_organic::junction_many(
                    &collars,
                    crate::mesh_organic::Options {
                        refinement_levels: super::junction_quality::level(
                            recipe,
                            std::iter::once(p.source).chain(roots.iter().map(|&i| poses[i].source)),
                            2,
                        ),
                        relaxation_steps: 2,
                        ..Default::default()
                    },
                ) {
                    Ok(mesh) => {
                        let mut candidate = Joint {
                            parent,
                            child: roots[0],
                            lo: u,
                            hi: u,
                            start: ports[0].1,
                            terminal: false,
                            peer: None,
                            mesh: Some(mesh),
                            basal: true,
                            root_ports: ports,
                        };
                        if organic {
                            match shape_joint(&mut candidate, poses, recipe) {
                                Ok(q) => {
                                    if q > quality {
                                        quality = q;
                                        accepted = Some(candidate);
                                    }
                                    if q >= 1. {
                                        break 'crown;
                                    }
                                    continue;
                                }
                                Err(e) => {
                                    organic_reason.get_or_insert(e.message.clone());
                                    reason = e.message;
                                    continue;
                                }
                            }
                        }
                        accepted = Some(candidate);
                        break 'crown;
                    }
                    Err(e) => reason = e.message,
                }
            }
        }
        result.push(accepted.ok_or_else(|| {
            invalid(format!(
                "Cannot fit root crown {}: {}",
                system.stem,
                organic_reason.unwrap_or(reason)
            ))
        })?);
    }
    for joint in &mut result {
        if joint.basal && recipe.source.version >= 7 && poses[joint.child].section.is_some() {
            continue;
        }
        shape_joint(joint, poses, recipe)?;
    }
    Ok(result)
}
fn shape_joint(joint: &mut Joint, poses: &[Pose], recipe: &Recipe) -> Result<f64> {
    let ports = joint_ports(joint);
    let fused = joint
        .mesh
        .as_ref()
        .is_some_and(|m| m.report.field.is_some());
    if !fused
        && !ports
            .iter()
            .any(|(i, _)| super::root_sections::shaped(&poses[*i]))
    {
        return Ok(1.);
    }
    if let Some(mesh) = &mut joint.mesh {
        let seed = if joint.basal && recipe.source.version >= 7 {
            Some(mesh.geometry.positions.clone())
        } else {
            None
        };
        let targets: Vec<Vec<_>> = ports
            .iter()
            .enumerate()
            .map(|(k, (i, u))| {
                let count = super::root_sections::sides(&poses[*i], recipe);
                (0..count)
                    .map(|slot| {
                        let angular = if k == 0 && !joint.basal {
                            (count - slot) % count
                        } else {
                            slot
                        };
                        super::root_sections::point(
                            &poses[*i],
                            &recipe.source,
                            *u,
                            TAU * angular as f64 / count as f64,
                        )
                    })
                    .collect()
            })
            .collect();
        let mut cuffs = vec![];
        if fused {
            let n = mesh.collar_vertices;
            for (k, boundary) in mesh.boundaries.iter().enumerate() {
                let (i, u) = ports[k];
                let pose = &poses[i];
                let count = boundary.vertices.len();
                for (slot, &vertex) in boundary.vertices.iter().enumerate() {
                    let outer =
                        DVec3::from_array(mesh.geometry.positions[vertex as usize].map(f64::from));
                    let inner_index = n + vertex as usize;
                    let inner =
                        DVec3::from_array(mesh.geometry.positions[inner_index].map(f64::from));
                    let guard = outer.distance(inner);
                    let inner_u = pose.offset(u, if k == 0 { guard } else { -guard });
                    let angular = if k == 0 { (count - slot) % count } else { slot };
                    cuffs.push((
                        inner_index,
                        super::root_sections::point(
                            pose,
                            &recipe.source,
                            inner_u,
                            TAU * angular as f64 / count as f64,
                        ),
                    ));
                }
            }
        }
        super::root_sections::deform_cuffs(mesh, &targets, &cuffs)?;
        if fused {
            let ends: Vec<_> = ports
                .iter()
                .map(|(i, _)| {
                    if *i == joint.parent {
                        if joint.terminal {
                            1.
                        } else {
                            poses[joint.child].insertion
                        }
                    } else {
                        0.
                    }
                })
                .collect();
            super::junction_flow::wood_mass(mesh, poses, &ports, &ends, recipe)?;
        }
        if let Some(seed) = seed {
            return super::root_crown::refine(mesh, &seed, poses, &ports, recipe);
        }
    }
    Ok(1.)
}
fn joint_ports(j: &Joint) -> Vec<(usize, f64)> {
    if j.basal {
        std::iter::once((j.parent, j.lo))
            .chain(j.root_ports.iter().copied())
            .collect()
    } else if j.terminal {
        std::iter::once((j.parent, j.lo))
            .chain(std::iter::once((j.child, j.start)))
            .chain(j.peer)
            .collect()
    } else {
        vec![(j.parent, j.lo), (j.parent, j.hi), (j.child, j.start)]
    }
}
fn tube(
    b: &mut Builder,
    pose: &Pose,
    collar: Option<collar::Port>,
    index: usize,
    recipe: &Recipe,
    joints: &[Joint],
    detail: Option<Detail>,
) -> Result<()> {
    let source = &recipe.source;
    // A plain round section within the tolerance needs only enough sides for
    // its polygon to stay within it; shaped and surfaced wood keeps its own.
    let plain = pose.wood_surface.is_none() && !super::root_sections::shaped(pose);
    // Tubes meeting a junction keep the ring the junction stitches to.
    let joined = collar.is_some_and(|port| port.sewn) || joints.iter().any(|j| {
        j.parent == index
            || j.child == index
            || j.incoming(index).is_some()
            || j.peer.is_some_and(|(p, _)| p == index)
            || j.root_ports.iter().any(|(p, _)| *p == index)
    });
    // A twig thinner than the tolerance with nothing growing from it is
    // left out; the opening it leaves in its parent is smaller still.
    if detail.is_some_and(|d| 2. * pose.radius <= d.tolerance)
        && !joints.iter().any(|j| j.parent == index)
        && pose.width == 0.
    {
        return Ok(());
    }
    // Rings along the axis may thin out either way: the junction rings are
    // kept below.
    let axial = detail.map(|d| d.tolerance).filter(|_| plain);
    let tolerance = axial.filter(|_| !joined);
    let sides = match tolerance {
        Some(e) => {
            let radius = pose.radius.max(1e-9);
            let needed = if e >= radius {
                3.
            } else {
                (std::f64::consts::PI / (1. - e / radius).acos()).ceil()
            };
            (needed as usize).clamp(3, super::root_sections::sides(pose, recipe))
        }
        None => super::root_sections::sides(pose, recipe),
    };
    let steps = pose
        .wood_surface
        .as_ref()
        .map_or(recipe.settings.axis_samples as usize, |s| {
            s.samples as usize
        });
    let incoming = joints.iter().find_map(|j| j.incoming(index));
    let start = incoming.or(collar.map(|port| port.start)).unwrap_or(0.);
    let end = joints
        .iter()
        .find(|j| j.parent == index && j.terminal)
        .map_or(1., |j| j.lo);
    let windows: Vec<_> = joints
        .iter()
        .filter(|j| j.parent == index && !j.basal)
        .map(|j| (j.lo, j.hi))
        .collect();
    if collar.is_some() && (incoming.is_some() || start >= end || windows.iter().any(|w| w.0 <= start)) {
        return Err(invalid("Branch collar overlaps another woody junction"));
    }
    // Keep exact collar parameters/addresses. A regular sample very close to
    // one can round to the same f32 ring: face() then drops collapsed triangles,
    // leaving two unstitched boundaries. Omit only that redundant grid sample.
    let scale = pose
        .samples
        .iter()
        .map(|f| f.p.abs().max_element() + pose.radius)
        .fold(1., f64::max);
    let clearance = 2. * f64::from(f32::EPSILON) * scale;
    let mut arc = Vec::with_capacity(pose.samples.len());
    arc.push(0.);
    for pair in pose.samples.windows(2) {
        arc.push(arc.last().unwrap() + pair[0].p.distance(pair[1].p));
    }
    let metric = |u: f64| {
        let x = u * (arc.len() - 1) as f64;
        let i = (x as usize).min(arc.len() - 2);
        arc[i] + (arc[i + 1] - arc[i]) * (x - i as f64)
    };
    let boundaries: Vec<_> = [start, end]
        .into_iter()
        .chain(windows.iter().flat_map(|(a, c)| [*a, *c]))
        .map(metric)
        .collect();
    let mut detail_coordinates = super::wood_details::coordinates(pose);
    // Radius landmarks describe anatomy, rather than optional display detail.
    // Preserve their rings even when an LOD lowers ordinary axial sampling.
    detail_coordinates.extend(pose.radius_profile.iter().map(|k| k[0]));
    detail_coordinates.sort_by(f64::total_cmp);
    detail_coordinates.dedup();
    let mut coordinates: Vec<_> = (0..=steps)
        .map(|i| i as f64 / steps as f64)
        .filter(|u| *u >= start && *u <= end && !windows.iter().any(|(a, c)| *u > *a && *u < *c))
        .filter(|u| {
            let s = metric(*u);
            !boundaries.iter().any(|b| (s - b).abs() < clearance)
                && !detail_coordinates
                    .iter()
                    .any(|b| (s - metric(*b)).abs() < clearance)
        })
        .collect();
    let mut previous_detail = None;
    for u in detail_coordinates {
        if u <= start || u >= end || windows.iter().any(|(a, c)| u > *a && u < *c) {
            continue;
        }
        let d = metric(u);
        if boundaries.iter().any(|b| (d - b).abs() < clearance)
            || previous_detail.is_some_and(|p: f64| (p - d).abs() < clearance)
        {
            continue;
        }
        coordinates.push(u);
        previous_detail = Some(d);
    }
    coordinates.push(start);
    coordinates.push(end);
    for (a, c) in &windows {
        coordinates.push(*a);
        if *c <= end {
            coordinates.push(*c);
        }
    }
    coordinates.sort_by(f64::total_cmp);
    coordinates.dedup();
    if let Some(e) = axial {
        let required: Vec<bool> = coordinates
            .iter()
            .map(|u| {
                *u == start
                    || *u == end
                    || windows.iter().any(|(a, c)| u == a || u == c)
            })
            .collect();
        let axis: Vec<_> = coordinates
            .iter()
            .map(|&u| (pose.at(u).p, pose.radius_at(source, u)))
            .collect();
        let kept = within_tolerance(coordinates.len() - 1, |a, c, k| {
            if required[k] {
                return false;
            }
            let t = (coordinates[k] - coordinates[a]) / (coordinates[c] - coordinates[a]);
            let (p, (ra, rb)) = axis[k];
            let lerp = |x: f64, y: f64| x + (y - x) * t;
            p.distance(axis[a].0.lerp(axis[c].0, t))
                + (ra - lerp(axis[a].1.0, axis[c].1.0))
                    .abs()
                    .max((rb - lerp(axis[a].1.1, axis[c].1.1)).abs())
                <= e
        });
        coordinates = kept.into_iter().map(|i| coordinates[i]).collect();
    }
    let flare = recipe.settings.wood_quality.is_some_and(|q| q != cable_network::TrunkQuality::Economy)
        && source.organs[pose.source].connection == Connection::Sheath
        && pose.parent.is_some() && pose.radius > 0.006 && collar.is_none();
    let reach = (6. * pose.radius / pose.length).min(0.36);
    if flare && detail.is_none() && !joined {
        for i in 1..=5 {
            let u=reach*i as f64/6.;
            if coordinates.iter().all(|&v| (metric(v)-metric(u)).abs()>clearance) {coordinates.push(u);}
        }
        coordinates.sort_by(f64::total_cmp);
    }
    let mut rings = vec![];
    for &u in &coordinates {
        let mut ring = vec![];
        for j in 0..sides {
            let theta = TAU * j as f64 / sides as f64;
            ring.push(b.vertex(
                index,
                pose,
                u,
                {
                    let point=super::root_sections::point(pose, source, u, theta);
                    if flare && !joined && u<reach {
                        let t = 1.-u/reach;
                        point + (point-pose.at(u).p)*(0.62*t*t)
                    } else {point}
                },
                surface_address(pose, recipe, u, j),
                recipe,
            )?);
        }
        rings.push(ring);
    }
    for i in 0..rings.len() - 1 {
        let mid = (coordinates[i] + coordinates[i + 1]) * 0.5;
        if windows.iter().any(|(a, c)| mid > *a && mid < *c) {
            continue;
        }
        for j in 0..sides {
            let k = (j + 1) % sides;
            if recipe.version >= 13 {
                let a = DVec3::from_array(b.positions[rings[i][j] as usize].map(f64::from));
                let c = DVec3::from_array(b.positions[rings[i + 1][j] as usize].map(f64::from));
                if (c - a).dot(pose.at(mid).t) <= 0. {
                    return Err(invalid(format!(
                        "Woody sweep folds back at {}: smooth the axis bend or use a junction volume",
                        source.organs[pose.source].id
                    )));
                }
            }
            b.face(rings[i][j], rings[i][k], rings[i + 1][k], index)?;
            b.face(rings[i][j], rings[i + 1][k], rings[i + 1][j], index)?;
        }
    }
    for (i, flip) in [(0, true), (rings.len() - 1, false)] {
        if (flip && (incoming.is_some() || collar.is_some_and(|port| port.sewn))) || (!flip && end < 1.) {
            continue;
        }
        let u = coordinates[i];
        let center = b.vertex(
            index,
            pose,
            u,
            super::root_sections::center(pose, source, u),
            surface_address(pose, recipe, u, 999),
            recipe,
        )?;
        for j in 0..sides {
            let k = (j + 1) % sides;
            let (a, c) = if flip {
                (rings[i][k], rings[i][j])
            } else {
                (rings[i][j], rings[i][k])
            };
            b.face(center, a, c, index)?;
        }
    }
    Ok(())
}
fn stitch(b: &mut Builder, j: &Joint, poses: &[Pose], recipe: &Recipe) -> Result<()> {
    let Some(mesh) = &j.mesh else {
        // Two-port skin after pruning one continuation. Align transported ring
        // phases by the shortest correspondence, retaining material addresses.
        let mut rings = vec![];
        for (organ, u) in [(j.parent, j.lo), (j.child, j.start)] {
            let p = &poses[organ];
            let sides = super::root_sections::sides(p, recipe);
            let mut ring = vec![];
            for k in 0..sides {
                let theta = TAU * k as f64 / sides as f64;
                ring.push(b.vertex(
                    organ,
                    p,
                    u,
                    super::root_sections::point(p, &recipe.source, u, theta),
                    surface_address(p, recipe, u, k),
                    recipe,
                )?);
            }
            rings.push(ring);
        }
        let sides = rings[0].len();
        if sides != rings[1].len() {
            return Err(invalid("Pruned root collar resolution mismatch"));
        }
        let shift = (0..sides)
            .min_by(|a, c| {
                let cost = |s: usize| {
                    (0..sides)
                        .map(|k| {
                            let p = glam::Vec3::from_array(b.positions[rings[0][k] as usize]);
                            p.distance_squared(glam::Vec3::from_array(
                                b.positions[rings[1][(k + s) % sides] as usize],
                            )) as f64
                        })
                        .sum::<f64>()
                };
                cost(*a).total_cmp(&cost(*c))
            })
            .unwrap();
        for k in 0..sides {
            let n = (k + 1) % sides;
            b.face(
                rings[0][k],
                rings[0][n],
                rings[1][(n + shift) % sides],
                j.parent,
            )?;
            b.face(
                rings[0][k],
                rings[1][(n + shift) % sides],
                rings[1][(k + shift) % sides],
                j.parent,
            )?;
        }
        return Ok(());
    };
    let mut map = vec![0; mesh.geometry.positions.len()];
    for k in 0..mesh.boundaries.len() {
        let (organ, u) = if j.basal {
            if k == 0 {
                (j.parent, j.lo)
            } else {
                j.root_ports[k - 1]
            }
        } else if k == 0 {
            (j.parent, j.lo)
        } else if j.terminal && k == 1 {
            (j.child, j.start)
        } else if j.terminal {
            j.peer.unwrap()
        } else if k == 1 {
            (j.parent, j.hi)
        } else {
            (j.child, j.start)
        };
        let pose = &poses[organ];
        let sides = mesh.boundaries[k].vertices.len();
        for (slot, &source) in mesh.boundaries[k].vertices.iter().enumerate() {
            let angular = if k == 0 && !j.basal {
                (sides - slot) % sides
            } else {
                slot
            };
            map[source as usize] = b.vertex(
                organ,
                pose,
                u,
                DVec3::from_array(mesh.geometry.positions[source as usize].map(f64::from)),
                surface_address(pose, recipe, u, angular),
                recipe,
            )?;
        }
    }
    // Interior points belong to this explicit joint domain. Changing a collar invalidates their addresses.
    let child_id = &recipe.source.organs[poses[j.child].source].id;
    let domain = if j.basal {
        let mut h = ring::digest::Context::new(&ring::digest::SHA256);
        h.update(b"root-crown-v1");
        h.update(&[recipe.settings.sides]);
        for tri in &mesh.geometry.triangles {
            for index in tri {
                h.update(&index.to_le_bytes());
            }
        }
        for (i, u) in &j.root_ports {
            let id = &recipe.source.organs[poses[*i].source].id;
            h.update(&(id.len() as u64).to_le_bytes());
            h.update(id.as_bytes());
            h.update(&u.to_bits().to_le_bytes());
        }
        h.update(&j.lo.to_bits().to_le_bytes());
        format!(
            "{}:root-crown:{}",
            recipe.source.organs[poses[j.parent].source].id,
            h.finish()
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )
    } else if j.terminal {
        let (other, u) = j.peer.unwrap();
        format!(
            "{child_id}:fork:{:016x}:{:016x}:{}:{:016x}",
            j.lo.to_bits(),
            j.start.to_bits(),
            recipe.source.organs[poses[other].source].id,
            u.to_bits()
        )
    } else {
        format!(
            "{child_id}:joint:{:016x}:{:016x}",
            j.lo.to_bits(),
            j.start.to_bits()
        )
    };
    let flow = super::junction_flow::strength(
        recipe,
        joint_ports(j).iter().map(|(i, _)| poses[*i].source),
    )
    .is_some();
    let domain = if flow
        || joint_ports(j)
            .iter()
            .any(|(i, _)| super::root_sections::shaped(&poses[*i]))
    {
        let mut h = ring::digest::Context::new(&ring::digest::SHA256);
        for boundary in &mesh.boundaries {
            h.update(&(boundary.vertices.len() as u64).to_le_bytes());
        }
        for tri in &mesh.geometry.triangles {
            for index in tri {
                h.update(&index.to_le_bytes());
            }
        }
        let topology = h
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        format!(
            "{domain}:{}:{}:{topology}",
            if flow { "flow-v1" } else { "wall-v1" },
            recipe.settings.sides
        )
    } else {
        domain
    };
    let domain = if j.basal && recipe.source.version >= 7 && poses[j.child].section.is_some() {
        format!("{domain}:valley-v1")
    } else {
        domain
    };
    for (i, point) in mesh
        .geometry
        .positions
        .iter()
        .enumerate()
        .skip(mesh.collar_vertices)
    {
        let u = if j.basal { j.lo } else { (j.lo + j.hi) * 0.5 };
        map[i] = b.vertex(
            j.parent,
            &poses[j.parent],
            u,
            DVec3::from_array(point.map(f64::from)),
            format!("{domain}:{i}"),
            recipe,
        )?;
    }
    for &[a, c, d] in &mesh.geometry.triangles {
        b.face(map[a as usize], map[c as usize], map[d as usize], j.parent)?;
    }
    if flow
        || recipe
            .settings
            .bark_material
            .as_ref()
            .is_some_and(super::surface::BarkMaterial::follows_axes)
    {
        let mut coordinates = vec![DVec3::ZERO; mesh.geometry.positions.len()];
        for boundary in &mesh.boundaries {
            for &i in &boundary.vertices {
                coordinates[i as usize] = DVec3::from_array(
                    wood_coordinate(&b.vertices[map[i as usize] as usize], poses, recipe)
                        .map(f64::from),
                );
            }
        }
        let mut adjacent = vec![BTreeSet::new(); coordinates.len()];
        for &[a, c, d] in &mesh.geometry.triangles {
            for (i, k) in [(a, c), (c, d), (d, a)] {
                adjacent[i as usize].insert(k as usize);
                adjacent[k as usize].insert(i as usize);
            }
        }
        let mut next = coordinates.clone();
        for _ in 0..160 {
            for i in mesh.collar_vertices..coordinates.len() {
                next[i] = adjacent[i].iter().map(|&k| coordinates[k]).sum::<DVec3>()
                    / adjacent[i].len() as f64;
            }
            std::mem::swap(&mut coordinates, &mut next);
        }
        for (i, q) in coordinates.iter().enumerate().skip(mesh.collar_vertices) {
            b.flow_coordinates.insert(map[i], q.as_vec3().to_array());
        }
    }
    Ok(())
}
fn wood_coordinate(v: &Vertex, poses: &[Pose], recipe: &Recipe) -> [f32; 3] {
    let p = &poses[v.organ];
    let angle = v.local.z.atan2(v.local.y);
    if recipe
        .settings
        .bark_material
        .as_ref()
        .is_some_and(super::surface::BarkMaterial::follows_axes)
    {
        return [
            (angle.sin() * p.radius) as f32,
            (v.u * p.length) as f32,
            (angle.cos() * p.radius) as f32,
        ];
    }
    if recipe.wood_details.is_some() {
        let a = p.wood_surface.as_ref().map_or(angle, |s| {
            let a = super::wood_details::grain_angle(s, &p.patches, v.u, angle);
            if recipe.version >= 13 {
                super::junction_flow::grain_angle(s, v.u, a)
            } else {
                a
            }
        }) - super::wood_details::root_profile(recipe, &recipe.source.organs[p.source].id)
            .map_or(0., |r| r.twist * v.u * p.length / recipe.settings.scale);
        [
            (a.sin() * p.radius) as f32,
            (v.u * p.length) as f32,
            (a.cos() * p.radius) as f32,
        ]
    } else {
        [
            (angle * p.radius) as f32,
            (v.u * p.length) as f32,
            v.local.z as f32,
        ]
    }
}
fn lamina(
    b: &mut Builder,
    pose: &Pose,
    index: usize,
    recipe: &Recipe,
    detail: Option<Detail>,
) -> Result<()> {
    let organ = &recipe.source.organs[pose.source];
    let Shape::Blade { outline, .. } = &organ.shape else {
        unreachable!()
    };
    if matches!(outline, Outline::Needles { .. }) {
        return needles(b, pose, index, recipe, detail);
    }
    let (nu, nv) = if matches!(outline, Outline::Palmate { .. }) {
        (4, 48)
    } else {
        (
            recipe.settings.blade_samples as usize,
            recipe.settings.blade_columns as usize,
        )
    };
    let contour = matches!(outline, Outline::Palmate { .. }).then(|| PalmateContour::new(outline));
    let surface = recipe
        .edits
        .get(&organ.id)
        .and_then(|e| e.blade_surface.as_ref());
    let u_at = |i: usize| {
        let raw = i as f64 / nu as f64;
        // A rounded beta tip has high curvature near its endpoints. Spend
        // the existing sample budget there instead of leaving a long spike.
        if recipe.version >= 13
            && matches!(outline, Outline::Strip { tip_power, .. } if *tip_power <= 0.5)
        {
            (1. - (std::f64::consts::PI * raw).cos()) * 0.5
        } else {
            raw
        }
    };
    let v_at = |i: usize, j: usize| {
        if i == 0 || (i == nu && !matches!(outline, Outline::Palmate { .. })) {
            0.
        } else if j == nv && matches!(outline, Outline::Palmate { .. }) {
            -1.
        } else {
            -1. + 2. * j as f64 / nv as f64
        }
    };
    // At a requested tolerance the generator keeps only the authored rows and
    // columns needed to stay within it, and a lamina thinner than the
    // tolerance becomes one two-sided sheet on its mid-surface.
    let tolerance = detail.map(|d| d.tolerance);
    let sheet = tolerance.is_some_and(|e| 2. * pose.radius <= e);
    // A leaf within a few tolerances of a point is drawn as one flat rhombus
    // from base to tip through its widest row.
    if let Some(e) = tolerance.filter(|_| sheet) {
        let point = |i: usize, j: usize| {
            blade_point(pose, organ, u_at(i), v_at(i, j), contour.as_ref(), surface)
        };
        let base = point(0, nv / 2).0;
        let tip = point(nu, nv / 2).0;
        let (widest, width) = (1..nu)
            .map(|i| (i, point(i, 0).0.distance(point(i, nv).0)))
            .fold((nu / 2, -1.), |a, b| if b.1 > a.1 { b } else { a });
        let size = base.distance(tip).max(width);
        if size <= RHOMBUS_LEAF * e {
            // Far from the eye a crown reads by coverage, not by leaf count:
            // keep a deterministic share of the small leaves and enlarge each
            // kept one so the crown's leaf area is preserved.
            let keep = (LEAF_KEEP * (size / e).powi(2)).clamp(1. / 16., 1.);
            let draw = organ.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
                (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
            });
            let draw = ((draw >> 11) as f64) / ((1u64 << 53) as f64);
            if draw >= keep {
                return Ok(());
            }
            let grow = keep.sqrt().recip();
            let middle = point(widest, nv / 2).0;
            let mut corner = |i: usize, j: usize, name: &str| {
                let (p, along) = point(i, j);
                let p = middle + (p - middle) * grow;
                b.vertex(
                    index,
                    pose,
                    along,
                    p,
                    format!("{}:leaf:rhombus:{name}", organ.id),
                    recipe,
                )
            };
            let a = corner(0, nv / 2, "base")?;
            let l = corner(widest, 0, "left")?;
            let t = corner(nu, nv / 2, "tip")?;
            let r = corner(widest, nv, "right")?;
            b.face(a, l, t, index)?;
            b.face(a, t, r, index)?;
            return Ok(());
        }
    }
    let (rows, columns): (Vec<usize>, Vec<usize>) = if let Some(e) = tolerance {
        let mid: Vec<Vec<DVec3>> = (0..=nu)
            .map(|i| {
                (0..=nv)
                    .map(|j| {
                        blade_point(pose, organ, u_at(i), v_at(i, j), contour.as_ref(), surface).0
                    })
                    .collect()
            })
            .collect();
        // Both ends of a strip close to a point: keep a row with width.
        let span = match detail.map_or(0, |d| d.flexible_segments) {
            0 => nu,
            n => nu.div_ceil(n).max(1),
        };
        let rows = within_tolerance(nu, |a, c, k| {
            if (a == 0 && c == nu) || c - a > span {
                return false;
            }
            let t = (u_at(k) - u_at(a)) / (u_at(c) - u_at(a));
            (0..=nv).all(|j| mid[k][j].distance(mid[a][j].lerp(mid[c][j], t)) <= e)
        });
        let columns = within_tolerance(nv, |a, c, k| {
            let t = (k - a) as f64 / (c - a) as f64;
            (0..=nu).all(|i| mid[i][k].distance(mid[i][a].lerp(mid[i][c], t)) <= e)
        });
        (rows, columns)
    } else {
        ((0..=nu).collect(), (0..=nv).collect())
    };
    let mut layers = vec![];
    for side in 0..if sheet { 1 } else { 2 } {
        let mut grid = vec![];
        for &i in &rows {
            let u = u_at(i);
            let mut row = vec![];
            for &j in &columns {
                let v = v_at(i, j);
                let (p, along) = blade_point(pose, organ, u, v, contour.as_ref(), surface);
                let f = pose.at(along);
                let offset = if sheet {
                    0.
                } else if side == 0 {
                    0.5
                } else {
                    -0.5
                };
                let key = format!(
                    "{}:leaf:{side}:{:016x}:{:016x}",
                    organ.id,
                    u.to_bits(),
                    v.to_bits()
                );
                row.push(b.vertex(
                    index,
                    pose,
                    along,
                    p + f.b() * (2. * pose.radius * offset),
                    key,
                    recipe,
                )?);
            }
            grid.push(row);
        }
        let (nu, nv) = (rows.len() - 1, columns.len() - 1);
        for i in 0..nu {
            for j in 0..nv {
                let [a, c, d, e] = [
                    grid[i][j],
                    grid[i + 1][j],
                    grid[i + 1][j + 1],
                    grid[i][j + 1],
                ];
                if side == 0 {
                    b.face(a, c, d, index)?;
                    b.face(a, d, e, index)?;
                } else {
                    b.face(a, d, c, index)?;
                    b.face(a, e, d, index)?;
                }
            }
        }
        layers.push(grid);
    }
    if sheet {
        return Ok(());
    }
    let (nu, nv) = (rows.len() - 1, columns.len() - 1);
    let mut edge = |a: u32, c: u32, d: u32, e: u32| -> Result<()> {
        b.face(a, c, d, index)?;
        b.face(a, d, e, index)
    };
    if matches!(outline, Outline::Palmate { .. }) {
        for j in 0..nv {
            edge(
                layers[0][nu][j],
                layers[1][nu][j],
                layers[1][nu][j + 1],
                layers[0][nu][j + 1],
            )?;
        }
    } else {
        for i in 0..nu {
            edge(
                layers[0][i][0],
                layers[1][i][0],
                layers[1][i + 1][0],
                layers[0][i + 1][0],
            )?;
            edge(
                layers[0][i + 1][nv],
                layers[1][i + 1][nv],
                layers[1][i][nv],
                layers[0][i][nv],
            )?;
        }
    }
    Ok(())
}
/// Kept needles per area-equivalent one: needles of a shoot overlap and
/// a lone strip reads thinner than its area, so a coarse shoot keeps more.
const NEEDLE_COVER: f64 = 1.5;
/// Tufts tried for a cored needle shoot, sparsest first: needles per needle
/// of its geometry (over the needles per fascicle, at least 1) and needle
/// width in texels of its card.
const NEEDLE_TUFTS: [(f64, f64); 6] = [(4., 1.5), (6., 2.), (8., 2.5), (12., 3.), (16., 3.5), (24., 4.5)];
/// Needle shoots draw their card up to this many times the usual length on
/// screen (see `FoliageCard::reach`).
const NEEDLE_CARD_REACH: f32 = 4.;
/// Fascicles of `pose`'s shoot, as (shoot fraction, needle index, direction).
fn needle_directions(pose: &Pose, outline: &Outline) -> Vec<(f64, u32, DVec3)> {
    let Outline::Needles {
        per_fascicle,
        spacing_m,
        start,
        angle_radians,
        spread_radians,
        ..
    } = *outline
    else {
        return vec![];
    };
    let span = pose.length * (1. - start);
    let count = ((span / spacing_m).floor() as usize).clamp(1, 4096);
    let mut out = Vec::with_capacity(count * per_fascicle as usize);
    for k in 0..count {
        let u = start + (1. - start) * (k as f64 + 0.5) / count as f64;
        let f = pose.at(u);
        // Golden-angle phyllotaxis of fascicles around the shoot.
        let around = k as f64 * 2.399_963_229_728_653;
        // Needles near the tip stand closer to the shoot, as in a new candle.
        let lean = angle_radians * (1. - 0.45 * ((u - start) / (1. - start)).powi(3));
        for j in 0..per_fascicle {
            let a = around
                + if per_fascicle > 1 {
                    spread_radians * (f64::from(j) / f64::from(per_fascicle - 1) - 0.5) * 2.
                } else {
                    0.
                };
            let side = f.n * a.cos() + f.b() * a.sin();
            out.push((u, u32::from(j) + k as u32 * u32::from(per_fascicle), (f.t * lean.cos() + side * lean.sin()).normalize()));
        }
    }
    out
}

/// Needles of a conifer shoot, each a thin two-sided tapered strip. Once
/// thinner than the tolerance a strip is widened to it, and once short against
/// it a deterministic share is kept, widened so the shoot's covered area is
/// preserved.
fn needles(
    b: &mut Builder,
    pose: &Pose,
    index: usize,
    recipe: &Recipe,
    detail: Option<Detail>,
) -> Result<()> {
    let organ = &recipe.source.organs[pose.source];
    let Shape::Blade { outline, .. } = &organ.shape else {
        unreachable!()
    };
    let Outline::Needles { droop, core, start, angle_radians, .. } = *outline else {
        unreachable!()
    };
    let length = pose.width;
    let radius = pose.radius.max(1e-5);
    let tolerance = detail.map(|d| d.tolerance);
    let flat = tolerance.is_some_and(|e| 2. * radius <= e);
    // A strip as wide as the tolerance stands for the needles it replaces:
    // keep the share whose widened strips cover the same area.
    let reach = length * angle_radians.sin() * core;
    let cored = core > 0.;
    // Up close every needle is its own blade, like a grass leaf: a toothed
    // core there reads as a saw. Generated levels are seen from metres away,
    // where a 2 mm needle is far under a pixel and vanishes, so they (and
    // the far leaf cards built from them) keep the core, or the crown reads
    // as bare branches.
    let core = if tolerance.is_some() { core } else { 0. };
    // A solid core already carries the shoot's mass; flat needles then
    // only fringe it.
    let fringe = if core > 0. { (1. - core).max(0.25) } else { 1. };
    let keep = tolerance
        .filter(|_| flat)
        .map_or(1., |e| (NEEDLE_COVER * 2. * radius / e * fringe).clamp(1. / 32., 1.));
    let widen = match tolerance.filter(|_| flat) {
        Some(e) => (e / (2. * radius)).min(NEEDLE_COVER * fringe / keep),
        None => 1.,
    }
    // In a cored species, widened needles read as broad leaves up close.
    .min(if cored { 2. } else { f64::INFINITY });
    if core > 0. {
        needle_core(b, pose, index, recipe, tolerance, (length, start, angle_radians, droop, core))?;
        // A smooth core is already as fine as the tolerance sees: its
        // needles would only cost triangles.
        if core_stations(pose, length, start, reach, tolerance) == 2 {
            return Ok(());
        }
    }
    for (u, j, dir) in needle_directions(pose, outline) {
        if keep < 1. {
            let draw = organ.id.bytes().chain(j.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
                (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
            });
            if ((draw >> 11) as f64) / ((1u64 << 53) as f64) >= keep {
                continue;
            }
        }
        let base = pose.at(u).p;
        // Sag toward the ground, strongest at the tip.
        let sag = DVec3::NEG_Y * (droop * length);
        let point = |s: f64| base + dir * (length * s) + sag * (s * s);
        let tangent = |s: f64| (dir * length + sag * (2. * s)).normalize();
        // A needle is a two-sided tapered strip. Strips turn by fascicle
        // around their own axis so a shoot reads full from every side.
        let t = tangent(0.5);
        let (s0, s1) = (bake_side(t), t.cross(bake_side(t)));
        let turn = f64::from(j) * 2.399_963_229_728_653;
        let side = s0 * turn.cos() + s1 * turn.sin();
        let key = |ring: usize, k: usize| format!("{}:needle:{j}:{ring}:{k}", organ.id);
        let w = radius * widen;
        let tip = b.vertex(index, pose, u, point(1.), key(9, 0), recipe)?;
        let mut v = [0u32; 4];
        for (n, (s, sign)) in [(0., -1.), (0., 1.), (0.55, 1.), (0.55, -1.)].into_iter().enumerate() {
            let taper = 1. - 0.4 * s;
            v[n] = b.vertex(index, pose, u, point(s) + side * (sign * w * taper), key(n, 1), recipe)?;
        }
        b.face(v[0], v[1], v[2], index)?;
        b.face(v[0], v[2], v[3], index)?;
        b.face(v[3], v[2], tip, index)?;
    }
    Ok(())
}
/// Stations of a needle core along its shoot: teeth one needle long, or
/// coarser once the tolerance passes them.
fn core_stations(pose: &Pose, length: f64, start: f64, reach: f64, tolerance: Option<f64>) -> usize {
    // Teeth deeper than the tolerance only; a coarser core is one smooth strip.
    if tolerance.is_some_and(|e| e >= 0.55 * reach) {
        return 2;
    }
    // Teeth overlap like the needles of a real shoot (several per length).
    let period = tolerance.map_or(0.8 * length, |e| (0.8 * length).max(2. * e));
    let teeth = ((pose.length * (1. - start) / period).ceil() as usize).clamp(1, 512);
    2 * teeth + 1
}
/// Solid toothed foliage along a needle shoot: two crossed strips whose
/// edges sweep forward like the needles and alternate full and inner reach.
fn needle_core(
    b: &mut Builder,
    pose: &Pose,
    index: usize,
    recipe: &Recipe,
    tolerance: Option<f64>,
    (length, start, angle, droop, core): (f64, f64, f64, f64, f64),
) -> Result<()> {
    let organ = &recipe.source.organs[pose.source];
    let reach = length * angle.sin() * core;
    let stations = core_stations(pose, length, start, reach, tolerance);
    let ahead = length * angle.cos() * 0.5;
    let frame = |i: usize| {
        let s = i as f64 / (stations - 1) as f64;
        let u = start + (1. - start) * s;
        (s, u, pose.at(u))
    };
    let sides = |f: &Frame| [f.n, -f.n, f.b(), -f.b()];
    if stations == 2 {
        // Coarse: two crossed smooth strips, tapering to the tip. Once the
        // tolerance passes the core's reach, a deterministic share of shoots
        // stays, widened to keep the covered area.
        let keep = tolerance.map_or(1., |e| (0.4 * reach / e).clamp(1. / 16., 1.));
        if keep < 1. {
            let draw = organ.id.bytes().fold(0x9e37_79b9_7f4a_7c15u64, |h, c| {
                (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
            });
            if ((draw >> 11) as f64) / ((1u64 << 53) as f64) >= keep {
                return Ok(());
            }
        }
        let reach = reach / keep;
        let mut rings = [[0u32; 4]; 2];
        for (i, ring) in rings.iter_mut().enumerate() {
            let (s, u, f) = frame(i);
            let h = reach * 0.75 * (1. - 0.7 * s);
            let at = f.p + f.t * ahead * 0.75 * (1. - s) + DVec3::NEG_Y * (droop * length * 0.75);
            for (k, side) in sides(&f).into_iter().enumerate() {
                ring[k] = b.vertex(index, pose, u, at + side * h, format!("{}:core:{i}:{k}", organ.id), recipe)?;
            }
        }
        for (a, c) in [(0, 1), (2, 3)] {
            b.face(rings[0][a], rings[0][c], rings[1][c], index)?;
            b.face(rings[0][a], rings[1][c], rings[1][a], index)?;
        }
        return Ok(());
    }
    // Fine: serrated crossed strips. A solid band along the shoot carries its
    // mass (a real shoot is an opaque bottle brush), and each tooth is one
    // triangle from the band's edge to a forward-swept tip.
    let mut valley: Option<(u32, [u32; 4])> = None;
    let mut tips: Option<[u32; 4]> = None;
    for i in 0..stations {
        let (s, u, f) = frame(i);
        if i % 2 == 0 {
            let at = b.vertex(index, pose, u, f.p, format!("{}:core:{i}:c", organ.id), recipe)?;
            let band = reach * 0.5 * (1. - 0.7 * s.powi(3));
            let mut edge = [0u32; 4];
            for (k, side) in sides(&f).into_iter().enumerate() {
                edge[k] = b.vertex(index, pose, u, f.p + side * band, format!("{}:core:{i}:e{k}", organ.id), recipe)?;
            }
            if let (Some((prev, prev_edge)), Some(tip)) = (valley, tips.take()) {
                for k in 0..4 {
                    b.face(prev, prev_edge[k], edge[k], index)?;
                    b.face(prev, edge[k], at, index)?;
                    b.face(prev_edge[k], tip[k], edge[k], index)?;
                }
            }
            valley = Some((at, edge));
        } else {
            let h = reach * (1. - 0.7 * s.powi(3));
            let at = f.p + f.t * ahead * (1. - s) + DVec3::NEG_Y * (droop * length);
            let mut tip = [0u32; 4];
            for (k, side) in sides(&f).into_iter().enumerate() {
                tip[k] = b.vertex(index, pose, u, at + side * h, format!("{}:core:{i}:{k}", organ.id), recipe)?;
            }
            tips = Some(tip);
        }
    }
    Ok(())
}
/// Coarse foliage masses: once cored shoots are smooth strips, the shoots
/// of one branch also share a solid puff filling their spread, so the crown
/// reads as clumped masses instead of scattered dots.
fn foliage_puffs(b: &mut Builder, poses: &[Pose], recipe: &Recipe, tolerance: f64) -> Result<()> {
    let mut groups: std::collections::BTreeMap<usize, (usize, DVec3, DVec3)> = Default::default();
    for (i, p) in poses.iter().enumerate() {
        let Some(parent) = p.parent else { continue };
        let Shape::Blade { outline: Outline::Needles { core, angle_radians, .. }, .. } =
            &recipe.source.organs[p.source].shape
        else {
            continue;
        };
        let reach = p.width * angle_radians.sin() * core;
        if *core <= 0. {
            continue;
        }
        let g = groups.entry(parent).or_insert((i, DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)));
        for f in &p.samples {
            g.1 = g.1.min(f.p - DVec3::splat(reach));
            g.2 = g.2.max(f.p + DVec3::splat(reach));
        }
    }
    // A jittered octahedron: eight faces, smooth normals pointing outward.
    const AXES: [DVec3; 6] = [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z];
    const FACES: [[usize; 3]; 8] =
        [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]];
    for (_, (i, lo, hi)) in groups {
        let pose = &poses[i];
        let organ = &recipe.source.organs[pose.source];
        let center = (lo + hi) * 0.5;
        // Shoots fill their box loosely; the puff sits inside it. Where the
        // shoots still show their teeth it stays deeper inside, a dark core
        // the eye does not see through.
        let reach = match &organ.shape {
            Shape::Blade { outline: Outline::Needles { core, angle_radians, .. }, .. } => {
                pose.width * angle_radians.sin() * core
            }
            _ => 0.,
        };
        // Where the shoots still show their teeth (near levels) the needles
        // themselves carry the mass: a solid puff would read as a faceted
        // stone among them.
        if tolerance < 0.55 * reach {
            continue;
        }
        let share = 0.7;
        let half = ((hi - lo) * 0.5 * share).max(DVec3::splat(tolerance * 0.5));
        let seed = organ.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
            (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
        });
        let mut v = [0u32; 6];
        for (k, axis) in AXES.iter().enumerate() {
            let jitter = 0.8 + 0.4 * (((seed >> (k * 8)) & 0xff) as f64 / 255.);
            let point = center + *axis * half * jitter;
            v[k] = b.vertex(i, pose, 0.5, point, format!("{}:puff:{k}", organ.id), recipe)?;
        }
        for [a, c, d] in FACES {
            b.face(v[a], v[c], v[d], i)?;
        }
    }
    Ok(())
}
fn bake_side(t: DVec3) -> DVec3 {
    let reference = if t.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
    t.cross(reference).normalize()
}
/// Greedy subset of the samples `0..=last`: from each kept sample, reach the
/// farthest one such that every skipped sample `k` passes `fits(a, c, k)`.
fn within_tolerance(last: usize, fits: impl Fn(usize, usize, usize) -> bool) -> Vec<usize> {
    let mut kept = vec![0];
    let mut a = 0;
    while a < last {
        let mut c = a + 1;
        while c < last && (a + 1..c + 1).all(|k| fits(a, c + 1, k)) {
            c += 1;
        }
        kept.push(c);
        a = c;
    }
    kept
}
fn bundle_skin(
    b: &mut Builder,
    skin: &super::wood_bundle::Skin,
    ports: &BTreeMap<usize, collar::Port>,
    poses: &[Pose],
    recipe: &Recipe,
) -> Result<()> {
    let mut surface = skin.mesh()?;
    if let Some(cfg) = &recipe.settings.cable_network {
        trunk::shape(&mut surface, poses, recipe, cfg)?;
    }
    if !ports.is_empty() {
        return collar::join(b, poses, recipe, ports, surface);
    }
    let mut indices = Vec::with_capacity(surface.positions.len());
    for (j, point) in surface.positions.into_iter().enumerate() {
        let (organ, u) = surface.sites[j];
        let index = b.vertex(
            organ,
            &poses[organ],
            u,
            point,
            surface.keys[j].clone(),
            recipe,
        )?;
        b.flow_coordinates.insert(index, surface.uv[j]);
        indices.push(index);
    }
    for face in surface.triangles {
        let [a, c, d] = face.map(|i| indices[i as usize]);
        b.face(a, c, d, b.vertices[a as usize].organ)?;
    }
    Ok(())
}

/// Share of leaves kept when a leaf is as large as the tolerance; smaller
/// leaves keep fewer, in proportion to their area.
const LEAF_KEEP: f64 = 2.;
/// Junctions of branches thinner than this many tolerances are not stitched
/// in a coarse level.
const LOOSE_JOINT: f64 = 2.;
/// A leaf no longer than this many tolerances is drawn as one rhombus.
const RHOMBUS_LEAF: f64 = 6.;
/// A geometric tolerance for a coarser representation baked by the same
/// generator from the same curves: every surface stays within `tolerance`
/// metres of the authored one, sampled from the authored grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detail {
    pub tolerance: f64,
    /// Segments a blade keeps along its length whatever its rest shape:
    /// grass bends at draw time (wind, gusts), so a nearly straight blade
    /// simplified to two segments would show its joints. 0 for none.
    pub flexible_segments: usize,
}
impl Detail {
    /// The recipe's own resolution controls raised to this tolerance: the
    /// wood skin's meshing error and cell, and the moss cushions' mesh edge.
    /// Pair it with `compile_with(.., Some(self))` for blades and plain axes,
    /// and with `compile_static_moss` for world moss on the coarser wood.
    pub fn recipe(&self, recipe: &Recipe) -> Recipe {
        let mut r = recipe.clone();
        let e = self.tolerance;
        if let Some(c) = r.settings.cable_network.as_mut() {
            if e >= c.cell_m / 8. {
                c.trunk_quality = cable_network::TrunkQuality::Economy;
            }
            c.error_m = c.error_m.max(e);
            c.cell_m = c.cell_m.max(8. * e);
            // Section structure finer than the level resolves is smoothed out,
            // so the cords still coarsen instead of refusing the level.
            c.wavelength_m = c.wavelength_m.max(4. * c.cell_m);
        }
        if let Some(relief) = r
            .settings
            .moss_layer
            .as_mut()
            .and_then(|m| m.relief.as_mut())
        {
            relief.mesh_edge_m = relief.mesh_edge_m.max(8. * e);
        }
        r
    }
}
pub fn compile(recipe: &Recipe) -> Result<Compiled> {
    compile_with(recipe, None)
}
pub fn compile_with(recipe: &Recipe, detail: Option<Detail>) -> Result<Compiled> {
    if detail.is_some_and(|d| !d.tolerance.is_finite() || d.tolerance < 0.) {
        return Err(invalid(
            "Botanical detail tolerance must be finite and non-negative",
        ));
    }
    let poses = poses(recipe)?;
    let age = super::development::state(recipe)?;
    let estimated = poses
        .iter()
        .map(|p| {
            if p.width == 0. {
                (p.wood_surface
                    .as_ref()
                    .map_or(recipe.settings.axis_samples as usize, |s| {
                        s.samples as usize
                    })
                    + 1
                    + p.patches.len() * 17)
                    * super::root_sections::sides(p, recipe)
                    + 2
            } else {
                if matches!(
                    recipe.source.organs[p.source].shape,
                    Shape::Blade {
                        outline: Outline::Palmate { .. },
                        ..
                    }
                ) {
                    386
                } else if let Shape::Blade {
                    outline: outline @ Outline::Needles { .. },
                    ..
                } = &recipe.source.organs[p.source].shape
                {
                    // No needle core at full detail: each needle is its own blade.
                    needle_directions(p, outline).len() * 5
                } else {
                    (recipe.settings.blade_samples as usize - 1)
                        * (recipe.settings.blade_columns as usize + 1)
                        * 2
                        + 4
                }
            }
        })
        .sum::<usize>();
    if estimated > MAX_VERTICES {
        return Err(invalid("Botanical preflight exceeds vertex budget"));
    }
    let skin = super::wood_bundle::Skin::new(&poses, recipe)?;
    let surface = super::surface::build(recipe, &poses, skin.as_ref())?;
    let mut joints = if skin.is_some() && !recipe.settings.cable_network.as_ref().is_some_and(|cfg|cfg.analytic_crown) {
        vec![]
    } else {
        junctions(&poses, recipe, skin.as_ref())?
    };
    // At a coarse tolerance a thin branch's junction is smaller than the error
    // allowed: draw it as a plain tube entering its parent, so both tubes can
    // coarsen instead of keeping every ring the junction stitched to.
    if let Some(d) = detail {
        joints.retain(|j| {
            j.basal || !j.root_ports.is_empty() || poses[j.child].radius > LOOSE_JOINT * d.tolerance
        });
    }
    let mut ports = BTreeMap::new();
    let mut builders = [Builder::new(), Builder::new()];
    for (i, p) in poses.iter().enumerate() {
        if p.width == 0. {
            if skin.as_ref().is_none_or(|s| !s.axes[i]) {
                // Both sides of a shared rim use the same arc-length station.
                let collar = recipe.settings.cable_network.as_ref().and_then(|cfg| {
                    let parent = &poses[p.parent?];
                    (cfg.branch_flare > 0.
                        && recipe.source.organs[parent.source].id == cfg.stem
                        && recipe.source.organs[p.source].connection != Connection::Basal)
                        .then(|| collar::Port::new(p, parent, recipe, cfg, detail))
                });
                if let Some(port) = collar.filter(|port| port.sewn) {
                    ports.insert(i, port);
                }
                tube(&mut builders[0], p, collar, i, recipe, &joints, detail)?;
            }
        } else {
            lamina(&mut builders[1], p, i, recipe, detail)?;
        }
    }
    if let Some(d) = detail {
        foliage_puffs(&mut builders[1], &poses, recipe, d.tolerance)?;
    }
    for joint in &joints {
        stitch(&mut builders[0], joint, &poses, recipe)?;
    }
    for builder in &mut builders {
        for (position, vertex) in builder.positions.iter_mut().zip(&mut builder.vertices) {
            let pose = &poses[vertex.organ];
            if let Some(field) = &pose.flutes {
                if !field.active(DVec3::from_array(position.map(f64::from)), 0.) {
                    continue;
                }
                let frame = pose.at(vertex.u);
                let edit = recipe
                    .manual
                    .get(&vertex.key)
                    .map_or(DVec3::ZERO, |v| frame.vector(DVec3::from_array(*v)));
                let point = field.warp(DVec3::from_array(position.map(f64::from)) - edit) + edit;
                *position = point.as_vec3().to_array();
                vertex.local = frame.local(point - frame.p);
            }
        }
    }
    if let Some(skin) = &skin {
        bundle_skin(&mut builders[0], skin, &ports, &poses, recipe)?;
    }
    if skin.is_none() {
        trunk::refine_axes(&mut builders[0], &poses, recipe, detail)?;
    }
    if builders.iter().map(|b| b.positions.len()).sum::<usize>() > MAX_VERTICES
        || builders.iter().map(|b| b.triangles.len()).sum::<usize>() > MAX_TRIANGLES
    {
        return Err(invalid("Botanical total mesh budget exceeded"));
    }
    let mut layer_document = meshes::Document::default();
    let mut deferred;
    let moss_recipe = if recipe.settings.moss_layer.as_ref().is_some_and(|m| m.world.is_some()) {
        deferred=recipe.clone();deferred.settings.moss_layer.as_mut().unwrap().coverage=0.; &deferred
    } else {recipe};
    let mut moss_layer = moss_layer::append(
        &builders[0],
        &builders[1],
        &poses,
        moss_recipe,
        skin.as_ref(),
        &mut layer_document,
        detail,
    )?;
    let mut anatomical_coordinates = surface.as_ref().map(|_| builders[0].positions.clone());
    if let Some(moss) = recipe
        .settings
        .surface
        .as_ref()
        .and_then(|s| s.moss.as_ref())
        && moss.coverage > 0.
    {
        let [wood, leaves] = &mut builders;
        if moss.thickness_m > 0. {
            let normals: Vec<_> = wood
                .positions
                .iter()
                .zip(&wood.vertices)
                .map(|(p, v)| {
                    skin.as_ref()
                        .filter(|s| s.axes[v.organ])
                        .map_or(glam::Vec3::ZERO, |s| {
                            s.normal_at(DVec3::from_array(p.map(f64::from))).as_vec3()
                        })
                })
                .collect();
            wood.positions =
                crate::materials::moss::displace(&wood.positions, &wood.triangles, moss, &normals)?;
            for (point, vertex) in wood.positions.iter().zip(&mut wood.vertices) {
                let frame = poses[vertex.organ].at(vertex.u);
                vertex.local = frame.local(DVec3::from_array(point.map(f64::from)) - frame.p);
            }
        }
        if let Some(rest) = &mut anatomical_coordinates {
            moss_growth::grow(
                wood,
                rest,
                &poses,
                recipe,
                moss,
                skin.as_ref(),
                (leaves.positions.len(), leaves.triangles.len()),
            )?;
        }
    }
    for key in recipe.manual.keys() {
        if !builders.iter().any(|b| b.keys.contains_key(key)) {
            return Err(invalid(format!(
                "Regeneration would lose adjusted material point: {key}"
            )));
        }
    }
    let mut document = meshes::Document::default();
    let mut vertices = [vec![], vec![]];
    let mut owners = [vec![], vec![]];
    for (i, b) in builders.into_iter().enumerate() {
        let id = recipe.parts()[i].clone();
        let geometry = meshes::Geometry {
            positions: b.positions,
            triangles: b.triangles,
            material_edge: None,
            material_coordinates: if i == 0
                && recipe
                    .settings
                    .bark_material
                    .as_ref()
                    .is_some_and(super::surface::BarkMaterial::follows_axes)
            {
                Some(
                    b.vertices
                        .iter()
                        .enumerate()
                        .map(|(index, v)| {
                            b.flow_coordinates
                                .get(&(index as u32))
                                .copied()
                                .unwrap_or_else(|| wood_coordinate(v, &poses, recipe))
                        })
                        .collect(),
                )
            } else if i == 0 && recipe.settings.bark_material.is_some() {
                None
            } else if i == 0 && surface.is_some() {
                anatomical_coordinates.take()
            } else if !b.flow_coordinates.is_empty()
                || recipe.wood_details.is_some()
                || recipe
                    .living
                    .as_ref()
                    .is_some_and(|p| (6..=8).contains(&p.definition.version))
            {
                Some(
                    b.vertices
                        .iter()
                        .enumerate()
                        .map(|(index, v)| {
                            let p = &poses[v.organ];
                            if i == 0 {
                                b.flow_coordinates
                                    .get(&(index as u32))
                                    .copied()
                                    .unwrap_or_else(|| wood_coordinate(v, &poses, recipe))
                            } else {
                                [(v.u * p.length) as f32, v.local.z as f32, v.local.y as f32]
                            }
                        })
                        .collect(),
                )
            } else {
                None
            },
        };
        // Empty foliage remains a tiny hidden placeholder so source ownership stays stable.
        let geometry = if geometry.positions.is_empty() {
            meshes::Geometry {
                positions: vec![[0.; 3], [0.00001, 0., 0.], [0., 0., 0.00001]],
                triangles: vec![[0, 1, 2]],
                material_edge: None, material_coordinates: None,
            }
        } else {
            geometry
        };
        document.assets.push(meshes::Asset {
            id: id.clone(),
            geometry: Arc::new(geometry),
            shading: meshes::Shading::Smooth,
            material: crate::materials::Material {
                pattern: if i == 0 {
                    recipe.settings.bark_pattern.map(|mut p| {
                        if let (Some(age), Some(profile)) =
                            (age, recipe.source.development.as_ref())
                        {
                            p.bump *= (1. + profile.bark_gain * age.maturity) as f32;
                        }
                        p
                    })
                } else {
                    recipe.settings.leaf_pattern.filter(|_| recipe.settings.broadleaf.is_none())
                },
                reflectance: Some(crate::materials::Reflectance {
                    roughness: if i == 0 { 0.85 } else { 0.62 },
                    f0: 0.03,
                    metallic: 0.,
                }),
                // Leaf blades are thin: sun behind them shows through.
                transmission: if i == 0 { 0. } else { recipe.settings.broadleaf.map_or(LEAF_TRANSMISSION, |m|m.transmission()) },
                ..Default::default()
            },
            rig: None,
            clips: vec![],
        });
        document.instances.push(meshes::Instance {
            id: id.clone(),
            asset: id,
            position: recipe.settings.position,
            rotation: [0., 0., 0., 1.],
            scale: 1.,
            color: if i == 0 {
                recipe.settings.bark_color
            } else {
                recipe.settings.leaf_color
            },
            playback: None,
            attachment: None,
        });
        vertices[i] = b.vertices;
        owners[i] = b.owners;
    }
    if recipe
        .living
        .as_ref()
        .is_some_and(|p| p.definition.version == 5)
    {
        let mut bark = crate::materials::library::Preset::Wood.recipe();
        bark.seed = recipe.source.seed as u32;
        bark.tile_size = [4., 60.];
        bark.height_m = 0.045;
        bark.base.color_roughness = [0.25, 0.12, 0.07, 0.95];
        bark.layers[0].frequency = [28, 2];
        bark.layers[0].target.color_roughness = [0.9, 0.58, 0.33, 0.88];
        bark.layers[1].target.color_roughness = [0.5, 0.29, 0.16, 0.95];
        document.assets[0].material = crate::materials::library::material(
            bark,
            crate::materials::library::Execution::Runtime,
        )?;
    }
    if let Some(surface) = surface {
        document.assets[0].material = crate::materials::Material {
            procedural: Some(Arc::new(surface)),
            ..Default::default()
        };
    }
    if let Some(bark) = &recipe.settings.bark_material {
        document.assets[0].material = crate::materials::Material {
            procedural: Some(bark.build()?),
            ..Default::default()
        };
    }
    document.assets[0].material.rain = Some(crate::materials::wet::Receiver::Bark);
    document.assets[1].material.rain = Some(crate::materials::wet::Receiver::Leaf);
    document.assets[1].material.season_color = recipe.settings.phenology.as_ref().and_then(|b|b.color());
    // Wood and leaves inside the crown see less sky than its open surface.
    // The crown is measured on the poses, so every level shares it.
    if let Some(shade) = crown_shade(&poses) {
        document.assets[0].material.foliage_shade = Some(shade);
        document.assets[1].material.foliage_shade = Some(shade);
    }
    // How the stems bend in the wind, from their thickness; worked out once
    // here so every level and the runtime only apply it.
    if let Some(wind) = plant_wind(&poses, recipe) {
        // Wood follows the wind-loaded stem and limbs. Leaf flutter and
        // shoot eddies should not distort the solid bark between them.
        document.assets[0].material.plant_wind = Some(crate::materials::PlantWind {
            flutter: 0.,
            tips: 0.,
            ..wind
        });
        document.assets[1].material.plant_wind = Some(wind);
        if recipe.version >= super::contact::RECIPE_VERSION {
            for (i, asset) in document.assets.iter_mut().enumerate() {
                asset.material.plant_contact = Some(recipe.settings.contact.crown(wind, i == 1));
            }
        }
    }
    super::reproduction::append(recipe, &poses, &mut document)?;
    if let Some(layer) = &mut moss_layer {
        layer.asset = document.assets.len();
        let bark = &document.assets[0].material;
        for coating in &mut layer_document.assets {
            super::moss_layer::inherit_support(&mut coating.material, bark);
        }
        document.assets.extend(layer_document.assets);
        document.instances.extend(layer_document.instances);
    }
    for asset in &mut document.assets {
        asset.material.shadows = recipe.settings.shadows;
    }
    document.validate()?;
    Ok(Compiled {
        moss_layer,
        document,
        poses,
        vertices,
        triangles_by_organ: owners,
        joints: joints.len(),
    })
}

/// Share of the light on a leaf's far side that passes through the blade.
const LEAF_TRANSMISSION: f32 = 0.35;
/// Fraction of open-sky light at the centre of a plant's foliage.
const CROWN_CORE_LIGHT: f32 = 0.4;
/// The ellipsoid holding a plant's leaf blades, from their posed axes.
fn crown_shade(poses: &[Pose]) -> Option<crate::materials::FoliageShade> {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = -lo;
    for pose in poses.iter().filter(|p| p.width > 0.) {
        for f in &pose.samples {
            lo = lo.min(f.p);
            hi = hi.max(f.p);
        }
    }
    let half = (hi - lo) * 0.5;
    // A plant whose leaves lie in a sheet has no volume to shade.
    if !(half.min_element() > 1e-3 && half.is_finite()) {
        return None;
    }
    let center = (lo + hi) * 0.5;
    Some(crate::materials::FoliageShade {
        center: center.as_vec3().to_array(),
        // Leaves reach a little past their axes: the open shell is the hull.
        radii: (half * 1.1).as_vec3().to_array(),
        core: CROWN_CORE_LIGHT,
    })
}
/// Green wood with sap, kg/m³ (the modulus is each organ's own).
const WOOD_DENSITY: f64 = 750.;
/// Air density times drag coefficient of porous foliage, over two (kg/m³).
const FOLIAGE_DRAG: f64 = 0.5 * 1.2 * 0.35;
/// A tapered stem bends this much more than a cylinder as thick as its base.
const TAPER_COMPLIANCE: f64 = 4.;
/// Plant wind from the stems: the trunk as a cantilever loaded by the
/// crown's drag at the crown's centre, limbs as cantilevers loaded along
/// their length by their foliage. Thicker stems bend less, as r⁴.
fn plant_wind(poses: &[Pose], recipe: &Recipe) -> Option<crate::materials::PlantWind> {
    let axis = |p: &Pose| matches!(recipe.source.organs[p.source].shape, Shape::Axis { .. });
    let (trunk_index, trunk) = poses.iter().enumerate().find(|(_, p)| p.parent.is_none() && axis(p))?;
    let base = trunk.samples.first()?.p;
    let height = trunk.length.max(0.1);
    let inertia = |r: f64| std::f64::consts::PI * r.powi(4) / 4.;
    // Crown: frontal area and the height its drag acts at.
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = -lo;
    for f in poses.iter().filter(|p| p.width > 0.).flat_map(|p| &p.samples) {
        lo = lo.min(f.p);
        hi = hi.max(f.p);
    }
    let (area, load_at) = if lo.x.is_finite() {
        let size = hi - lo;
        (std::f64::consts::FRAC_PI_4 * size.x.max(size.z) * size.y, ((lo.y + hi.y) * 0.5 - base.y).clamp(0.1, height))
    } else {
        (0.1 * height * height, 0.6 * height)
    };
    // Each stem's own wood: the species sets its modulus per organ, so a
    // fig's trunk can be stiff while its outer shoots still bend.
    let modulus = |p: &Pose| (recipe.source.organs[p.source].young * p.stiffness).clamp(1e6, 1e14);
    let ei = modulus(trunk) * inertia(trunk.radius.max(1e-3));
    let force = FOLIAGE_DRAG * area;
    // Deflection at the top under a point load at `load_at`, per (m/s)².
    let top = TAPER_COMPLIANCE * force * load_at * load_at * (3. * height - load_at) / (6. * ei);
    let crown = ((lo.y - base.y) / height).clamp(0., 0.95);
    let trunk_power = bend_power(trunk, recipe, crown);
    let trunk_rate = top / height.powf(trunk_power);
    // First bending mode of a cantilever, with the mean radius of a taper.
    let mode = |l: f64, r: f64, extra: f64, e: f64| {
        let mass = WOOD_DENSITY * std::f64::consts::PI * r * r + extra;
        0.56 * (e * inertia(r) / (mass * l.powi(4))).sqrt()
    };
    let trunk_hz = mode(height, 0.6 * trunk.radius, 0., modulus(trunk));
    // Limbs on the trunk: tip deflection over their horizontal reach².
    let mut limbs: Vec<(f64, f64, f64)> = poses
        .iter()
        .filter(|p| p.parent == Some(trunk_index) && axis(p) && p.length > 0.05)
        .filter_map(|p| {
            let (a, b) = (p.samples.first()?.p, p.samples.last()?.p);
            // A limb hanging straight down still swings out to its length.
            let reach = DVec3::new(b.x - a.x, 0., b.z - a.z).length().max(0.2 * (b - a).length()).max(0.05);
            let l = p.length;
            // Foliage along the limb: a band about a third of its length deep.
            let load = FOLIAGE_DRAG * 0.35 * l;
            let e = modulus(p);
            let tip = TAPER_COMPLIANCE * load * l.powi(3) / (8. * e * inertia(p.radius.max(1e-4)));
            let power = bend_power(p, recipe, 0.3);
            Some((tip / reach.powf(power), mode(l, 0.6 * p.radius.max(1e-4), 1.5, e), power))
        })
        .collect();
    limbs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (limb_rate, limb_hz, limb_power) = limbs.get(limbs.len() / 2).copied().unwrap_or((0., 1., 2.));
    // Shoots and leaves quiver a few millimetres per m/s.
    let flutter = if poses.iter().any(|p| p.width > 0.) { 0.004 } else { 0. };
    Some(crate::materials::PlantWind {
        base: base.as_vec3().to_array(),
        trunk: trunk_rate.min(1.) as f32,
        limb: limb_rate.min(1.) as f32,
        flutter,
        trunk_hz: trunk_hz.clamp(0.02, 20.) as f32,
        limb_hz: limb_hz.clamp(0.05, 50.) as f32,
        trunk_power: trunk_power as f32,
        limb_power: limb_power as f32,
        tips: if flutter > 0. { PLANT_TIPS } else { 0. },
    })
}
/// Outer shoots' chaotic motion as a share of their limb's bend.
const PLANT_TIPS: f32 = 0.15;
/// How a stem's bend grows along it, as the power of distance from its base:
/// the stem as a cantilever with its own taper and wood under a uniform load
/// on its outer part (from `loaded`, a share of its length). A uniform rod
/// gives about 2; a stem tapering to a thin tip bends more toward it, like a
/// fishing rod, and gives more.
fn bend_power(p: &Pose, recipe: &Recipe, loaded: f64) -> f64 {
    const STEPS: usize = 32;
    let l = p.length.max(1e-3);
    let a = loaded.clamp(0., 0.95) * l;
    let (mut theta, mut y, mut half) = (0., 0., 0.);
    let ds = l / STEPS as f64;
    for k in 0..STEPS {
        let s = (k as f64 + 0.5) * ds;
        let m = s.max(a);
        // Moment of the load beyond s about s.
        let moment = ((l - s).powi(2) - (m - s).powi(2)) * 0.5;
        let r = p.radius_at(&recipe.source, s / l).0.max(1e-5);
        theta += moment / r.powi(4) * ds;
        y += theta * ds;
        if k + 1 == STEPS / 2 {
            half = y;
        }
    }
    if half <= 0. || y <= 0. {
        return 2.;
    }
    (y / half).log2().clamp(1.5, 4.5)
}
/// Derive only a static coating from already placed source-local surfaces.
/// No trunk/branch/leaf regeneration or synthetic skeletal bindings are used.
pub fn compile_static_moss(recipe:&Recipe, wood:&meshes::Geometry, foliage:Option<&meshes::Geometry>, scale:f32) -> Result<meshes::Asset> {
    compile_static_moss_with(recipe, wood, foliage, scale, None)
}
/// World moss on a level's wood, resolved only as finely as `detail`.
pub fn compile_static_moss_with(recipe:&Recipe, wood:&meshes::Geometry, foliage:Option<&meshes::Geometry>, scale:f32, detail:Option<Detail>) -> Result<meshes::Asset> {
    recipe.validate()?;wood.validate()?;
    let builder=|g:Option<&meshes::Geometry>| {let mut b=Builder::new();
        if let Some(g)=g {b.positions=g.positions.iter().map(|p|p.map(|v|v*scale)).collect();b.triangles=g.triangles.clone();} b};
    let wood=builder(Some(wood));let foliage=builder(foliage);
    let mut document=meshes::Document::default();
    moss_layer::append(&wood,&foliage,&[],recipe,None,&mut document,detail)?;
    let mut asset=document.assets.pop().ok_or_else(||invalid("A moss layer is required for static coating preparation"))?;
    // Material coordinates stay in metric local space for fixed world texel size.
    let geometry=Arc::make_mut(&mut asset.geometry);
    for p in &mut geometry.positions {*p=p.map(|v|v/scale);}
    // Clipping and cushion subdivision can create a sliver that collapses
    // after the final f32 displacement/scale conversion. It has no represented
    // surface area: omit precisely those faces, without removing small valid
    // triangles or changing the support, material coordinates or other bakes.
    let before=geometry.triangles.len();
    geometry.triangles.retain(|t| {
        let [a,b,c]=t.map(|i|glam::Vec3::from_array(geometry.positions[i as usize]));
        (b-a).cross(c-a).length_squared()>0.
    });
    if geometry.triangles.len()!=before {
        eprintln!("World moss: omitted {} zero-area f32 faces after final displacement",before-geometry.triangles.len());
    }
    asset.validate()?;
    Ok(asset)
}

/// One leaf-bearing organ of a species, drawn from a single geometry: every
/// leaf or shoot of that organ, on every individual, is a copy of it placed
/// by position, rotation and scale.
#[derive(Clone)]
pub struct FoliageTemplate {
    /// Leaf or shoot of unit length along +x, its first frame's normal on +y.
    pub geometry: meshes::Geometry,
    /// The same leaf as seen from metres away, in the same frame: shoots of
    /// needles add the solid core that carries their mass once each needle
    /// is under a pixel. Plant images are taken from it.
    pub distant: meshes::Geometry,
    /// Needle shoots only: the shoot as loose needles with no core (a toothed
    /// core reads as a saw), denser and wider from one to the next. Empty
    /// for other leaves, whose card is taken from `geometry`.
    pub tufts: Vec<meshes::Geometry>,
    /// How much longer on screen copies keep drawing the card (see
    /// `FoliageCard::reach`).
    pub card_reach: f32,
    /// Per copy: position and scale, then rotation (quaternion xyzw), in the
    /// plant's frame.
    pub placements: Vec<[f32; 8]>,
}
/// The species' leaf geometries and where each copy goes on this individual.
/// The copy of median length is the model; every other copy keeps only its
/// base frame and length, so its own curvature and needle count give way to
/// the model's.
pub fn foliage_templates(recipe: &Recipe, poses: &[Pose]) -> Result<Vec<FoliageTemplate>> {
    // Organs are per instance; leaves of one kind share the blade's form
    // (fold, cup, outline) and differ only in size, which the copy's scale
    // carries.
    let mut organs = BTreeMap::<String, Vec<usize>>::new();
    for (i, p) in poses.iter().enumerate() {
        if p.width > 0. && p.length > 0.
            && let Shape::Blade { fold, cup, outline, .. } = &recipe.source.organs[p.source].shape
        {
            let key = if recipe.settings.broadleaf.is_some() {
                String::new()
            } else {
                serde_json::to_string(&(fold, cup, outline)).map_err(|e| invalid(e.to_string()))?
            };
            organs.entry(key).or_default().push(i);
        }
    }
    let mut out = vec![];
    for members in organs.values() {
        let placements = members
            .iter()
            .map(|&i| {
                let q = &poses[i];
                let f = q.at(0.);
                let rotation = DQuat::from_mat3(&DMat3::from_cols(f.t, f.n, f.b())).normalize();
                [f.p.x as f32, f.p.y as f32, f.p.z as f32, q.length as f32,
                 rotation.x as f32, rotation.y as f32, rotation.z as f32, rotation.w as f32]
            }).collect();
        if let Some(model) = recipe.settings.broadleaf {
            out.push(FoliageTemplate {
                geometry: model.geometry(true),
                distant: model.geometry(false),
                tufts: vec![],
                card_reach: 1.,
                placements,
            });
            continue;
        }
        let mut by_length = members.clone();
        by_length.sort_by(|a, b| poses[*a].length.total_cmp(&poses[*b].length));
        let model = by_length[by_length.len() / 2];
        // Use a species frame for needles, independent of the median
        // placement's bend, seed and position (including f32 rounding).
        let mut canonical;
        let pose = if let Some([length, width, diameter]) = recipe.settings.needle_model_m
            && matches!(recipe.source.organs[poses[model].source].shape,
                Shape::Blade { outline: Outline::Needles { .. }, .. })
        {
            canonical = poses[model].clone();
            canonical.samples = vec![
                Frame { p: DVec3::ZERO, t: DVec3::X, n: DVec3::Y },
                Frame { p: DVec3::X * length, t: DVec3::X, n: DVec3::Y },
            ];
            canonical.length = length;
            canonical.width = width;
            canonical.radius = 0.5 * diameter;
            &canonical
        } else {
            &poses[model]
        };
        let base = pose.at(0.);
        let leaf = |detail: Option<Detail>| -> Result<meshes::Geometry> {
            let mut b = Builder::new();
            lamina(&mut b, pose, model, recipe, detail)?;
            Ok(meshes::Geometry {
                positions: b
                    .positions
                    .iter()
                    .map(|p| (base.local(DVec3::from_array(p.map(f64::from)) - base.p) / pose.length).as_vec3().to_array())
                    .collect(),
                triangles: b.triangles,
                material_coordinates: None,
                material_edge: None,
            })
        };
        let geometry = leaf(None)?;
        if geometry.triangles.is_empty() {
            continue;
        }
        // A tolerance far under a needle's width keeps every needle and
        // adds the core generated levels draw.
        let distant = leaf(Some(Detail { tolerance: 1e-4, flexible_segments: 0 }))?;
        // Needle shoots: tufts of needles of growing density and width, for
        // the caller to pick the first that covers as much as the distant
        // shoot. Copies draw the chosen tuft as their geometry up close and
        // as their card farther out, so a shoot is as full near as far.
        let mut card_reach = 1.;
        let mut tufts = vec![];
        if let Shape::Blade { outline: Outline::Needles { core, per_fascicle, .. }, .. } =
            recipe.source.organs[pose.source].shape
            && core > 0.
        {
            card_reach = NEEDLE_CARD_REACH;
            let fascicle = f64::from(per_fascicle);
            for (density, width) in NEEDLE_TUFTS {
                let mut bare = recipe.clone();
                if let Shape::Blade { outline: Outline::Needles { core, spacing_m, .. }, .. } =
                    &mut Arc::make_mut(&mut bare.source).organs[pose.source].shape
                {
                    *core = 0.;
                    *spacing_m /= (density / fascicle).max(1.);
                }
                // Width in texels of the card's image, 128 along the shoot.
                let mut wide = pose.clone();
                wide.radius = pose.radius.max(0.5 * width * pose.length / 128.);
                let mut b = Builder::new();
                lamina(&mut b, &wide, model, &bare, None)?;
                tufts.push(meshes::Geometry {
                    positions: b
                        .positions
                        .iter()
                        .map(|p| (base.local(DVec3::from_array(p.map(f64::from)) - base.p) / pose.length).as_vec3().to_array())
                        .collect(),
                    triangles: b.triangles,
                    material_coordinates: None,
                    material_edge: None,
                });
            }
        }
        out.push(FoliageTemplate { geometry, distant, tufts, card_reach, placements });
    }
    Ok(out)
}
