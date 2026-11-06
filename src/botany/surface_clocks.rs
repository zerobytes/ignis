//! Appearance dates derived from existing source/living clocks, not a second simulation.
use super::*;

pub(super) struct Clocks {
    pub now: f64,
    dates: BTreeMap<String, [f64; 2]>,
    renewed: BTreeMap<String, f64>,
}
pub(crate) fn current_age(recipe: &Recipe) -> f64 {
    recipe.living.as_ref().map_or_else(
        || {
            recipe
                .settings
                .age_years
                .or_else(|| {
                    recipe
                        .source
                        .development
                        .as_ref()
                        .map(|p| p.reference_age_years)
                })
                .unwrap_or(0.)
        },
        |p| {
            p.production
                .plant
                .time
                .saturating_sub(p.production.plant.born) as f64
                / 365.
        },
    )
}
impl Clocks {
    pub fn new(recipe: &Recipe, profile: &surface::Profile) -> Result<Self> {
        let now = current_age(recipe);
        let mut dates = BTreeMap::new();
        for o in &recipe.source.organs {
            if let Some(l) = &o.life {
                dates.insert(o.id.clone(), [l.born_years, l.expansion_years]);
            }
        }
        if let Some(plant) = &recipe.living {
            let d = &plant.definition;
            if d.version == 9 {
                let p = d
                    .authored
                    .as_ref()
                    .ok_or_else(|| invalid("Authored surface chronology missing"))?;
                let mut days: BTreeMap<String, u64> = BTreeMap::new();
                for o in &p.source.organs {
                    let mut birth = if let Some(parent) = &o.parent {
                        *p.sites.get(&o.id).unwrap_or(&days[parent].saturating_add(
                            if matches!(o.shape, Shape::Blade { .. }) {
                                20
                            } else {
                                p.order_delay_days
                            },
                        ))
                    } else {
                        0
                    };
                    // Same admission date as the authored growth grammar's millimetric collars.
                    if o.parent.is_some()
                        && matches!(o.connection, Connection::Graft | Connection::Fork)
                        && let Shape::Axis { radius, .. } = o.shape
                    {
                        let required = radius.min(0.0011) / radius;
                        let f = ((required - 0.06) / 0.94)
                            * (-(-p.reference_years / p.radial_time_years).exp_m1());
                        let ready = if f <= 0. {
                            0
                        } else if f >= 1. {
                            growth::MAX_TIME + 1
                        } else {
                            (-p.radial_time_years * (-f).ln_1p() * 365.).ceil() as u64
                        };
                        birth = birth.max(ready);
                    }
                    days.insert(o.id.clone(), birth);
                    dates.insert(
                        o.id.clone(),
                        [birth as f64 / 365., p.expansion_days as f64 / 365.],
                    );
                }
            } else if (1..=4).contains(&d.version) {
                for o in &recipe.source.organs {
                    if !matches!(o.shape, Shape::Axis { .. }) {
                        continue;
                    }
                    let parts: Vec<_> = o.id.split('/').collect();
                    if o.parent.is_none() {
                        dates.insert(o.id.clone(), [0., 0.]);
                        continue;
                    }
                    let parse = |s: &str, prefix: &str| {
                        s.strip_prefix(prefix).and_then(|s| s.parse::<u64>().ok())
                    };
                    let Some(i) = parse(parts[0], "node") else {
                        return Err(invalid("Unrecognized living surface organ address"));
                    };
                    if i >= u64::from(d.maximum_nodes) || parts.len() > 3 {
                        return Err(invalid("Living surface address exceeds the source grammar"));
                    }
                    let mut birth = (i + 1) * d.interval;
                    let shoot = d
                        .continuous
                        .as_ref()
                        .map_or(d.interval * 4, |p| p.shoot_expansion_days);
                    let span = d
                        .continuous
                        .as_ref()
                        .map_or(d.interval, |p| p.shoot_expansion_days);
                    let mut expansion = if d.version == 1 { d.interval } else { shoot };
                    if let Some(s) = parts.get(1) {
                        let j = parse(s, "b")
                            .ok_or_else(|| invalid("Unrecognized secondary surface address"))?;
                        if j >= 6 {
                            return Err(invalid(
                                "Secondary surface address exceeds the source grammar",
                            ));
                        }
                        birth += d
                            .continuous
                            .as_ref()
                            .map_or(d.interval * 4, |p| p.shoot_expansion_days)
                            + j * span / 3;
                        expansion = d
                            .continuous
                            .as_ref()
                            .map_or(d.interval * 3, |p| p.shoot_expansion_days);
                    }
                    if let Some(s) = parts.get(2) {
                        let k = parse(s, "t")
                            .ok_or_else(|| invalid("Unrecognized terminal surface address"))?;
                        if k >= 4 {
                            return Err(invalid(
                                "Terminal surface address exceeds the source grammar",
                            ));
                        }
                        birth += d
                            .continuous
                            .as_ref()
                            .map_or(d.interval * 3, |p| p.shoot_expansion_days)
                            + k * span / 4;
                        expansion = d
                            .continuous
                            .as_ref()
                            .map_or(d.interval * 2, |p| p.shoot_expansion_days);
                    }
                    dates.insert(o.id.clone(), [birth as f64 / 365., expansion as f64 / 365.]);
                }
            } else {
                return Err(invalid(
                    "Per-organ surface clocks currently support chronological sources and living grammars1..4/9",
                ));
            }
        }
        let mut renewed: BTreeMap<String, f64> = BTreeMap::new();
        for r in &profile.renewals {
            if r.year <= now {
                let value = renewed.entry(r.organ.clone()).or_insert(r.year);
                *value = value.max(r.year);
            }
        }
        Ok(Self {
            now,
            dates,
            renewed,
        })
    }
    pub fn age(&self, id: &str, u: f64) -> [f32; 2] {
        let [birth, expansion] = self.dates.get(id).copied().unwrap_or([0., 0.]);
        let born = birth + expansion * u;
        let renewed = self.renewed.get(id).copied().unwrap_or(born).max(born);
        [
            (self.now - born).max(0.) as f32,
            (self.now - renewed).max(0.) as f32,
        ]
    }
}
