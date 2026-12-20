//! Species rules have no authored paths. A keyed seed builds a complete individual
//! once; chronological snapshots and editing continue through the normal baker.
use super::*;
use std::f64::consts::{PI, TAU};

pub const SCENE_VERSION: u32 = 134;
pub const PROFILE_VERSION: u16 = 2;
pub const MAX_PROFILE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}
impl Range {
    pub fn fixed(v: f64) -> Self {
        Self { min: v, max: v }
    }
    pub fn validate(self) -> Result<()> {
        if !self.min.is_finite() || !self.max.is_finite() || self.min > self.max {
            return Err(invalid("Species range must be finite and ordered"));
        }
        Ok(())
    }
    fn draw(self, seed: u64, key: &str, salt: u64) -> f64 {
        self.min + (self.max - self.min) * random(seed, key, salt)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Count {
    pub min: u16,
    pub max: u16,
}

/// Scalar gain by insertion along the immediate parent (e.g. compound leaflets).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub keys: Vec<[f64; 2]>,
}
impl Default for Envelope {
    fn default() -> Self {
        Self {
            keys: vec![[0., 1.], [1., 1.]],
        }
    }
}
impl Envelope {
    fn validate(&self) -> Result<()> {
        if self.keys.len() < 2
            || self.keys.len() > 64
            || self.keys.first().unwrap()[0] != 0.
            || self.keys.last().unwrap()[0] != 1.
            || self
                .keys
                .iter()
                .any(|k| !k[0].is_finite() || !k[1].is_finite() || k[1] <= 0.)
            || self.keys.windows(2).any(|k| k[0][0] >= k[1][0])
        {
            return Err(invalid(
                "Species envelope requires ordered0..1 keys and positive gains",
            ));
        }
        Ok(())
    }
    fn at(&self, u: f64) -> f64 {
        let i = self
            .keys
            .partition_point(|k| k[0] < u)
            .clamp(1, self.keys.len() - 1);
        let [a, b] = [self.keys[i - 1], self.keys[i]];
        let t = ((u - a[0]) / (b[0] - a[0])).clamp(0., 1.);
        a[1] + (b[1] - a[1]) * t * t * (3. - 2. * t)
    }
}

/// One population per eligible parent; parent rules precede children. Shape is
/// a reusable organ type, never a stored curve or a particular tree's skeleton.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub parent: Option<String>,
    pub count: Count,
    pub insertion: Range,
    pub length_m: Range,
    /// Multipliers on shape dimensions; woody children additionally follow the
    /// sampled parent radius when parent_radius_ratio is present.
    pub size: Range,
    pub parent_radius_ratio: Option<Range>,
    /// Eligibility of the tapered adult support at insertion; thin terminals
    /// stop branching instead of creating unrepresentable woody junctions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_radius_m: Option<Range>,
    pub inclination_radians: Range,
    /// Optional inclination distribution around the plant's upright axis.
    /// Parent-relative angles still supply the horizontal heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upright_inclination_radians: Option<Range>,
    pub azimuth_step: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azimuth_phase: Option<Range>,
    pub azimuth_jitter: f64,
    pub insertion_jitter: f64,
    /// Organs per whorl: children are inserted in rings at one height, spread
    /// evenly around the parent (conifer branch tiers). Absent: one per height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whorl: Option<u16>,
    /// Full range in radians of independent variation in each tier's angular step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whorl_step_jitter: Option<f64>,
    /// Fraction of one tier interval available to stagger individual insertions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whorl_spread: Option<f64>,
    pub curvature: f64,
    pub torsion: f64,
    /// Signed bend toward world up; negative values droop.
    pub tropism: f64,
    /// Persistent rest curvature before descendants are placed. Absent preserves
    /// the original version-1 oscillator and its source coordinates exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_curve: Option<RestCurve>,
    pub shape: Shape,
    pub connection: Connection,
    pub taper_power: f64,
    pub density: f64,
    pub young: f64,
    pub shear: f64,
    pub born_years: Range,
    pub expansion_years: f64,
    pub role: development::Role,
    #[serde(default)]
    pub length_envelope: Envelope,
    #[serde(default)]
    pub width_envelope: Envelope,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestCurve {
    /// Existing material-frame curvature field, in radians/metre; not vertex noise.
    pub field: deformation::Deformation,
    /// Keyed per-organ gain, independent of age, placement and tessellation.
    pub strength: Range,
    /// Vary handedness without turning a population into a uniform spiral.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror_binormal: bool,
}
impl RestCurve {
    fn validate(&self) -> Result<()> {
        self.field.validate()?;
        self.strength.validate()?;
        if self.strength.min < 0. {
            return Err(invalid("Rest-curve strength must be nonnegative"));
        }
        // Validate the largest configured gain before generating any population.
        self.scaled(self.strength.max).validate()
    }
    fn scaled(&self, gain: f64) -> deformation::Deformation {
        let mut field = self.field.clone();
        field.base = field.base.map(|v| v * gain);
        field.tip = field.tip.map(|v| v * gain);
        field.twist *= gain;
        field.sag *= gain;
        field.tropism *= gain;
        field.irregularity *= gain;
        field
    }
    fn apply(&self, path: &mut Vec<[f64; 3]>, normal: DVec3, seed: u64, id: &str) -> Result<()> {
        let gain = self.strength.draw(seed, id, 13);
        let points: Vec<_> = path.iter().copied().map(DVec3::from_array).collect();
        let base = bake::frames(&points, normal, 32, 0.)?;
        let mut field = self.scaled(gain);
        if self.mirror_binormal && random(seed, id, 15) < 0.5 {
            field.base[1] = -field.base[1];
            field.tip[1] = -field.tip[1];
            field.twist = -field.twist;
        }
        let curved = deformation::apply(base, &field, seed, id)?;
        // Store a bounded source curve, rather than leaving deformation in the
        // renderer or applying it after child attachment. Uniform arc sampling
        // keeps the source's existing 33-control-point budget.
        let mut distances = vec![0.; curved.len()];
        for i in 1..curved.len() {
            distances[i] = distances[i - 1] + curved[i - 1].p.distance(curved[i].p);
        }
        let total = *distances.last().unwrap();
        if !total.is_finite() || total <= 0. {
            return Err(invalid("Rest curve must have finite positive length"));
        }
        let mut segment = 0;
        *path = (0..=32)
            .map(|i| {
                let distance = total * f64::from(i) / 32.;
                while segment + 2 < curved.len() && distances[segment + 1] < distance {
                    segment += 1;
                }
                let t = ((distance - distances[segment])
                    / (distances[segment + 1] - distances[segment]))
                    .clamp(0., 1.);
                curved[segment].p.lerp(curved[segment + 1].p, t).to_array()
            })
            .collect();
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootRule {
    pub stem_rule: String,
    pub settings: roots::Settings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u16,
    pub id: String,
    pub name: String,
    pub rules: Vec<Rule>,
    pub roots: Vec<RootRule>,
    pub development: development::Profile,
    pub settings: Settings,
    /// Coupled whole-individual stature, separate from per-organ variation.
    pub stature: Range,
    pub diameter: Range,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Individual {
    pub profile: Arc<Profile>,
    pub seed: u64,
    #[serde(default)]
    pub layout_trial: u8,
}

fn random(seed: u64, key: &str, salt: u64) -> f64 {
    let mut h = seed ^ salt.wrapping_mul(0x9e3779b97f4a7c15);
    for b in key.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
fn length(o: &Organ) -> f64 {
    o.path
        .windows(2)
        .map(|p| DVec3::from_array(p[0]).distance(DVec3::from_array(p[1])))
        .sum()
}
fn radius(shape: &Shape) -> f64 {
    match shape {
        Shape::Axis { radius, .. } => *radius,
        Shape::Blade { width, .. } => *width * 0.5,
    }
}
fn shape_scale(shape: &mut Shape, amount: f64) {
    match shape {
        Shape::Axis { radius, .. } => *radius *= amount,
        Shape::Blade {
            width, thickness, ..
        } => {
            *width *= amount;
            *thickness *= amount;
        }
    }
}
fn frame(o: &Organ, u: f64) -> bake::Frame {
    let mut points = [DVec3::ZERO; 33];
    for (to, from) in points.iter_mut().zip(&o.path) {
        *to = DVec3::from_array(*from);
    }
    let (p, t) = bake::curve(&points[..o.path.len()], u);
    bake::Frame {
        p,
        t,
        n: bake::normal(t, DVec3::from_array(o.normal)),
    }
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        if !(1..=PROFILE_VERSION).contains(&self.version)
            || !identifier(&self.id)
            || self.name.len() > 128
            || self.rules.is_empty()
            || self.rules.len() > 128
            || self.roots.len() > 16
        {
            return Err(invalid("Invalid species identity/version/rule budget"));
        }
        self.development.validate()?;
        self.stature.validate()?;
        self.diameter.validate()?;
        if self.stature.min <= 0. || self.diameter.min <= 0. {
            return Err(invalid("Species stature and diameter must be positive"));
        }
        let mut seen = BTreeSet::new();
        let mut fork_parents = BTreeSet::new();
        for r in &self.rules {
            if let Some(phase) = r.azimuth_phase {
                phase.validate()?;
                if self.version < 2 {
                    return Err(invalid("Authored azimuth phase requires species profile2"));
                }
            }
            if let Some(inclination) = r.upright_inclination_radians {
                inclination.validate()?;
                if self.version < 2 || inclination.min < 0. || inclination.max > PI {
                    return Err(invalid(
                        "Upright inclination requires profile2 and a range within0..pi",
                    ));
                }
            }
            if let Some(curve) = &r.rest_curve {
                if self.version < 2 {
                    return Err(invalid("Persistent rest curves require species profile2"));
                }
                curve.validate()?;
            }
            for range in [
                r.insertion,
                r.length_m,
                r.size,
                r.inclination_radians,
                r.born_years,
            ] {
                range.validate()?;
            }
            r.length_envelope.validate()?;
            r.width_envelope.validate()?;
            if !identifier(&r.id)
                || !seen.insert(r.id.as_str())
                || r.parent
                    .as_ref()
                    .is_some_and(|p| !seen.contains(p.as_str()) || p == &r.id)
                || r.count.min > r.count.max
                || r.count.max == 0
                || r.length_m.min <= 0.
                || r.size.min <= 0.
                || r.insertion.min < 0.
                || r.insertion.max > 1.
                || r.inclination_radians.min < 0.
                || r.inclination_radians.max > PI
                || !r.expansion_years.is_finite()
                || !(0.1..=200.).contains(&r.expansion_years)
                || r.born_years.min < 0.
                || r.born_years.max > 2000.
                || !r.azimuth_step.is_finite()
                || !r.azimuth_jitter.is_finite()
                || !(0. ..=TAU).contains(&r.azimuth_jitter)
                || !r.insertion_jitter.is_finite()
                || !(0. ..=1.).contains(&r.insertion_jitter)
                || r.whorl_step_jitter.is_some_and(|v| self.version < 2 || r.whorl.is_none() || !(0. ..=TAU).contains(&v))
                || r.whorl_spread.is_some_and(|v| self.version < 2 || r.whorl.is_none() || !(0. ..=1.).contains(&v))
                || r.whorl.is_some_and(|w| !(2..=16).contains(&w))
                || [r.curvature, r.torsion, r.tropism]
                    .iter()
                    .any(|v| !v.is_finite())
                || r.role == development::Role::Root
                || r.connection == Connection::Basal
            {
                return Err(invalid(format!("Invalid species organ rule {}", r.id)));
            }
            if let Some(q) = r.parent_radius_ratio {
                q.validate()?;
                if q.min <= 0.
                    || q.max >= 1.
                    || r.parent.is_none()
                    || !matches!(r.shape, Shape::Axis { .. })
                {
                    return Err(invalid(
                        "Species child radius must be a positive fraction below its parent",
                    ));
                }
            }
            if let Some(q) = r.parent_radius_m {
                q.validate()?;
                if q.min < 0. || q.max <= 0. || r.parent.is_none() {
                    return Err(invalid(
                        "Parent radius eligibility requires a parent and nonnegative finite interval",
                    ));
                }
            }
            if r.connection == Connection::Fork
                && (r.parent.is_none()
                    || r.count != (Count { min: 2, max: 2 })
                    || r.insertion != Range::fixed(1.)
                    || !matches!(r.shape, Shape::Axis { .. }))
            {
                return Err(invalid(
                    "Species fork rules require exactly two terminal woody children",
                ));
            }
            if r.connection == Connection::Fork && !fork_parents.insert(r.parent.as_ref().unwrap())
            {
                return Err(invalid(
                    "A species parent can have only one terminal fork population",
                ));
            }
        }
        Source {
            version: 9,
            name: self.name.clone(),
            seed: 0,
            development: None,
            root_systems: vec![],
            organs: self
                .rules
                .iter()
                .map(|r| Organ {
                    id: r.id.clone(),
                    parent: None,
                    insertion: 0.,
                    path: vec![[0.; 3], [0., 1., 0.]],
                    normal: [1., 0., 0.],
                    twist: 0.,
                    shape: r.shape.clone(),
                    connection: Connection::Graft,
                    life: None,
                    birth: 0.,
                    duration: 1.,
                    taper_power: r.taper_power,
                    density: r.density,
                    young: r.young,
                    shear: r.shear,
                })
                .collect(),
        }
        .validate()?;
        for root in &self.roots {
            root.settings.validate()?;
            if !self.rules.iter().any(|r| {
                r.id == root.stem_rule
                    && r.parent.is_none()
                    && matches!(r.shape, Shape::Axis { .. })
            }) {
                return Err(invalid("Species roots require a top-level woody stem rule"));
            }
        }
        Ok(())
    }

    pub fn generate(
        &self,
        prefix: String,
        seed: u64,
        age: f64,
        position: [f64; 3],
    ) -> Result<Recipe> {
        self.generate_trial(prefix, seed, age, position, 0)
    }

    fn generate_trial(
        &self,
        prefix: String,
        seed: u64,
        age: f64,
        position: [f64; 3],
        trial: u8,
    ) -> Result<Recipe> {
        self.validate()?;
        let individual_seed = seed;
        let seed = if trial == 0 {
            seed
        } else {
            (random(seed, "species_layout", u64::from(trial)) * ((1u64 << 53) as f64)) as u64
        };
        self.development.evaluate(age, self.settings.vigor)?;
        if !identifier(&prefix) || prefix.len() > 24 || !finite(&position) {
            return Err(invalid("Invalid species individual prefix/position"));
        }
        let stature = self.stature.draw(seed, "individual", 1);
        let diameter = self.diameter.draw(seed, "individual", 2);
        let mut organs: Vec<Organ> = vec![];
        let mut populations: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut windows: BTreeMap<usize, Vec<[f64; 2]>> = BTreeMap::new();
        let mut incoming: BTreeMap<usize, f64> = BTreeMap::new();
        let analytic_crown = self
            .settings
            .cable_network
            .as_ref()
            .is_some_and(|cfg| cfg.analytic_crown);
        let fork_hosts: BTreeSet<_> = self
            .rules
            .iter()
            .filter(|r| r.connection == Connection::Fork)
            .filter_map(|r| r.parent.as_deref())
            .collect();
        for rule in &self.rules {
            let hosts = rule.parent.as_ref().map_or_else(
                || vec![None],
                |p| populations[p.as_str()].iter().map(|i| Some(*i)).collect(),
            );
            let mut population = vec![];
            for host in hosts {
                let key = host.map_or_else(
                    || rule.id.clone(),
                    |i| format!("{}/{}", organs[i].id, rule.id),
                );
                let span = u32::from(rule.count.max) - u32::from(rule.count.min) + 1;
                let count =
                    u32::from(rule.count.min) + (random(seed, &key, 3) * f64::from(span)) as u32;
                if organs.len() + count as usize > MAX_ORGANS {
                    return Err(invalid(
                        "Species generation exceeds organ budget; reduce rule populations",
                    ));
                }
                let phase = rule
                    .azimuth_phase
                    .map_or_else(|| random(seed, &key, 4) * TAU, |r| r.draw(seed, &key, 4));
                let mut tier_offset = 0.;
                let mut crowded = 0;
                for slot in 0..count {
                    let id = format!("{key}/{slot}");
                    // Each tier has a shared centre and an optional stagger per member.
                    let (place, places, jitter_key) = match rule.whorl {
                        Some(w) => {
                            let w = u32::from(w);
                            (slot / w, count.div_ceil(w), format!("{key}/whorl{}", slot / w))
                        }
                        None => (slot, count, id.clone()),
                    };
                    if let (Some(w), Some(jitter)) = (rule.whorl, rule.whorl_step_jitter)
                        && slot > 0 && slot % u32::from(w) == 0
                    {
                        tier_offset += jitter * (random(seed, &jitter_key, 101) - 0.5);
                    }
                    let stagger = rule.whorl_spread.map_or(0., |spread| {
                        spread.min(1. - rule.insertion_jitter) * (random(seed, &id, 102) - 0.5)
                    });
                    let fraction = ((f64::from(place)
                        + 0.5
                        + stagger
                        + rule.insertion_jitter * (random(seed, &jitter_key, 5) - 0.5))
                        / f64::from(places))
                    .clamp(0., 1.);
                    let mut u =
                        rule.insertion.min + (rule.insertion.max - rule.insertion.min) * fraction;
                    // The collar mesher needs a finite interval of parent bark.
                    // Search insertion positions within the authored interval;
                    // never reduce counts/radii or replace a graft with glued shells.
                    let mut child_start = 0.;
                    let field_stem = analytic_crown
                        && host.is_some_and(|i| {
                            organs[i].parent.is_none()
                                && organs.iter().position(|o| {
                                    o.parent.is_none() && matches!(o.shape, Shape::Axis { .. })
                                }) == Some(i)
                        });
                    if (self.settings.cable_network.is_none() || analytic_crown && !field_stem)
                        && rule.connection == Connection::Graft
                        && matches!(rule.shape, Shape::Axis { .. })
                        && let Some(parent) = host
                    {
                        let support = &organs[parent];
                        let len = length(support);
                        let start = incoming.get(&parent).copied().unwrap_or(0.);
                        let mut accepted = None;
                        for attempt in 0..128 {
                            let candidate = if attempt == 0 {
                                u
                            } else {
                                rule.insertion.draw(seed, &id, 800 + attempt)
                            };
                            let taper = match support.shape {
                                Shape::Axis { tip_ratio, .. } => {
                                    tip_ratio
                                        + (1. - tip_ratio)
                                            * (1. - candidate).powf(support.taper_power)
                                }
                                _ => 1.,
                            };
                            // Convert the physical radial gain to conservative
                            // source-curve collar spans under anisotropic scale.
                            // Legacy non-network profiles retain their old path.
                            let radial_gain = if analytic_crown {
                                self.settings.radius / self.settings.crown_width.min(1.)
                            } else {
                                self.settings.radius * self.settings.crown_width.max(1.)
                            };
                            let r = radius(&support.shape) * taper * radial_gain;
                            if rule
                                .parent_radius_m
                                .is_some_and(|range| r < range.min || r > range.max)
                            {
                                continue;
                            }
                            let half = 2.5 * r / len;
                            let a = candidate - half;
                            let b = candidate + half;
                            let child_length = rule.length_m.draw(seed, &id, 8)
                                * stature
                                * rule.length_envelope.at(candidate);
                            let own_start = 2.5 * r / child_length;
                            let end = if analytic_crown
                                && rule
                                    .parent
                                    .as_deref()
                                    .is_some_and(|id| fork_hosts.contains(id))
                            {
                                let tip = match support.shape {
                                    Shape::Axis { tip_ratio, .. } => tip_ratio,
                                    _ => 1.,
                                };
                                1. - 2.5 * radius(&support.shape) * tip * radial_gain / len
                            } else {
                                1.
                            };
                            if a > start
                                && b < end
                                && own_start < 0.8
                                && windows
                                    .get(&parent)
                                    .is_none_or(|rows| rows.iter().all(|v| a >= v[1] || b <= v[0]))
                            {
                                accepted = Some((candidate, [a, b], own_start));
                                break;
                            }
                        }
                        // A crowded slot is left empty (bark has no room for its
                        // collar), as long as the host keeps the rule's minimum.
                        let Some((candidate,window,start))=accepted else {
                            crowded += 1;
                            if count - crowded < u32::from(rule.count.min).min(count.div_ceil(2)) {
                                return Err(invalid(format!("Species rule {} cannot fit its branch population within the insertion interval; adjust spacing, counts or parent proportions",rule.id)));
                            }
                            continue;
                        };
                        u = candidate;
                        child_start = start;
                        windows.entry(parent).or_default().push(window);
                    }
                    if analytic_crown
                        && rule.connection == Connection::Fork
                        && !field_stem
                        && let Some(parent) = host
                    {
                        let support = &organs[parent];
                        let tip = match support.shape {
                            Shape::Axis { tip_ratio, .. } => tip_ratio,
                            _ => 1.,
                        };
                        let len =
                            rule.length_m.draw(seed, &id, 8) * stature * rule.length_envelope.at(u);
                        child_start = 2.5 * radius(&support.shape) * tip * self.settings.radius
                            / (self.settings.crown_width.min(1.) * len);
                    }
                    // Radius eligibility applies to every organ population,
                    // including sheath/leaf rules and cable-network species.
                    if let (Some(parent), Some(allowed)) = (host, rule.parent_radius_m) {
                        let support = &organs[parent];
                        let taper = match support.shape {
                            Shape::Axis { tip_ratio, .. } => {
                                tip_ratio + (1. - tip_ratio) * (1. - u).powf(support.taper_power)
                            }
                            _ => 1.,
                        };
                        let r = radius(&support.shape)
                            * taper
                            * self.settings.radius
                            * self.settings.crown_width.max(1.);
                        if r < allowed.min || r > allowed.max {
                            continue;
                        }
                    }
                    let parent_frame = host.map_or(
                        bake::Frame {
                            p: DVec3::ZERO,
                            t: DVec3::Y,
                            n: DVec3::X,
                        },
                        |i| frame(&organs[i], u),
                    );
                    let theta = rule.inclination_radians.draw(seed, &id, 6);
                    let azimuth = match rule.whorl {
                        Some(w) => {
                            let w = u32::from(w);
                            phase
                                + f64::from(slot / w) * rule.azimuth_step
                                + tier_offset
                                + TAU * f64::from(slot % w) / f64::from(w)
                        }
                        None => phase + f64::from(slot) * rule.azimuth_step,
                    } + rule.azimuth_jitter * (random(seed, &id, 7) - 0.5);
                    let sideways =
                        parent_frame.n * azimuth.cos() + parent_frame.b() * azimuth.sin();
                    let mut t = (parent_frame.t * theta.cos() + sideways * theta.sin()).normalize();
                    if let Some(inclination) = rule.upright_inclination_radians {
                        let alpha = inclination.draw(seed, &id, 14);
                        let heading = bake::normal(DVec3::Y, t);
                        t = heading * alpha.sin() + DVec3::Y * alpha.cos();
                    }
                    let initial = t;
                    let n = bake::normal(
                        t,
                        if rule.upright_inclination_radians.is_some() {
                            DVec3::Y
                        } else {
                            sideways
                        },
                    );
                    let mut p = parent_frame.p;
                    let len =
                        rule.length_m.draw(seed, &id, 8) * stature * rule.length_envelope.at(u);
                    let mut path = vec![p.to_array()];
                    let bend_phase = random(seed, &id, 9) * TAU;
                    for step in 1..=8 {
                        let s = f64::from(step) / 8.;
                        let side = bake::normal(t, n);
                        let wobble = side * (s * TAU + bend_phase).sin()
                            + t.cross(side) * (s * PI + bend_phase).cos();
                        let up = DVec3::Y - t * t.dot(DVec3::Y);
                        let delta = wobble * rule.curvature
                            + up * rule.tropism
                            + side.cross(t) * rule.torsion * s;
                        let next = (t + delta / 8.).normalize();
                        p += (t + next).normalize() * (len / 8.);
                        path.push(p.to_array());
                        t = next;
                    }
                    if let Some(curve) = &rule.rest_curve {
                        curve.apply(&mut path, n, seed, &id)?;
                    }
                    let mut shape = rule.shape.clone();
                    let size = rule.size.draw(seed, &id, 10);
                    let dimension_scale = if matches!(shape, Shape::Axis { .. }) {
                        diameter
                    } else {
                        rule.width_envelope.at(u)
                    };
                    shape_scale(&mut shape, size * dimension_scale);
                    if let (Some(parent), Some(ratio), Shape::Axis { radius: r, .. }) =
                        (host, rule.parent_radius_ratio, &mut shape)
                    {
                        let parent_radius = radius(&organs[parent].shape);
                        let taper = match organs[parent].shape {
                            Shape::Axis { tip_ratio, .. } => {
                                tip_ratio
                                    + (1. - tip_ratio) * (1. - u).powf(organs[parent].taper_power)
                            }
                            _ => 1.,
                        };
                        *r = parent_radius * taper * ratio.draw(seed, &id, 11) * size;
                    }
                    let parent_birth = host
                        .and_then(|i| organs[i].life.as_ref())
                        .map_or(0., |l| l.born_years);
                    let born = parent_birth + rule.born_years.draw(seed, &id, 12);
                    let organ = Organ {
                        id: id.clone(),
                        parent: host.map(|i| organs[i].id.clone()),
                        insertion: u,
                        path,
                        normal: bake::normal(initial, n).to_array(),
                        twist: rule.torsion,
                        shape,
                        connection: if host.is_some() {
                            rule.connection
                        } else {
                            Connection::Graft
                        },
                        taper_power: rule.taper_power,
                        birth: 0.,
                        duration: 1.,
                        density: rule.density,
                        young: rule.young,
                        shear: rule.shear,
                        life: Some(development::OrganLife {
                            born_years: born,
                            expansion_years: rule.expansion_years,
                            role: rule.role,
                            ..Default::default()
                        }),
                    };
                    population.push(organs.len());
                    incoming.insert(organs.len(), child_start);
                    organs.push(organ);
                }
            }
            populations.insert(rule.id.as_str(), population);
        }
        if organs.is_empty() {
            return Err(invalid("Species generated no organs"));
        }
        let mut settings = self.settings.clone();
        if let Some(world)=settings.moss_layer.as_mut().and_then(|m|m.world.as_mut()){world.prepared.clear();}
        settings.position = position.map(|v| v as f32);
        settings.age_years = Some(age);
        let first_axis = organs
            .iter()
            .find(|o| o.parent.is_none() && matches!(o.shape, Shape::Axis { .. }))
            .map(|o| o.id.clone());
        if let Some(network) = &mut settings.cable_network {
            network.stem = first_axis
                .clone()
                .ok_or_else(|| invalid("Cable species requires a woody stem"))?;
            network.seed ^= seed;
        }
        if let Some(moss) = &mut settings.moss_layer {
            moss.seed ^= seed as u32;
        }
        let mut recipe = Recipe {
            individual: Some(Individual {
                profile: Arc::new({
                    let mut dna=self.clone();
                    if let Some(moss)=&mut dna.settings.moss_layer {moss.world=None;}
                    dna
                }),
                seed: individual_seed,
                layout_trial: trial,
            }),
            wood_details: None,
            living: None,
            version: VERSION,
            prefix,
            source: Arc::new(Source {
                version: 9,
                name: self.name.clone(),
                seed: individual_seed,
                organs,
                development: Some(self.development.clone()),
                root_systems: vec![],
            }),
            settings,
            edits: BTreeMap::new(),
            pruned: BTreeSet::new(),
            manual: BTreeMap::new(),
        };
        for root in &self.roots {
            for &index in &populations[root.stem_rule.as_str()] {
                let stem = recipe.source.organs[index].id.clone();
                let mut cfg = root.settings.clone();
                cfg.seed ^= seed;
                recipe = roots::configure(&recipe, &stem, Some(cfg))?;
            }
        }
        recipe.validate()?;
        Ok(recipe)
    }

    /// Structural admission is evaluated at a fixed species reference age, not
    /// at the requested snapshot age. Retry decisions therefore cannot replace
    /// the individual's skeleton when the user changes time.
    pub fn prepare(
        &self,
        prefix: String,
        seed: u64,
        age: f64,
        position: [f64; 3],
    ) -> Result<(Recipe, bake::Compiled)> {
        self.validate()?;
        self.development.evaluate(age, self.settings.vigor)?;
        let reference = self.development.reference_age_years.max(0.25);
        let mut last = String::new();
        for trial in 0..8 {
            let candidate = self.generate_trial(prefix.clone(), seed, reference, position, trial);
            let mut recipe = match candidate {
                Ok(r) => r,
                Err(e) => {
                    last = e.message;
                    continue;
                }
            };
            let compiled = match bake::compile(&recipe) {
                Ok(c) => c,
                Err(e) => {
                    last = e.message;
                    continue;
                }
            };
            if age == reference {
                return Ok((recipe, compiled));
            }
            recipe.settings.age_years = Some(age);
            // Preserve the accepted adult graph even if this young snapshot is
            // below the existing mesh kernel's representable collar scale.
            let snapshot = bake::compile(&recipe)?;
            return Ok((recipe, snapshot));
        }
        Err(invalid(format!(
            "Species could not produce an admissible layout in8 deterministic trials: {last}"
        )))
    }
}

/// Infer an editable statistical starting profile. No legacy curve is retained.
/// This does not claim botanical calibration or exact reconstruction of the sample.
pub fn infer(recipe: &Recipe) -> Result<Profile> {
    recipe.validate()?;
    if let Some(individual) = &recipe.individual {
        return Ok((*individual.profile).clone());
    }
    let source = &recipe.source;
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows: Vec<Vec<&Organ>> = vec![];
    let mut parents: Vec<Option<usize>> = vec![];
    let mut by_organ: BTreeMap<&str, usize> = BTreeMap::new();
    for o in &source.organs {
        if source.root_systems.iter().any(|s| s.contains(&o.id)) {
            continue;
        }
        let parent = o
            .parent
            .as_ref()
            .and_then(|p| by_organ.get(p.as_str()))
            .copied();
        if o.parent.is_some() && parent.is_none() {
            continue;
        }
        let key = format!(
            "{:?}/{}/{:?}/{:?}",
            parent,
            matches!(o.shape, Shape::Blade { .. }),
            o.life.as_ref().map(|l| l.role),
            o.connection
        );
        let index = *classes.entry(key).or_insert_with(|| {
            let i = rows.len();
            rows.push(vec![]);
            parents.push(parent);
            i
        });
        rows[index].push(o);
        by_organ.insert(o.id.as_str(), index);
    }
    let lookup: BTreeMap<_, _> = source.organs.iter().map(|o| (o.id.as_str(), o)).collect();
    let spread = |values: Vec<f64>, variation: f64, floor: f64| -> Range {
        let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Range {
            min: (lo * (1. - variation)).max(floor),
            max: (hi * (1. + variation)).max(floor),
        }
    };
    let mut rules = vec![];
    for (i, group) in rows.iter().enumerate() {
        let sample = group[0];
        let mut counts: BTreeMap<Option<&str>, u16> = BTreeMap::new();
        if let Some(parent) = parents[i] {
            for o in &rows[parent] {
                counts.insert(Some(&o.id), 0);
            }
        } else {
            counts.insert(None, 0);
        }
        for o in group {
            let count = counts.entry(o.parent.as_deref()).or_default();
            *count = count.checked_add(1).ok_or_else(|| {
                invalid("A species population cannot represent more than65535 organs on one parent")
            })?;
        }
        let minimum = *counts.values().min().unwrap();
        let maximum = *counts.values().max().unwrap();
        let terminal_fork = sample.connection == Connection::Fork && minimum == 2 && maximum == 2;
        let axis = matches!(sample.shape, Shape::Axis { .. });
        let angles: Vec<_> = group
            .iter()
            .map(|o| {
                let t = (DVec3::from_array(o.path[1]) - DVec3::from_array(o.path[0])).normalize();
                let p = o
                    .parent
                    .as_ref()
                    .map_or(DVec3::Y, |p| frame(lookup[p.as_str()], o.insertion).t);
                t.dot(p).clamp(-1., 1.).acos()
            })
            .collect();
        let mut shape = sample.shape.clone();
        let median = group.iter().map(|o| radius(&o.shape)).sum::<f64>() / group.len() as f64;
        let scale = median / radius(&shape);
        shape_scale(&mut shape, scale);
        let ratio = if parents[i].is_some() && axis {
            Some(spread(
                group
                    .iter()
                    .map(|o| {
                        let p = lookup[o.parent.as_deref().unwrap()];
                        let taper = match p.shape {
                            Shape::Axis { tip_ratio, .. } => {
                                tip_ratio
                                    + (1. - tip_ratio) * (1. - o.insertion).powf(p.taper_power)
                            }
                            _ => 1.,
                        };
                        (radius(&o.shape) / (radius(&p.shape) * taper)).clamp(0.005, 0.85)
                    })
                    .collect(),
                0.08,
                0.005,
            ))
        } else {
            None
        };
        let born = group
            .iter()
            .map(|o| {
                let birth = o.life.as_ref().map_or(0., |l| l.born_years);
                let parent = o
                    .parent
                    .as_ref()
                    .and_then(|p| lookup[p.as_str()].life.as_ref())
                    .map_or(0., |l| l.born_years);
                (birth - parent).max(0.)
            })
            .collect();
        let inclination = Range {
            min: (angles.iter().copied().fold(f64::INFINITY, f64::min) - 0.12).max(0.),
            max: (angles.iter().copied().fold(0., f64::max) + 0.12).min(PI),
        };
        rules.push(Rule {
            id: format!("r{i}"),
            parent: parents[i].map(|p| format!("r{p}")),
            count: if terminal_fork {
                Count { min: 2, max: 2 }
            } else {
                Count {
                    min: minimum.saturating_sub(u16::from(minimum > 2)),
                    max: maximum.saturating_add(u16::from(maximum > 2)),
                }
            },
            insertion: if terminal_fork {
                Range::fixed(1.)
            } else {
                Range {
                    min: group.iter().map(|o| o.insertion).fold(1., f64::min),
                    max: group.iter().map(|o| o.insertion).fold(0., f64::max),
                }
            },
            length_m: spread(group.iter().map(|o| length(o)).collect(), 0.12, 0.001),
            size: Range {
                min: 0.88,
                max: 1.12,
            },
            parent_radius_ratio: ratio,
            parent_radius_m: None,
            inclination_radians: inclination,
            upright_inclination_radians: None,
            azimuth_step: 2.3999632297,
            azimuth_phase: None,
            azimuth_jitter: 0.65,
            insertion_jitter: 0.8,
            whorl: None,
            whorl_step_jitter: None,
            whorl_spread: None,
            curvature: if axis { 0.32 } else { 0.12 },
            torsion: if axis { 0.12 } else { 0.04 },
            tropism: if axis { 0.18 } else { 0.05 },
            rest_curve: None,
            shape,
            connection: if terminal_fork {
                Connection::Fork
            } else if sample.connection == Connection::Sheath {
                Connection::Sheath
            } else {
                Connection::Graft
            },
            taper_power: sample.taper_power,
            density: sample.density,
            young: sample.young,
            shear: sample.shear,
            born_years: spread(born, 0., 0.),
            expansion_years: sample.life.as_ref().map_or(2., |l| l.expansion_years),
            role: sample
                .life
                .as_ref()
                .map_or(development::Role::Axis, |l| l.role),
            length_envelope: Default::default(),
            width_envelope: Default::default(),
        });
    }
    // Depth-first sources can introduce child classes before a later sibling's
    // class. Reorder the reusable rules topologically without changing their IDs.
    let mut sorted = vec![];
    let mut done = BTreeSet::new();
    while !rules.is_empty() {
        let i = rules
            .iter()
            .position(|r| r.parent.as_ref().is_none_or(|p| done.contains(p)))
            .ok_or_else(|| invalid("Species inference found cyclic classes"))?;
        let rule = rules.remove(i);
        done.insert(rule.id.clone());
        sorted.push(rule);
    }
    let roots = source
        .root_systems
        .iter()
        .filter_map(|s| {
            by_organ.get(s.stem.as_str()).map(|i| RootRule {
                stem_rule: format!("r{i}"),
                settings: s.settings.clone(),
            })
        })
        .collect();
    let mut settings = recipe.settings.clone();
    if let Some(moss)=&mut settings.moss_layer {moss.world=None;}
    settings.age_years = None;
    settings.position = [0.; 3];
    if let Some(surface) = &mut settings.surface {
        surface.renewals.clear();
    }
    let profile = Profile {
        version: PROFILE_VERSION,
        id: format!("{}_species", recipe.prefix)
            .chars()
            .take(32)
            .collect(),
        name: source.name.clone(),
        rules: sorted,
        roots,
        development: source
            .development
            .clone()
            .unwrap_or_else(|| development::Profile {
                reference_age_years: recipe.settings.age_years.unwrap_or(50.),
                ..Default::default()
            }),
        settings,
        stature: Range { min: 0.9, max: 1.1 },
        diameter: Range { min: 0.9, max: 1.1 },
    };
    profile.validate()?;
    Ok(profile)
}
