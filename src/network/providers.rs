//! Trusted game integration. Async admission runs on the network runtime.
//! Implementations must yield on I/O and tolerate cancellation.
use anyhow::{Result, ensure};
use std::{future::Future, pin::Pin, sync::Arc};

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// Stable, provider-scoped subject. Never taken directly from the wire.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountId(Vec<u8>);
impl AccountId {
    pub fn new(id: impl Into<Vec<u8>>) -> Result<Self> {
        let id = id.into();
        ensure!((1..=256).contains(&id.len()), "Invalid account ID");
        Ok(Self(id))
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Protocol 19 keeps its original wire names. The hint is untrusted. The
/// credential must verify against the connection binding and fit CLIENT_BYTES.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    #[serde(rename = "key")]
    pub hint: [u8; 32],
    pub character: String,
    #[serde(rename = "signature")]
    pub credential: Vec<u8>,
}
impl std::fmt::Debug for Proof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Proof([redacted])")
    }
}
pub(super) fn binding(connection: &quinn::Connection, character: &str) -> Result<[u8; 32]> {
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

pub trait ClientCredentials: Send + Sync {
    fn character(&self) -> &str;
    fn prove(&self, binding: [u8; 32]) -> Pending<'_, Proof>;
}

pub trait AuthProvider: Send + Sync {
    fn authenticate<'a>(&'a self, proof: &'a Proof, binding: [u8; 32]) -> Pending<'a, AccountId>;
}
pub trait CharacterProvider: Send + Sync {
    /// Return success only for the exact character owned in this host's world.
    fn authorize<'a>(&'a self, account: &'a AccountId, character: &'a str) -> Pending<'a, ()>;
    /// Optional in-memory preflight for static assignments. No I/O here.
    fn validate_players(&self, _players: &std::collections::BTreeSet<String>) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
pub struct Providers {
    auth: Arc<dyn AuthProvider>,
    characters: Arc<dyn CharacterProvider>,
    pub(super) name: &'static str,
}
impl Providers {
    pub fn new(auth: Arc<dyn AuthProvider>, characters: Arc<dyn CharacterProvider>) -> Self {
        Self {
            auth,
            characters,
            name: "custom",
        }
    }
    pub(super) fn validate_players(
        &self,
        players: &std::collections::BTreeSet<String>,
    ) -> Result<()> {
        self.characters.validate_players(players)
    }
    pub(super) async fn authorize(&self, proof: Proof, binding: [u8; 32]) -> Result<Admission> {
        let account = self.auth.authenticate(&proof, binding).await?;
        self.characters
            .authorize(&account, &proof.character)
            .await?;
        Ok(Admission {
            account,
            character: proof.character,
        })
    }
}

pub(super) struct Admission {
    pub account: AccountId,
    pub character: String,
}
