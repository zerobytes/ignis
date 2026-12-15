//! `ignis loadtest`: many windowless clients in one process against a host.
//!
//! Each client joins, decodes every frame it is sent into its replica (as a
//! real client does) and confirms it, and walks: every 50 ms it sends a
//! movement in a direction that turns slowly. Input latency is the time from
//! sending a movement to the owner view confirming it (`input_ack`): one way
//! to the host, the wait for the next snapshot and one way back. The report
//! is JSON on stdout.
use super::{client::Connector, protocol::Movement};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

struct Options {
    address: SocketAddr,
    certificate: Vec<u8>,
    clients: usize,
    seconds: f64,
    warmup: f64,
    /// Simulated network for every client, each through its own relay.
    conditions: Option<super::conditions::Conditions>,
}
fn options(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let (mut address, mut certificate, mut clients, mut seconds, mut warmup) =
        (None, None, 100, 20., 5.);
    let mut conditions: Option<super::conditions::Conditions> = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--address" => address = Some(value()?.parse().context("--address IP:port")?),
            "--certificate" => {
                let path = value()?;
                let text = std::fs::read_to_string(&path).with_context(|| path.clone())?;
                certificate = Some(
                    base64::engine::general_purpose::STANDARD
                        .decode(text.trim())
                        .context("--certificate: base64 DER as inspect_multiplayer_host gives")?,
                );
            }
            "--clients" => clients = value()?.parse()?,
            "--seconds" => seconds = value()?.parse()?,
            "--warmup" => warmup = value()?.parse()?,
            "--latency-ms" => conditions.get_or_insert_default().latency_ms = value()?.parse()?,
            "--jitter-ms" => conditions.get_or_insert_default().jitter_ms = value()?.parse()?,
            "--loss-percent" => {
                conditions.get_or_insert_default().loss_percent = value()?.parse()?
            }
            "--help" | "-h" => {
                println!(
                    "ignis loadtest --address IP:port --certificate FILE [--clients 100] [--seconds 20] [--warmup 5]\n\
                     [--latency-ms 0] [--jitter-ms 0] [--loss-percent 0]: a simulated network per client, both ways.\n\
                     FILE holds the host's certificate_der (base64) from inspect_multiplayer_host.\n\
                     Clients join, decode and confirm frames and walk; the report (JSON) goes to stdout."
                );
                std::process::exit(0);
            }
            other => bail!("Unknown loadtest option {other}"),
        }
    }
    ensure!((1..=2000).contains(&clients), "--clients 1..=2000");
    if let Some(c) = &conditions {
        c.validate()?;
    }
    ensure!(
        seconds > 0. && warmup >= 0.,
        "--seconds and --warmup must be positive"
    );
    Ok(Options {
        address: address.context("--address is required")?,
        certificate: certificate.context("--certificate is required")?,
        clients,
        seconds,
        warmup,
        conditions,
    })
}

#[derive(Default)]
struct Tally {
    connected: usize,
    failed: Vec<String>,
    /// Per client over the measured window: bytes received, frames applied.
    bytes: Vec<u64>,
    frames: Vec<u64>,
    need_baseline: u64,
    latencies: Vec<f64>,
    actors: Vec<usize>,
}

pub fn run(args: impl Iterator<Item = String>) -> Result<()> {
    let o = options(args)?;
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get() / 2)
        .max(2);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads)
        .enable_all()
        .build()?;
    let tally = Arc::new(Mutex::new(Tally::default()));
    let started = Instant::now();
    runtime.block_on(async {
        let direct = Connector::new(o.address, &o.certificate)?;
        let measure_from = Instant::now() + Duration::from_secs_f64(o.warmup);
        let end = measure_from + Duration::from_secs_f64(o.seconds);
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..o.clients {
            let tally = tally.clone();
            let connector = match o.conditions {
                None => direct.clone(),
                Some(mut c) => {
                    c.seed = index as u64 + 1;
                    let shared = super::conditions::Shared::new(c);
                    Connector::new(
                        super::conditions::relay(o.address, shared).await?,
                        &o.certificate,
                    )?
                }
            };
            tasks.spawn(async move {
                if let Err(error) = walker(index, connector, measure_from, end, &tally).await {
                    tally
                        .lock()
                        .unwrap()
                        .failed
                        .push(format!("client {index}: {error:#}"));
                }
            });
            // Stagger handshakes: about 16 per 100 ms.
            if index % 16 == 15 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        while tasks.join_next().await.is_some() {}
        Ok::<_, anyhow::Error>(())
    })?;
    let t = tally.lock().unwrap();
    let mut latencies = t.latencies.clone();
    latencies.sort_by(f64::total_cmp);
    let pct = |p: f64| {
        latencies
            .get(((latencies.len() as f64 - 1.) * p).round() as usize)
            .map(|v| (v * 10.).round() / 10.)
    };
    let mean = |v: &[u64]| v.iter().sum::<u64>() as f64 / v.len().max(1) as f64;
    let report = serde_json::json!({
        "clients": o.clients,
        "connected": t.connected,
        "failed": t.failed.len(),
        "failures": t.failed.iter().take(5).collect::<Vec<_>>(),
        "measured_seconds": o.seconds,
        "conditions": o.conditions,
        "per_client": {
            "bytes_per_second_mean": (mean(&t.bytes) / o.seconds).round(),
            "bytes_per_second_max": (t.bytes.iter().copied().max().unwrap_or(0) as f64 / o.seconds).round(),
            "frames_per_second_mean": (mean(&t.frames) / o.seconds * 10.).round() / 10.,
            "frames_per_second_min": (t.frames.iter().copied().min().unwrap_or(0) as f64 / o.seconds * 10.).round() / 10.,
            "actors_in_view_mean": (t.actors.iter().sum::<usize>() as f64 / t.actors.len().max(1) as f64).round(),
        },
        "all_clients_bytes_per_second": (t.bytes.iter().sum::<u64>() as f64 / o.seconds).round(),
        "need_baseline": t.need_baseline,
        "input_latency_ms": {"samples": latencies.len(), "p50": pct(0.5), "p95": pct(0.95), "p99": pct(0.99), "max": pct(1.)},
        "wall_seconds": (started.elapsed().as_secs_f64() * 10.).round() / 10.,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

async fn walker(
    index: usize,
    connector: Connector,
    measure_from: Instant,
    end: Instant,
    tally: &Mutex<Tally>,
) -> Result<()> {
    // The host admits 32 handshakes at a time and refuses the rest: retry.
    let mut attempt = 0;
    let client = loop {
        match connector.connect(None).await {
            Ok(client) => break client,
            Err(error) if attempt == 8 => return Err(error),
            Err(_) => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(100 * attempt + index as u64 % 97)).await;
            }
        }
    };
    tally.lock().unwrap().connected += 1;
    let mut sent: VecDeque<(u64, Instant)> = VecDeque::new();
    let mut sequence = 0u64;
    let mut latencies = Vec::new();
    let mut start: Option<(u64, u64, u64)> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let heading = index as f32 * 2.399;
    loop {
        tick.tick().await;
        let now = Instant::now();
        let (owner, connected, frames, baseline) = {
            let s = client.state.lock().unwrap();
            if let Some(error) = &s.error {
                bail!("{error}");
            }
            (
                s.owner.as_ref().map(|o| (o.actor.life, o.input_ack)),
                s.connected,
                s.full_frames + s.delta_frames,
                s.need_baseline,
            )
        };
        ensure!(connected, "disconnected");
        let measuring = now >= measure_from;
        if measuring && start.is_none() {
            start = Some((received(&client), frames, baseline));
        }
        if now >= end {
            let (bytes, f0, b0) = start.unwrap_or_default();
            let actors = client.state.lock().unwrap().replica.actors().len();
            let mut t = tally.lock().unwrap();
            t.bytes.push(received(&client) - bytes);
            t.frames.push(frames - f0);
            t.need_baseline += baseline - b0;
            t.latencies.extend(latencies);
            t.actors.push(actors);
            client.disconnect();
            return Ok(());
        }
        let Some((life, ack)) = owner else { continue };
        // The confirmed movement's latency; older ones it replaced are dropped.
        while sent.front().is_some_and(|(s, _)| *s <= ack) {
            let (s, at) = sent.pop_front().unwrap();
            if measuring && s == ack {
                latencies.push(now.duration_since(at).as_secs_f64() * 1000.);
            }
        }
        sequence = sequence.max(ack) + 1;
        let angle = heading + now.duration_since(measure_from.min(now)).as_secs_f32() * 0.3;
        client.movement(Movement {
            sequence,
            life,
            input: crate::physics::Input {
                x: angle.cos(),
                z: angle.sin(),
                mode: Default::default(),
            },
        })?;
        sent.push_back((sequence, now));
        if sent.len() > 64 {
            sent.pop_front();
        }
    }
}
fn received(client: &super::client::Client) -> u64 {
    client.transport_stats()["udp_received_bytes"]
        .as_u64()
        .unwrap_or(0)
}
