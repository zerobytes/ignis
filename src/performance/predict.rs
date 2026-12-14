//! Per-pass performance prediction for other machines from a benchmark
//! report. See docs/performance-prediction.md for the method.
use super::benchmark::round;
use super::hardware::{Cpu, Database, Gpu, Machine};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const FORMAT: &str = "ignis-performance-prediction";
pub const VERSION: u32 = 1;

fn default_resolution() -> [u32; 2] {
    [1920, 1080]
}
fn default_fps() -> f32 {
    60.
}

/// What to predict from which benchmark report.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Project-relative benchmark report measured on this or another machine.
    pub report: String,
    /// Machine ids from the hardware database; empty predicts every machine.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Target render size, such as 1920x1080, 2560x1440 or 3840x2160.
    #[serde(default = "default_resolution")]
    pub resolution: [u32; 2],
    #[serde(default = "default_fps")]
    pub target_fps: f32,
    /// Machine id of the measuring host; omitted, it is matched from the
    /// report's GPU name and core count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Project-relative path to save the prediction as JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}
impl Request {
    pub fn validate(&self) -> Result<()> {
        let [w, h] = self.resolution;
        if !(64..=8192).contains(&w) || !(64..=8192).contains(&h) {
            return Err(invalid("Prediction resolution must be in [64,8192]"));
        }
        if !self.target_fps.is_finite() || !(1.0..=1000.0).contains(&self.target_fps) {
            return Err(invalid("target_fps must be in [1,1000]"));
        }
        if self.targets.len() > 64 {
            return Err(invalid("At most 64 prediction targets"));
        }
        Ok(())
    }
}

/// A real measurement on a target machine, to correct its predictions.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    /// Project-relative report from the usual measuring host.
    pub report: String,
    /// Project-relative report of the same scene and settings measured on
    /// the target machine.
    pub measured: String,
    /// Machine id of the target; omitted, matched from the measured report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Machine id of the usual host; omitted, matched from `report`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// One pass's measured cost at the target resolution, split by bottleneck.
#[derive(Clone, Copy, Default)]
struct Parts {
    alu: f64,
    fill: f64,
    texture: f64,
    geometry: f64,
    memory: f64,
    render_targets: f64,
}
impl Parts {
    fn sum(&self) -> f64 {
        self.alu + self.fill + self.texture + self.geometry + self.memory + self.render_targets
    }
    fn json(&self, factor: f64) -> Value {
        json!({"alu": round(self.alu * factor), "fill": round(self.fill * factor),
            "texture": round(self.texture * factor), "geometry": round(self.geometry * factor),
            "memory": round(self.memory * factor), "render_targets": round(self.render_targets * factor)})
    }
    fn bottleneck(&self) -> &'static str {
        [
            ("alu", self.alu),
            ("fill", self.fill),
            ("texture", self.texture),
            ("geometry", self.geometry),
            ("memory", self.memory),
            ("render_targets", self.render_targets),
        ]
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or("alu", |p| p.0)
    }
}

/// A pass as measured: fit and counters.
struct Pass {
    label: String,
    fixed_ms: f64,
    ms_per_megapixel: f64,
    counters: Value,
    measured_megapixels: f64,
}

/// The measured passes, with the scene pass replaced by its parts.
fn passes(report: &Value) -> Result<Vec<Pass>> {
    let summary = &report["summary"];
    let resolutions = summary["resolutions"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or_else(|| invalid("Benchmark report has no resolutions"))?;
    // Counters of the largest measured size.
    let largest = resolutions
        .iter()
        .max_by(|a, b| {
            a["megapixels"]
                .as_f64()
                .unwrap_or(0.)
                .total_cmp(&b["megapixels"].as_f64().unwrap_or(0.))
        })
        .unwrap();
    let fits = summary["fits"].as_array().cloned().unwrap_or_default();
    let fit = |label: &str| {
        fits.iter()
            .find(|f| f["pass"] == label)
            .map_or((0., 0.), |f| {
                (
                    f["fixed_ms"].as_f64().unwrap_or(0.),
                    f["ms_per_megapixel"].as_f64().unwrap_or(0.),
                )
            })
    };
    let parts: Vec<String> = largest["scene_parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["pass"].as_str().map(String::from))
        .collect();
    let mut out = Vec::new();
    for p in largest["passes"].as_array().into_iter().flatten() {
        let label = p["pass"].as_str().unwrap_or_default();
        let labels = if label == "scene" && !parts.is_empty() {
            parts.clone()
        } else {
            vec![label.to_string()]
        };
        for l in labels {
            let (fixed_ms, ms_per_megapixel) = fit(&l);
            out.push(Pass {
                counters: largest["counters"][&l].clone(),
                label: l,
                fixed_ms,
                ms_per_megapixel,
                measured_megapixels: largest["megapixels"].as_f64().unwrap_or(1.),
            });
        }
    }
    Ok(out)
}

/// Splits a pass's host time at `megapixels` into bottleneck components.
fn decompose(pass: &Pass, host: &Gpu, megapixels: f64, eff: f64) -> (Parts, f64) {
    let c = &pass.counters;
    let kind = c["kind"].as_str().unwrap_or("compute");
    let n = |k: &str| c[k].as_f64().unwrap_or(0.);
    // Shadow maps keep their size; screen passes follow the render size.
    let pixels = if pass.label.starts_with("shadow") {
        n("pixels")
    } else {
        n("pixels") * megapixels / pass.measured_megapixels.max(1e-6)
    };
    let pixel_ms = pass.ms_per_megapixel * megapixels;
    let fixed_ms = pass.fixed_ms;
    let mut parts = Parts::default();
    // Pixel-dependent time: what fill, texturing and sampled traffic need at
    // peak rate, the rest is shading.
    let (fill, texture, memory) = match kind {
        "raster" => (
            pixels / (host.fill_gpix * 1e6),
            2. * pixels / (host.texture_gtex * 1e6),
            0.,
        ),
        "depth_only" => (pixels / (host.fill_gpix * 2e6), 0., 0.),
        "fullscreen" => (
            pixels / (host.fill_gpix * 1e6),
            n("sampled_bytes_per_pixel") / 4. * pixels / (host.texture_gtex * 1e6),
            n("sampled_bytes_per_pixel") * pixels / (host.bandwidth_gbs * eff * 1e6),
        ),
        _ => (0., 0., 0.),
    };
    let bound = fill + texture + memory;
    let scale = if bound > pixel_ms && bound > 0. {
        pixel_ms / bound
    } else {
        1.
    };
    parts.fill = fill * scale;
    parts.texture = texture * scale;
    parts.memory = memory * scale;
    parts.alu = (pixel_ms - bound * scale).max(0.);
    // Fixed time: geometry at peak triangle rate, the rest is shader work.
    let geometry = (n("triangles") / (host.triangles_gtri * 1e6)).min(fixed_ms);
    parts.geometry = geometry;
    parts.alu += fixed_ms - geometry;
    (parts, pixels)
}

/// Host components scaled to a target, plus render-target traffic an
/// immediate-mode target pays that a tile-based host keeps on chip.
fn scale(parts: Parts, pass: &Pass, pixels: f64, host: &Gpu, target: &Gpu, db: &Database) -> Parts {
    let alu = |g: &Gpu| g.fp32_tflops * g.alu_efficiency;
    let mut out = Parts {
        alu: parts.alu * alu(host) / alu(target),
        fill: parts.fill * host.fill_gpix / target.fill_gpix,
        texture: parts.texture * host.texture_gtex / target.texture_gtex,
        geometry: parts.geometry * host.triangles_gtri / target.triangles_gtri,
        memory: parts.memory * host.bandwidth_gbs / target.bandwidth_gbs,
        render_targets: 0.,
    };
    if host.tile_based && !target.tile_based {
        let c = &pass.counters;
        let n = |k: &str| c[k].as_f64().unwrap_or(0.);
        let overdraw = db.model.immediate_overdraw;
        let bytes = match c["kind"].as_str().unwrap_or("compute") {
            // Colour written per covered fragment; depth read and written.
            "raster" => {
                n("color_bytes_per_pixel") * overdraw + n("depth_bytes_per_pixel") * 2. * overdraw
            }
            "depth_only" => n("depth_bytes_per_pixel") * 2. * overdraw,
            "fullscreen" => n("color_bytes_per_pixel"),
            _ => 0.,
        };
        out.render_targets =
            bytes * pixels / (target.bandwidth_gbs * db.model.memory_efficiency * 1e6);
    }
    out
}

/// CPU stage time on `target` from time on `host`: single-thread speed and
/// the parallel share spread over the cores each may use.
fn cpu_factor(host: &Cpu, host_cores: u32, target: &Cpu, target_cores: u32, p: f64) -> f64 {
    let spread = |cores: u32| (1. - p) + p / f64::from(cores.max(1));
    host.single_thread / target.single_thread * spread(target_cores) / spread(host_cores)
}

fn host_machine<'a>(db: &'a Database, report: &Value, id: Option<&str>) -> Result<&'a Machine> {
    match id {
        Some(id) => db.machine(id),
        None => db.match_host(&report["host"]).ok_or_else(|| {
            invalid(format!(
                "No hardware profile matches the report's host ({}); pass host",
                report["host"]["gpu"]
            ))
        }),
    }
}

/// Predicted frame on one machine; `calibrated` applies its stored factors.
fn predict_machine(
    db: &Database,
    report: &Value,
    host: &Machine,
    target: &Machine,
    resolution: [u32; 2],
    target_fps: f64,
    calibrated: bool,
) -> Result<Value> {
    let host_gpu = db.gpu(&host.gpu)?;
    let host_cpu = db.cpu(&host.cpu)?;
    let gpu = db.gpu(&target.gpu)?;
    let cpu = db.cpu(&target.cpu)?;
    let calibration = calibrated
        .then(|| db.calibrations.get(&target.id))
        .flatten();
    let gpu_factor = calibration.map_or(1., |c| c.gpu);
    let megapixels = f64::from(resolution[0]) * f64::from(resolution[1]) / 1e6;
    let mut gpu_ms = 0.;
    let mut rows = Vec::new();
    for pass in passes(report)? {
        let (host_parts, pixels) =
            decompose(&pass, host_gpu, megapixels, db.model.memory_efficiency);
        let parts = scale(host_parts, &pass, pixels, host_gpu, gpu, db);
        let ms = parts.sum() * gpu_factor;
        gpu_ms += ms;
        rows.push(
            json!({"pass": pass.label, "ms": round(ms), "host_ms": round(host_parts.sum()),
            "bottleneck": parts.bottleneck(), "components": parts.json(gpu_factor)}),
        );
    }
    rows.sort_by(|a, b| {
        b["ms"]
            .as_f64()
            .unwrap_or(0.)
            .total_cmp(&a["ms"].as_f64().unwrap_or(0.))
    });
    // CPU: encoding and frame building every frame, simulation ticks at 60 Hz.
    let largest = report["summary"]["resolutions"]
        .as_array()
        .and_then(|r| r.last())
        .cloned()
        .unwrap_or(Value::Null);
    let ticks_per_frame = 60. / target_fps;
    let mut stages = vec![
        (
            "render_encode".to_string(),
            largest["cpu_render_encode_ms"].as_f64().unwrap_or(0.),
        ),
        (
            "frame_build".to_string(),
            largest["cpu_frame_build_ms"].as_f64().unwrap_or(0.),
        ),
    ];
    for phase in report["simulation"]["phases"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let ms = phase["median_ms"].as_f64().unwrap_or(0.);
        if ms > 0. {
            stages.push((
                format!("simulation.{}", phase["phase"].as_str().unwrap_or("?")),
                ms * ticks_per_frame,
            ));
        }
    }
    let factor = cpu_factor(
        host_cpu,
        host_cpu.performance_cores.unwrap_or(host_cpu.cores),
        cpu,
        target
            .available_cores
            .unwrap_or(cpu.performance_cores.unwrap_or(cpu.cores)),
        db.model.cpu_parallel_fraction,
    ) * calibration.and_then(|c| c.cpu).unwrap_or(1.);
    let cpu_stages: Vec<Value> = stages
        .iter()
        .map(|(stage, ms)| json!({"stage": stage, "ms": round(ms * factor), "host_ms": round(*ms)}))
        .collect();
    let cpu_ms: f64 = stages.iter().map(|(_, ms)| ms * factor).sum();
    let uncertainty = if calibration.is_some() {
        db.model.calibrated_uncertainty
    } else {
        db.model.uncalibrated_uncertainty
    };
    let frame_ms = gpu_ms.max(cpu_ms);
    let budget = 1000. / target_fps;
    let range = |ms: f64| {
        json!([
            round(ms * (1. - uncertainty)),
            round(ms * (1. + uncertainty))
        ])
    };
    let fps = |ms: f64| {
        if ms > 0. {
            (1000. / ms * 10.).round() / 10.
        } else {
            0.
        }
    };
    Ok(json!({
        "machine": target.id, "name": target.name, "kind": target.kind,
        "gpu": gpu.name, "cpu": cpu.name,
        "gpu_ms": round(gpu_ms), "gpu_range_ms": range(gpu_ms),
        "cpu_ms": round(cpu_ms), "cpu_range_ms": range(cpu_ms),
        "frame_ms": round(frame_ms),
        "fps": fps(frame_ms), "fps_range": [fps(frame_ms * (1. + uncertainty)), fps(frame_ms * (1. - uncertainty))],
        "bound": if gpu_ms >= cpu_ms { "gpu" } else { "cpu" },
        "bottleneck_pass": rows.first().map(|r| r["pass"].clone()),
        // The most expensive GPU pass or CPU stage, whichever side limits.
        "bottleneck": if gpu_ms >= cpu_ms {
            rows.first().map(|r| r["pass"].clone())
        } else {
            cpu_stages.iter().max_by(|a, b| a["ms"].as_f64().unwrap_or(0.).total_cmp(&b["ms"].as_f64().unwrap_or(0.))).map(|s| s["stage"].clone())
        },
        "headroom_16_6_ms": round(1000. / 60. - frame_ms),
        "headroom_33_3_ms": round(1000. / 30. - frame_ms),
        "meets_target": frame_ms * (1. + uncertainty) <= budget,
        "may_meet_target": frame_ms * (1. - uncertainty) <= budget,
        "uncertainty": uncertainty,
        "calibrated": calibration.is_some(),
        "passes": rows, "cpu_stages": cpu_stages,
    }))
}

/// Prediction document for `request` from `report`.
pub fn predict(db: &Database, report: &Value, request: &Request) -> Result<Value> {
    request.validate()?;
    let host = host_machine(db, report, request.host.as_deref())?;
    let targets: Vec<&Machine> = if request.targets.is_empty() {
        db.machines.iter().collect()
    } else {
        request
            .targets
            .iter()
            .map(|t| db.machine(t))
            .collect::<Result<_>>()?
    };
    let predictions = targets
        .iter()
        .map(|t| {
            predict_machine(
                db,
                report,
                host,
                t,
                request.resolution,
                f64::from(request.target_fps),
                true,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut notes = vec![
        "Model per pass: the measured fixed and per-megapixel cost is split into ALU, fill, texture, geometry and memory by peak rates, each scaled by the host/target ratio; immediate-mode targets add render-target traffic that tile-based hosts keep on chip.".to_string(),
        "CPU stages scale by single-thread speed and a parallel share over the usable cores; simulation runs at 60 Hz.".to_string(),
    ];
    if report["build"]["optimized"] == false {
        notes.push("The report comes from an unoptimized build: CPU predictions are far too slow; benchmark with --release.".into());
    }
    Ok(json!({
        "format": FORMAT, "version": VERSION,
        "report": request.report,
        "scene": report["scene"]["label"],
        "host": {"machine": host.id, "name": host.name, "measured_on": report["host"]["id"]},
        "resolution": request.resolution, "target_fps": request.target_fps,
        "predictions": predictions,
        "notes": notes,
    }))
}

/// Correction factors for `target` from a report measured on it.
pub fn calibrate(
    db: &Database,
    report: &Value,
    measured: &Value,
    request: &Calibration,
) -> Result<(String, super::hardware::Calibration)> {
    let host = host_machine(db, report, request.host.as_deref())?;
    let target = host_machine(db, measured, request.target.as_deref())?;
    if host.id == target.id {
        return Err(invalid("Calibration needs a report from another machine"));
    }
    let largest = measured["summary"]["resolutions"]
        .as_array()
        .and_then(|r| r.last())
        .ok_or_else(|| invalid("Measured report has no resolutions"))?;
    let resolution = [
        largest["width"].as_u64().unwrap_or(1920) as u32,
        largest["height"].as_u64().unwrap_or(1080) as u32,
    ];
    let predicted = predict_machine(db, report, host, target, resolution, 60., false)?;
    let gpu = largest["gpu_sum_ms"].as_f64().unwrap_or(0.)
        / predicted["gpu_ms"].as_f64().unwrap_or(0.).max(1e-6);
    let optimized = report["build"]["optimized"] == true && measured["build"]["optimized"] == true;
    let measured_cpu = largest["cpu_render_encode_ms"].as_f64().unwrap_or(0.)
        + largest["cpu_frame_build_ms"].as_f64().unwrap_or(0.)
        + measured["simulation"]["tick"]["median"]
            .as_f64()
            .unwrap_or(0.);
    let cpu = (optimized && measured_cpu > 0.)
        .then(|| measured_cpu / predicted["cpu_ms"].as_f64().unwrap_or(0.).max(1e-6));
    if !gpu.is_finite() || gpu <= 0. {
        return Err(invalid("Measured report has no GPU time to calibrate with"));
    }
    Ok((
        target.id.clone(),
        super::hardware::Calibration {
            gpu: round(gpu),
            cpu: cpu.map(round),
            host_report: request.report.clone(),
            measured_report: request.measured.clone(),
            date: super::benchmark::utc_date(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs()),
            ),
        },
    ))
}
