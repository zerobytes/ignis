//! QUIC backend. Sockets, TLS, serialization and packet encoding never touch Engine.
use super::{
    protocol::*,
    replica::Frame,
    wire::{self, Control, Hello, Message},
};
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use quinn::{Connection, Endpoint};
use serde::Serialize;
use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, Semaphore, mpsc, oneshot, watch},
    task::JoinSet,
};
#[derive(Debug, Clone, Serialize)]
pub struct Info {
    pub state: String,
    pub address: Option<String>,
    pub certificate_der: Option<String>,
    pub error: Option<String>,
}
impl Default for Info {
    fn default() -> Self {
        Self {
            state: "starting".into(),
            address: None,
            certificate_der: None,
            error: None,
        }
    }
}
#[derive(Default)]
pub struct Counters {
    pub accepted: AtomicU64,
    pub closed: AtomicU64,
    pub sent_bytes: AtomicU64,
    /// Earthwork feed bytes (also counted in `sent_bytes`).
    pub ground_bytes: AtomicU64,
    pub received_bytes: AtomicU64,
    pub full_frames: AtomicU64,
    pub delta_frames: AtomicU64,
    pub reordered_acks: AtomicU64,
    /// Bytes of owner updates (results and the owner's view).
    pub owner_bytes: AtomicU64,
}
#[derive(Default)]
pub struct Inbox {
    pub lobby: VecDeque<super::lobby::Action>,
    pub operations: VecDeque<Operation>,
    pub movement: Option<(Movement, u64)>,
}
#[derive(Default)]
pub struct Outbox {
    pub lobby: Option<super::lobby::View>,
    pub results: VecDeque<OperationResult>,
    pub owner: Option<OwnerView>,
}
pub struct Link {
    pub inbox: Mutex<Inbox>,
    pub outbox: Mutex<Outbox>,
    pub closed: AtomicBool,
    pub notify: Notify,
    ack: Mutex<Option<u64>>,
    /// Replica ID of the session's actor (0: none); centre of its relevance.
    pub focus: AtomicU64,
    /// Snapshot bytes sent on this link.
    pub sent: AtomicU64,
    /// Packets the relevance encoder builds for this link.
    pub slot: Arc<super::relevance::Slot>,
}
impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}
impl Link {
    pub fn new() -> Self {
        Self {
            inbox: Mutex::new(Inbox {
                lobby: VecDeque::new(),
                operations: VecDeque::with_capacity(OPERATIONS),
                movement: None,
            }),
            outbox: Mutex::new(Outbox {
                lobby: None,
                results: VecDeque::with_capacity(RESULTS),
                owner: None,
            }),
            closed: AtomicBool::new(false),
            notify: Notify::new(),
            ack: Mutex::new(None),
            focus: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            slot: Default::default(),
        }
    }
    /// Replica ticks never regress within a connection. Delayed UDP ACKs cannot
    /// force an already-current client back onto an obsolete baseline.
    fn acknowledge(&self, tick: Option<u64>) -> bool {
        let mut current = self.ack.lock().unwrap();
        let regressed = current.is_some_and(|old| tick.is_none_or(|new| new < old));
        if let Some(tick) = tick
            && current.is_none_or(|old| tick > old)
        {
            *current = Some(tick);
        }
        regressed
    }
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.notify.notify_one();
    }
}
pub(super) enum Request {
    Anonymous,
    Character(super::providers::Admission),
    Resume { session: u64, secret: Secret },
}
pub struct Open {
    pub(super) request: Request,
    pub reply: oneshot::Sender<Result<(Welcome, Arc<Link>), Rejection>>,
}
pub struct Backend {
    pub incoming: mpsc::Receiver<Open>,
    pub frames: watch::Sender<Option<Arc<Frame>>>,
    pub info: Arc<Mutex<Info>>,
    pub counters: Arc<Counters>,
    pub hub: Arc<Mutex<wire::Hub>>,
    stop: Arc<AtomicBool>,
    pub clock: Instant,
    /// Per-client relevance encoder; without it the shared `Hub` encodes.
    pub encoder: Option<super::relevance::Encoder>,
}
impl Backend {
    pub(super) fn launch(
        providers: Option<super::providers::Providers>,
        address: SocketAddr,
        capacity: usize,
        content: Arc<super::content::Content>,
        relevance: Option<super::relevance::Relevance>,
    ) -> Result<Self> {
        let (incoming_tx, incoming) = mpsc::channel(64);
        let (frames, rx) = watch::channel(None);
        let info = Arc::new(Mutex::new(Info::default()));
        let counters = Arc::new(Counters::default());
        let relevance = relevance.map(Arc::new);
        let encoder = relevance
            .clone()
            .map(super::relevance::Encoder::launch)
            .transpose()?;
        let mut hub = wire::Hub::default();
        hub.relevance = relevance;
        let hub = Arc::new(Mutex::new(hub));
        let stop = Arc::new(AtomicBool::new(false));
        let clock = Instant::now();
        let (ti, tc, th, ts) = (info.clone(), counters.clone(), hub.clone(), stop.clone());
        std::thread::Builder::new()
            .name("ignis-quic-host".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let content: bytes::Bytes = content.encode()?.into();
                    let runtime = tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .enable_all()
                        .build()?;
                    let result = runtime.block_on(serve(
                        providers,
                        address,
                        capacity,
                        incoming_tx,
                        rx,
                        ti.clone(),
                        tc,
                        th,
                        ts,
                        clock,
                        content,
                    ));
                    runtime.shutdown_timeout(Duration::from_secs(1));
                    result
                })();
                let mut info = ti.lock().unwrap();
                if let Err(error) = result {
                    info.state = "failed".into();
                    info.error = Some(error.to_string());
                } else {
                    info.state = "stopped".into();
                }
            })?;
        Ok(Self {
            incoming,
            frames,
            info,
            counters,
            hub,
            stop,
            clock,
            encoder,
        })
    }
    /// The link's confirmed snapshot tick.
    pub fn ack(link: &Link) -> Option<u64> {
        *link.ack.lock().unwrap()
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn now_ms(&self) -> u64 {
        self.clock.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}
pub fn transport_config() -> quinn::TransportConfig {
    let mut cfg = quinn::TransportConfig::default();
    cfg.max_concurrent_bidi_streams(1u32.into())
        .max_concurrent_uni_streams(1u32.into())
        .stream_receive_window((128u32 * 1024).into())
        .receive_window((256u32 * 1024).into())
        .send_window(64 * 1024)
        .datagram_receive_buffer_size(Some(64 * 1024))
        .datagram_send_buffer_size(64 * 1024)
        .max_idle_timeout(Some(quinn::VarInt::from_u32(10_000).into()))
        .keep_alive_interval(Some(Duration::from_secs(2)));
    cfg
}
pub fn client_config(certificate: &[u8]) -> Result<quinn::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(rustls::pki_types::CertificateDer::from(
        certificate.to_vec(),
    ))?;
    let mut crypto = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    crypto.alpn_protocols = vec![b"ignis/2".to_vec()];
    crypto.enable_early_data = false;
    let mut cfg = quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(crypto)?,
    ));
    cfg.transport_config(Arc::new(transport_config()));
    Ok(cfg)
}
#[allow(clippy::too_many_arguments)]
async fn serve(
    providers: Option<super::providers::Providers>,
    address: SocketAddr,
    capacity: usize,
    incoming: mpsc::Sender<Open>,
    frames: watch::Receiver<Option<Arc<Frame>>>,
    info: Arc<Mutex<Info>>,
    counters: Arc<Counters>,
    hub: Arc<Mutex<wire::Hub>>,
    stop: Arc<AtomicBool>,
    clock: Instant,
    content: bytes::Bytes,
) -> Result<()> {
    let cert = rcgen::generate_simple_self_signed(vec!["ignis.local".into()])?;
    let der = cert.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let mut crypto = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![der.clone()], key.into())?;
    crypto.alpn_protocols = vec![b"ignis/2".to_vec()];
    // Game operations cannot be replayable TLS early data.
    crypto.max_early_data_size = 0;
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(crypto)?,
    ));
    config.transport_config(Arc::new(transport_config()));
    config
        .max_incoming(64)
        .incoming_buffer_size(16 * 1024)
        .incoming_buffer_size_total(1024 * 1024);
    let endpoint = Endpoint::server(config, address)?;
    {
        let mut state = info.lock().unwrap();
        state.state = "listening".into();
        state.address = Some(endpoint.local_addr()?.to_string());
        state.certificate_der = Some(STANDARD.encode(der));
    }
    let slots = Arc::new(Semaphore::new(capacity + 32));
    let handshakes = Arc::new(Semaphore::new(32));
    // Bound in-flight provider calls independently of established players.
    let admissions = Arc::new(Semaphore::new(32));
    let mut tasks = JoinSet::new();
    let mut timer = tokio::time::interval(Duration::from_millis(25));
    loop {
        tokio::select! {
        _=timer.tick()=>{if stop.load(Ordering::Relaxed){break;}}
        Some(_)=tasks.join_next(),if !tasks.is_empty()=>{}
        connection=endpoint.accept()=>{let Some(connection)=connection else{break};
        if !connection.remote_address_validated(){let _=connection.retry();continue;}
        let Ok(slot)=slots.clone().try_acquire_owned()else{connection.refuse();continue;};let Ok(handshake)=handshakes.clone().try_acquire_owned()else{connection.refuse();continue;};
        let providers = providers.clone();
        let admissions = admissions.clone();
        let(tx,frames,counters,hub,content)=(incoming.clone(),frames.clone(),counters.clone(),hub.clone(),content.clone());tasks.spawn(async move{let _slot=slot;
        let Ok(Ok(connection))=tokio::time::timeout(wire::DEADLINE,connection).await else{return};drop(handshake);counters.accepted.fetch_add(1,Ordering::Relaxed);
        let _=session(providers,admissions,connection.clone(),tx,frames,counters.clone(),hub,clock,content).await;connection.close(0u32.into(),b"session closed");counters.closed.fetch_add(1,Ordering::Relaxed);
        });}
        }
    }
    endpoint.close(0u32.into(), b"host stopped");
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    let _ = tokio::time::timeout(Duration::from_secs(1), endpoint.wait_idle()).await;
    Ok(())
}
struct CloseLink(Arc<Link>);
impl Drop for CloseLink {
    fn drop(&mut self) {
        self.0.close();
    }
}
#[allow(clippy::too_many_arguments)]
async fn session(
    providers: Option<super::providers::Providers>,
    admissions: Arc<Semaphore>,
    connection: Connection,
    incoming: mpsc::Sender<Open>,
    frames: watch::Receiver<Option<Arc<Frame>>>,
    counters: Arc<Counters>,
    hub: Arc<Mutex<wire::Hub>>,
    clock: Instant,
    content: bytes::Bytes,
) -> Result<()> {
    let (mut send, mut recv) =
        tokio::time::timeout(wire::DEADLINE, connection.accept_bi()).await??;
    let hello: Hello = tokio::time::timeout(
        wire::DEADLINE,
        wire::read_json(&mut recv, wire::CLIENT_BYTES),
    )
    .await??;
    let version = match &hello {
        Hello::Directory { version, .. }
        | Hello::Character { version, .. }
        | Hello::Join { version }
        | Hello::Resume { version, .. } => *version,
    };
    ensure!(version == VERSION, "Unsupported multiplayer version");
    let request = match hello {
        Hello::Directory {
            operation, proof, ..
        } => {
            let providers =
                providers.ok_or_else(|| anyhow::anyhow!("Character service unavailable"))?;
            let binding = operation.binding(&connection, &proof.character)?;
            let reply = {
                let _permit = admissions.try_acquire()?;
                tokio::time::timeout(wire::DEADLINE, providers.manage(proof, binding, operation))
                    .await?
                    .unwrap_or(super::characters::Response::Unavailable)
            };
            wire::write_json(&mut send, &reply).await?;
            send.finish()?;
            // Let QUIC deliver the response before closing this short-lived connection.
            let _ = tokio::time::timeout(wire::DEADLINE, send.stopped()).await;
            return Ok(());
        }
        Hello::Character { proof, .. } => {
            let providers =
                providers.ok_or_else(|| anyhow::anyhow!("Account service unavailable"))?;
            let _permit = admissions.try_acquire()?;
            let binding = super::providers::binding(&connection, &proof.character)?;
            Request::Character(
                tokio::time::timeout(wire::DEADLINE, providers.authorize(proof, binding)).await??,
            )
        }
        Hello::Join { .. } => {
            ensure!(providers.is_none(), "Account required");
            Request::Anonymous
        }
        Hello::Resume {
            session, secret, ..
        } => Request::Resume { session, secret },
    };
    let (reply, answer) = oneshot::channel();
    tokio::time::timeout(wire::DEADLINE, incoming.send(Open { request, reply })).await??;
    let (welcome, link) = tokio::time::timeout(wire::DEADLINE, answer)
        .await??
        .map_err(|r| anyhow::anyhow!("Session rejected: {r:?}"))?;
    let _guard = CloseLink(link.clone());
    let world = welcome.world;
    wire::write_message(&mut send, &Message::Welcome { welcome }).await?;
    let reader = async {
        let mut rate = wire::Rate::new(128);
        loop {
            let control: Control = tokio::time::timeout(
                Duration::from_secs(10),
                wire::read_json(&mut recv, wire::CLIENT_BYTES),
            )
            .await??;
            ensure!(rate.admit(), "Control rate exceeded");
            match control {
                Control::Ping => {}
                Control::Lobby { action } => {
                    let mut inbox = link.inbox.lock().unwrap();
                    ensure!(inbox.lobby.len() < 8, "Lobby mailbox full");
                    inbox.lobby.push_back(action);
                }
                Control::Operation { operation } => {
                    let mut inbox = link.inbox.lock().unwrap();
                    ensure!(
                        inbox.operations.len() < OPERATIONS,
                        "Operation mailbox full"
                    );
                    inbox.operations.push_back(operation);
                }
            }
        }
    };
    let datagrams = async {
        let mut rate = wire::Rate::new(128);
        loop {
            let bytes = connection.read_datagram().await?;
            counters
                .received_bytes
                .fetch_add(bytes.len() as u64, Ordering::Relaxed);
            ensure!(rate.admit(), "Datagram rate exceeded");
            match wire::datagram(&bytes)? {
                wire::Datagram::Ack { world: w, tick } => {
                    ensure!(w == world, "ACK world mismatch");
                    if link.acknowledge(tick) {
                        counters.reordered_acks.fetch_add(1, Ordering::Relaxed);
                    }
                }
                wire::Datagram::Movement(m) => {
                    let mut inbox = link.inbox.lock().unwrap();
                    if inbox
                        .movement
                        .as_ref()
                        .is_none_or(|(old, _)| m.sequence > old.sequence)
                    {
                        inbox.movement =
                            Some((m, clock.elapsed().as_millis().min(u64::MAX as u128) as u64));
                    }
                }
            }
        }
    };
    let writer = async {
        let mut timer = tokio::time::interval(Duration::from_millis(50));
        loop {
            tokio::select! {_=link.notify.notified()=>{},_=timer.tick()=>{}}
            ensure!(
                !link.closed.load(Ordering::Relaxed),
                "Session no longer current"
            );
            let (results, owner, lobby) = {
                let mut out = link.outbox.lock().unwrap();
                (
                    out.results.drain(..).collect::<Vec<_>>(),
                    out.owner.take(),
                    out.lobby.take(),
                )
            };
            if let Some(view) = lobby {
                wire::write_message(&mut send, &Message::Lobby { view }).await?;
            }
            if !results.is_empty() || owner.is_some() {
                let bytes =
                    wire::write_message(&mut send, &Message::Update { results, owner }).await?;
                counters
                    .owner_bytes
                    .fetch_add(bytes as u64, Ordering::Relaxed);
            }
        }
    };
    let snapshots = snapshots(
        connection.clone(),
        link.clone(),
        frames,
        counters.clone(),
        hub,
        content,
    );
    tokio::select! {r=reader=>r,r=datagrams=>r,r=writer=>r,r=snapshots=>r}
}
async fn snapshots(
    connection: Connection,
    link: Arc<Link>,
    frames: watch::Receiver<Option<Arc<Frame>>>,
    counters: Arc<Counters>,
    hub: Arc<Mutex<wire::Hub>>,
    content: bytes::Bytes,
) -> Result<()> {
    wire::write_blob(&connection, 0, &content).await?;
    let ground = ground(connection.clone(), frames.clone(), counters.clone());
    let frames = frame_loop(connection, link, frames, counters, hub);
    tokio::select! {r=ground=>r,r=frames=>r}
}
/// Earthwork chunks the client does not hold yet on reliable streams: water
/// at most five times a second, a chunk's ground at most once a second
/// (erosion wears it a little all the time); a large backlog goes in
/// budgeted parts.
async fn ground(
    connection: Connection,
    mut frames: watch::Receiver<Option<Arc<Frame>>>,
    counters: Arc<Counters>,
) -> Result<()> {
    use crate::earthwork::mirror::{Feed, MAX_FEED_BYTES};
    // Per chunk: revisions sent and when its ground was last sent.
    let mut sent = std::collections::HashMap::<(u16, u32), (u64, u64, Instant)>::new();
    let ground_every = Duration::from_secs(1);
    loop {
        let frame = frames.borrow_and_update().clone();
        let mut deferred = false;
        if let Some(frame) = frame {
            let mut chunks = Vec::new();
            let mut bytes = 0;
            let now = Instant::now();
            for (key, state) in frame.ground.iter() {
                let held = sent.get(key).copied();
                let ground = held.is_none_or(|(g, _, at)| {
                    g != state.ground_revision && now.duration_since(at) >= ground_every
                });
                let water = held.is_none_or(|(_, w, _)| w != state.water_revision);
                deferred |= !ground && held.is_some_and(|(g, ..)| g != state.ground_revision);
                if !ground && !water {
                    continue;
                }
                let mut part = (**state).clone();
                if !ground {
                    // Keep the held ground; send only the water.
                    part.ground_revision = 0;
                    part.ground = None;
                }
                if !water {
                    part.water_revision = 0;
                    part.water = None;
                }
                if bytes + part.bytes() > MAX_FEED_BYTES && !chunks.is_empty() {
                    deferred = true;
                    break;
                }
                bytes += part.bytes();
                let entry = sent.entry(*key).or_insert((0, 0, now));
                if ground {
                    (entry.0, entry.2) = (state.ground_revision, now);
                }
                if water {
                    entry.1 = state.water_revision;
                }
                chunks.push(part);
            }
            if !chunks.is_empty() {
                let data = Feed {
                    world: frame.world,
                    chunks,
                }
                .encode()?;
                wire::write_blob(&connection, 2, &data).await?;
                counters
                    .sent_bytes
                    .fetch_add(data.len() as u64, Ordering::Relaxed);
                counters
                    .ground_bytes
                    .fetch_add(data.len() as u64, Ordering::Relaxed);
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        // Held-back ground still goes out while the host is paused.
        if deferred {
            if let Ok(changed) = tokio::time::timeout(ground_every, frames.changed()).await {
                changed?;
            }
        } else {
            frames.changed().await?;
        }
    }
}
async fn frame_loop(
    connection: Connection,
    link: Arc<Link>,
    mut frames: watch::Receiver<Option<Arc<Frame>>>,
    counters: Arc<Counters>,
    hub: Arc<Mutex<wire::Hub>>,
) -> Result<()> {
    let mut last_full = None::<Instant>;
    // With relevance the encoder thread builds this link's packets.
    let relevance = hub.lock().unwrap().relevance.is_some();
    loop {
        let frame = if relevance {
            None
        } else {
            frames.borrow_and_update().clone()
        };
        let packet = if relevance {
            link.slot.ready.lock().unwrap().take()
        } else if let Some(frame) = frame {
            let ack = *link.ack.lock().unwrap();
            hub.lock().unwrap().packet(frame, ack)?
        } else {
            None
        };
        {
            if let Some(packet) = packet {
                if packet.full {
                    if last_full.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                        wire::write_blob(&connection, 3, &packet.data).await?;
                        counters
                            .sent_bytes
                            .fetch_add(packet.data.len() as u64, Ordering::Relaxed);
                        link.sent
                            .fetch_add(packet.data.len() as u64, Ordering::Relaxed);
                        counters.full_frames.fetch_add(1, Ordering::Relaxed);
                        last_full = Some(Instant::now());
                        *link.slot.last_full.lock().unwrap() = last_full;
                    }
                } else {
                    for fragment in &packet.fragments {
                        connection.send_datagram(fragment.clone())?;
                        counters
                            .sent_bytes
                            .fetch_add(fragment.len() as u64, Ordering::Relaxed);
                        link.sent
                            .fetch_add(fragment.len() as u64, Ordering::Relaxed);
                    }
                    counters.delta_frames.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if relevance {
            link.slot.notify.notified().await;
        } else {
            frames.changed().await?;
        }
    }
}
