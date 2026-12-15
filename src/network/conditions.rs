//! Simulated network conditions for a remote client.
//!
//! A UDP relay in the client's process sits between the client and the host:
//! the client's QUIC connection goes to the relay, which forwards each
//! datagram after a one-way latency plus random jitter, or drops it. Both
//! directions see the same conditions, so the round trip is twice the
//! latency. QUIC above it behaves as over a real path: it measures the round
//! trip, retransmits lost stream data and loses unreliable datagrams (input
//! and acknowledgements). Conditions can change while connected. Jitter can
//! reorder datagrams, as real paths do.
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::net::UdpSocket;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Conditions {
    /// One-way delay added to every datagram, in milliseconds (0 to 2000).
    #[serde(default)]
    pub latency_ms: f32,
    /// Extra random delay up to this many milliseconds (0 to 1000).
    #[serde(default)]
    pub jitter_ms: f32,
    /// Chance of losing each datagram in each direction, in percent (0 to 100).
    #[serde(default)]
    pub loss_percent: f32,
    /// Seed of the loss and jitter draws.
    #[serde(default)]
    pub seed: u64,
}
impl Conditions {
    pub fn validate(&self) -> crate::model::Result<()> {
        let within = |v: f32, max: f32| v.is_finite() && (0. ..=max).contains(&v);
        if !within(self.latency_ms, 2000.)
            || !within(self.jitter_ms, 1000.)
            || !within(self.loss_percent, 100.)
        {
            return Err(crate::model::invalid(
                "Network conditions: latency_ms 0..2000, jitter_ms 0..1000, loss_percent 0..100",
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Counters {
    to_host: AtomicU64,
    to_host_lost: AtomicU64,
    to_client: AtomicU64,
    to_client_lost: AtomicU64,
}

/// The relay's shared settings and counts; the relay itself runs as a task.
#[derive(Clone)]
pub struct Shared {
    conditions: Arc<Mutex<(Conditions, u64)>>,
    counters: Arc<Counters>,
}
impl Shared {
    pub fn new(conditions: Conditions) -> Self {
        Self {
            conditions: Arc::new(Mutex::new((conditions, conditions.seed | 1))),
            counters: Default::default(),
        }
    }
    pub fn set(&self, conditions: Conditions) {
        *self.conditions.lock().unwrap() = (conditions, conditions.seed | 1);
    }
    /// The delay of the next datagram, or None when it is lost.
    fn draw(&self) -> Option<Duration> {
        let mut guard = self.conditions.lock().unwrap();
        let (c, state) = &mut *guard;
        let mut next = || {
            *state ^= *state << 13;
            *state ^= *state >> 7;
            *state ^= *state << 17;
            (*state >> 11) as f32 / (1u64 << 53) as f32
        };
        if next() * 100. < c.loss_percent {
            return None;
        }
        Some(Duration::from_secs_f32(
            (c.latency_ms + next() * c.jitter_ms) / 1000.,
        ))
    }
    pub fn inspect(&self) -> serde_json::Value {
        let c = &self.counters;
        let load = |a: &AtomicU64| a.load(Ordering::Relaxed);
        serde_json::json!({
            "conditions": self.conditions.lock().unwrap().0,
            "to_host": load(&c.to_host),
            "to_host_lost": load(&c.to_host_lost),
            "to_client": load(&c.to_client),
            "to_client_lost": load(&c.to_client_lost),
        })
    }
}

/// Starts a relay to `host` on the current tokio runtime and returns the
/// local address the client connects to instead.
pub async fn relay(host: SocketAddr, shared: Shared) -> Result<SocketAddr> {
    let (bind, local) = if host.is_ipv4() {
        ("0.0.0.0:0", "127.0.0.1")
    } else {
        ("[::]:0", "::1")
    };
    let socket = Arc::new(UdpSocket::bind(bind).await.context("Relay socket")?);
    let port = socket.local_addr()?.port();
    let address = SocketAddr::new(local.parse()?, port);
    tokio::spawn(async move {
        let mut client: Option<SocketAddr> = None;
        let mut buffer = vec![0u8; 65536];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buffer).await else {
                break;
            };
            let to_host = from != host;
            let target = if to_host {
                client = Some(from);
                host
            } else {
                match client {
                    Some(c) => c,
                    None => continue,
                }
            };
            let c = &shared.counters;
            let Some(delay) = shared.draw() else {
                if to_host {
                    &c.to_host_lost
                } else {
                    &c.to_client_lost
                }
                .fetch_add(1, Ordering::Relaxed);
                continue;
            };
            if to_host { &c.to_host } else { &c.to_client }.fetch_add(1, Ordering::Relaxed);
            let (socket, data) = (socket.clone(), buffer[..n].to_vec());
            if delay.is_zero() {
                let _ = socket.send_to(&data, target).await;
            } else {
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let _ = socket.send_to(&data, target).await;
                });
            }
        }
    });
    ensure!(port != 0, "Relay without a port");
    Ok(address)
}
