//! Hardware profiles used by the prediction model (`hardware.json` beside this
//! file; a project may own a calibrated copy).
use crate::model::{Result, invalid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: &str = "ignis-hardware";
pub const VERSION: u32 = 1;
/// The engine's copy; a project may keep its own at [`PATH`].
pub const EMBEDDED: &str = include_str!("hardware.json");
/// Project-relative path of the database a project owns and calibrates.
pub const PATH: &str = "assets/perf/hardware.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Match {
    /// Case-insensitive substrings of the adapter or chip name.
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_cores: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Units {
    pub shaders: u32,
    pub tmus: u32,
    pub rops: u32,
    pub raster_units: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gpu {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub architecture: String,
    /// Tile-based deferred rendering: attachments live in tile memory.
    pub tile_based: bool,
    pub clock_mhz: f64,
    pub units: Units,
    pub fp32_tflops: f64,
    /// Share of the peak FP32 rate real shaders reach, relative to Apple and
    /// RDNA 2 (1.0): dual-issue and shared FP32/INT paths reach less.
    pub alu_efficiency: f64,
    pub bandwidth_gbs: f64,
    pub fill_gpix: f64,
    pub texture_gtex: f64,
    pub triangles_gtri: f64,
    pub sources: Vec<String>,
    #[serde(default)]
    pub estimated: Vec<String>,
    #[serde(default)]
    pub r#match: Match,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cpu {
    pub id: String,
    pub name: String,
    pub cores: u32,
    pub threads: u32,
    pub clock_ghz: f64,
    /// Relative single-thread speed (Geekbench 6 single-core scale).
    pub single_thread: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance_cores: Option<u32>,
    pub sources: Vec<String>,
    #[serde(default)]
    pub estimated: Vec<String>,
    #[serde(default)]
    pub r#match: Match,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// console, handheld, pc or mac.
    pub kind: String,
    pub gpu: String,
    pub cpu: String,
    /// Cores a game may use, when the system keeps some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_cores: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSettings {
    /// Relative half-width of the range of an uncalibrated prediction.
    pub uncalibrated_uncertainty: f64,
    pub calibrated_uncertainty: f64,
    /// Overdraw assumed for render-target traffic on immediate-mode GPUs.
    pub immediate_overdraw: f64,
    /// Share of peak bandwidth that render-target and sampled traffic reach.
    pub memory_efficiency: f64,
    /// Share of CPU stage time that runs in parallel across cores.
    pub cpu_parallel_fraction: f64,
}
/// Correction factors from a real measurement on a machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Calibration {
    pub gpu: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f64>,
    pub host_report: String,
    pub measured_report: String,
    pub date: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Database {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub description: String,
    pub model: ModelSettings,
    pub gpus: Vec<Gpu>,
    pub cpus: Vec<Cpu>,
    pub machines: Vec<Machine>,
    /// By machine id.
    #[serde(default)]
    pub calibrations: BTreeMap<String, Calibration>,
}
impl Database {
    pub fn parse(text: &str) -> Result<Self> {
        let db: Self =
            serde_json::from_str(text).map_err(|e| invalid(format!("Hardware database: {e}")))?;
        db.validate()?;
        Ok(db)
    }
    pub fn validate(&self) -> Result<()> {
        if self.format != FORMAT || self.version != VERSION {
            return Err(invalid(format!(
                "Hardware database must be {FORMAT} version {VERSION}"
            )));
        }
        for g in &self.gpus {
            if [
                g.fp32_tflops,
                g.alu_efficiency,
                g.bandwidth_gbs,
                g.fill_gpix,
                g.texture_gtex,
                g.triangles_gtri,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.)
            {
                return Err(invalid(format!("GPU {}: rates must be positive", g.id)));
            }
        }
        for c in &self.cpus {
            if !c.single_thread.is_finite() || c.single_thread <= 0. || c.cores == 0 {
                return Err(invalid(format!("CPU {}: invalid speed or cores", c.id)));
            }
        }
        for m in &self.machines {
            self.gpu(&m.gpu)?;
            self.cpu(&m.cpu)?;
        }
        for (id, c) in &self.calibrations {
            self.machine(id)?;
            if !c.gpu.is_finite() || c.gpu <= 0. || c.cpu.is_some_and(|f| !f.is_finite() || f <= 0.)
            {
                return Err(invalid(format!(
                    "Calibration {id}: factors must be positive"
                )));
            }
        }
        Ok(())
    }
    pub fn gpu(&self, id: &str) -> Result<&Gpu> {
        self.gpus
            .iter()
            .find(|g| g.id == id)
            .ok_or_else(|| invalid(format!("Unknown GPU profile {id}")))
    }
    pub fn cpu(&self, id: &str) -> Result<&Cpu> {
        self.cpus
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| invalid(format!("Unknown CPU profile {id}")))
    }
    pub fn machine(&self, id: &str) -> Result<&Machine> {
        self.machines
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| invalid(format!("Unknown machine {id}")))
    }
    /// The machine whose GPU matches a report's host: the longest name found
    /// in the adapter or chip name, with equal GPU cores when both say.
    pub fn match_host(&self, host: &serde_json::Value) -> Option<&Machine> {
        let names: Vec<String> = ["gpu", "gpu_adapter", "cpu"]
            .iter()
            .filter_map(|k| host[*k].as_str())
            .map(str::to_lowercase)
            .collect();
        let cores = host["gpu_cores"].as_u64();
        self.machines
            .iter()
            .filter_map(|m| {
                let gpu = self.gpu(&m.gpu).ok()?;
                if gpu.r#match.gpu_cores.is_some()
                    && cores.is_some()
                    && gpu.r#match.gpu_cores != cores
                {
                    return None;
                }
                let best = gpu
                    .r#match
                    .names
                    .iter()
                    .filter(|n| names.iter().any(|h| contains_word(h, &n.to_lowercase())))
                    .map(String::len)
                    .max()?;
                Some((best, m))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, m)| m)
    }
}
/// `needle` in `text`, not followed by more of a model name ("rtx 4060" is
/// not in "rtx 4060 ti"; "apple m4" is not in "apple m4 pro").
fn contains_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(at, _)| {
        let rest = text[at + needle.len()..].trim_start();
        !(rest.starts_with("ti")
            || rest.starts_with("pro")
            || rest.starts_with("max")
            || rest.starts_with("super")
            || rest.starts_with("ultra")
            || rest.starts_with("xt")
            || rest.chars().next().is_some_and(|c| {
                c.is_ascii_alphanumeric() && !text[at + needle.len()..].starts_with(' ')
            }))
    })
}
