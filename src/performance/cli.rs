//! `ignis benchmark ...`: the Benchmark command from a terminal.
use crate::engine::Command;
use crate::service::Service;
use anyhow::{Context, Result, anyhow};
use serde_json::Value;
use std::path::PathBuf;

const BENCHMARK_HELP: &str =
    "ignis benchmark [--root DIRECTORY] [--scene RELATIVE_JSON] [--label NAME]
    [--resolutions 960x540,1920x1080] [--poses N] [--frames N] [--warmup N]
    [--ticks N] [--output RELATIVE_JSON]

Measures the scene on this machine (GPU per pass, CPU per stage, host
hardware) and writes a versioned report, by default under
artifacts/benchmarks/. Build with --release for meaningful CPU times.";

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    args.next()
        .ok_or_else(|| anyhow!("{flag} requires a value"))
}
fn count(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<u32> {
    value(args, flag)?
        .parse()
        .with_context(|| format!("{flag} requires a whole number"))
}

/// Runs `ignis benchmark` with the arguments after `benchmark`.
pub fn benchmark(mut args: impl Iterator<Item = String>, root: PathBuf) -> Result<()> {
    let mut root = root;
    let mut settings = super::benchmark::Settings::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = PathBuf::from(value(&mut args, "--root")?),
            "--scene" => settings.scene = Some(value(&mut args, "--scene")?),
            "--label" => settings.label = Some(value(&mut args, "--label")?),
            "--output" => settings.output = Some(value(&mut args, "--output")?),
            "--poses" => settings.pose_count = count(&mut args, "--poses")?,
            "--frames" => settings.frames = count(&mut args, "--frames")?,
            "--warmup" => settings.warmup_frames = count(&mut args, "--warmup")?,
            "--ticks" => settings.simulation_ticks = count(&mut args, "--ticks")?,
            "--resolutions" => {
                settings.resolutions = value(&mut args, "--resolutions")?
                    .split(',')
                    .map(|r| {
                        let (w, h) = r
                            .split_once('x')
                            .ok_or_else(|| anyhow!("Resolution {r} must be WIDTHxHEIGHT"))?;
                        Ok([w.trim().parse()?, h.trim().parse()?])
                    })
                    .collect::<Result<_>>()?
            }
            "--help" | "-h" => {
                println!("{BENCHMARK_HELP}");
                return Ok(());
            }
            _ => anyhow::bail!("Unknown benchmark argument: {arg}\n\n{BENCHMARK_HELP}"),
        }
    }
    let mut service = Service::new(&root, crate::model::RoomRecipe::default().generate()?)?;
    let reply = service
        .execute(
            Command::Benchmark {
                settings: Box::new(settings),
            }
            .into(),
        )
        .map_err(|e| anyhow!("{}: {}", e.code, e.message))?;
    print_benchmark(&reply.data);
    Ok(())
}

fn print_benchmark(data: &Value) {
    let summary = &data["summary"];
    println!("Relatório: {}", data["path"].as_str().unwrap_or("?"));
    println!("Máquina: {}", data["host"]["id"].as_str().unwrap_or("?"));
    for r in summary["resolutions"].as_array().into_iter().flatten() {
        println!(
            "\n{}x{}: GPU {:.3} ms (pior p95 {:.3}), quadro completo {:.3} ms, CPU encode {:.3} ms, montagem {:.3} ms",
            r["width"],
            r["height"],
            r["gpu_sum_ms"].as_f64().unwrap_or(0.),
            r["gpu_sum_worst_p95_ms"].as_f64().unwrap_or(0.),
            r["wall_ms"].as_f64().unwrap_or(0.),
            r["cpu_render_encode_ms"].as_f64().unwrap_or(0.),
            r["cpu_frame_build_ms"].as_f64().unwrap_or(0.),
        );
        for p in r["passes"].as_array().into_iter().flatten() {
            println!(
                "  {:<28} {:>9.3} ms",
                p["pass"].as_str().unwrap_or("?"),
                p["median_ms"].as_f64().unwrap_or(0.)
            );
        }
        for p in r["scene_parts"].as_array().into_iter().flatten() {
            println!(
                "    {:<26} {:>9.3} ms",
                p["pass"].as_str().unwrap_or("?"),
                p["median_ms"].as_f64().unwrap_or(0.)
            );
        }
    }
    let sim = &data["simulation"];
    if let Some(tick) = sim["tick"]["median"].as_f64() {
        println!(
            "\nSimulação: {tick:.3} ms por tick (p95 {:.3})",
            sim["tick"]["p95"].as_f64().unwrap_or(0.)
        );
        for p in sim["phases"].as_array().into_iter().flatten() {
            println!(
                "  {:<28} {:>9.3} ms",
                p["phase"].as_str().unwrap_or("?"),
                p["median_ms"].as_f64().unwrap_or(0.)
            );
        }
    } else if let Some(reason) = sim["skipped"].as_str() {
        println!("\nSimulação não medida: {reason}");
    }
}

const PREDICT_HELP: &str = "ignis predict --report RELATIVE_JSON [--root DIRECTORY]
    [--targets ps5,xbox-series-x,pc-rtx-4090] [--resolution 1920x1080]
    [--fps 60] [--host MACHINE] [--output RELATIVE_JSON]

ignis calibrate --report RELATIVE_JSON --measured RELATIVE_JSON
    [--target MACHINE] [--host MACHINE] [--root DIRECTORY]

predict: GPU per pass, CPU per stage and FPS on known machines from a
benchmark report. calibrate: stores correction factors for the machine
that measured --measured in assets/perf/hardware.json.";

fn size(text: &str) -> Result<[u32; 2]> {
    let (w, h) = text
        .split_once('x')
        .ok_or_else(|| anyhow!("Resolution {text} must be WIDTHxHEIGHT"))?;
    Ok([w.trim().parse()?, h.trim().parse()?])
}

/// Runs `ignis predict` or `ignis calibrate` with the arguments after it.
pub fn predict(
    calibrate: bool,
    mut args: impl Iterator<Item = String>,
    root: PathBuf,
) -> Result<()> {
    let mut root = root;
    let (mut report, mut measured, mut target, mut host, mut output) =
        (None, None, None, None, None);
    let mut targets = Vec::new();
    let mut resolution = None;
    let mut fps = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = PathBuf::from(value(&mut args, "--root")?),
            "--report" => report = Some(value(&mut args, "--report")?),
            "--measured" => measured = Some(value(&mut args, "--measured")?),
            "--target" => target = Some(value(&mut args, "--target")?),
            "--host" => host = Some(value(&mut args, "--host")?),
            "--output" => output = Some(value(&mut args, "--output")?),
            "--targets" => {
                targets = value(&mut args, "--targets")?
                    .split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            }
            "--resolution" => resolution = Some(size(&value(&mut args, "--resolution")?)?),
            "--fps" => fps = Some(value(&mut args, "--fps")?.parse::<f32>()?),
            "--help" | "-h" => {
                println!("{PREDICT_HELP}");
                return Ok(());
            }
            _ => anyhow::bail!("Unknown argument: {arg}\n\n{PREDICT_HELP}"),
        }
    }
    let report = report.ok_or_else(|| anyhow!("--report is required\n\n{PREDICT_HELP}"))?;
    let mut service = Service::new(&root, crate::model::RoomRecipe::default().generate()?)?;
    let command = if calibrate {
        Command::CalibratePerformance {
            calibration: Box::new(super::predict::Calibration {
                report,
                measured: measured.ok_or_else(|| anyhow!("--measured is required"))?,
                target,
                host,
            }),
        }
    } else {
        Command::PredictPerformance {
            report,
            targets,
            resolution,
            target_fps: fps,
            host,
            output,
        }
    };
    let reply = service
        .execute(command.into())
        .map_err(|e| anyhow!("{}: {}", e.code, e.message))?;
    if calibrate {
        println!("{}", serde_json::to_string_pretty(&reply.data)?);
    } else {
        print_prediction(&reply.data);
    }
    Ok(())
}

/// The prediction as a table.
pub fn print_prediction(data: &Value) {
    println!(
        "Cena {} medida em {} · {}x{} · meta {} FPS",
        data["scene"].as_str().unwrap_or("?"),
        data["host"]["name"].as_str().unwrap_or("?"),
        data["resolution"][0],
        data["resolution"][1],
        data["target_fps"]
    );
    if let Some(path) = data["path"].as_str() {
        println!("Salvo em {path}");
    }
    println!(
        "\n{:<42} {:>8} {:>8} {:>14} {:>4} {:<24} {:>9} {:>9}",
        "Máquina", "GPU ms", "CPU ms", "FPS (faixa)", "lim", "gargalo", "folga60", "folga30"
    );
    let n = |v: &Value| v.as_f64().unwrap_or(0.);
    for p in data["predictions"].as_array().into_iter().flatten() {
        println!(
            "{:<42} {:>8.2} {:>8.2} {:>5.0} ({:>3.0}-{:<3.0}) {:>4} {:<24} {:>+9.2} {:>+9.2}",
            p["name"].as_str().unwrap_or("?"),
            n(&p["gpu_ms"]),
            n(&p["cpu_ms"]),
            n(&p["fps"]),
            n(&p["fps_range"][0]),
            n(&p["fps_range"][1]),
            p["bound"].as_str().unwrap_or("?"),
            p["bottleneck"].as_str().unwrap_or("-"),
            n(&p["headroom_16_6_ms"]),
            n(&p["headroom_33_3_ms"]),
        );
    }
    for note in data["notes"].as_array().into_iter().flatten() {
        println!("\n{}", note.as_str().unwrap_or_default());
    }
}
