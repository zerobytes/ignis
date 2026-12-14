//! `ignis benchmark ...`: the Benchmark command from a terminal.
use crate::engine::Command;
use crate::service::Service;
use anyhow::{Context, Result, anyhow, ensure};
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

/// Checks a report file is a benchmark report this build understands.
pub fn ensure_report(report: &Value) -> Result<()> {
    ensure!(
        report["format"] == super::benchmark::FORMAT,
        "Not an Ignis benchmark report"
    );
    ensure!(
        report["version"] == super::benchmark::VERSION,
        "Benchmark report version {} is not {}",
        report["version"],
        super::benchmark::VERSION
    );
    Ok(())
}
