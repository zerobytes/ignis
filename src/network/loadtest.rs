//! `ignis loadtest`: many windowless clients in one process against a host.
//!
//! Each client joins, decodes every frame it is sent into its replica (as a
//! real client does) and confirms it, and walks: every 50 ms it sends a
//! movement in a direction that turns slowly. Input latency is the time from
//! sending a movement to the owner view confirming it (`input_ack`): one way
//! to the host, the wait for the next snapshot and one way back. The report
//! is JSON on stdout.
//!
//! With `--fight` each client plays its actor instead of walking: it reads
//! its program HUD (slots, cooldowns, ranges, decision roles) and the
//! replicated actors with their factions, walks toward the nearest hostile,
//! uses offensive programs on it in range and healing programs on the most
//! hurt ally in range. Only what any client receives is used.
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
    fight: bool,
}
fn options(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let (mut address, mut certificate, mut clients, mut seconds, mut warmup) =
        (None, None, 100, 20., 5.);
    let mut conditions: Option<super::conditions::Conditions> = None;
    let mut fight = false;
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
            "--fight" => fight = true,
            "--latency-ms" => conditions.get_or_insert_default().latency_ms = value()?.parse()?,
            "--jitter-ms" => conditions.get_or_insert_default().jitter_ms = value()?.parse()?,
            "--loss-percent" => {
                conditions.get_or_insert_default().loss_percent = value()?.parse()?
            }
            "--help" | "-h" => {
                println!(
                    "ignis loadtest --address IP:port --certificate FILE [--clients 100] [--seconds 20] [--warmup 5]\n\
                     [--latency-ms 0] [--jitter-ms 0] [--loss-percent 0]: a simulated network per client, both ways.\n\
                     [--fight]: each client fights with its actor's programs instead of walking.\n\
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
        fight,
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
    /// `--fight`: program operations sent, their results, deaths seen.
    casts: u64,
    heals: u64,
    accepted: u64,
    rejected: std::collections::BTreeMap<String, u64>,
    died: u64,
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
            let fight = o.fight;
            tasks.spawn(async move {
                if let Err(error) =
                    walker(index, connector, measure_from, end, fight, &tally).await
                {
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
        "fight": o.fight.then(|| serde_json::json!({
            "program_operations": t.casts, "heal_operations": t.heals,
            "accepted": t.accepted, "rejected": t.rejected, "clients_died": t.died,
            "operations_per_second": (t.casts as f64 / (o.seconds + o.warmup) * 10.).round() / 10.,
        })),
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
    fight: bool,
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
    let mut fighter = Fighter::default();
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
            t.casts += fighter.casts;
            t.heals += fighter.heals;
            t.accepted += fighter.accepted;
            t.died += u64::from(fighter.died);
            for (reason, n) in fighter.rejected {
                *t.rejected.entry(reason).or_default() += n;
            }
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
        let input = if fight {
            fighter.step(&client, now)?
        } else {
            [angle.cos(), angle.sin()]
        };
        client.movement(Movement {
            sequence,
            life,
            input: crate::physics::Input {
                x: input[0],
                z: input[1],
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

/// `--fight`: one client playing its actor from what it receives.
#[derive(Default)]
struct Fighter {
    operation: u64,
    /// Earliest local time each slot may be pressed again.
    ready: std::collections::BTreeMap<u8, Instant>,
    casts: u64,
    heals: u64,
    accepted: u64,
    rejected: std::collections::BTreeMap<String, u64>,
    died: bool,
}
struct Slot {
    slot: u8,
    cooldown: u64,
    range: f32,
    heal: bool,
}
impl Fighter {
    /// Chooses this step's program (if any) and returns the walk direction.
    fn step(&mut self, client: &super::client::Client, now: Instant) -> Result<[f32; 2]> {
        use super::protocol::{Intent, Operation, Status, Target};
        use crate::targeting::Attitude;
        let mut s = client.state.lock().unwrap();
        for r in s.results.drain(..) {
            match r.status {
                Status::Accepted => self.accepted += 1,
                Status::Rejected { reason } => {
                    *self.rejected.entry(format!("{reason:?}")).or_default() += 1
                }
                _ => {}
            }
        }
        let (Some(owner), Some(content)) = (s.owner.as_ref(), s.content.clone()) else {
            return Ok([0., 0.]);
        };
        if !owner.alive {
            self.died = true;
            return Ok([0., 0.]);
        }
        let me = owner.actor;
        let at = glam::Vec2::new(owner.position[0], owner.position[2]);
        let actors = s.replica.actors();
        let Some(faction) = actors.get(&me.actor).map(|a| a.appearance.faction.clone()) else {
            return Ok([0., 0.]);
        };
        let mut slots: Vec<Slot> = owner
            .programs
            .as_ref()
            .and_then(|h| h["programs"].as_array())
            .into_iter()
            .flatten()
            .filter(|p| p["blocked"].as_bool() != Some(true))
            .filter(|p| p["cooldown_left"].as_u64() == Some(0))
            .filter_map(|p| {
                Some(Slot {
                    slot: u8::try_from(p["slot"].as_u64()?).ok()?,
                    cooldown: p["cooldown"].as_u64().unwrap_or(0),
                    range: p["range"].as_f64()? as f32,
                    heal: p["roles"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|x| x == "heal")),
                })
            })
            .collect();
        // Longer cooldowns are the stronger programs: try them first.
        slots.sort_by_key(|x| std::cmp::Reverse(x.cooldown));
        let mut hostile: Option<(f32, &super::replica::Actor)> = None;
        let mut hurt: Option<(f32, f32, &super::replica::Actor)> = None;
        for a in actors.values() {
            let Some(h) = a.health.filter(|h| h.units > 0 && h.maximum > 0) else {
                continue;
            };
            if !a.appearance.kind.actor() {
                continue;
            }
            let p = a.position();
            let d = at.distance(glam::Vec2::new(p[0], p[2]));
            match content.attitude(&faction, &a.appearance.faction) {
                Attitude::Hostile if hostile.is_none_or(|(best, _)| d < best) => {
                    hostile = Some((d, a))
                }
                Attitude::Allied => {
                    let ratio = h.units as f32 / h.maximum as f32;
                    if ratio < 0.9 && hurt.is_none_or(|(best, _, _)| ratio < best) {
                        hurt = Some((ratio, d, a));
                    }
                }
                _ => {}
            }
        }
        let mut choice = None;
        for x in &slots {
            if self.ready.get(&x.slot).is_some_and(|t| now < *t) {
                continue;
            }
            let target = if x.heal {
                hurt.filter(|(_, d, _)| *d <= x.range).map(|(_, _, a)| a)
            } else {
                hostile.filter(|(d, _)| *d <= x.range).map(|(_, a)| a)
            };
            if let Some(a) = target {
                choice = Some((x.slot, x.cooldown, x.heal, a.id, a.life, a.position()));
                break;
            }
        }
        // Walk to the nearest hostile until the shortest offensive range.
        let reach = slots
            .iter()
            .filter(|x| !x.heal)
            .map(|x| x.range)
            .fold(f32::INFINITY, f32::min);
        let reach = if reach.is_finite() { reach * 0.8 } else { 2. };
        let walk = hostile.map_or([0., 0.], |(d, a)| {
            let p = a.position();
            let to = (glam::Vec2::new(p[0], p[2]) - at).normalize_or_zero();
            if d > reach.max(1.) { [to.x, to.y] } else { [0., 0.] }
        });
        let last = s.last_operation;
        // What a drawing client would show now (it lags the newest frame).
        let last_tick = s
            .interpolation
            .render_tick(now)
            .map(|t| t.max(0.).round() as u64)
            .or(s.replica.tick());
        drop(s);
        if let Some((slot, cooldown, heal, actor, life, point)) = choice {
            self.operation = self.operation.max(last) + 1;
            client.operation(Operation {
                id: self.operation,
                life: me.life,
                intent: Intent::Program {
                    slot,
                    release: false,
                    target: Some(Target { actor, life }),
                    point: Some(point),
                    direction: None,
                    view: None,
                    pointer: None,
                    steer: false,
                    seen: last_tick,
                },
            })?;
            self.casts += 1;
            self.heals += u64::from(heal);
            let wait = Duration::from_secs_f64((cooldown as f64 / 60.).max(0.25));
            self.ready.insert(slot, now + wait);
        }
        Ok(walk)
    }
}
