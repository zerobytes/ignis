//! Server provisioned accounts. Private keys never enter scenes, MCP or the wire.
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::signature::{self, Ed25519KeyPair, KeyPair};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

pub type Account = [u8; 32];

pub use super::providers::Proof;
use super::providers::{
    AccountId, AuthProvider, CharacterProvider, ClientCredentials, Pending, Providers,
};

pub struct PublicKeyAuth;
impl AuthProvider for PublicKeyAuth {
    fn authenticate<'a>(&'a self, proof: &'a Proof, binding: [u8; 32]) -> Pending<'a, AccountId> {
        Box::pin(async move {
            signature::UnparsedPublicKey::new(&signature::ED25519, proof.hint)
                .verify(&binding, &proof.credential)
                .map_err(|_| anyhow::anyhow!("Account authentication failed"))?;
            AccountId::new(proof.hint)
        })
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
    pub fn public_key(&self) -> [u8; 32] {
        self.key
            .public_key()
            .as_ref()
            .try_into()
            .expect("Ed25519 public key")
    }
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
}

impl ClientCredentials for Identity {
    fn character(&self) -> &str {
        &self.character
    }
    fn prove(&self, binding: [u8; 32]) -> Pending<'_, Proof> {
        Box::pin(async move {
            Ok(Proof {
                hint: self.key.public_key().as_ref().try_into()?,
                character: self.character.clone(),
                credential: self.key.sign(&binding).as_ref().to_vec(),
            })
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
    pub fn providers(self) -> Providers {
        let mut providers = Providers::new(
            std::sync::Arc::new(PublicKeyAuth),
            std::sync::Arc::new(self),
        );
        providers.name = "roster";
        providers
    }
}
impl CharacterProvider for Roster {
    fn authorize<'a>(&'a self, account: &'a AccountId, character: &'a str) -> Pending<'a, ()> {
        Box::pin(async move {
            ensure!(
                self.0
                    .get(character)
                    .is_some_and(|key| key.as_slice() == account.as_bytes()),
                "Character unavailable"
            );
            Ok(())
        })
    }
    fn manage<'a>(
        &'a self,
        account: &'a AccountId,
        operation: super::characters::Operation,
    ) -> Pending<'a, super::characters::Response> {
        use super::characters::{Character, Operation, Response};
        Box::pin(async move {
            if !matches!(operation, Operation::List) {
                return Ok(Response::Unavailable);
            }
            let characters = self
                .0
                .iter()
                .filter(|(_, key)| key.as_slice() == account.as_bytes())
                .map(|(id, _)| Character {
                    id: id.clone(),
                    name: id.clone(),
                    retired: false,
                })
                .collect();
            Ok(Response::Listed { characters })
        })
    }
    fn validate_players(&self, players: &std::collections::BTreeSet<String>) -> Result<()> {
        ensure!(
            self.0.keys().all(|id| players.contains(id)),
            "Roster contains an unknown Player"
        );
        Ok(())
    }
}
