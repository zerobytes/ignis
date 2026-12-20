//! World admission and tick-boundary snapshots. Transport and periodic writes run off-thread.
use super::{
    protocol::*,
    replica::Frame,
    sessions::Authority,
    transport::Request,
    transport::{Backend, Link},
};
use crate::{
    engine::Engine,
    model::{Result, invalid},
};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
};
pub struct Host {
    progress: Option<super::persistence::Runtime>,
    authority: Authority,
    backend: Backend,
    pub(crate) lobby: Option<super::lobby::Lobby>,
    links: BTreeMap<u64, (u64, Arc<Link>)>,
    previous: Option<Arc<Frame>>,
    /// Per session: the connection and the HUD and locomotion last sent on it.
    owner_sent: BTreeMap<
        u64,
        (
            u64,
            Option<serde_json::Value>,
            Option<crate::model::Locomotion>,
        ),
    >,
    closed: bool,
    operations: Vec<Operation>,
    /// Per tick: admission, simulation and snapshot time (sums and worst).
    phases: [std::time::Duration; 3],
    worst_tick: std::time::Duration,
    ticks: u64,
    started: std::time::Instant,
}
impl Host {
    pub fn launch(
        engine: &mut Engine,
        address: SocketAddr,
        capacity: usize,
        relevance: Option<super::relevance::Relevance>,
    ) -> Result<Self> {
        let providers = if let Some(path) = std::env::var_os("IGNIS_CHARACTER_STORE") {
            if std::env::var_os("IGNIS_ROSTER").is_some() {
                return Err(invalid(
                    "Choose either IGNIS_CHARACTER_STORE or IGNIS_ROSTER",
                ));
            }
            Some(
                super::characters::FileCharacters::open(std::path::Path::new(&path))
                    .map_err(|e| invalid(e.to_string()))?
                    .providers(),
            )
        } else {
            match std::env::var_os("IGNIS_ROSTER") {
                Some(path) => {
                    let roster = super::accounts::Roster::load(std::path::Path::new(&path))
                        .map_err(|e| invalid(e.to_string()))?;
                    Some(roster.providers())
                }
                None if address.ip().is_loopback()
                    && std::env::var_os("IGNIS_LOCAL_LOADTEST").as_deref()
                        == Some(std::ffi::OsStr::new("1")) =>
                {
                    None
                }
                None => {
                    return Err(invalid(
                        "Set IGNIS_CHARACTER_STORE or IGNIS_ROSTER (loopback load tests only: IGNIS_LOCAL_LOADTEST=1)",
                    ));
                }
            }
        };
        let providers =
            match super::persistence::Config::configured().map_err(|e| invalid(e.to_string()))? {
                None => providers,
                Some(config) => Some(
                    providers
                        .ok_or_else(|| invalid("Persistent worlds require accounts"))?
                        .with_persistence(config),
                ),
            };
        Self::start(engine, address, capacity, relevance, providers)
    }
    pub fn launch_with_providers(
        engine: &mut Engine,
        address: SocketAddr,
        capacity: usize,
        relevance: Option<super::relevance::Relevance>,
        providers: super::providers::Providers,
    ) -> Result<Self> {
        Self::start(engine, address, capacity, relevance, Some(providers))
    }
    fn start(
        engine: &mut Engine,
        address: SocketAddr,
        capacity: usize,
        relevance: Option<super::relevance::Relevance>,
        providers: Option<super::providers::Providers>,
    ) -> Result<Self> {
        let (progress, mut restored) = match providers.as_ref().and_then(|p| p.persistence.clone())
        {
            Some(config) => {
                let (progress, mut candidate) =
                    super::persistence::Runtime::prepare(config, engine)
                        .map_err(|e| invalid(format!("Persistent world: {e}")))?;
                if let Some(c) = candidate.as_mut() {
                    engine.prepare_restored_engine(c)?;
                }
                (Some(progress), candidate)
            }
            None => (None, None),
        };
        let target = restored.as_mut().unwrap_or(engine);
        let mut authority = match &providers {
            Some(p) => Authority::with_providers(target, capacity, p)?,
            None => Authority::new(target, capacity)?,
        };
        let content = Arc::new(super::content::Content::capture(target, authority.world()));
        let backend = match Backend::launch(providers, address, capacity, content, relevance) {
            Ok(b) => b,
            Err(e) => {
                authority.close(target);
                return Err(invalid(e.to_string()));
            }
        };
        if let Some(candidate) = restored {
            *engine = candidate;
        }
        Ok(Self {
            progress,
            authority,
            backend,
            lobby: None,
            links: BTreeMap::new(),
            previous: None,
            owner_sent: BTreeMap::new(),
            closed: false,
            operations: Vec::with_capacity(OPERATIONS),
            phases: Default::default(),
            worst_tick: Default::default(),
            ticks: 0,
            started: std::time::Instant::now(),
        })
    }
    pub fn poll(&mut self, engine: &mut Engine) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        if !self.authority.valid(engine) {
            self.close(engine);
            return Err(invalid("Multiplayer world changed; host stopped"));
        }
        let now = self.backend.now_ms();
        self.authority.expire(now);
        for _ in 0..64 {
            let Ok(open) = self.backend.incoming.try_recv() else {
                break;
            };
            if open.reply.is_closed() {
                continue;
            }
            let welcome = match open.request {
                Request::Character(proof) => {
                    if self.lobby.as_ref().is_some_and(|l| !l.allows(&proof))
                        || self.progress.as_ref().is_some_and(|p| !p.allows(&proof))
                    {
                        Err(Rejection::Unavailable)
                    } else {
                        let result = self
                            .authority
                            .join_character(engine, now, &proof)
                            .map_err(|_| Rejection::Unavailable);
                        if let (Ok(w), Some(l)) = (&result, &mut self.lobby) {
                            l.joined(w.session, &proof);
                        }
                        if result.is_ok()
                            && let Some(p) = &mut self.progress
                        {
                            p.remember(&proof);
                        }
                        result
                    }
                }
                Request::Anonymous => self
                    .authority
                    .join(engine, now)
                    .map_err(|_| Rejection::Unavailable),
                Request::Resume {
                    session, secret, ..
                } => self.authority.resume(engine, session, &secret, now),
            };
            let response = welcome.map(|welcome| {
                let link = Arc::new(Link::new());
                if let Some(l) = &self.lobby {
                    link.outbox.lock().unwrap().lobby = Some(l.view().clone());
                    link.notify.notify_one();
                }
                if let Some((_, old)) = self
                    .links
                    .insert(welcome.session, (welcome.connection, link.clone()))
                {
                    old.close();
                }
                (welcome, link)
            });
            if let Err(Ok((welcome, link))) = open.reply.send(response) {
                link.close();
                self.authority
                    .disconnect(engine, welcome.session, welcome.connection, now);
            }
        }
        if let Some(l) = &mut self.lobby {
            l.sync(|id| {
                self.authority.reserved(id).then(|| {
                    self.links.get(&id).is_some_and(|(g, link)| {
                        self.authority.is_connected(id, *g) && !link.closed.load(Ordering::Relaxed)
                    })
                })
            });
            let waiting = l.waiting();
            for (&id, (g, link)) in &self.links {
                if !self.authority.is_connected(id, *g) || link.closed.load(Ordering::Relaxed) {
                    continue;
                }
                let actions = std::mem::take(&mut link.inbox.lock().unwrap().lobby);
                for action in actions {
                    if let Some(target) = l.action(id, action) {
                        if let Some((generation, other)) = self.links.get(&target) {
                            self.authority.disconnect(engine, target, *generation, now);
                            other.close();
                        }
                        self.authority.revoke(target);
                        if let Some(p) = &mut self.progress {
                            p.request();
                        }
                    }
                }
            }
            if waiting && !l.waiting() {
                engine.playing = true;
            }
            if let Some(view) = l.update() {
                for (_, link) in self.links.values() {
                    link.outbox.lock().unwrap().lobby = Some(view.clone());
                    link.notify.notify_one();
                }
            }
        }
        for (&id, (generation, link)) in &self.links {
            if !self.authority.is_connected(id, *generation) {
                if let Some(p) = &mut self.progress {
                    p.request();
                }
                link.close();
                continue;
            }
            if link.closed.load(Ordering::Relaxed) {
                if let Some(p) = &mut self.progress {
                    p.request();
                }
                self.authority.disconnect(engine, id, *generation, now);
                continue;
            }
            let movement = {
                let mut inbox = link.inbox.lock().unwrap();
                if self.lobby.as_ref().is_some_and(|l| l.waiting()) {
                    inbox.operations.clear();
                    inbox.movement = None;
                    continue;
                }
                self.operations.extend(inbox.operations.drain(..));
                inbox.movement.take()
            };
            if let Some((movement, received)) = movement {
                let _ = self
                    .authority
                    .movement(engine, id, *generation, movement, received);
            }
            for operation in self.operations.drain(..) {
                if let Err(reason) = self.authority.operation(engine, id, *generation, operation) {
                    let mut out = link.outbox.lock().unwrap();
                    if out.results.len() == RESULTS {
                        link.close();
                        break;
                    }
                    out.results.push_back(OperationResult {
                        id: operation.id,
                        tick: engine.simulation.tick,
                        status: Status::Rejected { reason },
                    });
                    link.notify.notify_one();
                }
            }
        }
        self.links
            .retain(|_, (_, link)| !link.closed.load(Ordering::Relaxed));
        self.owner_sent.retain(|id, _| self.links.contains_key(id));
        if !engine.playing
            && let Some(p) = &mut self.progress
        {
            if let Err(error) = p.save(engine, false) {
                self.close(engine);
                return Err(error);
            }
        }
        Ok(())
    }
    pub fn before_tick(&mut self, engine: &mut Engine) -> Result<()> {
        self.poll(engine)?;
        if self.closed {
            return Ok(());
        }
        self.authority
            .before_tick(engine, self.backend.now_ms())
            .map_err(|r| invalid(format!("Multiplayer admission failed: {r:?}")))
    }
    pub fn after_tick(&mut self, engine: &mut Engine) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        if let Err(reason) = self.authority.after_tick(engine) {
            self.close(engine);
            return Err(invalid(format!(
                "Multiplayer outcome overflow/world invalid: {reason:?}"
            )));
        }
        if let Some(p) = &mut self.progress {
            p.save(engine, false)?;
        }
        let snapshot = self
            .previous
            .as_ref()
            .is_none_or(|f| engine.simulation.tick.saturating_sub(f.tick) >= 6);
        for (&id, (generation, link)) in &self.links {
            let Ok(results) = self.authority.take_results(id, *generation) else {
                link.close();
                continue;
            };
            let mut out = link.outbox.lock().unwrap();
            if out.results.len() + results.len() > RESULTS {
                link.close();
                continue;
            }
            out.results.extend(results);
            if snapshot {
                let view = self.authority.owner_view(engine, id, *generation).ok();
                out.owner = view.map(|mut view| {
                    if let Some(hud) = view.programs.as_mut() {
                        super::protocol::hud_to_wire(hud, view.tick);
                    }
                    let sent = self.owner_sent.entry(id).or_default();
                    if sent.0 != *generation {
                        *sent = (*generation, None, None);
                    }
                    if view.programs.is_some() && view.programs == sent.1 {
                        view.programs = None;
                    } else if view.programs.is_some() {
                        sent.1.clone_from(&view.programs);
                    }
                    if view.locomotion.is_some() && view.locomotion == sent.2 {
                        view.locomotion = None;
                    } else if view.locomotion.is_some() {
                        sent.2 = view.locomotion;
                    }
                    // A change the writer has not sent yet stays in the
                    // replacing view.
                    if let Some(unsent) = out.owner.take() {
                        if view.programs.is_none() {
                            view.programs = unsent.programs;
                        }
                        if view.locomotion.is_none() {
                            view.locomotion = unsent.locomotion;
                        }
                    }
                    view
                });
                link.focus.store(
                    self.authority.instance(id, *generation).unwrap_or(0),
                    Ordering::Relaxed,
                );
            }
            drop(out);
            link.notify.notify_one();
        }
        if snapshot {
            let frame = Arc::new(Frame::capture(
                engine,
                self.authority.world(),
                self.previous.as_deref(),
            )?);
            self.backend.frames.send_replace(Some(frame.clone()));
            if let Some(encoder) = &self.backend.encoder {
                let jobs = self
                    .links
                    .values()
                    .filter(|(_, l)| !l.closed.load(Ordering::Relaxed))
                    .map(|(_, l)| super::relevance::Job {
                        slot: l.slot.clone(),
                        ack: Backend::ack(l),
                        focus: Some(l.focus.load(Ordering::Relaxed)).filter(|&f| f != 0),
                    })
                    .collect();
                encoder.submit(frame.clone(), jobs);
            }
            self.previous = Some(frame);
        }
        Ok(())
    }
    /// Times one host tick by phase: admission (sessions and inputs), the
    /// simulation, and the snapshot (capture, owner views, encoder hand-off).
    pub fn record_tick(&mut self, phases: [std::time::Duration; 3]) {
        for (sum, p) in self.phases.iter_mut().zip(phases) {
            *sum += p;
        }
        self.worst_tick = self.worst_tick.max(phases.iter().sum());
        self.ticks += 1;
    }
    fn tick_report(&self) -> serde_json::Value {
        let n = self.ticks.max(1) as f64;
        let ms = |d: std::time::Duration| (d.as_secs_f64() * 1000. / n * 1000.).round() / 1000.;
        serde_json::json!({
            "ticks": self.ticks,
            "ticks_per_second": (self.ticks as f64 / self.started.elapsed().as_secs_f64() * 10.).round() / 10.,
            "admission_ms": ms(self.phases[0]),
            "simulation_ms": ms(self.phases[1]),
            "snapshot_ms": ms(self.phases[2]),
            "worst_tick_ms": (self.worst_tick.as_secs_f64() * 1e6).round() / 1000.,
        })
    }
    fn progress(&mut self, engine: &Engine) -> Result<&mut super::persistence::Runtime> {
        if self.closed || !self.authority.valid(engine) {
            return Err(invalid("Inactive multiplayer world"));
        }
        self.progress
            .as_mut()
            .ok_or_else(|| invalid("Persistent progress is disabled"))
    }
    pub fn read_progress(
        &mut self,
        engine: &Engine,
        character: Option<&str>,
    ) -> Result<serde_json::Value> {
        self.progress(engine)?.read(character)
    }
    pub fn set_progress(
        &mut self,
        engine: &Engine,
        character: Option<&str>,
        expected_revision: u64,
        schema: u32,
        data: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.progress(engine)?
            .update(engine, character, expected_revision, schema, data)
    }
    pub fn flush(&mut self, engine: &Engine) -> Result<serde_json::Value> {
        let progress = self.progress(engine)?;
        progress.save(engine, true)?;
        Ok(progress.inspect())
    }
    pub fn shutdown(&mut self, engine: &mut Engine) -> Result<()> {
        if self.progress.is_some() && !self.closed {
            self.flush(engine)?;
            engine.playing = false;
        }
        self.close(engine);
        Ok(())
    }
    pub fn close(&mut self, engine: &mut Engine) {
        if self.closed {
            return;
        }
        self.authority.close(engine);
        for (_, link) in self.links.values() {
            link.close();
        }
        self.links.clear();
        self.backend.stop();
        self.closed = true;
    }
    pub(crate) fn endpoint(&self) -> super::transport::Info {
        self.backend.info.lock().unwrap().clone()
    }
    pub fn inspect(&self) -> serde_json::Value {
        let c = &self.backend.counters;
        serde_json::json!({"persistence":self.progress.as_ref().map(|p|p.inspect()),"transport":*self.backend.info.lock().unwrap(),"closed":self.closed,"domain":self.authority.inspect(),"accepted":c.accepted.load(Ordering::Relaxed),"closed_connections":c.closed.load(Ordering::Relaxed),"snapshot_payload_bytes":c.sent_bytes.load(Ordering::Relaxed),"earthwork_feed_bytes":c.ground_bytes.load(Ordering::Relaxed),"input_payload_bytes":c.received_bytes.load(Ordering::Relaxed),"owner_update_bytes":c.owner_bytes.load(Ordering::Relaxed),"full_frames":c.full_frames.load(Ordering::Relaxed),"delta_frames":c.delta_frames.load(Ordering::Relaxed),"reordered_acks":c.reordered_acks.load(Ordering::Relaxed),"encoded_packets":self.backend.hub.lock().unwrap().encoded,"relevance":self.backend.hub.lock().unwrap().relevance.as_deref(),"deferred_actor_updates":self.backend.encoder.as_ref().map(|e|e.stats.deferred.load(Ordering::Relaxed)),"encoder":self.backend.encoder.as_ref().map(|e|{let s=&e.stats;let f=s.frames.load(Ordering::Relaxed);serde_json::json!({"threads":e.threads,"frames":f,"skipped_frames":s.skipped.load(Ordering::Relaxed),"mean_ms":s.micros.load(Ordering::Relaxed) as f64/f.max(1) as f64/1000.,"last_ms":s.last_micros.load(Ordering::Relaxed) as f64/1000.})}),"links":self.links.iter().map(|(&id,(_,l))|serde_json::json!({"session":id,"snapshot_bytes":l.sent.load(Ordering::Relaxed)})).collect::<Vec<_>>(),"tick":self.tick_report(),"connected":self.links.len(),"snapshot_hz":10,"control_per_second":128,"datagrams_per_second":128})
    }
}
