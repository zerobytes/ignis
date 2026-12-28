//! One revision covers the authoritative simulation and game-defined progress.
//! Only immutable snapshots cross the writer boundary. No credentials are saved.
use super::providers::Admission;
use crate::{
    engine::{Engine, ExecutionMode},
    model::{Result as EngineResult, invalid},
    portable_save::PortableSave,
};
use anyhow::{Context, Result, ensure};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread::JoinHandle,
};

const MAGIC: &[u8; 8] = b"IGNISMP1";
const HEADER: usize = 8 + 32 + 4;
const META_LIMIT: usize = 8 * 1024 * 1024;
const MAX: usize = HEADER + META_LIMIT + crate::portable_save::MAX_BYTES;

/// One instance per world. Implementations must atomically compare the current
/// revision and replace the entire record. Never publish a partial write.
/// The initial load runs at startup. Commits run on a dedicated writer thread.
pub trait PersistenceProvider: Send + Sync {
    fn load(&self, world: &str) -> Result<Option<Vec<u8>>>;
    fn commit(&self, world: &str, expected: u64, revision: u64, bytes: &[u8]) -> Result<()>;
}

#[derive(Clone)]
pub struct Config {
    provider: Arc<dyn PersistenceProvider>,
    world: String,
    interval: u64,
}
impl Config {
    pub fn new(
        world: String,
        interval_ticks: u64,
        provider: Arc<dyn PersistenceProvider>,
    ) -> Result<Self> {
        ensure!(
            !world.trim().is_empty() && world.len() <= 256 && interval_ticks > 0,
            "Invalid persistent world ID or save interval"
        );
        Ok(Self {
            provider,
            world,
            interval: interval_ticks,
        })
    }
    pub(super) fn configured() -> Result<Option<Self>> {
        let Some(path) = std::env::var_os("IGNIS_WORLD_SAVE") else {
            return Ok(None);
        };
        let world =
            std::env::var("IGNIS_WORLD_ID").context("Set IGNIS_WORLD_ID with IGNIS_WORLD_SAVE")?;
        let ticks = match std::env::var_os("IGNIS_SAVE_TICKS") {
            Some(value) => value.to_str().context("Invalid save interval")?.parse()?,
            None => 1800,
        };
        Ok(Some(Self::new(
            world,
            ticks,
            Arc::new(LocalFile::open(Path::new(&path))?),
        )?))
    }
}

pub struct LocalFile {
    path: PathBuf,
    _lock: File,
    writes: std::sync::Mutex<()>,
}
impl LocalFile {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.extension().is_some_and(|e| e == "ignis-world"),
            "Expected an absolute .ignis-world path"
        );
        let path = path
            .parent()
            .context("Missing world directory")?
            .canonicalize()?
            .join(path.file_name().context("Missing world file")?);
        ensure!(!path.is_symlink(), "Use the actual world file path");
        Ok(Self {
            _lock: super::characters::lock_file(&path)?,
            path,
            writes: Default::default(),
        })
    }
}
impl PersistenceProvider for LocalFile {
    fn load(&self, _world: &str) -> Result<Option<Vec<u8>>> {
        let file = match File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut data = Vec::new();
        file.take(MAX as u64 + 1).read_to_end(&mut data)?;
        ensure!(data.len() <= MAX, "World file too large");
        Ok(Some(data))
    }
    fn commit(&self, world: &str, expected: u64, revision: u64, bytes: &[u8]) -> Result<()> {
        let _guard = self
            .writes
            .lock()
            .map_err(|_| anyhow::anyhow!("World writer unavailable"))?;
        let (meta, _) = unpack(bytes)?;
        ensure!(
            meta.world == world
                && meta.revision == revision
                && expected.checked_add(1) == Some(revision),
            "Invalid world update"
        );
        if let Some(current) = self.load(world)? {
            if current == bytes {
                return Ok(());
            }
            let (old, _) = unpack(&current)?;
            ensure!(
                old.world == world && old.revision == expected,
                "World revision conflict"
            );
        } else {
            ensure!(expected == 0, "World file disappeared");
        }
        let parent = self.path.parent().context("Missing world directory")?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(&self.path)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    revision: u64,
    schema: u32,
    data: Value,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Character {
    owner: [u8; 32],
    player: String,
    fields: Fields,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    version: u32,
    world: String,
    revision: u64,
    shared: Fields,
    characters: BTreeMap<String, Character>,
}

fn unpack(bytes: &[u8]) -> Result<(Metadata, &[u8])> {
    ensure!(
        (HEADER..=MAX).contains(&bytes.len()) && &bytes[..8] == MAGIC,
        "Unknown or invalid multiplayer save"
    );
    ensure!(
        digest(&SHA256, &bytes[40..]).as_ref() == &bytes[8..40],
        "World integrity mismatch"
    );
    let n = u32::from_le_bytes(bytes[40..44].try_into()?) as usize;
    ensure!(
        n <= META_LIMIT && HEADER + n < bytes.len(),
        "Invalid world metadata length"
    );
    let meta: Metadata = serde_json::from_slice(&bytes[HEADER..HEADER + n])?;
    ensure!(
        meta.version == 1 && meta.revision > 0,
        "World schema requires migration"
    );
    Ok((meta, &bytes[HEADER + n..]))
}
fn publish(
    mut meta: Metadata,
    save: PortableSave,
    provider: &dyn PersistenceProvider,
) -> Result<(u64, u64)> {
    let previous = meta.revision;
    meta.revision = previous
        .checked_add(1)
        .context("World revision exhausted")?;
    let mut bytes = vec![0; HEADER];
    serde_json::to_writer(&mut bytes, &meta)?;
    let n = bytes.len() - HEADER;
    ensure!(n <= META_LIMIT, "World progress exceeds budget");
    bytes[..8].copy_from_slice(MAGIC);
    bytes[40..44].copy_from_slice(&(n as u32).to_le_bytes());
    bytes.extend_from_slice(&save.encode()?);
    let hash = digest(&SHA256, &bytes[40..]);
    bytes[8..40].copy_from_slice(hash.as_ref());
    // Validate nested game data under the same decoder limits as a restart.
    unpack(&bytes)?;
    provider.commit(&meta.world, previous, meta.revision, &bytes)?;
    Ok((meta.revision, save.tick()))
}

pub(super) struct Runtime {
    config: Config,
    meta: Metadata,
    committed_tick: u64,
    writing: Option<JoinHandle<Result<(u64, u64)>>>,
    requested: bool,
    failed: Option<String>,
}

impl Runtime {
    pub fn prepare(config: Config, engine: &Engine) -> Result<(Self, Option<Engine>)> {
        ensure!(
            !engine.playing && !engine.planet_active(),
            "Start persistent hosting from a paused compatible scene"
        );
        let (meta, candidate, tick) = if let Some(bytes) = config.provider.load(&config.world)? {
            let (meta, world) = unpack(&bytes)?;
            ensure!(meta.world == config.world, "Wrong world ID");
            let candidate = Engine::from_portable_save(world, Some(ExecutionMode::Continuous))?;
            ensure!(
                candidate.scene == engine.scene,
                "World scene differs from the game. Migrate before hosting"
            );
            let mut players = std::collections::BTreeSet::new();
            for (id, record) in &meta.characters {
                ensure!(
                    (1..=256).contains(&id.len())
                        && players.insert(record.player.clone())
                        && candidate
                            .scene
                            .entities
                            .iter()
                            .any(|e| e.id == record.player
                                && e.body == Some(crate::model::BodyKind::Player)),
                    "Invalid saved Player binding"
                );
            }
            let tick = candidate.simulation.tick;
            (meta, Some(candidate), tick)
        } else {
            ensure!(
                engine.simulation.tick == 0,
                "A new persistent world must start at tick zero"
            );
            PortableSave::capture(engine)?;
            (
                Metadata {
                    version: 1,
                    world: config.world.clone(),
                    revision: 0,
                    shared: Fields::default(),
                    characters: BTreeMap::new(),
                },
                None,
                0,
            )
        };
        Ok((
            Self {
                config,
                meta,
                committed_tick: tick,
                writing: None,
                requested: false,
                failed: None,
            },
            candidate,
        ))
    }
    fn owner(a: &Admission) -> [u8; 32] {
        digest(&SHA256, a.account.as_bytes())
            .as_ref()
            .try_into()
            .unwrap()
    }
    pub fn allows(&self, a: &Admission) -> bool {
        match self.meta.characters.get(&a.character) {
            Some(record) => record.player == a.player && record.owner == Self::owner(a),
            None => !self.meta.characters.values().any(|r| r.player == a.player),
        }
    }
    pub fn remember(&mut self, a: &Admission) {
        self.meta
            .characters
            .entry(a.character.clone())
            .or_insert_with(|| Character {
                owner: Self::owner(a),
                player: a.player.clone(),
                fields: Fields::default(),
            });
        self.requested = true;
    }
    pub fn request(&mut self) {
        self.requested = true;
    }
    fn finish(&mut self) -> Result<()> {
        if let Some(message) = &self.failed {
            anyhow::bail!("{message}")
        }
        if let Some(worker) = self.writing.take() {
            match worker
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("World writer failed")))
            {
                Ok((revision, tick)) => {
                    self.meta.revision = revision;
                    self.committed_tick = tick;
                }
                Err(error) => {
                    self.failed = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        Ok(())
    }
    fn schedule(&mut self, engine: &Engine, force: bool) -> Result<()> {
        if !force && self.writing.as_ref().is_some_and(|w| !w.is_finished()) {
            return Ok(());
        }
        self.finish()?;
        if !force
            && !self.requested
            && engine.simulation.tick.saturating_sub(self.committed_tick) < self.config.interval
        {
            return Ok(());
        }
        let save = engine.capture_host_save()?;
        let meta = self.meta.clone();
        let provider = self.config.provider.clone();
        self.writing = Some(
            std::thread::Builder::new()
                .name("ignis-world-save".into())
                .stack_size(16 * 1024 * 1024)
                .spawn(move || publish(meta, save, provider.as_ref()))?,
        );
        self.requested = false;
        if force {
            self.finish()?
        }
        Ok(())
    }
    pub fn save(&mut self, engine: &Engine, force: bool) -> EngineResult<()> {
        self.schedule(engine, force)
            .map_err(|e| invalid(format!("World persistence: {e}")))
    }
    pub fn inspect(&self) -> Value {
        json!({"world":self.meta.world,"revision":self.meta.revision,"tick":self.committed_tick,"characters":self.meta.characters.len(),"interval_ticks":self.config.interval,"writing":self.writing.is_some(),"pending":self.requested,"error":self.failed})
    }
    fn fields(&self, id: Option<&str>) -> EngineResult<&Fields> {
        match id {
            None => Ok(&self.meta.shared),
            Some(id) => self
                .meta
                .characters
                .get(id)
                .map(|c| &c.fields)
                .ok_or_else(|| invalid("Character has no progress binding")),
        }
    }
    pub fn read(&self, id: Option<&str>) -> EngineResult<Value> {
        Ok(json!(self.fields(id)?))
    }
    pub fn update(
        &mut self,
        engine: &Engine,
        id: Option<&str>,
        expected: u64,
        schema: u32,
        data: &Value,
    ) -> EngineResult<Value> {
        let old = self.fields(id)?;
        if old.revision != expected || schema == 0 || schema < old.schema || !data.is_object() {
            return Err(invalid(
                "Progress conflict, invalid schema or non-object data",
            ));
        }
        let encoded = serde_json::to_vec(data).map_err(|e| invalid(e.to_string()))?;
        if encoded.len() > 65536 || serde_json::from_slice::<Value>(&encoded).is_err() {
            return Err(invalid("Invalid or oversized progress data"));
        }
        let next = Fields {
            revision: expected
                .checked_add(1)
                .ok_or_else(|| invalid("Progress revision exhausted"))?,
            schema,
            data: data.clone(),
        };
        let slot = match id {
            None => &mut self.meta.shared,
            Some(id) => &mut self.meta.characters.get_mut(id).unwrap().fields,
        };
        let previous = std::mem::replace(slot, next);
        if serde_json::to_vec(&self.meta).map_or(true, |b| {
            b.len() > META_LIMIT || serde_json::from_slice::<Metadata>(&b).is_err()
        }) {
            self.replace(id, previous);
            return Err(invalid("World progress exceeds budget"));
        }
        if let Err(error) = self.save(engine, true) {
            self.replace(id, previous);
            return Err(error);
        }
        self.read(id)
    }
    fn replace(&mut self, id: Option<&str>, value: Fields) {
        match id {
            None => self.meta.shared = value,
            Some(id) => self.meta.characters.get_mut(id).unwrap().fields = value,
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(worker) = self.writing.take() {
            let _ = worker.join();
        }
    }
}
