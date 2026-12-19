//! Server provisioned accounts. Private keys never enter scenes, MCP or the wire.
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::signature::{self, Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

pub type Account = [u8; 32];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub key: Account,
    pub character: String,
    signature: Vec<u8>,
}

fn challenge(connection: &quinn::Connection, character: &str) -> Result<[u8; 32]> {
    ensure!((1..=256).contains(&character.len()), "Invalid character ID");
    let mut bytes = [0; 32];
    connection
        .export_keying_material(
            &mut bytes,
            b"EXPORTER-Ignis-character-v19",
            character.as_bytes(),
        )
        .map_err(|_| anyhow::anyhow!("Session binding unavailable"))?;
    Ok(bytes)
}

impl Proof {
    pub(super) fn verify(&self, connection: &quinn::Connection) -> Result<()> {
        signature::UnparsedPublicKey::new(&signature::ED25519, self.key)
            .verify(&challenge(connection, &self.character)?, &self.signature)
            .map_err(|_| anyhow::anyhow!("Account authentication failed"))
    }
}

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= max, "Account file too large");
    Ok(data)
}

pub fn create_key(path: &Path) -> Result<String> {
    let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("Key generation failed"))?;
    let key = parse_key(doc.as_ref())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(doc.as_ref())?;
    file.sync_all()?;
    Ok(STANDARD.encode(key.public_key().as_ref()))
}

fn parse_key(data: &[u8]) -> Result<Ed25519KeyPair> {
    Ed25519KeyPair::from_pkcs8(data).map_err(|_| anyhow::anyhow!("Invalid Ignis account key"))
}

pub struct Identity {
    key: Ed25519KeyPair,
    character: String,
}
impl Identity {
    pub fn load(path: &Path, character: String) -> Result<Self> {
        Ok(Self {
            key: parse_key(&read_limited(path, 512)?)?,
            character,
        })
    }
    pub(super) fn configured() -> Result<Option<Self>> {
        match (
            std::env::var_os("IGNIS_ACCOUNT_KEY"),
            std::env::var_os("IGNIS_CHARACTER"),
        ) {
            (None, None) => Ok(None),
            (Some(path), Some(id)) => Ok(Some(Self::load(
                Path::new(&path),
                id.into_string()
                    .map_err(|_| anyhow::anyhow!("Invalid character ID"))?,
            )?)),
            _ => anyhow::bail!("Set IGNIS_ACCOUNT_KEY and IGNIS_CHARACTER together"),
        }
    }
    pub(super) fn prove(&self, connection: &quinn::Connection) -> Result<Proof> {
        Ok(Proof {
            key: self.key.public_key().as_ref().try_into()?,
            character: self.character.clone(),
            signature: self
                .key
                .sign(&challenge(connection, &self.character)?)
                .as_ref()
                .to_vec(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    public_key: String,
    characters: Vec<String>,
}

pub struct Roster(BTreeMap<String, Account>);
impl Roster {
    pub fn load(path: &Path) -> Result<Self> {
        let entries: Vec<Entry> = serde_json::from_slice(&read_limited(path, 1024 * 1024)?)?;
        let mut owners = BTreeMap::new();
        for entry in entries {
            let key: Account = STANDARD
                .decode(entry.public_key)?
                .try_into()
                .ok()
                .context("Invalid public key")?;
            ensure!(!entry.characters.is_empty(), "Account has no characters");
            for id in entry.characters {
                ensure!(
                    (1..=256).contains(&id.len()) && owners.insert(id, key).is_none(),
                    "Invalid or duplicate character assignment"
                );
            }
        }
        ensure!(!owners.is_empty(), "Empty multiplayer roster");
        Ok(Self(owners))
    }
    pub(super) fn owner(&self, id: &str) -> Option<Account> {
        self.0.get(id).copied()
    }
    pub(super) fn characters(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }
}
