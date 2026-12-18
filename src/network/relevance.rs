//! Per-client relevance and bandwidth budget for replicated frames.
//!
//! The host captures one world frame. Each client then gets its own view of it:
//! - the actors near its own actor, the ones marked always relevant, and its own actor;
//! - projectiles and cues in the same radius;
//! - poses of the actors it sees.
//!
//! A view fits a byte budget per frame. Changed actors build up priority, weighted by distance and
//! importance, and the highest go first. An actor that waits keeps, in the client's view, the
//! state the client already has. Its priority keeps growing until it is sent. Deltas are taken
//! against the last view the client confirmed, so a lost datagram only means those actors are
//! sent again.
use super::replica::{Actor, Frame, MAX_CUES, WindPose};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

/// Snapshots per second; the host captures one every six ticks at 60 Hz.
pub const SNAPSHOT_HZ: u32 = 10;
pub const MAX_ALWAYS: usize = 64;
const HISTORY: usize = 12;

/// What each client receives: a radius around its own actor, entities that
/// every client sees, and a byte budget.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Relevance {
    /// Actors, projectiles and cues within this distance of the client's actor.
    #[serde(default = "radius")]
    pub radius_meters: f32,
    /// Snapshot bytes per second for each client (actors, projectiles, cues, poses).
    #[serde(default = "budget")]
    pub bytes_per_second: u32,
    /// Entity IDs every client sees at any distance (a world boss).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub always: Vec<String>,
}
fn radius() -> f32 {
    60.
}
fn budget() -> u32 {
    48_000
}
impl Default for Relevance {
    fn default() -> Self {
        Self {
            radius_meters: radius(),
            bytes_per_second: budget(),
            always: Vec::new(),
        }
    }
}
impl Relevance {
    pub fn validate(&self) -> Result<()> {
        if !self.radius_meters.is_finite() || !(1.0..=100_000.).contains(&self.radius_meters) {
            return Err(invalid("Relevance radius must be 1..100000 m"));
        }
        if !(8_000..=4_000_000).contains(&self.bytes_per_second) {
            return Err(invalid(
                "Relevance budget must be 8000..4000000 bytes per second",
            ));
        }
        if self.always.len() > MAX_ALWAYS
            || self.always.iter().any(|id| id.is_empty() || id.len() > 256)
        {
            return Err(invalid("At most 64 always-relevant entity IDs"));
        }
        Ok(())
    }
    /// Bytes one view may take.
    pub fn frame_bytes(&self) -> usize {
        (self.bytes_per_second / SNAPSHOT_HZ) as usize
    }
}

/// What one client has been sent: its recent views and the priority each
/// waiting actor has built up.
#[derive(Default)]
pub struct Interest {
    history: VecDeque<Arc<Frame>>,
    priority: BTreeMap<u64, f32>,
    /// Actor updates that waited for budget in the last view.
    pub deferred: usize,
}

/// Generous size of one actor row, as `Frame::encode` writes it.
fn row_cost(current: &Actor, before: Option<&Actor>) -> usize {
    let var = |v: u64| (64 - v.max(1).leading_zeros()).div_ceil(7) as usize;
    let signed = |v: i64| var(((v << 1) ^ (v >> 63)) as u64);
    let life = |a: &Actor| {
        var(a.life)
            + 1
            + a.health.map_or(0, |h| {
                var(h.units as u64) + var(h.maximum as u64) + var(u64::from(h.scale))
            })
    };
    // Identity step (at most two bytes in a sorted view) and flags.
    let head = 3;
    match before {
        None => {
            head + var(current.appearance.label.len() as u64)
                + current.appearance.label.len()
                + 26
                + current
                    .millimeters
                    .iter()
                    .map(|&m| signed(i64::from(m)))
                    .sum::<usize>()
                + life(current)
        }
        Some(b) => {
            let axes: usize = (0..3)
                .filter(|&a| current.millimeters[a] != b.millimeters[a])
                .map(|a| signed(i64::from(current.millimeters[a]) - i64::from(b.millimeters[a])))
                .sum();
            let changed = current.life != b.life || current.health != b.health;
            head + axes + if changed { life(current) } else { 0 }
        }
    }
}
/// Equal actors, comparing shared appearances by pointer first.
fn same(a: &Actor, b: &Actor) -> bool {
    a.millimeters == b.millimeters
        && a.life == b.life
        && a.health == b.health
        && (Arc::ptr_eq(&a.appearance, &b.appearance) || a.appearance == b.appearance)
}
fn find(list: &[Actor], id: u64) -> Option<&Actor> {
    list.binary_search_by_key(&id, |a| a.id)
        .ok()
        .map(|i| &list[i])
}
fn distance(a: [i32; 3], b: [i32; 3]) -> f32 {
    let d = |i: usize| (a[i] - b[i]) as f32 / 1000.;
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}
const POSE_COST: usize = 120;
/// Generous size of one aerodynamic pose row (protocol 13).
const WIND_ROW: usize = 24;

impl Interest {
    /// The baseline the client confirmed, if it is still in the history.
    pub fn baseline(&self, ack: Option<u64>) -> Option<Arc<Frame>> {
        let tick = ack?;
        self.history.iter().find(|f| f.tick == tick).cloned()
    }
    /// This client's view of `frame`, relative to `baseline`. `focus` is the
    /// client's actor (its replica ID); `always` holds the replica IDs every
    /// client sees.
    pub fn view(
        &mut self,
        config: &Relevance,
        frame: &Frame,
        focus: Option<u64>,
        always: &BTreeSet<u64>,
        baseline: Option<&Frame>,
    ) -> Arc<Frame> {
        let center = focus
            .and_then(|id| find(&frame.actors, id))
            .map(|a| a.millimeters);
        let radius = config.radius_meters;
        // Squared millimetres: no square root per actor.
        let reach = (f64::from(radius) * 1000.).powi(2);
        let near = |at: [i32; 3]| {
            center.is_none_or(|c| {
                (0..3)
                    .map(|i| (f64::from(at[i]) - f64::from(c[i])).powi(2))
                    .sum::<f64>()
                    <= reach
            })
        };
        let old = baseline.map_or(&[][..], |b| b.actors.as_slice());
        // A full view (no baseline) goes once over the reliable stream: whole.
        let mut budget = if baseline.is_some() {
            config.frame_bytes().saturating_sub(64)
        } else {
            usize::MAX
        };
        // Relevant now (in the radius, always relevant, or the client's own),
        // each paired with what the client holds; both lists are sorted by ID.
        let mut relevant: Vec<(&Actor, Option<&Actor>)> = Vec::with_capacity(old.len() + 16);
        let mut removed = 0;
        let mut o = 0;
        for a in &frame.actors {
            while o < old.len() && old[o].id < a.id {
                removed += 1;
                o += 1;
            }
            let before = (o < old.len() && old[o].id == a.id).then(|| &old[o]);
            if Some(a.id) == focus || always.contains(&a.id) || near(a.millimeters) {
                relevant.push((a, before));
            } else if before.is_some() {
                removed += 1;
            }
            if before.is_some() {
                o += 1;
            }
        }
        removed += old.len() - o;
        // Removals are cheap and always sent.
        budget = budget.saturating_sub(removed * 4);
        // Changed actors compete for the rest by built-up priority.
        let mut changed: Vec<(f32, usize, usize)> = Vec::new();
        let mut priority = BTreeMap::new();
        for (index, &(a, before)) in relevant.iter().enumerate() {
            if before.is_some_and(|b| same(a, b)) {
                continue;
            }
            let weight = if Some(a.id) == focus {
                f32::INFINITY
            } else {
                let d = center.map_or(0., |c| distance(a.millimeters, c));
                let importance = if always.contains(&a.id) { 4. } else { 1. };
                importance / (1. + d / 10.)
            };
            let p = self.priority.get(&a.id).copied().unwrap_or(0.) + weight;
            changed.push((p, index, row_cost(a, before)));
        }
        changed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut sent = vec![false; relevant.len()];
        self.deferred = 0;
        for (p, index, cost) in changed {
            if cost <= budget || p == f32::INFINITY {
                budget = budget.saturating_sub(cost);
                sent[index] = true;
            } else {
                self.deferred += 1;
                priority.insert(relevant[index].0.id, p);
            }
        }
        // Only actors still waiting keep their built-up priority.
        self.priority = priority;
        // Sent actors carry this frame's state; waiting ones keep what the
        // client has, and a waiting newcomer stays out until it is sent.
        let mut actors = Vec::with_capacity(relevant.len());
        for (index, (a, before)) in relevant.into_iter().enumerate() {
            if sent[index] || before.is_some_and(|b| same(a, b)) {
                actors.push(a.clone());
            } else if let Some(b) = before {
                actors.push(b.clone());
            }
        }
        let mut avatars = Vec::new();
        for p in &frame.avatars {
            let shown = find(&actors, p.actor).is_some_and(|a| a.life == p.life);
            if shown && budget >= POSE_COST {
                budget -= POSE_COST;
                avatars.push(*p);
            }
        }
        let mut projectiles: Vec<_> = frame
            .projectiles
            .iter()
            .filter(|p| near(p.millimeters))
            .copied()
            .collect();
        if projectiles.len() * 16 > budget {
            if let Some(c) = center {
                projectiles.sort_by(|a, b| {
                    distance(a.millimeters, c).total_cmp(&distance(b.millimeters, c))
                });
            }
            projectiles.truncate(budget / 16);
            projectiles.sort_unstable_by_key(|p| p.execution);
        }
        budget = budget.saturating_sub(projectiles.len() * 16);
        // Free aerodynamic bodies in the radius; a moved pose costs a row,
        // and one over budget keeps the pose the client has (the nearest
        // are sent first). Bodies out of range stay where the client last
        // saw them.
        let held = baseline.map_or(&[][..], |b| b.wind.as_slice());
        let holding = |instance: u32| {
            held.binary_search_by_key(&instance, |w| w.instance)
                .ok()
                .map(|i| held[i])
        };
        let mut wind: Vec<WindPose> = Vec::with_capacity(frame.wind.len());
        let mut moved: Vec<(f32, usize)> = Vec::new();
        for w in frame.wind.iter().filter(|w| near(w.millimeters)) {
            if holding(w.instance) != Some(*w) {
                moved.push((center.map_or(0., |c| distance(w.millimeters, c)), wind.len()));
            }
            wind.push(*w);
        }
        if moved.len() * WIND_ROW > budget {
            moved.sort_by(|a, b| a.0.total_cmp(&b.0));
            for &(_, index) in &moved[budget / WIND_ROW..] {
                match holding(wind[index].instance) {
                    Some(old) => wind[index] = old,
                    None => wind[index].instance = u32::MAX,
                }
            }
            wind.retain(|w| w.instance != u32::MAX);
        }
        budget = budget.saturating_sub(moved.len().min(budget / WIND_ROW) * WIND_ROW);
        // Cues near the client, the nearest first when over the per-client
        // cap or budget (its own and its fight's cues are the nearest).
        let mut cues: Vec<_> = frame
            .cues
            .iter()
            .filter(|c| near(c.millimeters))
            .copied()
            .collect();
        let keep = (budget / 24).min(MAX_CUES);
        if cues.len() > keep {
            if let Some(c) = center {
                cues.sort_by(|a, b| {
                    distance(a.millimeters, c)
                        .total_cmp(&distance(b.millimeters, c))
                        .then(b.sequence.cmp(&a.sequence))
                });
            } else {
                cues.reverse();
            }
            cues.truncate(keep);
            cues.sort_unstable_by_key(|c| c.sequence);
        }
        let view = Arc::new(Frame {
            avatars,
            world: frame.world,
            tick: frame.tick,
            actors,
            projectiles,
            omitted_projectiles: frame.omitted_projectiles,
            cues,
            wind: Arc::new(wind),
            grains: frame.grains.clone(),
            omitted_grains: frame.omitted_grains,
            // Emitters are few and shape the air everywhere near them.
            emitters: frame.emitters.clone(),
            wind_history: frame.wind_history.clone(),
            // Earthwork goes on its own stream, not in the encoded frame.
            ground: frame.ground.clone(),
        });
        self.history.push_back(view.clone());
        if self.history.len() > HISTORY {
            self.history.pop_front();
        }
        view
    }
}

/// Replica IDs of the always-relevant entities in a frame.
pub fn always_ids(config: &Relevance, frame: &Frame) -> BTreeSet<u64> {
    if config.always.is_empty() {
        return BTreeSet::new();
    }
    frame
        .actors
        .iter()
        .filter(|a| config.always.iter().any(|id| *id == a.appearance.label))
        .map(|a| a.id)
        .collect()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EstimateParams {
    /// The relevance to measure; omitted, the defaults.
    #[serde(default)]
    relevance: Option<Relevance>,
    /// Snapshots to run (six ticks each).
    #[serde(default = "estimate_frames")]
    frames: u32,
}
fn estimate_frames() -> u32 {
    30
}

/// Bytes, (actors, cues, projectiles) shown and deferred updates of one view.
type Sample = (usize, (usize, usize, usize), usize);

/// `ignis.replication_estimate`: steps the world snapshot by snapshot and
/// encodes, for every player in the scene, what a connected client would be
/// sent: the whole world (no relevance) and its own view (with relevance).
/// No socket is opened; the steps record themselves.
pub struct Estimate;
impl crate::extensions::CommandKind for Estimate {
    fn description(&self) -> &str {
        "Step the world and measure replication bytes per client, whole world against per-client relevance with a byte budget, for every player in the scene"
    }
    fn schema(&self) -> serde_json::Value {
        crate::extensions::schema_of::<EstimateParams>()
    }
    fn execute(
        &self,
        engine: &mut crate::engine::Engine,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let p: EstimateParams = crate::extensions::parse(params, "ignis.replication_estimate")?;
        let config = p.relevance.unwrap_or_default();
        config.validate()?;
        if !(2..=600).contains(&p.frames) {
            return Err(invalid("frames: 2..=600"));
        }
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, 8);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .map_err(|e| invalid(e.to_string()))?;
        let mut previous: Option<Arc<Frame>> = None;
        let mut clients: BTreeMap<u64, (Interest, Option<Arc<Frame>>)> = BTreeMap::new();
        let (mut whole, mut whole_full) = (0usize, 0usize);
        let (mut views, mut view_max, mut view_full) = (0usize, 0usize, 0usize);
        let (mut shown, mut deferred, mut samples) = (0usize, 0usize, 0usize);
        let (mut view_cues, mut view_projectiles) = (0usize, 0usize);
        let (mut world_cues, mut world_projectiles) = (0usize, 0usize);
        let mut capture = std::time::Duration::ZERO;
        let mut encode = std::time::Duration::ZERO;
        for f in 0..p.frames {
            engine.execute(crate::engine::Command::Step { ticks: 6 }.into())?;
            let at = std::time::Instant::now();
            let frame = Arc::new(Frame::capture(engine, 1, previous.as_deref())?);
            capture += at.elapsed();
            let at = std::time::Instant::now();
            let size = super::wire::Packet::new(&frame, previous.as_deref())
                .map_err(|e| invalid(e.to_string()))?
                .data
                .len();
            if f == 0 {
                whole_full = size;
            } else {
                whole += size;
            }
            world_cues = world_cues.max(frame.cues.len());
            world_projectiles = world_projectiles.max(frame.projectiles.len());
            let always = always_ids(&config, &frame);
            for a in frame.actors.iter().filter(|a| a.appearance.player) {
                clients.entry(a.id).or_default();
            }
            let mut list: Vec<_> = clients.iter_mut().collect();
            let sizes: Vec<Result<Sample>> = pool.install(|| {
                use rayon::prelude::*;
                list.par_iter_mut()
                    .map(|(id, (interest, last))| {
                        let view =
                            interest.view(&config, &frame, Some(**id), &always, last.as_deref());
                        let bytes = super::wire::Packet::new(&view, last.as_deref())
                            .map_err(|e| invalid(e.to_string()))?
                            .data
                            .len();
                        let shown = (view.actors.len(), view.cues.len(), view.projectiles.len());
                        *last = Some(view);
                        Ok((bytes, shown, interest.deferred))
                    })
                    .collect()
            });
            for size in sizes {
                let (bytes, seen, waiting) = size?;
                if f == 0 {
                    view_full = view_full.max(bytes);
                } else {
                    views += bytes;
                    view_max = view_max.max(bytes);
                    shown += seen.0;
                    view_cues += seen.1;
                    view_projectiles += seen.2;
                    deferred += waiting;
                    samples += 1;
                }
            }
            encode += at.elapsed();
            previous = Some(frame);
        }
        let n = clients.len().max(1);
        let steady = (p.frames - 1) as f64;
        let hz = f64::from(SNAPSHOT_HZ);
        let per_client = views as f64 / samples.max(1) as f64 * hz;
        let whole_rate = whole as f64 / steady * hz;
        Ok(serde_json::json!({
            "clients": clients.len(),
            "frames": p.frames,
            "relevance": config,
            "whole_world": {
                "full_frame_bytes": whole_full,
                "cues_max": world_cues,
                "projectiles_max": world_projectiles,
                "bytes_per_second_per_client": whole_rate.round(),
                "host_bytes_per_second": (whole_rate * n as f64).round(),
            },
            "per_client": {
                "largest_full_view_bytes": view_full,
                "bytes_per_second_mean": per_client.round(),
                "largest_frame_bytes": view_max,
                "host_bytes_per_second": (per_client * n as f64).round(),
                "actors_in_view_mean": (shown as f64 / samples.max(1) as f64).round(),
                "cues_in_view_mean": (view_cues as f64 / samples.max(1) as f64 * 10.).round() / 10.,
                "projectiles_in_view_mean": (view_projectiles as f64 / samples.max(1) as f64 * 10.).round() / 10.,
                "deferred_updates_mean": (deferred as f64 / samples.max(1) as f64 * 10.).round() / 10.,
            },
            "host_ms_per_snapshot": {
                "capture": (capture.as_secs_f64() * 1000. / f64::from(p.frames) * 100.).round() / 100.,
                "encoder_threads": threads,
                "encode_all_clients": (encode.as_secs_f64() * 1000. / f64::from(p.frames) * 100.).round() / 100.,
            },
        }))
    }
}

/// What the encoder leaves for one connection.
pub struct Slot {
    pub interest: std::sync::Mutex<Interest>,
    pub ready: std::sync::Mutex<Option<Arc<super::wire::Packet>>>,
    pub notify: tokio::sync::Notify,
    /// When this connection last got a full view.
    pub last_full: std::sync::Mutex<Option<std::time::Instant>>,
}
impl Default for Slot {
    fn default() -> Self {
        Self {
            interest: Default::default(),
            ready: Default::default(),
            notify: tokio::sync::Notify::new(),
            last_full: Default::default(),
        }
    }
}
/// One connection to encode: its slot, confirmed tick and actor.
pub struct Job {
    pub slot: Arc<Slot>,
    pub ack: Option<u64>,
    pub focus: Option<u64>,
}
#[derive(Default)]
pub struct Stats {
    pub deferred: std::sync::atomic::AtomicU64,
    pub frames: std::sync::atomic::AtomicU64,
    pub skipped: std::sync::atomic::AtomicU64,
    pub micros: std::sync::atomic::AtomicU64,
    pub last_micros: std::sync::atomic::AtomicU64,
}

/// Builds every connection's packet for a frame on its own thread pool, off
/// the simulation thread and the socket tasks.
pub struct Encoder {
    queue: std::sync::mpsc::SyncSender<(Arc<Frame>, Vec<Job>)>,
    pub stats: Arc<Stats>,
    pub threads: usize,
}
impl Encoder {
    pub fn launch(config: Arc<Relevance>) -> std::io::Result<Self> {
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, 8);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("ignis-net-encode-{i}"))
            .build()
            .map_err(std::io::Error::other)?;
        let (queue, rx) = std::sync::mpsc::sync_channel::<(Arc<Frame>, Vec<Job>)>(2);
        let stats = Arc::new(Stats::default());
        let s = stats.clone();
        std::thread::Builder::new()
            .name("ignis-net-encoder".into())
            .spawn(move || {
                use rayon::prelude::*;
                use std::sync::atomic::Ordering::Relaxed;
                while let Ok(mut next) = rx.recv() {
                    // Behind: only the newest frame matters.
                    while let Ok(newer) = rx.try_recv() {
                        s.skipped.fetch_add(1, Relaxed);
                        next = newer;
                    }
                    let (frame, jobs) = next;
                    let at = std::time::Instant::now();
                    let always = always_ids(&config, &frame);
                    pool.install(|| {
                        jobs.par_iter().for_each(|job| {
                            if let Some(packet) = encode(&config, &frame, &always, job, &s) {
                                *job.slot.ready.lock().unwrap() = Some(packet);
                                job.slot.notify.notify_one();
                            }
                        })
                    });
                    let micros = at.elapsed().as_micros() as u64;
                    s.micros.fetch_add(micros, Relaxed);
                    s.last_micros.store(micros, Relaxed);
                    s.frames.fetch_add(1, Relaxed);
                }
            })?;
        Ok(Self {
            queue,
            stats,
            threads,
        })
    }
    /// Queues a frame; when the encoder is two frames behind it is dropped.
    pub fn submit(&self, frame: Arc<Frame>, jobs: Vec<Job>) {
        if self.queue.try_send((frame, jobs)).is_err() {
            self.stats
                .skipped
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
fn encode(
    config: &Relevance,
    frame: &Frame,
    always: &BTreeSet<u64>,
    job: &Job,
    stats: &Stats,
) -> Option<Arc<super::wire::Packet>> {
    let mut interest = job.slot.interest.lock().unwrap();
    if job.ack == Some(frame.tick) {
        return None;
    }
    let baseline = interest
        .baseline(job.ack)
        .filter(|b| b.world == frame.world && b.tick < frame.tick);
    if baseline.is_none()
        && job
            .slot
            .last_full
            .lock()
            .unwrap()
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1))
    {
        return None;
    }
    let view = interest.view(config, frame, job.focus, always, baseline.as_deref());
    stats.deferred.fetch_add(
        interest.deferred as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
    super::wire::Packet::new(&view, baseline.as_deref())
        .ok()
        .map(Arc::new)
}
