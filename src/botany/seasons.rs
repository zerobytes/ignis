//! Optional phenology. Event identities are independent of frame rate and plant age.
use super::*;
use crate::{materials, meshes};
use glam::{Quat, Vec3};

pub const SCENE_VERSION: u32 = 139;
pub const RECIPE_VERSION: u16 = 35;
const MAX_EVENTS: usize = 1_000_000;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Calendar {
    pub day: f64,
    pub year_days: f64,
    /// Spring, summer, autumn, winter boundaries in normalized annual phase.
    pub starts: [f64; 4],
    pub offset_days: f64,
    pub seconds_per_day: f64,
    pub wind_m_s: [f32; 3],
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            day: 0.,
            year_days: 365.,
            starts: [0., 0.25, 0.5, 0.75],
            offset_days: 0.,
            seconds_per_day: 86400.,
            wind_m_s: [0.; 3],
        }
    }
}
impl Calendar {
    pub fn validate(&self) -> Result<()> {
        if !self.day.is_finite()
            || !(0. ..=growth::MAX_TIME as f64).contains(&self.day)
            || !self.year_days.is_finite()
            || self.year_days < 1.
            || self.year_days > 1_000_000.
            || !self.offset_days.is_finite()
            || self.offset_days.abs() > self.year_days
            || !self.seconds_per_day.is_finite()
            || !(1. ..=1_000_000.).contains(&self.seconds_per_day)
            || self.starts[0] != 0.
            || self
                .starts
                .iter()
                .any(|v| !v.is_finite() || !(0. ..1.).contains(v))
            || self.starts.windows(2).any(|w| w[0] >= w[1])
            || self
                .wind_m_s
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 1000.)
        {
            return Err(invalid("Invalid shared botanical calendar"));
        }
        Ok(())
    }
    pub fn phase(&self) -> f64 {
        ((self.day + self.offset_days) / self.year_days).rem_euclid(1.)
    }
    pub fn season(&self) -> usize {
        self.starts
            .partition_point(|v| *v <= self.phase())
            .saturating_sub(1)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct World {
    pub calendar: Calendar,
    #[serde(default)]
    pub litter_ids: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Activity {
    Always,
    Window {
        start: f64,
        end: f64,
        #[serde(default)]
        fade: f64,
    },
}
impl Activity {
    fn validate(&self) -> Result<()> {
        if let Self::Window { start, end, fade } = self {
            if [*start, *end, *fade]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
                || (end - start).rem_euclid(1.) == 0.
                || *fade > 0.5
            {
                return Err(invalid(
                    "Annual window needs distinct phases0..1 and fade0..0.5",
                ));
            }
        }
        Ok(())
    }
    fn span(&self) -> (f64, f64) {
        match *self {
            Self::Always => (0., 1.),
            Self::Window { start, end, .. } => (start, (end - start).rem_euclid(1.)),
        }
    }
    fn weight(&self, phase: f64) -> f64 {
        match *self {
            Self::Always => 1.,
            Self::Window { start, end, fade } => {
                let u = (phase - start).rem_euclid(1.);
                let span = (end - start).rem_euclid(1.);
                if u >= span {
                    0.
                } else if fade == 0. {
                    1.
                } else {
                    smooth((u / fade).min((span - u) / fade))
                }
            }
        }
    }
    fn next(&self, after: f64, clock: &Calendar, phase: f64) -> f64 {
        if matches!(self, Self::Always) {
            return after;
        }
        let (start, span) = self.span();
        let y = ((after + clock.offset_days) / clock.year_days - start).floor();
        let candidate = (y + start + span * phase) * clock.year_days - clock.offset_days;
        if candidate >= after {
            candidate
        } else {
            candidate + clock.year_days
        }
    }
}
fn smooth(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorKey {
    pub phase: f64,
    pub color: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shedding {
    pub window: Activity,
    pub retain_fraction: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Turnover {
    pub lifespan_days: f64,
    pub variation: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Litter {
    pub falling: bool,
    pub ground: bool,
    pub ground_y: f32,
    pub fall_speed_m_s: f32,
    pub wind_gain: f32,
    pub decay_days: f64,
    pub max_visible: usize,
    pub color: [f32; 3],
}
impl Default for Litter {
    fn default() -> Self {
        Self {
            falling: true,
            ground: true,
            ground_y: 0.,
            fall_speed_m_s: 0.6,
            wind_gain: 0.25,
            decay_days: 45.,
            max_visible: 2048,
            color: [0.38, 0.16, 0.035],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub flowering: Option<Activity>,
    pub budding: Option<Activity>,
    pub colors: Option<Vec<ColorKey>>,
    pub shedding: Option<Shedding>,
    pub turnover: Option<Turnover>,
    pub litter: Option<Litter>,
    pub expansion_days: f64,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            flowering: None,
            budding: None,
            colors: None,
            shedding: None,
            turnover: None,
            litter: None,
            expansion_days: 14.,
        }
    }
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        for a in [&self.flowering, &self.budding].into_iter().flatten() {
            a.validate()?;
        }
        if !self.expansion_days.is_finite()
            || self.expansion_days <= 0.
            || self.expansion_days > 1_000_000.
        {
            return Err(invalid("Invalid leaf expansion days"));
        }
        if let Some(s) = &self.shedding {
            s.window.validate()?;
            if matches!(s.window, Activity::Always) {
                return Err(invalid("Seasonal shedding requires a window"));
            }
            if !s.retain_fraction.is_finite() || !(0. ..=1.).contains(&s.retain_fraction) {
                return Err(invalid("Invalid retained foliage fraction"));
            }
        }
        if let Some(t) = &self.turnover {
            if !t.lifespan_days.is_finite()
                || t.lifespan_days <= 0.
                || !t.variation.is_finite()
                || !(0. ..1.).contains(&t.variation)
            {
                return Err(invalid("Invalid leaf longevity/variation"));
            }
        }
        if let Some(keys) = &self.colors {
            if keys.len() < 2
                || keys.len() > 64
                || keys[0].phase != 0.
                || keys.last().unwrap().phase != 1.
                || keys.first().unwrap().color != keys.last().unwrap().color
                || keys.windows(2).any(|w| w[0].phase >= w[1].phase)
                || keys.iter().any(|k| {
                    !k.phase.is_finite() || !(0. ..=1.).contains(&k.phase) || !rgb(k.color)
                })
            {
                return Err(invalid(
                    "Leaf palette needs ordered0..1 annual keys and a continuous seam",
                ));
            }
        }
        if let Some(l) = &self.litter {
            if !l.ground_y.is_finite()
                || !l.fall_speed_m_s.is_finite()
                || l.fall_speed_m_s <= 0.
                || !l.wind_gain.is_finite()
                || !(0. ..=10.).contains(&l.wind_gain)
                || !l.decay_days.is_finite()
                || l.decay_days <= 0.
                || l.max_visible == 0
                || l.max_visible > MAX_ORGANS
                || !rgb(l.color)
            {
                return Err(invalid("Invalid falling-leaf transport/residency budget"));
            }
        }
        Ok(())
    }
    pub fn preset(name: &str) -> Result<Self> {
        let mut p = Self::default();
        match name {
            "deciduous" => {
                p.budding = Some(Activity::Window {
                    start: 0.02,
                    end: 0.18,
                    fade: 0.,
                });
                p.shedding = Some(Shedding {
                    window: Activity::Window {
                        start: 0.55,
                        end: 0.72,
                        fade: 0.,
                    },
                    retain_fraction: 0.02,
                });
                p.turnover = Some(Turnover {
                    lifespan_days: 400.,
                    variation: 0.15,
                });
                p.litter = Some(Litter::default());
                p.colors = Some(vec![
                    ColorKey {
                        phase: 0.,
                        color: [0.12, 0.35, 0.035],
                    },
                    ColorKey {
                        phase: 0.3,
                        color: [0.055, 0.22, 0.025],
                    },
                    ColorKey {
                        phase: 0.52,
                        color: [0.65, 0.31, 0.025],
                    },
                    ColorKey {
                        phase: 0.68,
                        color: [0.45, 0.09, 0.015],
                    },
                    ColorKey {
                        phase: 0.85,
                        color: [0.12, 0.35, 0.035],
                    },
                    ColorKey {
                        phase: 1.,
                        color: [0.12, 0.35, 0.035],
                    },
                ]);
            }
            "evergreen" => {
                p.turnover = Some(Turnover {
                    lifespan_days: 900.,
                    variation: 0.4,
                });
                p.litter = Some(Litter::default());
            }
            "continuous_flower" => {
                p.flowering = Some(Activity::Always);
                p.turnover = Some(Turnover {
                    lifespan_days: 240.,
                    variation: 0.35,
                });
                p.litter = Some(Litter::default());
            }
            "none" => {}
            _ => return Err(invalid("Unknown phenology preset")),
        }
        Ok(p)
    }
}
fn organ_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && id.is_ascii()
}
fn rgb(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v))
}
fn random(seed: u64, id: &str, salt: u64) -> f64 {
    let mut h = seed ^ salt;
    for b in id.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
    h ^= h >> 31;
    ((h >> 11) as f64) / (1u64 << 53) as f64
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Leaf {
    pub generation: u64,
    pub born: f64,
    pub drop: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fallen {
    pub leaf: String,
    pub generation: u64,
    pub detached: f64,
    pub origin: [f32; 3],
    pub normal: [f32; 3],
    pub geometry: Arc<meshes::Geometry>,
    pub wind: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub profile: Profile,
    pub calendar: Calendar,
    pub leaves: BTreeMap<String, Leaf>,
    pub fallen: Vec<Fallen>,
    pub dropped: u64,
    pub visual_omitted: u64,
    #[serde(default)]
    pub harvested: BTreeSet<production::FruitId>,
    /// Living age at binding and its corresponding world date.
    pub age_anchor: u64,
    pub day_anchor: f64,
}
impl Binding {
    pub fn new(profile: Profile, calendar: Calendar, recipe: &Recipe) -> Result<Self> {
        profile.validate()?;
        calendar.validate()?;
        Ok(Self {
            profile,
            calendar: calendar.clone(),
            leaves: BTreeMap::new(),
            fallen: vec![],
            dropped: 0,
            visual_omitted: 0,
            harvested: BTreeSet::new(),
            age_anchor: recipe
                .living
                .as_ref()
                .map_or(0, |p| p.production.plant.time),
            day_anchor: calendar.day,
        })
    }
    pub fn validate(&self) -> Result<()> {
        self.profile.validate()?;
        self.calendar.validate()?;
        if !self.day_anchor.is_finite()
            || self.day_anchor < 0.
            || self.harvested.len() > growth::MAX_HARVESTED
            || self.leaves.len() > MAX_ORGANS
            || self.fallen.len() > self.profile.litter.as_ref().map_or(0, |l| l.max_visible)
            || self.leaves.iter().any(|(id, l)| {
                !organ_id(id) || !l.born.is_finite() || !l.drop.is_finite() || l.drop < l.born
            })
        {
            return Err(invalid("Invalid persistent foliar state"));
        }
        if self
            .fallen
            .iter()
            .map(|f| f.geometry.positions.len())
            .sum::<usize>()
            > MAX_VERTICES
            || self
                .fallen
                .iter()
                .map(|f| f.geometry.triangles.len())
                .sum::<usize>()
                > MAX_TRIANGLES
        {
            return Err(invalid(
                "Persistent leaf litter geometry exceeds botanical budget",
            ));
        }
        let mut identities = BTreeSet::new();
        for f in &self.fallen {
            if !identities.insert((&f.leaf, f.generation)) {
                return Err(invalid("Duplicate detached leaf generation"));
            }
            if !organ_id(&f.leaf)
                || !f.detached.is_finite()
                || f.detached < 0.
                || f.detached > self.calendar.day
                || !Vec3::from(f.origin).is_finite()
                || !Vec3::from(f.normal).is_normalized()
                || !Vec3::from(f.wind).is_finite()
            {
                return Err(invalid("Invalid detached leaf"));
            }
            f.geometry.validate()?;
        }
        Ok(())
    }
    pub fn scale(&self, id: &str) -> f64 {
        self.leaves.get(id).map_or(1., |l| {
            if self.calendar.day >= l.drop || self.calendar.day < l.born {
                0.
            } else {
                smooth((self.calendar.day - l.born) / self.profile.expansion_days)
            }
        })
    }
    pub fn color(&self) -> Option<[f32; 3]> {
        let k = self.profile.colors.as_ref()?;
        let p = self.calendar.phase();
        let i = k.partition_point(|k| k.phase < p).clamp(1, k.len() - 1);
        let t = smooth((p - k[i - 1].phase) / (k[i].phase - k[i - 1].phase)) as f32;
        Some(std::array::from_fn(|n| {
            k[i - 1].color[n] + (k[i].color[n] - k[i - 1].color[n]) * t
        }))
    }
}
fn next_drop(
    profile: &Profile,
    clock: &Calendar,
    seed: u64,
    id: &str,
    generation: u64,
    born: f64,
    after: f64,
) -> f64 {
    let mut d = growth::MAX_TIME as f64 + 1.;
    if let Some(t) = &profile.turnover {
        d = born
            + t.lifespan_days * (1. + t.variation * (2. * random(seed, id, generation + 71) - 1.));
    }
    if let Some(s) = &profile.shedding {
        if random(seed, id, 1001) >= s.retain_fraction {
            d = d.min(s.window.next(after + 1e-9, clock, random(seed, id, 1002)));
        }
    }
    d.max(after + 1e-9)
}
/// Update persistent leaf generations. A refused budget never mutates the caller.
pub fn advance(
    recipe: &Recipe,
    mut binding: Binding,
    clock: &Calendar,
    full: &bake::Compiled,
    force: Option<f64>,
) -> Result<Binding> {
    clock.validate()?;
    binding.validate()?;
    if clock.day < binding.calendar.day {
        return Err(invalid("World calendar cannot rewind; use preview"));
    }
    let old = binding.calendar.day;
    let seed = recipe.source.seed;
    let profile = binding.profile.clone();
    let mut indices: BTreeMap<String, usize> = BTreeMap::new();
    for (i, p) in full.poses.iter().enumerate() {
        if p.width > 0. {
            indices.insert(recipe.source.organs[p.source].id.clone(), i);
        }
    }
    let mut triangles: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    if profile.litter.is_some() {
        for (t, owner) in full.triangles_by_organ[1].iter().enumerate() {
            triangles.entry(*owner).or_default().push(t);
        }
    }
    let mut resident: BTreeMap<(u64, String, u64), Fallen> = std::mem::take(&mut binding.fallen)
        .into_iter()
        .filter(|f| {
            profile
                .litter
                .as_ref()
                .is_some_and(|l| clock.day - f.detached < l.decay_days)
        })
        .map(|f| ((f.detached.to_bits(), f.leaf.clone(), f.generation), f))
        .collect();
    let mut resident_vertices = resident
        .values()
        .map(|f| f.geometry.positions.len())
        .sum::<usize>();
    let mut resident_triangles = resident
        .values()
        .map(|f| f.geometry.triangles.len())
        .sum::<usize>();
    let mut work = 0usize;
    for (id, index) in indices {
        let mut leaf = binding.leaves.get(&id).cloned().unwrap_or_else(|| {
            let born = profile
                .turnover
                .as_ref()
                .map_or(old - profile.expansion_days, |t| {
                    old - profile.expansion_days
                        - random(seed, &id, 9)
                            * (t.lifespan_days
                                * (1.
                                    + t.variation
                                        * (2. * random(seed, &id, binding.dropped + 71) - 1.))
                                - profile.expansion_days)
                                .max(0.)
                });
            let mut leaf = Leaf {
                generation: binding.dropped,
                born,
                drop: next_drop(&profile, clock, seed, &id, binding.dropped, born, old),
            };
            if let Some(s) = &profile.shedding
                && random(seed, &id, 1001) >= s.retain_fraction
            {
                let previous = s
                    .window
                    .next(old - clock.year_days, clock, random(seed, &id, 1002));
                let bud = profile.budding.as_ref().unwrap_or(&Activity::Always).next(
                    previous + 1e-7,
                    clock,
                    random(seed, &id, 17),
                );
                if bud > old {
                    leaf.born = bud;
                    leaf.drop = next_drop(&profile, clock, seed, &id, binding.dropped, bud, bud);
                }
            }
            leaf
        });
        if force.is_some_and(|f| random(seed, &id, leaf.generation + 111) < f)
            && leaf.born <= clock.day
        {
            leaf.drop = clock.day;
        }
        while leaf.drop <= clock.day {
            work += 1;
            if work > MAX_EVENTS {
                return Err(invalid(
                    "Foliar event work budget exceeded; advance in smaller intervals",
                ));
            }
            let at = leaf.drop;
            if at >= old {
                binding.dropped = binding
                    .dropped
                    .checked_add(1)
                    .ok_or_else(|| invalid("Leaf generation overflow"))?;
                if let Some(litter) = &profile.litter {
                    let p = &full.poses[index];
                    let center = p.at(0.5).p.as_vec3() + Vec3::from(recipe.settings.position);
                    let seconds = (clock.day - at) * clock.seconds_per_day;
                    let duration =
                        ((center.y - litter.ground_y).max(0.) / litter.fall_speed_m_s).max(0.05);
                    if (seconds < f64::from(duration) && litter.falling)
                        || (litter.ground && clock.day - at < litter.decay_days)
                    {
                        if let Some(ts) = triangles.get(&index) {
                            let source = &full.document.assets[1].geometry;
                            let mut map = BTreeMap::new();
                            let mut g = meshes::Geometry {
                                positions: vec![],
                                triangles: vec![],
                                material_edge: None,
                                material_coordinates: None,
                            };
                            for &t in ts {
                                let mut tri = [0; 3];
                                for (k, &v) in source.triangles[t].iter().enumerate() {
                                    let next = map.len() as u32;
                                    tri[k] = *map.entry(v).or_insert_with(|| {
                                        g.positions.push(
                                            (Vec3::from(source.positions[v as usize])
                                                + Vec3::from(recipe.settings.position)
                                                - center)
                                                .to_array(),
                                        );
                                        next
                                    });
                                }
                                g.triangles.push(tri);
                            }
                            resident_vertices += g.positions.len();
                            resident_triangles += g.triangles.len();
                            resident.insert(
                                (at.to_bits(), id.clone(), leaf.generation),
                                Fallen {
                                    leaf: id.clone(),
                                    generation: leaf.generation,
                                    detached: at,
                                    origin: center.to_array(),
                                    normal: p.at(0.5).b().as_vec3().to_array(),
                                    geometry: Arc::new(g),
                                    wind: clock.wind_m_s,
                                },
                            );
                            while resident.len() > litter.max_visible {
                                let (_, f) = resident.pop_first().unwrap();
                                resident_vertices -= f.geometry.positions.len();
                                resident_triangles -= f.geometry.triangles.len();
                                binding.visual_omitted += 1;
                            }
                            if resident_vertices > MAX_VERTICES
                                || resident_triangles > MAX_TRIANGLES
                            {
                                return Err(invalid(
                                    "Leaf litter geometry residency budget exceeded",
                                ));
                            }
                        }
                    }
                }
            }
            leaf.generation = leaf
                .generation
                .checked_add(1)
                .ok_or_else(|| invalid("Leaf generation overflow"))?;
            let bud = profile.budding.as_ref().unwrap_or(&Activity::Always).next(
                at + 1e-7,
                clock,
                random(seed, &id, 17),
            );
            leaf.born = bud;
            leaf.drop = next_drop(&profile, clock, seed, &id, leaf.generation, bud, bud);
        }
        binding.leaves.insert(id, leaf);
    }
    binding.fallen = resident.into_values().collect();
    if let Some(l) = &profile.litter {
        binding.fallen.retain(|f| {
            clock.day - f.detached < l.decay_days
                && (l.ground
                    || (clock.day - f.detached) * clock.seconds_per_day
                        < ((f.origin[1] - l.ground_y).max(0.) / l.fall_speed_m_s) as f64)
        });
        if binding.fallen.len() > l.max_visible {
            let n = binding.fallen.len() - l.max_visible;
            binding.fallen.drain(..n);
            binding.visual_omitted += n as u64;
        }
    } else {
        binding.fallen.clear();
    }
    binding.calendar = clock.clone();
    binding.validate()?;
    Ok(binding)
}
/// Current reproductive presentation; existing production/harvest IDs remain stable.
pub fn attached(recipe: &Recipe) -> Result<Vec<(production::FruitId, lifecycle::Stage)>> {
    let Some(binding) = &recipe.settings.phenology else {
        return recipe.living.as_ref().map_or(Ok(vec![]), |p| {
            p.production
                .attached(&p.definition.schedule, growth::MAX_ATTACHED)
                .map_err(invalid)
        });
    };
    let Some(activity) = &binding.profile.flowering else {
        return recipe.living.as_ref().map_or(Ok(vec![]), |p| {
            p.production
                .attached(&p.definition.schedule, growth::MAX_ATTACHED)
                .map_err(invalid)
        });
    };
    let mut result = vec![];
    let clock = &binding.calendar;
    let sites: Vec<_> = if let Some(p) = &recipe.living {
        if p.production.plant.dead
            || p.production
                .plant
                .time
                .saturating_sub(p.production.plant.born)
                < p.definition.schedule.maturity
        {
            return Ok(vec![]);
        }
        p.production
            .sites
            .iter()
            .filter(|(id, _)| !p.production.removed_sites.contains(*id))
            .map(|(id, n)| (id.clone(), *n))
            .collect()
    } else {
        recipe
            .source
            .organs
            .iter()
            .filter(|o| o.parent.is_some() && matches!(o.shape, Shape::Axis { .. }))
            .take(16)
            .map(|o| (o.id.clone(), 1))
            .collect()
    };
    if sites.is_empty() {
        return Ok(result);
    }
    let year = ((clock.day + clock.offset_days) / clock.year_days).floor() as i64;
    let fruit_days = recipe.living.as_ref().map_or(0., |p| {
        (p.definition.schedule.fruit_duration + p.definition.schedule.ripe_duration) as f64
    });
    let first = year - (fruit_days / clock.year_days).ceil() as i64 - 1;
    if (year - first + 1) as usize * sites.iter().map(|(_, n)| usize::from(*n)).sum::<usize>()
        > MAX_EVENTS
    {
        return Err(invalid("Seasonal reproductive event budget exceeded"));
    }
    for cohort in first..=year {
        let (start, span) = activity.span();
        let begin = (cohort as f64 + start) * clock.year_days - clock.offset_days;
        let end = begin + span * clock.year_days;
        let stage = if matches!(activity, Activity::Always) {
            if cohort != year {
                continue;
            }
            Some(lifecycle::Stage::Flower)
        } else if clock.day >= begin && clock.day < end {
            Some(lifecycle::Stage::Flower)
        } else if let Some(p) = &recipe.living {
            let age = clock.day - end;
            if age >= 0. && age < (p.definition.schedule.fruit_duration as f64) {
                Some(lifecycle::Stage::GrowingFruit)
            } else if age >= 0.
                && age
                    < ((p.definition.schedule.fruit_duration + p.definition.schedule.ripe_duration)
                        as f64)
            {
                Some(lifecycle::Stage::RipeFruit)
            } else {
                None
            }
        } else {
            None
        };
        let Some(stage) = stage else {
            continue;
        };
        for (site, count) in &sites {
            for slot in 0..*count {
                let id = production::FruitId {
                    site: site.clone(),
                    cohort: if matches!(activity, Activity::Always) {
                        u64::MAX - cohort.max(0) as u64
                    } else {
                        if cohort >= 0 {
                            2 * cohort as u64
                        } else {
                            2 * cohort.unsigned_abs() - 1
                        }
                    },
                    slot,
                };
                if binding.harvested.contains(&id) {
                    continue;
                }
                if stage == lifecycle::Stage::Flower
                    && random(recipe.source.seed, site, u64::from(slot) + 99)
                        > activity.weight(clock.phase())
                {
                    continue;
                }
                result.push((id, stage));
                if result.len() > growth::MAX_ATTACHED {
                    return Err(invalid("Seasonal reproductive budget exceeded"));
                }
            }
        }
    }
    if matches!(activity, Activity::Always)
        && let Some(p) = &recipe.living
    {
        result.extend(
            p.production
                .attached(&p.definition.schedule, growth::MAX_ATTACHED)
                .map_err(invalid)?
                .into_iter()
                .filter(|(id, stage)| {
                    *stage != lifecycle::Stage::Flower && !binding.harvested.contains(id)
                }),
        );
        if result.len() > growth::MAX_ATTACHED {
            return Err(invalid(
                "Continuous flower and fruit presentation exceeds reproductive budget",
            ));
        }
    }
    Ok(result)
}

/// Native animated leaf chunks. The tree is never rebuilt per display frame.
pub fn litter_document(recipe: &Recipe) -> Result<meshes::Document> {
    let mut doc = meshes::Document::default();
    let Some(b) = &recipe.settings.phenology else {
        return Ok(doc);
    };
    let Some(l) = &b.profile.litter else {
        return Ok(doc);
    };
    for (chunk, items) in b.fallen.chunks(128).enumerate() {
        let id = format!("__foliage_litter_{}_{}", recipe.prefix, chunk);
        let mut g = meshes::Geometry {
            positions: vec![],
            triangles: vec![],
            material_edge: None,
            material_coordinates: None,
        };
        let mut bones = vec![];
        let mut weights = vec![];
        let mut tracks = vec![];
        let mut maximum = 1u32;
        let mut airborne = false;
        for (n, f) in items.iter().enumerate() {
            let origin = Vec3::from(f.origin);
            let height = (origin.y - l.ground_y).max(0.);
            let duration = (height / l.fall_speed_m_s).max(0.05);
            let elapsed = if l.falling {
                ((b.calendar.day - f.detached) * b.calendar.seconds_per_day) as f32
            } else {
                duration
            };
            let remaining = (duration - elapsed).max(0.);
            airborne |= remaining > 0.;
            if remaining * 60. > meshes::MAX_TICK as f32 {
                return Err(invalid(
                    "Leaf fall exceeds native clip duration; increase fall speed",
                ));
            }
            let end_tick = (remaining * 60.)
                .ceil()
                .max(1.)
                .min(meshes::MAX_TICK as f32) as u32;
            maximum = maximum.max(end_tick);
            let decay =
                1. - smooth(((b.calendar.day - f.detached) / l.decay_days - 0.65) / 0.35) as f32;
            let base = g.positions.len() as u32;
            for p in &f.geometry.positions {
                g.positions
                    .push((Vec3::from(*p) * decay + origin).to_array());
                weights.push(meshes::Weight {
                    joints: [n as u8, 0, 0, 0],
                    weights: [1., 0., 0., 0.],
                    extra: None,
                });
            }
            g.triangles
                .extend(f.geometry.triangles.iter().map(|t| t.map(|v| v + base)));
            bones.push(meshes::Bone {
                name: format!("leaf{n}"),
                parent: None,
                translation: f.origin,
                rotation: Quat::IDENTITY.to_array(),
            });
            let settle = Quat::from_rotation_arc(Vec3::from(f.normal), Vec3::Y);
            let support = f
                .geometry
                .positions
                .iter()
                .map(|p| (settle * Vec3::from(*p) * decay).y)
                .fold(f32::INFINITY, f32::min);
            let mut keys = vec![];
            for k in 0..=4 {
                let tick = if k == 0 {
                    0
                } else {
                    ((end_tick as u64 * k) / 4).max(1) as u32
                };
                if keys
                    .last()
                    .is_some_and(|key: &meshes::Keyframe| key.tick >= tick)
                {
                    continue;
                }
                let t = (elapsed + tick as f32 / 60.).min(duration);
                let u = (t / duration).clamp(0., 1.);
                let drift = Vec3::from(f.wind) * l.wind_gain * t;
                let position = Vec3::new(
                    origin.x + drift.x,
                    l.ground_y + height * (1. - u) - support * u,
                    origin.z + drift.z,
                );
                let flutter =
                    Quat::from_axis_angle(Vec3::new(0.6, 0.2, 0.7).normalize(), t * 3. * (1. - u));
                let rotation = flutter.slerp(settle, smooth(((u - 0.65) / 0.35) as f64) as f32);
                keys.push(meshes::Keyframe {
                    tick,
                    translation: position.to_array(),
                    rotation: rotation.to_array(),
                });
            }
            tracks.push(meshes::Track {
                bone: n as u8,
                keys,
            });
        }
        for t in &mut tracks {
            if t.keys.last().unwrap().tick < maximum {
                let mut key = t.keys.last().unwrap().clone();
                key.tick = maximum;
                t.keys.push(key);
            }
        }
        if g.positions.len() > MAX_VERTICES || g.triangles.len() > MAX_TRIANGLES {
            return Err(invalid("Leaf litter geometry budget exceeded"));
        }
        let mut material = materials::Material::default();
        material.season_color = Some(l.color);
        material.shadows = recipe.settings.shadows;
        if !airborne {
            for (p, w) in g.positions.iter_mut().zip(&weights) {
                let i = w.joints[0] as usize;
                let key = tracks[i].keys.last().unwrap();
                *p = (Quat::from_array(key.rotation)
                    * (Vec3::from(*p) - Vec3::from(bones[i].translation))
                    + Vec3::from(key.translation))
                .to_array();
            }
        }
        doc.assets.push(meshes::Asset {
            id: id.clone(),
            geometry: Arc::new(g),
            shading: meshes::Shading::Smooth,
            material,
            rig: airborne.then(|| Arc::new(meshes::Rig { bones, weights })),
            clips: if airborne {
                vec![Arc::new(meshes::Clip {
                    id: "fall".into(),
                    duration_ticks: maximum,
                    tracks,
                })]
            } else {
                vec![]
            },
        });
        doc.instances.push(meshes::Instance {
            id: id.clone(),
            asset: id,
            position: [0.; 3],
            rotation: Quat::IDENTITY.to_array(),
            scale: 1.,
            color: [1.; 3],
            playback: airborne.then_some(meshes::Playback {
                clip: "fall".into(),
                offset_ticks: 0,
                looping: false,
            }),
            attachment: None,
        });
    }
    doc.validate()?;
    Ok(doc)
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Inspect,
    SetCalendar {
        calendar: Calendar,
    },
    SetProfile {
        prefix: String,
        profile: Option<Profile>,
    },
    SetPreset {
        prefix: String,
        preset: String,
    },
    Advance {
        day: f64,
    },
    Preview {
        day: f64,
    },
    Shed {
        prefix: String,
        fraction: f64,
    },
}
pub fn fruit_fraction(recipe: &Recipe, id: &production::FruitId) -> f64 {
    let Some(p) = &recipe.living else {
        return 0.;
    };
    if let Some(b) = &recipe.settings.phenology
        && let Some(a @ Activity::Window { .. }) = &b.profile.flowering
    {
        let (start, span) = a.span();
        let year = if id.cohort % 2 == 0 {
            (id.cohort / 2) as f64
        } else {
            -((id.cohort / 2 + 1) as f64)
        };
        let end = (year + start + span) * b.calendar.year_days - b.calendar.offset_days;
        ((b.calendar.day - end) / p.definition.schedule.fruit_duration.max(1) as f64).clamp(0., 1.)
    } else {
        let start = p
            .definition
            .schedule
            .start(id.cohort)
            .unwrap_or(p.production.plant.time)
            .saturating_add(p.definition.schedule.flower_duration);
        p.production.plant.time.saturating_sub(start) as f64
            / p.definition.schedule.fruit_duration.max(1) as f64
    }
}
pub fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if let Some(w) = &scene.botany_calendar {
        if scene.version < SCENE_VERSION {
            return Err(invalid("Shared botanical calendar requires scene139"));
        }
        w.calendar.validate()?;
        let mut ids = BTreeSet::new();
        for id in &w.litter_ids {
            if !id.starts_with("__foliage_litter_")
                || !ids.insert(id)
                || !scene.meshes.assets.iter().any(|a| a.id == *id)
                || !scene
                    .meshes
                    .instances
                    .iter()
                    .any(|i| i.id == *id && i.asset == *id)
            {
                return Err(invalid("Invalid leaf litter ownership"));
            }
        }
    }
    if scene.version < SCENE_VERSION
        && (scene.botany.iter().any(|r| r.settings.phenology.is_some())
            || scene
                .meshes
                .assets
                .iter()
                .any(|a| a.material.season_color.is_some()))
    {
        return Err(invalid("Phenology requires scene139"));
    }
    Ok(())
}
/// One authoring transaction, including removal of obsolete owned litter chunks.
pub fn apply_scene(
    scene: &mut crate::model::Scene,
    world: World,
    recipes: Vec<Recipe>,
    document: meshes::Document,
) -> Result<()> {
    world.calendar.validate()?;
    document.validate()?;
    let old_litter = scene
        .botany_calendar
        .as_ref()
        .map_or(vec![], |w| w.litter_ids.clone());
    let affected: BTreeSet<_> = document.assets.iter().map(|a| a.id.as_str()).collect();
    for r in &recipes {
        if !affected.contains(r.parts()[0].as_str()) {
            continue;
        }
        if let Some(old) = scene.botany.iter().find(|old| old.prefix == r.prefix) {
            for id in old.all_parts() {
                if !affected.contains(id.as_str()) {
                    scene.meshes.instances.retain(|i| i.id != id);
                    scene.meshes.assets.retain(|a| a.id != id);
                }
            }
        }
    }
    for id in &world.litter_ids {
        if !old_litter.contains(id) && scene.meshes.assets.iter().any(|a| a.id == *id) {
            return Err(invalid("Leaf litter ID collides with unrelated mesh"));
        }
    }
    scene
        .meshes
        .instances
        .retain(|i| !old_litter.contains(&i.id));
    scene.meshes.assets.retain(|a| !old_litter.contains(&a.id));
    for asset in document.assets {
        scene.meshes.apply(meshes::Edit::PutAsset { asset })?;
    }
    for instance in document.instances {
        scene.meshes.apply(meshes::Edit::PutInstance { instance })?;
    }
    scene.version = scene.version.max(SCENE_VERSION);
    scene.botany = recipes;
    scene.botany_calendar = Some(world);
    Ok(())
}
