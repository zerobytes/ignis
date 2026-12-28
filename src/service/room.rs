//! Listen hosting uses an ordinary authenticated client, including for the owner.
mod lan;
use super::Service;
use crate::{
    engine::Engine,
    network::{
        accounts::{self, Identity},
        characters::{Character, FileCharacters, Operation, Response},
        client::{Connector, Native},
        host::Host,
        lobby::{Action, Gate, Guest, Lobby},
        persistence::{Config, LocalFile},
        providers::{AccountId, Providers},
    },
};
use anyhow::{Context, Result, ensure};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::PathBuf,
    sync::Arc,
    thread::JoinHandle,
};

#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoomOperation {
    Inspect,
    Discover,
    Host {
        name: String,
        capacity: usize,
        #[serde(default)]
        port: u16,
        #[serde(default)]
        advertise: String,
        #[serde(default)]
        visible_lan: bool,
        #[serde(default)]
        password: String,
    },
    Join {
        invite: String,
        #[serde(default)]
        password: String,
    },
    Refresh,
    Create {
        name: String,
    },
    Select {
        id: String,
    },
    Lobby {
        command: Action,
    },
    Leave,
}

impl std::fmt::Debug for RoomOperation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Host { .. } => f.write_str("Host([redacted])"),
            Self::Join { .. } => f.write_str("Join([redacted])"),
            _ => write!(f, "Room({:?})", std::mem::discriminant(self)),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    name: String,
    address: SocketAddr,
    certificate: String,
    secret: [u8; 32],
}
impl Invite {
    fn parse(code: &str) -> Result<Self> {
        let i: Self = serde_json::from_slice(
            &URL_SAFE_NO_PAD.decode(
                code.trim()
                    .strip_prefix("ignis1.")
                    .context("Convite inválido")?,
            )?,
        )?;
        ensure!(
            !i.name.is_empty()
                && i.name.len() <= 64
                && !i.name.chars().any(char::is_control)
                && i.address.is_ipv4()
                && i.address.port() != 0
                && !i.address.ip().is_multicast()
                && !i.address.ip().is_unspecified()
                && i.address.ip() != Ipv4Addr::BROADCAST,
            "Convite inválido"
        );
        Ok(i)
    }
}
struct Target {
    address: SocketAddr,
    cert: Vec<u8>,
    key: PathBuf,
    gate: Gate,
}
impl Target {
    fn guest(&self, id: String) -> Result<Arc<Guest>> {
        Ok(Arc::new(Guest(
            Identity::load(&self.key, id)?,
            self.gate.clone(),
        )))
    }
}
struct Opening {
    name: String,
    ip: Ipv4Addr,
    secret: [u8; 32],
    gate: Gate,
    key: PathBuf,
}
#[derive(Default)]
pub(super) struct State {
    offline: Option<Box<Engine>>,
    beacon: Option<lan::Beacon>,
    browser: lan::Browser,
    prior_play: Option<bool>,
    opening: Option<Opening>,
    invite: Option<String>,
    target: Option<Target>,
    job: Option<JoinHandle<Result<Response>>>,
    characters: Vec<Character>,
    error: Option<String>,
    retried: Option<u64>,
}
impl State {
    pub(super) fn active(&self) -> bool {
        self.prior_play.is_some()
    }
    fn request(&mut self, op: Operation) -> Result<()> {
        ensure!(self.job.is_none(), "Aguarde a operação atual");
        let target = self.target.as_ref().context("Sala indisponível")?;
        let guest = target.guest(String::new())?;
        let addr = target.address;
        let cert = target.cert.clone();
        self.job = Some(
            std::thread::Builder::new()
                .name("room-directory".into())
                .spawn(move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?
                        .block_on(async move {
                            Connector::new(addr, &cert)?
                                .with_credentials(guest)
                                .characters(op)
                                .await
                        })
                })?,
        );
        self.error = None;
        Ok(())
    }
}
fn profile() -> Result<PathBuf> {
    let dir = if let Some(p) = std::env::var_os("IGNIS_PROFILE_DIR") {
        PathBuf::from(p)
    } else {
        crate::project_browser::default_file()
            .context("Missing profile")?
            .with_file_name("Multiplayer")
    };
    ensure!(dir.is_absolute(), "Expected absolute profile directory");
    std::fs::create_dir_all(&dir)?;
    let key = dir.join("identity.pk8");
    if !key.try_exists()? {
        accounts::create_key(&key)?;
    }
    Ok(key)
}
fn local_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V4(a) => Some(*a.ip()),
        _ => None,
    }
}
impl Service {
    pub(crate) fn room_active(&self) -> bool {
        self.room.active()
    }
    pub(crate) fn room_players(&self) -> Vec<String> {
        let sim = &self.engine.simulation;
        sim.actors
            .order()
            .iter()
            .copied()
            .filter(|&a| {
                sim.definitions().entities[sim.actors.entity(a)].body
                    == Some(crate::model::BodyKind::Player)
            })
            .map(|a| sim.actors.id(sim.definitions(), a).to_owned())
            .collect()
    }
    fn open_room(
        &mut self,
        name: String,
        capacity: usize,
        port: u16,
        advertise: String,
        password: String,
        visible_lan: bool,
    ) -> Result<()> {
        ensure!(
            !self.engine.planet_active() && !self.engine.inspection_flight_active(),
            "Hospedagem requer uma cena multiplayer sem modo planetário ou voo de inspeção"
        );
        ensure!(
            !name.trim().is_empty()
                && name.len() <= 64
                && !name.chars().any(char::is_control)
                && password.len() <= 128,
            "Nome ou senha inválidos"
        );
        let mut players = self.room_players();
        ensure!(
            capacity > 0
                && capacity <= players.len()
                && capacity <= crate::network::lobby::MAX_MEMBERS,
            "Capacidade excede o número de Players disponíveis"
        );
        players.truncate(capacity);
        let ip = if advertise.trim().is_empty() {
            local_ip().unwrap_or(Ipv4Addr::LOCALHOST)
        } else {
            advertise.trim().parse()?
        };
        ensure!(
            !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast(),
            "IPv4 inválido"
        );
        let beacon = visible_lan.then(|| lan::Beacon::new(ip)).transpose()?;
        let key = profile()?;
        let owner = Identity::load(&key, String::new())?.public_key();
        let world = URL_SAFE_NO_PAD.encode(ring::digest::digest(
            &ring::digest::SHA256,
            &serde_json::to_vec(&(&self.root, &self.scene_path, &self.engine.scene.name, &name))?,
        ));
        let path = key.with_file_name(&world);
        let store = FileCharacters::room(&path.with_extension("json"), owner, players)?;
        let config = Config::new(
            world,
            1800,
            Arc::new(LocalFile::open(&path.with_extension("ignis-world"))?),
        )?;
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|_| anyhow::anyhow!("Invitation unavailable"))?;
        let gate = Gate::new(secret, &password);
        let providers =
            Providers::new(Arc::new(gate.clone()), Arc::new(store)).with_persistence(config);
        let mut game = Box::new(Engine::new(self.engine.scene.clone())?);
        let bind = if ip.is_loopback() {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        };
        let mut host =
            Host::launch_with_providers(&mut game, (bind, port).into(), capacity, None, providers)?;
        host.lobby = Some(Lobby::new(name.clone(), capacity, AccountId::new(owner)?));
        std::mem::swap(&mut self.engine, &mut *game);
        self.room.offline = Some(game);
        self.room.beacon = beacon;
        self.room.browser = Default::default();
        self.network_host = Some(host);
        self.room.opening = Some(Opening {
            name,
            ip,
            secret,
            gate,
            key,
        });
        Ok(())
    }
    fn update_room(&mut self) -> Result<()> {
        if self.room.opening.is_some() {
            let info = self
                .network_host
                .as_ref()
                .context("Host unavailable")?
                .endpoint();
            if let Some(err) = info.error {
                self.room.opening = None;
                anyhow::bail!("{err}");
            }
            if let (Some(addr), Some(certificate)) = (info.address, info.certificate_der) {
                let port = addr.parse::<SocketAddr>()?.port();
                let o = self.room.opening.take().unwrap();
                let invite = Invite {
                    name: o.name,
                    address: (o.ip, port).into(),
                    certificate,
                    secret: o.secret,
                };
                self.room.invite = Some(format!(
                    "ignis1.{}",
                    URL_SAFE_NO_PAD.encode(serde_json::to_vec(&invite)?)
                ));
                self.room.target = Some(Target {
                    address: (Ipv4Addr::LOCALHOST, port).into(),
                    key: o.key,
                    cert: STANDARD.decode(invite.certificate)?,
                    gate: o.gate,
                });
                self.room.request(Operation::List)?;
            }
        }
        if let (Some(b), Some(code)) = (&mut self.room.beacon, &self.room.invite)
            && let Err(err) = b.publish(code)
        {
            self.room.beacon = None;
            self.room.error = Some(format!("Falha no anúncio LAN: {err}"));
        }
        if self.room.job.as_ref().is_some_and(|j| j.is_finished()) {
            match self
                .room
                .job
                .take()
                .unwrap()
                .join()
                .map_err(|_| anyhow::anyhow!("Directory unavailable"))??
            {
                Response::Listed { characters } => self.room.characters = characters,
                Response::Created { character } => self.room.characters = vec![character],
                Response::Busy => anyhow::bail!("Servidor ocupado"),
                _ => anyhow::bail!("Acesso negado ou sala sem vagas"),
            }
        }
        if let Ok(s) = self.remote_state() {
            let retry = {
                let s = s.lock().unwrap();
                (!s.connected && self.room.retried != Some(s.connection)).then_some(s.connection)
            };
            if let Some(id) = retry {
                self.room.retried = Some(id);
                self.network_client = Some(self.network_client.as_ref().unwrap().reconnect()?);
            }
        }
        Ok(())
    }
    pub(super) fn poll_room(&mut self) {
        self.room.browser.poll();
        if self.room.active()
            && let Err(e) = self.update_room()
        {
            self.room.error = Some(e.to_string());
        }
    }
    pub(crate) fn room_info(&self) -> Value {
        let mut v = json!({"visible_lan":self.room.beacon.is_some(),"scanning":self.room.browser.busy(),"rooms":self.room.browser.rooms,"active":self.room.active(),"host":self.room.offline.is_some(),"invite":self.room.invite,"characters":self.room.characters,"busy":self.room.job.is_some()||self.room.opening.is_some(),"error":self.room.error,"connecting":self.network_client.is_some()});
        if let Ok(shared) = self.remote_state() {
            let s = shared.lock().unwrap();
            v["connecting"] = json!(false);
            v["session"] = json!(s.session);
            v["lobby"] = json!(s.lobby);
            v["ping_ms"] = json!(s.ping_ms);
            v["lost_packets"] = json!(s.lost_packets);
            v["connected"] = json!(s.connected);
            if let Some(e) = &s.error {
                v["error"] = json!(e);
            }
        } else if let Some(c) = &self.network_client
            && let Some(e) = c.error.lock().unwrap().as_ref()
        {
            v["error"] = json!(e);
            v["connecting"] = json!(false);
        }
        v
    }
    pub(super) fn room_command(&mut self, op: RoomOperation) -> Result<Value> {
        use RoomOperation::*;
        if matches!(&op, Host { .. } | Join { .. }) {
            ensure!(
                !self.engine.planet_active()
                    && !self.engine.inspection_flight_active()
                    && self.engine.scene.granular.is_empty(),
                "A cena usa recursos exclusivos do modo offline"
            );
        }
        match op {
            Inspect => return Ok(self.room_info()),
            Discover => {
                ensure!(
                    !self.room.active() && !self.network_active(),
                    "Sessão já aberta"
                );
                self.room.browser.start()?;
            }
            Host {
                visible_lan,
                name,
                capacity,
                port,
                advertise,
                password,
            } => {
                ensure!(
                    !self.room.active() && !self.network_active(),
                    "Sessão já aberta"
                );
                let prior = self.engine.playing;
                self.open_room(name, capacity, port, advertise, password, visible_lan)?;
                self.room.prior_play = Some(prior);
            }
            Join { invite, password } => {
                ensure!(
                    !self.room.active() && !self.network_active(),
                    "Sessão já aberta"
                );
                ensure!(
                    invite.len() <= 32768 && password.len() <= 128,
                    "Convite ou senha inválidos"
                );
                let i = Invite::parse(&invite)?;
                let mut state = State {
                    prior_play: Some(self.engine.playing),
                    target: Some(Target {
                        address: i.address,
                        cert: STANDARD.decode(i.certificate)?,
                        key: profile()?,
                        gate: Gate::new(i.secret, &password),
                    }),
                    ..Default::default()
                };
                state.request(Operation::List)?;
                self.room = state;
                self.engine.playing = false;
            }
            Refresh | Create { .. } => {
                ensure!(self.network_client.is_none(), "Já conectado");
                self.room.request(if let Create { name } = op {
                    Operation::Create { name }
                } else {
                    Operation::List
                })?;
            }
            Select { id } => {
                if self.room.active()
                    && self.network_client.as_ref().is_some_and(|c| {
                        c.error.lock().unwrap().is_some() && c.state.lock().unwrap().is_none()
                    })
                {
                    self.network_client = None;
                }
                ensure!(
                    self.network_client.is_none()
                        && self.room.job.is_none()
                        && self
                            .room
                            .characters
                            .iter()
                            .any(|c| c.id == id && !c.retired),
                    "Personagem indisponível"
                );
                let t = self.room.target.as_ref().context("Sala indisponível")?;
                self.network_client = Some(Native::launch_with_credentials(
                    t.address,
                    t.cert.clone(),
                    None,
                    None,
                    Some(t.guest(id)?),
                )?);
                self.room.error = None;
                self.network_frame = None;
                self.network_camera = None;
                self.remote_audio_tick = 0;
            }
            Lobby { command } => {
                ensure!(self.room.active(), "Sem sala");
                let shared = self.remote_state()?;
                let mut s = shared.lock().unwrap();
                ensure!(
                    s.connected && s.lobby.is_some() && s.lobby_commands.len() < 8,
                    "Sala ocupada ou desconectada"
                );
                s.lobby_commands.push_back(command);
            }
            Leave => {
                ensure!(self.room.active(), "Sem sala");
                if let Some(h) = &mut self.network_host {
                    h.shutdown(&mut self.engine)?;
                }
                self.network_client = None;
                self.network_host = None;
                if let Some(mut offline) = self.room.offline.take() {
                    std::mem::swap(&mut self.engine, &mut *offline);
                }
                self.engine.playing = self.room.prior_play.unwrap_or(false);
                self.room = State::default();
                self.network_controls = Default::default();
                self.network_frame = None;
                self.network_camera = None;
                self.remote_audio_tick = 0;
            }
        }
        Ok(self.room_info())
    }
}
