//! Optional native client, also usable by headless tools. No dependency on Engine.
use super::{
    protocol::*,
    replica::{Applied, Replica},
    transport,
    wire::{self, Control, Hello, Message},
};
use anyhow::{Context, Result, ensure};
use quinn::{Connection, Endpoint};
use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};
#[derive(Clone, Debug)]
pub struct Resume {
    pub session: u64,
    pub secret: Secret,
}
#[derive(Clone)]
pub struct Connector {
    identity: Option<Arc<dyn super::providers::ClientCredentials>>,
    endpoint: Endpoint,
    address: SocketAddr,
}
impl Connector {
    pub fn new(address: SocketAddr, certificate: &[u8]) -> Result<Self> {
        let bind = if address.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let mut endpoint = Endpoint::client(bind.parse()?)?;
        endpoint.set_default_client_config(transport::client_config(certificate)?);
        Ok(Self {
            endpoint,
            address,
            identity: None,
        })
    }
    pub fn with_identity(self, identity: super::accounts::Identity) -> Self {
        self.with_credentials(Arc::new(identity))
    }
    pub fn with_credentials(
        mut self,
        identity: Arc<dyn super::providers::ClientCredentials>,
    ) -> Self {
        self.identity = Some(identity);
        self
    }
    pub fn handshakes_started(&self) -> u64 {
        self.endpoint.stats().outgoing_handshakes
    }
    async fn dial(&self) -> Result<(Connection, u8)> {
        let mut handshake_attempts = 0u8;
        let connection = loop {
            handshake_attempts += 1;
            match tokio::time::timeout(
                wire::DEADLINE,
                self.endpoint.connect(self.address, "ignis.local")?,
            )
            .await
            {
                Ok(result) => break result.context("QUIC handshake failed")?,
                Err(error) if handshake_attempts == 3 => {
                    return Err(error).context("QUIC handshake timeout after 3 attempts");
                }
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100 * u64::from(handshake_attempts)))
                        .await
                }
            }
        };
        Ok((connection, handshake_attempts))
    }
    pub async fn characters(
        &self,
        operation: super::characters::Operation,
    ) -> Result<super::characters::Response> {
        let identity = self
            .identity
            .as_ref()
            .context("Account credentials required")?;
        let (connection, _) = self.dial().await?;
        let binding = operation.binding(&connection, identity.character())?;
        let proof = tokio::time::timeout(wire::DEADLINE, identity.prove(binding)).await??;
        ensure!(
            proof.character == identity.character(),
            "Account context changed"
        );
        let hello = Hello::Directory {
            version: VERSION,
            proof,
            operation,
        };
        ensure!(
            serde_json::to_vec(&hello)?.len() <= wire::CLIENT_BYTES,
            "Credential exceeds handshake budget"
        );
        let (mut send, mut recv) = connection.open_bi().await?;
        wire::write_json(&mut send, &hello).await?;
        send.finish()?;
        let reply = tokio::time::timeout(
            wire::DEADLINE,
            wire::read_json(&mut recv, wire::CONTROL_BYTES),
        )
        .await??;
        connection.close(0u32.into(), b"directory complete");
        Ok(reply)
    }
    pub async fn connect(&self, resume: Option<Resume>) -> Result<Client> {
        let (connection, handshake_attempts) = self.dial().await?;
        let (mut send, mut recv) = connection.open_bi().await?;
        let hello = match resume {
            Some(r) => Hello::Resume {
                version: VERSION,
                session: r.session,
                secret: r.secret,
            },
            None => match &self.identity {
                Some(identity) => Hello::Character {
                    version: VERSION,
                    proof: {
                        let character = identity.character();
                        let binding = super::providers::binding(&connection, character)?;
                        let proof =
                            tokio::time::timeout(wire::DEADLINE, identity.prove(binding)).await??;
                        ensure!(proof.character == character, "Character selection changed");
                        proof
                    },
                },
                None => Hello::Join { version: VERSION },
            },
        };
        ensure!(
            serde_json::to_vec(&hello)?.len() <= wire::CLIENT_BYTES,
            "Credential exceeds handshake budget"
        );
        wire::write_json(&mut send, &hello)
            .await
            .context("Session hello failed")?;
        let message = tokio::time::timeout(
            wire::DEADLINE,
            wire::read_message(&mut recv, wire::CONTROL_BYTES),
        )
        .await
        .context("Session welcome timeout")?
        .context("Session welcome failed")?;
        let Message::Welcome { welcome } = message else {
            anyhow::bail!("Expected multiplayer welcome")
        };
        ensure!(
            welcome.version == VERSION
                && welcome.world != 0
                && welcome.results.len() <= RESULTS + OPERATIONS,
            "Invalid welcome"
        );
        let mut initial = State::connected(&welcome);
        initial.handshake_attempts = handshake_attempts;
        let state = Arc::new(Mutex::new(initial));
        let ticket = Resume {
            session: welcome.session,
            secret: welcome.secret,
        };
        let (tx, rx) = mpsc::channel(OPERATIONS);
        let (input, input_rx) = watch::channel(None);
        let running = connection.clone();
        let status = state.clone();
        tokio::spawn(async move {
            let result = run(running.clone(), send, recv, rx, input_rx, status.clone()).await;
            running.close(0u32.into(), b"client stopped");
            let mut state = status.lock().unwrap();
            state.connected = false;
            if let Err(error) = result {
                state.error = Some(error.to_string());
            }
        });
        Ok(Client {
            connector: self.clone(),
            connection,
            state,
            ticket,
            operations: tx,
            input,
        })
    }
}
pub struct State {
    pub lobby: Option<super::lobby::View>,
    pub(crate) lobby_commands: VecDeque<super::lobby::Action>,
    pub ping_ms: u64,
    pub lost_packets: u64,
    pub handshake_attempts: u8,
    pub connected: bool,
    pub error: Option<String>,
    pub world: u64,
    pub session: u64,
    pub connection: u64,
    pub actor: Target,
    pub last_operation: u64,
    pub owner: Option<OwnerView>,
    pub replica: Replica,
    pub content: Option<Arc<super::content::Content>>,
    pub(crate) plant_air: Mutex<crate::planet::environment::PlantAirState>,
    /// The content field plus the latest authoritative change history.
    pub wind: Option<Arc<crate::wind::CompiledField>>,
    pub results: VecDeque<OperationResult>,
    pub dropped_results: u64,
    pub full_frames: u64,
    pub delta_frames: u64,
    pub need_baseline: u64,
    // Fault injection is native/local instrumentation; never a server command.
    pub drop_every: u32,
    pub datagrams_seen: u64,
    /// Protocol 9: the content's particles plus the playing cues, rebuilt
    /// when the set of playing cues changes.
    pub cue_particles: Option<Arc<crate::particles::Document>>,
    cue_key: Vec<u64>,
    /// When the last owner view arrived (client prediction).
    pub owner_at: Option<std::time::Instant>,
    /// The owner's HUD as it last arrived (times as absolute ticks).
    owner_hud: Option<serde_json::Value>,
    /// The host's earthwork as drawn here, and feed messages that arrived
    /// before the content.
    pub ground: Option<crate::earthwork::mirror::Mirror>,
    early_ground: Vec<crate::earthwork::mirror::Feed>,
    /// Inputs sent and the display correction of the owned actor.
    pub prediction: super::prediction::Prediction,
    /// Recent positions of every actor; others are drawn slightly in the past.
    pub interpolation: super::interpolation::Interpolation,
    /// Static mesh surfaces from the content, for prediction.
    pub surfaces: Vec<crate::surfaces::Surface>,
    /// Recent frames, newest last: baselines for deltas the host encoded
    /// against a frame older than the current one.
    baselines: VecDeque<Replica>,
    /// Deltas applied on such an older frame.
    pub older_baselines: u64,
}
/// As many frames as the host keeps per client (1.2 s at 10 Hz).
const BASELINES: usize = 12;
impl State {
    fn connected(w: &Welcome) -> Self {
        Self {
            lobby: None,
            lobby_commands: VecDeque::new(),
            ping_ms: 0,
            lost_packets: 0,
            handshake_attempts: 1,
            connected: true,
            error: None,
            world: w.world,
            session: w.session,
            connection: w.connection,
            actor: w.actor,
            last_operation: w.last_operation,
            owner: None,
            replica: Replica::new(w.world),
            content: None,
            wind: None,
            plant_air: Default::default(),
            results: w
                .results
                .iter()
                .rev()
                .take(RESULTS)
                .rev()
                .cloned()
                .collect(),
            dropped_results: w.results.len().saturating_sub(RESULTS) as u64,
            full_frames: 0,
            delta_frames: 0,
            need_baseline: 0,
            drop_every: 0,
            datagrams_seen: 0,
            cue_particles: None,
            cue_key: Vec::new(),
            owner_at: None,
            owner_hud: None,
            ground: None,
            early_ground: Vec::new(),
            prediction: Default::default(),
            interpolation: Default::default(),
            surfaces: Vec::new(),
            baselines: VecDeque::new(),
            older_baselines: 0,
        }
    }
    /// Rebuild the particle placements of the playing cues when they change.
    fn refresh_cue_particles(&mut self) {
        let (Some(content), Some(tick)) = (self.content.as_ref(), self.replica.tick()) else {
            return;
        };
        let playing: Vec<&super::replica::Cue> = self
            .replica
            .cues()
            .iter()
            .filter(|c| {
                tick < c.until
                    && content
                        .cues
                        .get(c.cue as usize)
                        .is_some_and(|l| l.particles.is_some())
            })
            .collect();
        let key: Vec<u64> = playing.iter().map(|c| c.sequence).collect();
        if key == self.cue_key {
            return;
        }
        self.cue_key = key;
        if playing.is_empty() {
            self.cue_particles = None;
            return;
        }
        let mut doc = (*content.particles).clone();
        for c in playing {
            let look = &content.cues[c.cue as usize];
            if let Some(placement) = crate::programs::cues::particle_placement(
                look.particles.as_deref(),
                look.scale,
                c.sequence,
                c.tick,
                c.position(),
            ) {
                doc.instances.push(placement);
            }
        }
        self.cue_particles = Some(Arc::new(doc));
    }
    /// Voices of the cue sounds started in the last second, for the client's
    /// audio (content version 17).
    pub fn cue_voices(&self) -> Vec<crate::npc_presentation::Voice> {
        let Some(content) = self.content.as_ref() else {
            return Vec::new();
        };
        self.replica
            .cues()
            .iter()
            .filter_map(|c| {
                let sound = content.cues.get(c.cue as usize)?.sound?;
                Some(crate::npc_presentation::Voice {
                    instance: crate::identity::Reference {
                        slot: 0,
                        generation: 0,
                        instance: c.sequence,
                    },
                    life: 0,
                    sound,
                    started: c.tick,
                    position: c.position(),
                })
            })
            .rev()
            .take(crate::npc_presentation::VOICES)
            .collect()
    }
    fn inspect_cues(&self) -> serde_json::Value {
        let content = self.content.as_ref();
        serde_json::Value::Array(
            self.replica
                .cues()
                .iter()
                .map(|c| {
                    let look = content.and_then(|x| x.cues.get(c.cue as usize));
                    serde_json::json!({"sequence": c.sequence, "cue": c.cue, "tick": c.tick, "until": c.until,
                        "position": c.position(), "particles": look.and_then(|l| l.particles.clone()),
                        "sound": look.and_then(|l| l.sound).and_then(|s| content.map(|x| x.audio.sounds[s as usize].id.clone())),
                        "animation": look.and_then(|l| l.animation.clone())})
                })
                .collect(),
        )
    }
    fn result(&mut self, result: OperationResult) {
        if self.results.len() == RESULTS {
            self.results.pop_front();
            self.dropped_results = self.dropped_results.saturating_add(1);
        }
        // An envelope rejected before admission (for example a sequence jump)
        // must not advertise that ID as the server's consumed operation.
        if !matches!(result.status, Status::Rejected { .. }) {
            self.last_operation = self.last_operation.max(result.id);
        }
        self.results.push_back(result);
    }
    /// Protocol 16: the host's live emitters, and the air the client's
    /// composed field gives two metres along the first one.
    fn inspect_emitters(&self) -> serde_json::Value {
        let emitters = self.replica.emitters();
        let probe = emitters
            .first()
            .zip(self.wind.as_ref())
            .zip(self.replica.tick())
            .map(|((first, field), tick)| {
                let field = field.with_emitters(emitters.as_ref().clone());
                let at = glam::DVec3::from_array(first.origin)
                    + glam::DVec3::from_array(first.direction) * 2.;
                serde_json::json!({"position": at.to_array(), "velocity_mps": field
                    .sample(at, tick as f64 / 60.)
                    .to_array()})
            });
        serde_json::json!({"ids": emitters.iter().map(|l| &l.emitter.id).collect::<Vec<_>>(), "probe": probe})
    }
    fn inspect_world_wind(&self) -> Option<serde_json::Value> {
        let field = self.wind.as_ref()?;
        let time = self.replica.tick()? as f64 / 60.;
        Some(
            serde_json::json!({"clock_seconds":time, "mean_mps":field.mean_at(time).to_array(), "history":field.history()}),
        )
    }
    pub fn inspect(&self, actors: bool) -> serde_json::Value {
        serde_json::json!({"handshake_attempts":self.handshake_attempts,"state":if self.connected{"connected"}else{"disconnected"},"error":self.error,"world":self.world,"session":self.session,"connection":self.connection,"actor":self.actor,"last_operation":self.last_operation,"owner":self.owner,"replica_tick":self.replica.tick(),"actor_count":self.replica.actor_count(),"entity_count":self.replica.actors().len(),"projectile_count":self.replica.projectiles().len(),"wind_bodies":self.replica.wind().len(),"world_wind":self.inspect_world_wind(),"wind_emitters":self.inspect_emitters(),"grains":self.replica.grains().0.len(),"omitted_grains":self.replica.grains().1,"wind_first":self.replica.wind().values().next().map(|w|{let drawn=self.interpolation.pose(w.instance,self.interpolation.render_tick(std::time::Instant::now()),(w.position(),w.rotation()));serde_json::json!({"instance":w.instance,"position":w.position(),"rotation":w.rotation(),"drawn_position":drawn.0,"drawn_rotation":drawn.1})}),"omitted_projectiles":self.replica.omitted_projectiles(),"content":self.content.as_ref().map(|c|serde_json::json!({"version":c.version,"world":c.world,"camera":c.camera,"assets":c.meshes.assets.len(),"instances":c.meshes.instances.len(),"wind":!c.wind.is_calm()})),"actors":actors.then(||self.replica.actors()),"results":self.results,"dropped_results":self.dropped_results,"full_frames":self.full_frames,"delta_frames":self.delta_frames,"need_baseline":self.need_baseline,"older_baselines":self.older_baselines,"cues":self.inspect_cues(),"cue_particles":self.cue_particles.as_ref().map(|d|d.instances.len()),"earthwork":self.ground.as_ref().map(|g|g.summary())})
    }
}
pub struct Client {
    connector: Connector,
    connection: Connection,
    pub state: Arc<Mutex<State>>,
    ticket: Resume,
    operations: mpsc::Sender<Operation>,
    input: watch::Sender<Option<Movement>>,
}
impl Client {
    pub fn resume(&self) -> Resume {
        self.ticket.clone()
    }
    pub fn operation(&self, operation: Operation) -> Result<()> {
        self.operations
            .try_send(operation)
            .map_err(|_| anyhow::anyhow!("Client operation mailbox full/closed"))
    }
    pub fn movement(&self, movement: Movement) -> Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            ensure!(state.connected, "Client disconnected");
            state
                .prediction
                .sent(movement.input, std::time::Instant::now());
        }
        self.input.send_replace(Some(movement));
        Ok(())
    }
    pub fn disconnect(&self) {
        self.connection.close(0u32.into(), b"client disconnect");
    }
    pub fn transport_stats(&self) -> serde_json::Value {
        let stats = self.connection.stats();
        serde_json::json!({"handshake_attempts":self.state.lock().unwrap().handshake_attempts,"udp_sent_bytes":stats.udp_tx.bytes,"udp_received_bytes":stats.udp_rx.bytes,"lost_packets":stats.path.lost_packets,"rtt_us":stats.path.rtt.as_micros()})
    }
    pub async fn reconnect(&self) -> Result<Client> {
        self.connector.connect(Some(self.resume())).await
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.disconnect();
    }
}
fn apply(
    state: &Arc<Mutex<State>>,
    connection: &Connection,
    bytes: &[u8],
    full: bool,
) -> Result<()> {
    let (world, tick) = {
        let mut state = state.lock().unwrap();
        let content = state.content.clone();
        let validate = |poses: &[crate::npc_presentation::Pose]| {
            let content = content
                .as_ref()
                .ok_or_else(|| crate::model::invalid("Visual content not ready"))?;
            for p in poses {
                let asset = content
                    .meshes
                    .assets
                    .get(p.asset as usize)
                    .ok_or_else(|| crate::model::invalid("Avatar asset absent"))?;
                p.validate_asset(asset)?;
            }
            Ok(())
        };
        let mut applied = state.replica.apply_with_avatars(bytes, validate)?;
        // The host encodes against the last frame this client confirmed. With
        // a round trip longer than a frame that is often not the newest one
        // here, so a recent frame kept for that serves as the baseline.
        if applied == Applied::NeedBaseline
            && let Some((_, baseline)) = Replica::header(bytes)
            && let Some(kept) = state.baselines.iter().find(|r| r.tick() == Some(baseline))
        {
            let mut next = kept.clone();
            applied = next.apply_with_avatars(bytes, validate)?;
            if applied == Applied::Current {
                state.replica = next;
                state.older_baselines += 1;
            }
        }
        match applied {
            Applied::Current => {
                if let Some(wind) = &state.wind
                    && !Arc::ptr_eq(wind.history(), &state.replica.wind_history)
                {
                    state.wind = Some(Arc::new(wind.with_history(
                        state.replica.wind_history.clone(),
                        state.replica.tick().unwrap(),
                    )?));
                }
                if state.baselines.len() == BASELINES {
                    state.baselines.pop_front();
                }
                let current = state.replica.clone();
                state.baselines.push_back(current);
                if full {
                    state.full_frames += 1;
                } else {
                    state.delta_frames += 1;
                }
                state.refresh_cue_particles();
                let state = &mut *state;
                state
                    .interpolation
                    .record(&state.replica, std::time::Instant::now());
            }
            Applied::NeedBaseline => state.need_baseline += 1,
            Applied::Stale => {}
        }
        (state.world, state.replica.tick())
    };
    connection.send_datagram(wire::ack(world, tick))?;
    Ok(())
}
async fn run(
    connection: Connection,
    mut send: quinn::SendStream,
    mut recv: quinn::RecvStream,
    mut operations: mpsc::Receiver<Operation>,
    mut input: watch::Receiver<Option<Movement>>,
    state: Arc<Mutex<State>>,
) -> Result<()> {
    let reader = async {
        loop {
            let message = wire::read_message(&mut recv, wire::CONTROL_BYTES).await?;
            match message {
                Message::Lobby { view } => {
                    ensure!(
                        view.capacity <= super::lobby::MAX_MEMBERS
                            && view.members.len() <= view.capacity
                            && view.name.len() <= 128,
                        "Invalid lobby"
                    );
                    state.lock().unwrap().lobby = Some(view);
                }
                Message::Update { results, owner } => {
                    ensure!(results.len() <= RESULTS, "Result budget exceeded");
                    let mut state = state.lock().unwrap();
                    for result in results {
                        state.result(result);
                    }
                    if let Some(mut owner) = owner {
                        let now = std::time::Instant::now();
                        let shown = state.shown(now);
                        ensure!(
                            owner.actor.actor == state.actor.actor,
                            "Private owner mismatch/budget"
                        );
                        // Protocol 12: the HUD and locomotion come only when
                        // they change; absent, the held ones stay. The HUD's
                        // times arrive as absolute ticks.
                        if let Some(hud) = owner.programs.take() {
                            state.owner_hud = Some(hud);
                        }
                        owner.programs = state.owner_hud.clone().map(|mut hud| {
                            hud_from_wire(&mut hud, owner.tick);
                            hud
                        });
                        if let Some(held) = state.owner.take()
                            && owner.locomotion.is_none()
                        {
                            owner.locomotion = held.locomotion;
                        }
                        state.actor = owner.actor;
                        state.owner = Some(owner);
                        state.owner_at = Some(now);
                        state.reconcile(shown, now);
                    }
                }
                Message::Rejected { operation, reason } => {
                    state.lock().unwrap().result(OperationResult {
                        id: operation,
                        tick: 0,
                        status: Status::Rejected { reason },
                    });
                }
                Message::Welcome { .. } => anyhow::bail!("Unexpected second welcome"),
            }
        }
    };
    let writer = async {
        let mut ping = tokio::time::interval(Duration::from_secs(2));
        let mut lobby = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
            operation=operations.recv()=>{let Some(operation)=operation else{return Ok(())};wire::write_json(&mut send,&Control::Operation{operation}).await?;}
            change=input.changed()=>{change?;let movement=*input.borrow_and_update();if let Some(movement)=movement{connection.send_datagram(wire::movement(&movement)?)?;}}
            _=lobby.tick()=>{
                let actions=std::mem::take(&mut state.lock().unwrap().lobby_commands);
                for action in actions{wire::write_json(&mut send,&Control::Lobby{action}).await?;}
            }
            _=ping.tick()=>{wire::write_json(&mut send,&Control::Ping).await?;let(world,tick)={let mut s=state.lock().unwrap();s.ping_ms=connection.rtt().as_millis() as u64;s.lost_packets=connection.stats().path.lost_packets;s.prediction.rtt=connection.rtt().as_secs_f32().min(1.);(s.world,s.replica.tick())};connection.send_datagram(wire::ack(world,tick))?;}
            }
        }
    };
    let full = async {
        loop {
            let mut stream = connection.accept_uni().await?;
            let (kind, data) = wire::read_blob(&mut stream).await?;
            if kind == 0 {
                let world = state.lock().unwrap().world;
                let content = super::content::Content::decode(world, &data)?;
                let mut state = state.lock().unwrap();
                ensure!(state.content.is_none(), "Unexpected content replacement");
                if !content.earthwork.is_empty() {
                    let mut mirror =
                        crate::earthwork::mirror::Mirror::new(content.earthwork.clone())?;
                    for feed in std::mem::take(&mut state.early_ground) {
                        mirror.apply(feed.chunks)?;
                    }
                    state.ground = Some(mirror);
                }
                let wind = crate::wind::CompiledField::new(&content.wind)?;
                state.wind = Some(Arc::new(wind.with_history(
                    state.replica.wind_history.clone(),
                    state.replica.tick().unwrap_or(0),
                )?));
                state.surfaces =
                    crate::surfaces::prepare_meshes(&content.meshes, &content.collision_meshes)?;
                state.content = Some(Arc::new(content));
            } else if kind == 2 {
                let world = state.lock().unwrap().world;
                let feed = crate::earthwork::mirror::Feed::decode(world, &data)?;
                let mut state = state.lock().unwrap();
                if let Some(mirror) = state.ground.as_mut() {
                    mirror.apply(feed.chunks)?;
                } else {
                    ensure!(
                        state.content.is_none() && state.early_ground.len() < 64,
                        "Earthwork feed without earthwork content"
                    );
                    state.early_ground.push(feed);
                }
            } else if kind == 3 {
                apply(&state, &connection, &wire::decompress(&data)?, true)?;
            } else {
                apply(&state, &connection, &data, true)?;
            }
        }
    };
    let delta = async {
        let mut assembler = wire::Assembler::default();
        loop {
            let data = connection.read_datagram().await?;
            let (world, drop) = {
                let mut s = state.lock().unwrap();
                s.datagrams_seen += 1;
                (
                    s.world,
                    s.drop_every > 0 && s.datagrams_seen.is_multiple_of(s.drop_every as u64),
                )
            };
            if drop {
                continue;
            }
            if let Some(data) = assembler.push(world, data)? {
                apply(&state, &connection, &data, false)?;
            }
        }
    };
    tokio::select! {r=reader=>r,r=writer=>r,r=full=>r,r=delta=>r}
}
/// Service-side handle: starting/stopping and input submission perform no socket I/O.
pub struct Native {
    pub state: Arc<Mutex<Option<Arc<Mutex<State>>>>>,
    pub error: Arc<Mutex<Option<String>>>,
    operations: mpsc::Sender<Operation>,
    input: watch::Sender<Option<super::controls::InputUpdate>>,
    sequence: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    ticket: Arc<Mutex<Option<Resume>>>,
    address: SocketAddr,
    certificate: Vec<u8>,
    /// Simulated network between this client and the host, when asked for.
    conditions: Option<super::conditions::Shared>,
}
impl Native {
    pub fn launch(
        address: SocketAddr,
        certificate: Vec<u8>,
        resume: Option<Resume>,
        conditions: Option<super::conditions::Shared>,
    ) -> Result<Self> {
        let identity = if resume.is_some() {
            None
        } else {
            super::accounts::Identity::configured()?
                .map(|v| Arc::new(v) as Arc<dyn super::providers::ClientCredentials>)
        };
        Self::launch_with_credentials(address, certificate, resume, conditions, identity)
    }
    pub fn launch_with_credentials(
        address: SocketAddr,
        certificate: Vec<u8>,
        resume: Option<Resume>,
        conditions: Option<super::conditions::Shared>,
        identity: Option<Arc<dyn super::providers::ClientCredentials>>,
    ) -> Result<Self> {
        ensure!(
            !certificate.is_empty() && certificate.len() <= 16 * 1024,
            "Invalid certificate budget"
        );
        let (state, error, stop, ticket) = (
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(None)),
        );
        let (operations, mut rx) = mpsc::channel(OPERATIONS);
        let (input, mut input_rx) = watch::channel(None);
        let sequence = Arc::new(AtomicU64::new(0));
        let input_sequence = sequence.clone();
        let (ts, te, tx, tt, cert, relay) = (
            state.clone(),
            error.clone(),
            stop.clone(),
            ticket.clone(),
            certificate.clone(),
            conditions.clone(),
        );
        std::thread::Builder::new().name("ignis-quic-client".into()).spawn(move || {
            let result = (|| -> Result<()> {
                let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
                let result = runtime.block_on(async {
                    let target = match relay {
                        Some(shared) => super::conditions::relay(address, shared).await?,
                        None => address,
                    };
                    let mut connector = Connector::new(target, &cert)?;
                    if let Some(identity) = identity {
                        connector = connector.with_credentials(identity);
                    }
                    let cancelled = async {
                        loop {
                            if tx.load(Ordering::Relaxed) { break; }
                            tokio::time::sleep(Duration::from_millis(25)).await;
                        }
                    };
                    let client = tokio::select! {
                        result = connector.connect(resume) => result?,
                        _ = cancelled => return Ok::<_, anyhow::Error>(()),
                    };
                    if tx.load(Ordering::Relaxed) {
                        client.disconnect();
                        return Ok::<_, anyhow::Error>(());
                    }
                    *tt.lock().unwrap() = Some(client.resume());
                    *ts.lock().unwrap() = Some(client.state.clone());
                    let mut timer = tokio::time::interval(Duration::from_millis(25));
                    let mut held=None;let mut last_input=None;
                    loop {
                        tokio::select! {
                            operation = rx.recv() => {
                                let Some(operation) = operation else { break };
                                client.operation(operation)?;
                            }
                            change = input_rx.changed() => {
                                if change.is_err() { break; }
                                let update = *input_rx.borrow_and_update();
                                match update {
                                    Some(super::controls::InputUpdate::Raw(movement))=>{held=None;client.movement(movement)?;input_sequence.fetch_max(movement.sequence,Ordering::Relaxed);},
                                    Some(super::controls::InputUpdate::Hold(hold))=>{held=Some(hold);send_held(&client,&mut held,&input_sequence)?;last_input=Some(std::time::Instant::now());},
                                    None=>held=None,
                                }
                            }
                            _ = timer.tick() => {
                                if tx.load(Ordering::Relaxed) || !client.state.lock().unwrap().connected { break; }
                                if last_input.is_none_or(|at:std::time::Instant|at.elapsed()>=Duration::from_millis(100)) {
                                    send_held(&client,&mut held,&input_sequence)?;last_input=Some(std::time::Instant::now());
                                }
                            }
                        }
                    }
                    client.disconnect();
                    client.state.lock().unwrap().connected = false;
                    Ok::<_, anyhow::Error>(())
                });
                runtime.shutdown_timeout(Duration::from_secs(1));
                result
            })();
            let error = result.err().map(|e|e.to_string());
            if let Some(state) = &*ts.lock().unwrap() {
                let mut state = state.lock().unwrap();
                state.connected = false;
                if error.is_some() { state.error = error.clone(); }
            }
            *te.lock().unwrap() = error;
        })?;
        Ok(Self {
            state,
            error,
            operations,
            input,
            sequence,
            stop,
            ticket,
            address,
            certificate,
            conditions,
        })
    }
    /// Changes the simulated network of a client connected with conditions.
    pub fn set_conditions(&self, conditions: super::conditions::Conditions) -> Result<()> {
        self.conditions
            .as_ref()
            .context("Connect with conditions to simulate the network")?
            .set(conditions);
        Ok(())
    }
    pub fn reconnect(&self) -> Result<Self> {
        let ticket = self
            .ticket
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("No resumable session"))?;
        self.stop.store(true, Ordering::Relaxed);
        Self::launch(
            self.address,
            self.certificate.clone(),
            Some(ticket),
            self.conditions.clone(),
        )
    }
    pub fn operation(&self, operation: Operation) -> Result<()> {
        self.operations
            .try_send(operation)
            .map_err(|_| anyhow::anyhow!("Client operation mailbox full/closed"))
    }
    pub fn movement(&self, movement: Movement) -> Result<()> {
        crate::engine::Engine::validate_input(movement.input)?;
        let shared = self
            .state
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Client is not ready"))?;
        let state = shared.lock().unwrap();
        let context = super::controls::Context::current(&state)
            .filter(|c| c.alive)
            .ok_or_else(|| anyhow::anyhow!("Client character is not ready/alive"))?;
        let local_sequence = self.sequence.load(Ordering::Relaxed);
        ensure!(
            movement.life == context.actor.life
                && movement.sequence > local_sequence
                && movement.sequence <= local_sequence.saturating_add(1024),
            "Stale/out-of-window native input"
        );
        drop(state);
        self.input
            .send(Some(super::controls::InputUpdate::Raw(movement)))
            .map_err(|_| anyhow::anyhow!("Client input mailbox closed"))
    }
    pub fn hold(&self, hold: super::controls::Hold) -> Result<()> {
        crate::engine::Engine::validate_input(hold.input)?;
        let shared = self
            .state
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Client is not ready"))?;
        ensure!(
            hold.context.valid(&shared.lock().unwrap()),
            "Remote input context changed"
        );
        self.input
            .send(Some(super::controls::InputUpdate::Hold(hold)))
            .map_err(|_| anyhow::anyhow!("Client input mailbox closed"))
    }
    pub fn inspect(&self, actors: bool) -> serde_json::Value {
        if let Some(state) = &*self.state.lock().unwrap() {
            let mut value = state.lock().unwrap().inspect(actors);
            value["local_input_sequence"] =
                serde_json::json!(self.sequence.load(Ordering::Relaxed));
            value["network_conditions"] =
                serde_json::json!(self.conditions.as_ref().map(|c| c.inspect()));
            value
        } else {
            let error = self.error.lock().unwrap().clone();
            serde_json::json!({"state":if self.stop.load(Ordering::Relaxed){"stopped"}else if error.is_some(){"failed"}else{"connecting"},"error":error})
        }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn send_held(
    client: &Client,
    held: &mut Option<super::controls::Hold>,
    sequence: &AtomicU64,
) -> Result<()> {
    let Some(hold) = *held else { return Ok(()) };
    let ack = {
        let state = client.state.lock().unwrap();
        if !hold.context.valid(&state) {
            *held = None;
            return Ok(());
        }
        state.owner.as_ref().unwrap().input_ack
    };
    let next = sequence
        .load(Ordering::Relaxed)
        .max(ack)
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Client input sequence exhausted"))?;
    client.movement(Movement {
        sequence: next,
        life: hold.context.actor.life,
        input: hold.input,
    })?;
    sequence.store(next, Ordering::Relaxed);
    Ok(())
}
