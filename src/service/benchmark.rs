//! `Benchmark`: measures the open (or given) scene on this machine and
//! writes a versioned report. See docs/performance-prediction.md.
use super::*;
use crate::performance::benchmark::{self as bench, PassSeries, Settings};

impl Service {
    pub(crate) fn benchmark(&mut self, settings: &Settings) -> Result<Value> {
        settings.validate()?;
        if let Some(path) = &settings.scene {
            self.execute(Command::LoadScene { path: path.clone() }.into())?;
        }
        if self.engine.planet_active() {
            return Err(invalid(
                "Benchmark measures local scenes; disable the planet runtime first",
            ));
        }
        if self.profiled_renderer.is_none() {
            let instance = wgpu::Instance::new(&Default::default());
            self.profiled_renderer = Some(
                pollster::block_on(Renderer::new_profiled(&instance, None)).map_err(|e| Error {
                    code: "graphics_unavailable",
                    message: e.to_string(),
                })?,
            );
        }
        let mut renderer = self.profiled_renderer.take().unwrap();
        let measured = self.benchmark_gpu(&mut renderer, settings);
        let adapter = renderer.adapter.get_info();
        let renderer_info = renderer.info();
        self.profiled_renderer = Some(renderer);
        let (measurements, summary) = measured?;
        let simulation = self.benchmark_simulation(settings.simulation_ticks);
        let host = crate::performance::host::detect(&adapter);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let label = settings.label.clone().unwrap_or_else(|| {
            settings
                .scene
                .as_deref()
                .or(self.scene_path.as_deref())
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| {
                    let n = n.to_string_lossy();
                    n.split('.').next().unwrap_or(&n).to_string()
                })
                .unwrap_or_else(|| "open-scene".into())
        });
        let date = bench::utc_date(now);
        let output = settings.output.clone().unwrap_or_else(|| {
            format!(
                "artifacts/benchmarks/{}-{}-{date}.json",
                bench::slug(&label),
                host["id"].as_str().unwrap_or("host")
            )
        });
        let mut notes = vec![
            "GPU times are pass timestamps of offscreen frames; presentation and readback are excluded.".to_string(),
            "The scene pass is measured whole; scene_parts split it by a second run with one pass per part and keep the whole time.".to_string(),
        ];
        if cfg!(debug_assertions) {
            notes.push("Debug build: CPU times are far slower than a release build; measure with --release before predicting CPU.".into());
        }
        let report = json!({
            "format": bench::FORMAT,
            "version": bench::VERSION,
            "created_unix_s": now,
            "date": date,
            "build": {"id": env!("IGNIS_BUILD_ID"), "optimized": !cfg!(debug_assertions)},
            "host": host,
            "renderer": {"name": adapter.name, "backend": format!("{:?}", adapter.backend),
                "tile_based": matches!(adapter.backend, wgpu::Backend::Metal) && adapter.name.starts_with("Apple")},
            "scene": {"label": label, "path": settings.scene.as_ref().or(self.scene_path.as_ref()),
                "revision": self.engine.revision, "tick": self.engine.simulation.tick,
                "entities": self.engine.scene.entities.len(),
                "instancing": renderer_info["instancing"], "visibility": renderer_info["visibility"]},
            "settings": settings,
            "environment": std::env::vars()
                .filter(|(k, _)| k.starts_with("IGNIS_"))
                .collect::<std::collections::BTreeMap<_, _>>(),
            "summary": summary,
            "measurements": measurements,
            "simulation": simulation,
            "notes": notes,
        });
        let bytes = serde_json::to_vec_pretty(&report).map_err(|e| invalid(e.to_string()))?;
        let path = self.write(&output, &bytes)?;
        Ok(
            json!({"path": path, "host": report["host"], "scene": report["scene"],
            "summary": report["summary"], "simulation": report["simulation"], "notes": report["notes"]}),
        )
    }

    fn benchmark_gpu(
        &self,
        renderer: &mut Renderer,
        settings: &Settings,
    ) -> Result<(Vec<Value>, Value)> {
        let failed = |e: anyhow::Error| Error {
            code: "benchmark_failed",
            message: e.to_string(),
        };
        let cameras = settings.cameras(&self.engine.scene.camera);
        let mut frame = self.game_frame();
        let mut measurements = Vec::new();
        for (pose, camera) in cameras.iter().enumerate() {
            for &[width, height] in &settings.resolutions {
                let mut series = PassSeries::default();
                let (mut cpu, mut wall, mut build) = (Vec::new(), Vec::new(), Vec::new());
                for i in 0..settings.warmup_frames + settings.frames {
                    let started = std::time::Instant::now();
                    self.update_game_frame(&mut frame);
                    let build_ms = started.elapsed().as_secs_f64() * 1000.;
                    frame.camera = camera.clone();
                    let drawn = renderer
                        .benchmark_draw(&frame, width, height, false)
                        .map_err(failed)?;
                    if i >= settings.warmup_frames {
                        series.push(&drawn.passes);
                        cpu.push(drawn.cpu_ms);
                        wall.push(drawn.wall_ms);
                        build.push(build_ms);
                    }
                }
                let counters = renderer.pass_counters(&frame, width, height);
                // The split run, for the share of each part of the scene pass.
                let mut parts = PassSeries::default();
                for i in 0..settings.warmup_frames.div_ceil(2) + settings.frames.div_ceil(2) {
                    let drawn = renderer
                        .benchmark_draw(&frame, width, height, true)
                        .map_err(failed)?;
                    if i >= settings.warmup_frames.div_ceil(2) {
                        let only: Vec<_> = drawn
                            .passes
                            .iter()
                            .filter(|(l, _)| l.starts_with("scene_"))
                            .copied()
                            .collect();
                        parts.push(&only);
                    }
                }
                let passes = series.report();
                let scene_ms = passes
                    .iter()
                    .find(|p| p["pass"] == "scene")
                    .and_then(|p| p["median_ms"].as_f64())
                    .unwrap_or(0.);
                let part_medians: Vec<(&str, f64)> = parts
                    .labels
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        (
                            *l,
                            bench::summary(&parts.samples(i))["median"]
                                .as_f64()
                                .unwrap_or(0.),
                        )
                    })
                    .collect();
                let split_total: f64 = part_medians.iter().map(|p| p.1).sum();
                let scene_parts: Vec<Value> = part_medians
                    .iter()
                    .map(|(label, ms)| {
                        let share = if split_total > 0. { ms / split_total } else { 0. };
                        json!({"pass": label, "share": bench::round(share), "ms": bench::round(scene_ms * share), "split_median_ms": ms})
                    })
                    .collect();
                measurements.push(json!({
                    "pose": pose, "camera": camera, "width": width, "height": height,
                    "megapixels": f64::from(width * height) / 1e6,
                    "frames": settings.frames,
                    "gpu": {"passes": passes, "sum": bench::summary(&series.sums()), "wall": bench::summary(&wall)},
                    "cpu": {"render_encode": bench::summary(&cpu), "frame_build": bench::summary(&build)},
                    "scene_parts": scene_parts,
                    "split_scene_total_ms": bench::round(split_total),
                    "counters": counters,
                }));
            }
        }
        let summary = summarize(&measurements, &settings.resolutions, cameras.len());
        Ok((measurements, summary))
    }

    /// Ticks of a copy of the world, restored from an in-memory checkpoint.
    fn benchmark_simulation(&self, ticks: u32) -> Value {
        if ticks == 0 {
            return json!({"skipped": "simulation_ticks is 0"});
        }
        if self.remote_client() {
            return json!({"skipped": "a remote client has no authoritative world"});
        }
        let copy = crate::checkpoint::Checkpoint::capture(&self.engine)
            .and_then(|c| c.encode())
            .and_then(|bytes| Engine::from_checkpoint(&bytes, None));
        let mut engine = match copy {
            Ok(engine) => engine,
            Err(e) => return json!({"skipped": format!("world copy failed: {}", e.message)}),
        };
        let warmup = (ticks / 4).min(30);
        let phases = crate::tick_profile::PHASES;
        let mut per_phase = vec![Vec::new(); phases.len()];
        let mut tick_ms = Vec::new();
        for i in 0..warmup + ticks {
            let started = std::time::Instant::now();
            if let Err(e) = engine.advance(1) {
                return json!({"skipped": format!("tick failed: {}", e.message)});
            }
            let ms = started.elapsed().as_secs_f64() * 1000.;
            if i >= warmup {
                tick_ms.push(ms);
                for (p, ns) in engine.simulation.tick_profile.last_ns().iter().enumerate() {
                    per_phase[p].push(*ns as f64 / 1e6);
                }
            }
        }
        json!({
            "ticks": ticks, "warmup_ticks": warmup, "tick_rate_hz": 60,
            "tick": bench::summary(&tick_ms),
            "phases": phases.iter().zip(&per_phase).map(|(phase, samples)| {
                let s = bench::summary(samples);
                json!({"phase": phase, "median_ms": s["median"], "p95_ms": s["p95"], "mean_ms": s["mean"]})
            }).collect::<Vec<_>>(),
            "actors": engine.simulation.actors.actors.len(),
            "threads": crate::parallel::inspect(),
        })
    }
}

/// Labels of `key` entries across rows, in first-seen order.
fn labels(rows: &[&Value], key: &dyn Fn(&Value) -> Option<Vec<Value>>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for row in rows {
        for p in key(row).into_iter().flatten() {
            let l = p["pass"].as_str().unwrap_or_default().to_string();
            if !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out
}

/// Per resolution: each pass's mean over poses of its median and worst p95,
/// the scene parts the same way, and mean counters. Then a fixed plus
/// per-megapixel fit of each pass over the resolutions.
fn summarize(measurements: &[Value], resolutions: &[[u32; 2]], poses: usize) -> Value {
    let mut points: Vec<(String, Vec<(f64, f64)>)> = Vec::new();
    let mut add_point = |pass: &str, mp: f64, ms: f64| match points.iter_mut().find(|p| p.0 == pass)
    {
        Some(p) => p.1.push((mp, ms)),
        None => points.push((pass.to_string(), vec![(mp, ms)])),
    };
    let mut out = Vec::new();
    for &[width, height] in resolutions {
        let rows: Vec<&Value> = measurements
            .iter()
            .filter(|m| m["width"] == width && m["height"] == height)
            .collect();
        let mp = f64::from(width * height) / 1e6;
        let mean_of = |f: &dyn Fn(&Value) -> f64| {
            rows.iter().map(|r| f(r)).sum::<f64>() / rows.len().max(1) as f64
        };
        let pick = |row: &Value, key: &str, label: &str, field: &str| {
            let list = if key == "gpu" {
                &row["gpu"]["passes"]
            } else {
                &row[key]
            };
            list.as_array()
                .and_then(|a| a.iter().find(|p| p["pass"] == label))
                .and_then(|p| p[field].as_f64())
                .unwrap_or(0.)
        };
        let mut passes = Vec::new();
        for label in labels(&rows, &|r| r["gpu"]["passes"].as_array().cloned()) {
            let ms = mean_of(&|r| pick(r, "gpu", &label, "median_ms"));
            let worst = rows
                .iter()
                .map(|r| pick(r, "gpu", &label, "p95_ms"))
                .fold(0., f64::max);
            add_point(&label, mp, ms);
            passes.push(json!({"pass": label, "median_ms": bench::round(ms), "worst_p95_ms": bench::round(worst)}));
        }
        let mut parts = Vec::new();
        for label in labels(&rows, &|r| r["scene_parts"].as_array().cloned()) {
            let ms = mean_of(&|r| pick(r, "scene_parts", &label, "ms"));
            add_point(&label, mp, ms);
            parts.push(json!({"pass": label, "median_ms": bench::round(ms)}));
        }
        let stat = |r: &Value, path: [&str; 3]| r[path[0]][path[1]][path[2]].as_f64().unwrap_or(0.);
        let counter_sets: Vec<&Value> = rows.iter().map(|r| &r["counters"]).collect();
        out.push(json!({
            "width": width, "height": height, "megapixels": mp,
            "passes": passes, "scene_parts": parts,
            "gpu_sum_ms": bench::round(mean_of(&|r| stat(r, ["gpu", "sum", "median"]))),
            "gpu_sum_worst_p95_ms": bench::round(rows.iter().map(|r| stat(r, ["gpu", "sum", "p95"])).fold(0., f64::max)),
            "wall_ms": bench::round(mean_of(&|r| stat(r, ["gpu", "wall", "median"]))),
            "cpu_render_encode_ms": bench::round(mean_of(&|r| stat(r, ["cpu", "render_encode", "median"]))),
            "cpu_frame_build_ms": bench::round(mean_of(&|r| stat(r, ["cpu", "frame_build", "median"]))),
            "counters": bench::mean_counters(&counter_sets),
        }));
    }
    let fits: Vec<Value> = points
        .iter()
        .map(|(pass, pts)| {
            let (fixed, slope) = bench::fit(pts);
            json!({"pass": pass, "fixed_ms": bench::round(fixed), "ms_per_megapixel": bench::round(slope)})
        })
        .collect();
    json!({"poses": poses, "resolutions": out, "fits": fits})
}

impl Service {
    /// The project's hardware database, or the engine's copy when the
    /// project has none.
    pub(crate) fn hardware_database(&self) -> Result<crate::performance::hardware::Database> {
        let path = self.resolve(crate::performance::hardware::PATH)?;
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                crate::performance::hardware::EMBEDDED.to_string()
            }
            Err(e) => return Err(invalid(format!("Hardware database: {e}"))),
        };
        crate::performance::hardware::Database::parse(&text)
    }
    fn benchmark_report(&self, path: &str) -> Result<Value> {
        let text = std::fs::read_to_string(self.resolve(path)?)
            .map_err(|e| invalid(format!("Benchmark report {path}: {e}")))?;
        let report: Value = serde_json::from_str(&text)
            .map_err(|e| invalid(format!("Benchmark report {path}: {e}")))?;
        if report["format"] != bench::FORMAT || report["version"] != bench::VERSION {
            return Err(invalid(format!(
                "{path} is not a {} version {} report",
                bench::FORMAT,
                bench::VERSION
            )));
        }
        Ok(report)
    }
    pub(crate) fn predict_performance(
        &mut self,
        request: &crate::performance::predict::Request,
    ) -> Result<Value> {
        let db = self.hardware_database()?;
        let report = self.benchmark_report(&request.report)?;
        let mut prediction = crate::performance::predict::predict(&db, &report, request)?;
        if let Some(output) = &request.output {
            let bytes =
                serde_json::to_vec_pretty(&prediction).map_err(|e| invalid(e.to_string()))?;
            prediction["path"] = json!(self.write(output, &bytes)?);
        }
        self.performance.prediction = Some(prediction.clone());
        Ok(prediction)
    }
    pub(crate) fn calibrate_performance(
        &self,
        request: &crate::performance::predict::Calibration,
    ) -> Result<Value> {
        let mut db = self.hardware_database()?;
        let report = self.benchmark_report(&request.report)?;
        let measured = self.benchmark_report(&request.measured)?;
        let (machine, calibration) =
            crate::performance::predict::calibrate(&db, &report, &measured, request)?;
        let reply = json!({"machine": machine, "calibration": calibration,
            "database": crate::performance::hardware::PATH});
        db.calibrations.insert(machine, calibration);
        db.validate()?;
        let mut bytes = serde_json::to_vec_pretty(&db).map_err(|e| invalid(e.to_string()))?;
        bytes.push(b'\n');
        self.write(crate::performance::hardware::PATH, &bytes)?;
        Ok(reply)
    }
}
