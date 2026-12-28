//! Account-scoped character operations. Management never binds a gameplay actor.
use super::providers::{AccountId, CharacterProvider, Pending, Providers};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    List,
    Create { name: String },
    Retire { id: String },
}
impl Operation {
    pub(super) fn binding(
        &self,
        connection: &quinn::Connection,
        subject: &str,
    ) -> Result<[u8; 32]> {
        ensure!(subject.len() <= 256, "Invalid account context");
        match self {
            Self::Create { name } => validate_name(name)?,
            Self::Retire { id } => ensure!((1..=256).contains(&id.len()), "Invalid ID"),
            Self::List => {}
        }
        let mut bytes = [0; 32];
        connection
            .export_keying_material(
                &mut bytes,
                b"EXPORTER-Ignis-directory-v1",
                &serde_json::to_vec(&(subject, self))?,
            )
            .map_err(|_| anyhow::anyhow!("Session binding unavailable"))?;
        Ok(bytes)
    }
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        (1..=40).contains(&name.chars().count())
            && name.trim() == name
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\'')),
        "Invalid character name"
    );
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Character {
    pub id: String,
    pub name: String,
    pub retired: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Listed { characters: Vec<Character> },
    Created { character: Character },
    Retired { id: String },
    Unavailable,
    Busy,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    public_key: String,
    player: String,
    #[serde(default)]
    character: Option<Character>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    slots: Vec<Slot>,
}

impl Slot {
    fn belongs(&self, account: &AccountId) -> bool {
        STANDARD
            .decode(&self.public_key)
            .is_ok_and(|key| key == account.as_bytes())
    }
}

const MAX_BYTES: u64 = 2 * 1024 * 1024;
struct Storage {
    room: bool,
    path: PathBuf,
    _lock: File,
    manifest: Manifest,
}

/// One host per world. Each authored Player is assigned once, including retired IDs.
pub struct FileCharacters {
    players: BTreeSet<String>,
    storage: Arc<tokio::sync::Mutex<Storage>>,
}
impl FileCharacters {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_inner(path, None)
    }
    pub fn room(path: &Path, owner: [u8; 32], players: Vec<String>) -> Result<Self> {
        ensure!(!players.is_empty(), "No Player in scene");
        if !path.try_exists()? {
            let manifest = Manifest {
                version: 1,
                slots: players
                    .iter()
                    .enumerate()
                    .map(|(i, player)| Slot {
                        player: player.clone(),
                        public_key: if i == 0 {
                            STANDARD.encode(owner)
                        } else {
                            String::new()
                        },
                        character: None,
                    })
                    .collect(),
            };
            let mut temp =
                tempfile::NamedTempFile::new_in(path.parent().context("Missing directory")?)?;
            serde_json::to_writer(&mut temp, &manifest)?;
            temp.as_file().sync_all()?;
            temp.persist_noclobber(path)?;
        }
        Self::open_inner(path, Some((owner, players)))
    }
    fn open_inner(path: &Path, room: Option<([u8; 32], Vec<String>)>) -> Result<Self> {
        let path = path.canonicalize()?;
        let lock = lock_file(&path)?;
        let mut data = Vec::new();
        File::open(&path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= MAX_BYTES, "Character store too large");
        let manifest: Manifest = serde_json::from_slice(&data)?;
        ensure!(
            manifest.version == 1 && !manifest.slots.is_empty(),
            "Invalid character store"
        );
        if let Some((owner, expected)) = &room {
            ensure!(
                manifest.slots[0].public_key == STANDARD.encode(owner)
                    && manifest.slots.iter().map(|s| &s.player).eq(expected.iter()),
                "Room owner or Player list changed"
            );
        }
        let mut players = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut counts = std::collections::BTreeMap::new();
        for slot in &manifest.slots {
            if room.is_some() && slot.public_key.is_empty() {
                ensure!(
                    slot.character.is_none() && players.insert(slot.player.clone()),
                    "Invalid unclaimed slot"
                );
                continue;
            }
            let key = STANDARD.decode(&slot.public_key)?;
            ensure!(
                key.len() == 32 && players.insert(slot.player.clone()),
                "Invalid key or duplicate Player"
            );
            let n = counts.entry(key).or_insert(0);
            *n += 1;
            ensure!(*n <= 64, "At most 64 slots per account");
            if let Some(c) = &slot.character {
                validate_name(&c.name)?;
                ensure!(
                    c.id.len() == 32
                        && c.id.bytes().all(|b| b.is_ascii_hexdigit())
                        && ids.insert(c.id.clone()),
                    "Invalid or duplicate character ID"
                );
            }
        }
        Ok(Self {
            players,
            storage: Arc::new(tokio::sync::Mutex::new(Storage {
                path,
                _lock: lock,
                room: room.is_some(),
                manifest,
            })),
        })
    }
    pub fn providers(self) -> Providers {
        let mut p = Providers::new(Arc::new(super::accounts::PublicKeyAuth), Arc::new(self));
        p.name = "characters";
        p
    }
    async fn resolve(&self, account: &AccountId, id: &str) -> Result<String> {
        let store = self.storage.lock().await;
        store
            .manifest
            .slots
            .iter()
            .find(|s| {
                s.belongs(account)
                    && s.character
                        .as_ref()
                        .is_some_and(|c| c.id == id && !c.retired)
            })
            .map(|s| s.player.clone())
            .context("Character unavailable")
    }
}
impl CharacterProvider for FileCharacters {
    fn authorize<'a>(&'a self, account: &'a AccountId, id: &'a str) -> Pending<'a, ()> {
        Box::pin(async move { self.resolve(account, id).await.map(|_| ()) })
    }
    fn select<'a>(&'a self, account: &'a AccountId, id: &'a str) -> Pending<'a, String> {
        Box::pin(self.resolve(account, id))
    }
    fn validate_players(&self, players: &BTreeSet<String>) -> Result<()> {
        ensure!(
            self.players.is_subset(players),
            "Character store references unknown Players"
        );
        Ok(())
    }
    fn manage<'a>(&'a self, account: &'a AccountId, operation: Operation) -> Pending<'a, Response> {
        Box::pin(async move {
            let mut store = self.storage.clone().lock_owned().await;
            if matches!(operation, Operation::List) {
                let characters = store
                    .manifest
                    .slots
                    .iter()
                    .filter(|s| s.belongs(account))
                    .filter_map(|s| s.character.clone())
                    .collect();
                return Ok(Response::Listed { characters });
            }
            let account = account.clone();
            tokio::task::spawn_blocking(move || store.update(&account, operation)).await?
        })
    }
}
impl Storage {
    fn update(&mut self, account: &AccountId, op: Operation) -> Result<Response> {
        let mut next = self.manifest.clone();
        let response = match op {
            Operation::Create { name } => {
                validate_name(&name)?;
                ensure!(
                    !next.slots.iter().any(|s| s.belongs(account)
                        && s.character
                            .as_ref()
                            .is_some_and(|c| !c.retired && c.name == name)),
                    "Name already used"
                );
                let mut random = [0u8; 16];
                getrandom::fill(&mut random)
                    .map_err(|_| anyhow::anyhow!("Character ID unavailable"))?;
                let id = random
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                ensure!(
                    !next
                        .slots
                        .iter()
                        .any(|s| s.character.as_ref().is_some_and(|c| c.id == id)),
                    "Duplicate ID"
                );
                if self.room && !next.slots.iter().any(|s| s.belongs(account)) {
                    let free = next
                        .slots
                        .iter_mut()
                        .find(|s| s.public_key.is_empty())
                        .context("Room full")?;
                    free.public_key = STANDARD.encode(account.as_bytes());
                }
                let slot = next
                    .slots
                    .iter_mut()
                    .find(|s| s.belongs(account) && s.character.is_none())
                    .context("No free slot")?;
                let character = Character {
                    id,
                    name,
                    retired: false,
                };
                slot.character = Some(character.clone());
                Response::Created { character }
            }
            Operation::Retire { id } => {
                ensure!(!self.room, "Room characters cannot retire");
                let character = next
                    .slots
                    .iter_mut()
                    .filter(|s| s.belongs(account))
                    .filter_map(|s| s.character.as_mut())
                    .find(|c| c.id == id)
                    .context("Character unavailable")?;
                character.retired = true;
                Response::Retired { id }
            }
            Operation::List => anyhow::bail!("Expected mutation"),
        };
        let bytes = serde_json::to_vec_pretty(&next)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "Character store too large");
        let dir = self.path.parent().context("Missing directory")?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path)?;
        self.manifest = next;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        Ok(response)
    }
}

pub fn run(args: impl Iterator<Item = String>) -> Result<()> {
    let args: Vec<_> = args.collect();
    let operation = match args.as_slice() {
        [_, action] if action == "list" => Operation::List,
        [_, action, name] if action == "create" => Operation::Create { name: name.clone() },
        [_, action, id] if action == "retire" => Operation::Retire { id: id.clone() },
        _ => anyhow::bail!("Usage: ignis characters IP:port list | create NAME | retire ID"),
    };
    let reply = execute(args[0].parse()?, operation)?;
    println!("{}", serde_json::to_string_pretty(&reply)?);
    ensure!(
        !matches!(reply, Response::Busy | Response::Unavailable),
        "Character operation declined"
    );
    Ok(())
}

/// Short-lived native client. Invoke on a CLI or MCP thread outside the simulation.
pub fn execute(address: std::net::SocketAddr, operation: Operation) -> Result<Response> {
    let key = std::env::var_os("IGNIS_ACCOUNT_KEY").context("Set IGNIS_ACCOUNT_KEY")?;
    let certificate = STANDARD.decode(
        std::env::var("IGNIS_SERVER_CERTIFICATE").context("Set IGNIS_SERVER_CERTIFICATE")?,
    )?;
    let identity = super::accounts::Identity::load(Path::new(&key), "directory".into())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        super::client::Connector::new(address, &certificate)?
            .with_identity(identity)
            .characters(operation)
            .await
    })
}

pub(super) fn lock_file(path: &Path) -> Result<File> {
    let mut lock_name = path.as_os_str().to_os_string();
    lock_name.push(".lock");
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let lock = options
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_name)?;
    #[cfg(unix)]
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
        .context("Character store is in use")?;
    #[cfg(not(any(unix, windows)))]
    anyhow::bail!("Character store requires file locking");
    Ok(lock)
}
