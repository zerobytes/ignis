//! The measuring machine: CPU, GPU and memory, read from the operating
//! system. Every field is best effort; a missing tool leaves it null.
use serde_json::{Value, json};

fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}
fn sysctl(key: &str) -> Option<String> {
    run("sysctl", &["-n", key])
}
fn number(text: Option<String>) -> Option<u64> {
    text?.trim().parse().ok()
}

/// Host description for a benchmark report. `id` is a short slug for file
/// names, such as `apple-m4-pro-20c`.
pub fn detect(adapter: &wgpu::AdapterInfo) -> Value {
    let logical = std::thread::available_parallelism().map_or(0, |n| n.get());
    let mut host = json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpu_logical_cores": logical,
        "gpu_adapter": adapter.name,
        "gpu_backend": format!("{:?}", adapter.backend),
        "gpu_device_type": format!("{:?}", adapter.device_type),
        "gpu_driver": adapter.driver,
        "gpu_driver_info": adapter.driver_info,
    });
    match std::env::consts::OS {
        "macos" => {
            host["cpu"] = json!(sysctl("machdep.cpu.brand_string"));
            host["cpu_performance_cores"] = json!(number(sysctl("hw.perflevel0.physicalcpu")));
            host["cpu_efficiency_cores"] = json!(number(sysctl("hw.perflevel1.physicalcpu")));
            host["memory_bytes"] = json!(number(sysctl("hw.memsize")));
            host["os_version"] = json!(run("sw_vers", &["-productVersion"]));
            if let Some(text) = run("system_profiler", &["SPDisplaysDataType", "-json"])
                && let Ok(doc) = serde_json::from_str::<Value>(&text)
                && let Some(gpu) = doc["SPDisplaysDataType"].as_array().and_then(|a| a.first())
            {
                host["gpu"] = gpu["sppci_model"].clone();
                host["gpu_cores"] = json!(
                    gpu["sppci_cores"]
                        .as_str()
                        .and_then(|c| c.parse::<u32>().ok())
                );
            }
        }
        "linux" => {
            let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
            host["cpu"] = json!(
                cpuinfo
                    .lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split(':').nth(1))
                    .map(|s| s.trim().to_string())
            );
            let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
            host["memory_bytes"] = json!(
                meminfo
                    .lines()
                    .find(|l| l.starts_with("MemTotal"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|k| k.parse::<u64>().ok())
                    .map(|k| k * 1024)
            );
            if let Some(text) = run(
                "nvidia-smi",
                &[
                    "--query-gpu=name,memory.total,clocks.max.sm,driver_version",
                    "--format=csv,noheader,nounits",
                ],
            ) {
                let fields: Vec<_> = text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split(',')
                    .map(str::trim)
                    .collect();
                host["gpu"] = json!(fields.first());
                host["gpu_memory_mib"] = json!(fields.get(1).and_then(|m| m.parse::<u64>().ok()));
                host["gpu_max_clock_mhz"] =
                    json!(fields.get(2).and_then(|m| m.parse::<u64>().ok()));
                host["gpu_driver"] = json!(fields.get(3));
            }
        }
        _ => {}
    }
    if host["gpu"].is_null() {
        host["gpu"] = json!(adapter.name);
    }
    let gpu = host["gpu"].as_str().unwrap_or("gpu").to_string();
    let id = match host["gpu_cores"].as_u64() {
        Some(cores) => format!("{}-{cores}c", super::benchmark::slug(&gpu)),
        None => super::benchmark::slug(&gpu),
    };
    host["id"] = json!(id);
    host
}
