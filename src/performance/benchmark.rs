//! Benchmark settings, report format and statistics.
use crate::model::{Camera, Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Report format name and version; bump the version on any breaking change.
pub const FORMAT: &str = "ignis-benchmark";
pub const VERSION: u32 = 1;

fn default_pose_count() -> u32 {
    4
}
fn default_resolutions() -> Vec<[u32; 2]> {
    vec![[960, 540], [1920, 1080]]
}
fn default_warmup() -> u32 {
    8
}
fn default_frames() -> u32 {
    24
}
fn default_ticks() -> u32 {
    120
}

/// What a benchmark measures and how often.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Project-relative scene loaded first, as `load_scene` does. Omitted,
    /// the open scene is measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// Name used in the report and its file name; defaults to the scene file
    /// stem, or `open-scene`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Camera poses. Omitted, `pose_count` poses orbit the scene camera's
    /// target at its distance and height, starting at the scene camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poses: Option<Vec<Camera>>,
    #[serde(default = "default_pose_count")]
    pub pose_count: u32,
    /// Render sizes in pixels. Two or more separate the cost that grows with
    /// pixels from the fixed cost of each pass.
    #[serde(default = "default_resolutions")]
    pub resolutions: Vec<[u32; 2]>,
    /// Frames drawn and discarded before measuring each pose and size.
    #[serde(default = "default_warmup")]
    pub warmup_frames: u32,
    /// Frames measured for each pose and size.
    #[serde(default = "default_frames")]
    pub frames: u32,
    /// Simulation ticks measured on a copy of the world; the open world does
    /// not advance. 0 skips the simulation.
    #[serde(default = "default_ticks")]
    pub simulation_ticks: u32,
    /// Project-relative report path. Defaults to
    /// `artifacts/benchmarks/<label>-<host>-<date>.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            scene: None,
            label: None,
            poses: None,
            pose_count: default_pose_count(),
            resolutions: default_resolutions(),
            warmup_frames: default_warmup(),
            frames: default_frames(),
            simulation_ticks: default_ticks(),
            output: None,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if let Some(poses) = &self.poses {
            if poses.is_empty() || poses.len() > 16 {
                return Err(invalid("Benchmark poses must be 1 to 16 cameras"));
            }
            for pose in poses {
                pose.validate()?;
            }
        }
        if !(1..=16).contains(&self.pose_count) {
            return Err(invalid("Benchmark pose_count must be in [1,16]"));
        }
        if self.resolutions.is_empty() || self.resolutions.len() > 4 {
            return Err(invalid("Benchmark needs 1 to 4 resolutions"));
        }
        if self
            .resolutions
            .iter()
            .any(|[w, h]| !(64..=4096).contains(w) || !(64..=4096).contains(h))
        {
            return Err(invalid("Benchmark resolutions must be in [64,4096]"));
        }
        if !(1..=600).contains(&self.frames) || self.warmup_frames > 600 {
            return Err(invalid(
                "Benchmark frames must be in [1,600] and warmup_frames at most 600",
            ));
        }
        if self.simulation_ticks > 3600 {
            return Err(invalid("Benchmark simulation_ticks must be at most 3600"));
        }
        if let Some(label) = &self.label
            && (label.is_empty() || label.len() > 64)
        {
            return Err(invalid("Benchmark label must have 1 to 64 characters"));
        }
        Ok(())
    }
    /// The measured cameras: the given poses, or an orbit around the scene
    /// camera's target that starts at the scene camera.
    pub fn cameras(&self, scene: &Camera) -> Vec<Camera> {
        if let Some(poses) = &self.poses {
            return poses.clone();
        }
        let target = glam::Vec3::from(scene.target);
        let offset = glam::Vec3::from(scene.position) - target;
        (0..self.pose_count)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / self.pose_count as f32;
                let turned = glam::Quat::from_rotation_y(angle) * offset;
                Camera {
                    position: (target + turned).into(),
                    target: scene.target,
                    fov_degrees: scene.fov_degrees,
                }
            })
            .collect()
    }
}

/// Median, 95th percentile (nearest rank), minimum, maximum and mean.
pub fn summary(samples: &[f64]) -> Value {
    if samples.is_empty() {
        return json!({"median":0.,"p95":0.,"min":0.,"max":0.,"mean":0.});
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank =
        |q: f64| sorted[((q * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1];
    let median = if sorted.len() % 2 == 1 {
        sorted[sorted.len() / 2]
    } else {
        (sorted[sorted.len() / 2 - 1] + sorted[sorted.len() / 2]) / 2.
    };
    json!({"median":round(median),"p95":round(rank(0.95)),"min":round(sorted[0]),
        "max":round(sorted[sorted.len()-1]),"mean":round(sorted.iter().sum::<f64>()/sorted.len() as f64)})
}
pub fn round(ms: f64) -> f64 {
    (ms * 10_000.).round() / 10_000.
}

/// Per-frame pass times: one row per frame, labels in first-seen order. A
/// pass missing from a frame cost nothing in it; repeated labels add up.
#[derive(Default)]
pub struct PassSeries {
    pub labels: Vec<&'static str>,
    pub frames: Vec<Vec<f64>>,
}
impl PassSeries {
    pub fn push(&mut self, passes: &[(&'static str, f64)]) {
        let mut row = vec![0.; self.labels.len()];
        for (label, ms) in passes {
            let index = match self.labels.iter().position(|l| l == label) {
                Some(i) => i,
                None => {
                    self.labels.push(label);
                    for frame in &mut self.frames {
                        frame.push(0.);
                    }
                    row.push(0.);
                    self.labels.len() - 1
                }
            };
            row[index] += ms;
        }
        self.frames.push(row);
    }
    pub fn samples(&self, index: usize) -> Vec<f64> {
        self.frames.iter().map(|f| f[index]).collect()
    }
    pub fn sums(&self) -> Vec<f64> {
        self.frames.iter().map(|f| f.iter().sum()).collect()
    }
    /// `[{pass, median_ms, p95_ms, min_ms, max_ms}]`.
    pub fn report(&self) -> Vec<Value> {
        self.labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let s = summary(&self.samples(i));
                json!({"pass":label,"median_ms":s["median"],"p95_ms":s["p95"],"min_ms":s["min"],"max_ms":s["max"]})
            })
            .collect()
    }
}

/// Least-squares `ms = fixed + slope * megapixels`, with both terms kept
/// non-negative. One resolution gives a fixed cost only.
pub fn fit(points: &[(f64, f64)]) -> (f64, f64) {
    let n = points.len() as f64;
    if points.len() < 2 {
        return (points.first().map_or(0., |p| p.1), 0.);
    }
    let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let slope = if sxx > 0. { sxy / sxx } else { 0. };
    if slope <= 0. {
        return (my, 0.);
    }
    let fixed = my - slope * mx;
    if fixed >= 0. {
        return (fixed, slope);
    }
    // Through the origin.
    let sxx0: f64 = points.iter().map(|p| p.0 * p.0).sum();
    let sxy0: f64 = points.iter().map(|p| p.0 * p.1).sum();
    (0., sxy0 / sxx0)
}

/// Mean of the numeric fields of several counter objects with the same keys;
/// strings are kept from the first.
pub fn mean_counters(sets: &[&Value]) -> Value {
    let Some(first) = sets.first().and_then(|v| v.as_object()) else {
        return Value::Null;
    };
    let mut out = Map::new();
    for (pass, counters) in first {
        let Some(fields) = counters.as_object() else {
            continue;
        };
        let mut merged = Map::new();
        for (key, value) in fields {
            if value.is_number() {
                let values: Vec<f64> = sets.iter().filter_map(|s| s[pass][key].as_f64()).collect();
                merged.insert(
                    key.clone(),
                    json!((values.iter().sum::<f64>() / values.len().max(1) as f64).round()),
                );
            } else {
                merged.insert(key.clone(), value.clone());
            }
        }
        out.insert(pass.clone(), Value::Object(merged));
    }
    Value::Object(out)
}

/// `YYYY-MM-DD` in UTC.
pub fn utc_date(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    // Civil from days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Lowercase ASCII letters, digits and single dashes.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(48).collect()
}
