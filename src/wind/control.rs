//! Runtime destinations and bounded simulation-time history. The authored
//! field is implicit, including for a return to the original wind.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Field {
        field: Field,
    },
    Preset {
        preset: Preset,
        #[serde(default)]
        heading_degrees: f64,
    },
    Scene,
}

pub const MAX_CHANGES: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    pub tick: u64,
    pub duration_seconds: f64,
    pub field: Option<Field>,
}

impl Change {
    pub fn start(&self) -> f64 {
        self.tick as f64 / 60.
    }
    pub fn weight(&self, time: f64) -> f64 {
        if time < self.start() {
            return 0.;
        }
        if time >= self.start() + self.duration_seconds {
            return 1.;
        }
        let t = ((time - self.start()) / self.duration_seconds).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub(crate) struct History(pub Vec<Change>);

impl History {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn validate(&self, tick: u64) -> Result<()> {
        if self.0.len() > MAX_CHANGES || self.0.windows(2).any(|p| p[0].tick > p[1].tick) {
            return Err(invalid("Wind change order or capacity"));
        }
        for c in &self.0 {
            if c.tick > tick || !bounded(c.duration_seconds, 0., 1e9) {
                return Err(invalid(
                    "Wind change time or duration outside 0..1e9 seconds",
                ));
            }
            if let Some(field) = &c.field {
                field.validate()?;
            }
        }
        Ok(())
    }
    pub fn changed(&self, tick: u64, target: &Target, duration_seconds: f64) -> Result<Self> {
        if !bounded(duration_seconds, 0., 1e9) {
            return Err(invalid("Wind duration outside 0..1e9 seconds"));
        }
        let field = match target {
            Target::Scene => None,
            Target::Field { field } => Some(field.clone()),
            Target::Preset {
                preset,
                heading_degrees,
            } => {
                if !heading_degrees.is_finite() {
                    return Err(invalid("Wind preset heading must be finite"));
                }
                Some(preset.field(*heading_degrees))
            }
        };
        let mut next = self.clone();
        // An interrupted fade at its very first instant has zero weight.
        if let Some(last) = next.0.last()
            && last.tick == tick
            && (duration_seconds == 0. || last.duration_seconds > 0.)
        {
            next.0.pop();
        }
        next.0.push(Change {
            tick,
            duration_seconds,
            field,
        });
        if next.0.len() > MAX_CHANGES {
            // Keep the longest suffix independent of the discarded field.
            // A completed ramp can be the new constant starting field.
            let cut = (1..next.0.len())
                .find(|&i| {
                    let until = next.0.get(i + 1).map_or(tick as f64 / 60., Change::start);
                    next.0[i].weight(until) == 1.
                })
                .ok_or_else(|| {
                    invalid("32 overlapping wind fades; finish the fade or use an instant change")
                })?;
            next.0.drain(..cut);
            next.0[0].duration_seconds = 0.;
        }
        Ok(next)
    }

    // Walk backwards, freezing only the *weights* at each interruption.
    // Every participating field continues to run on the same world clock.
    // Index zero is the scene, index i + 1 corresponds to change i.
    pub fn weights(&self, time: f64) -> impl Iterator<Item = (usize, f64)> + '_ {
        let mut at = time;
        let mut remaining = 1.;
        let mut end = self.0.partition_point(|c| c.start() <= time);
        std::iter::from_fn(move || {
            while remaining > 0. {
                let index = end;
                if end == 0 {
                    return Some((0, std::mem::take(&mut remaining)));
                }
                end -= 1;
                let change = &self.0[end];
                let fraction = change.weight(at);
                at = change.start();
                let weight = remaining * fraction;
                remaining *= 1. - fraction;
                if weight > 0. {
                    return Some((index, weight));
                }
            }
            None
        })
    }
}
