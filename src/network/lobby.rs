//! Optional pre-game coordination on authenticated sessions, independent of ticks.
use super::providers::{AccountId, Admission};
pub const MAX_MEMBERS: usize = 64;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Ready { ready: bool },
    Start,
    Transfer { session: u64 },
    Kick { session: u64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub session: u64,
    pub player: String,
    pub ready: bool,
    pub connected: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    pub capacity: usize,
    pub leader: Option<u64>,
    pub started: bool,
    pub members: Vec<Member>,
}

pub(crate) struct Lobby {
    view: View,
    owner: AccountId,
    accounts: BTreeMap<u64, AccountId>,
    blocked: HashSet<AccountId>,
    dirty: bool,
}
impl Lobby {
    pub fn new(name: String, capacity: usize, owner: AccountId) -> Self {
        Self {
            view: View {
                name,
                capacity,
                leader: None,
                started: false,
                members: vec![],
            },
            owner,
            accounts: BTreeMap::new(),
            blocked: HashSet::new(),
            dirty: true,
        }
    }
    pub(super) fn allows(&self, proof: &Admission) -> bool {
        !self.blocked.contains(&proof.account)
    }
    pub(super) fn joined(&mut self, session: u64, proof: &Admission) {
        self.accounts.insert(session, proof.account.clone());
        self.view.members.push(Member {
            session,
            player: proof.player.clone(),
            connected: true,
            ready: false,
        });
        if self.owner == proof.account && self.view.leader.is_none() {
            self.view.leader = Some(session);
        }
        self.dirty = true;
    }
    pub fn sync(&mut self, mut status: impl FnMut(u64) -> Option<bool>) {
        let mut expired = vec![];
        for m in &mut self.view.members {
            match status(m.session) {
                None => expired.push(m.session),
                Some(connected) if connected != m.connected => {
                    m.connected = connected;
                    m.ready = false;
                    self.dirty = true;
                }
                _ => {}
            }
        }
        for id in expired {
            self.remove(id);
        }
    }
    pub fn remove(&mut self, session: u64) {
        self.accounts.remove(&session);
        self.view.members.retain(|m| m.session != session);
        if self.view.leader == Some(session) {
            self.view.leader = self
                .accounts
                .iter()
                .find(|(_, a)| **a == self.owner)
                .map(|(&id, _)| id);
        }
        self.dirty = true;
    }
    pub fn waiting(&self) -> bool {
        !self.view.started
    }
    pub fn update(&mut self) -> Option<View> {
        std::mem::take(&mut self.dirty).then(|| self.view.clone())
    }
    pub fn view(&self) -> &View {
        &self.view
    }
    pub fn action(&mut self, from: u64, action: Action) -> Option<u64> {
        if !self.accounts.contains_key(&from) {
            return None;
        }
        self.dirty = true;
        match action {
            Action::Ready { ready } if !self.view.started => {
                self.view
                    .members
                    .iter_mut()
                    .find(|m| m.session == from)?
                    .ready = ready;
            }
            _ if self.view.leader != Some(from) => {}
            Action::Start
                if !self.view.started
                    && self.view.members.iter().all(|m| m.ready && m.connected) =>
            {
                self.view.started = true;
            }
            Action::Transfer { session }
                if self
                    .view
                    .members
                    .iter()
                    .any(|m| m.session == session && m.connected) =>
            {
                self.view.leader = Some(session)
            }
            Action::Kick { session } if session != from => {
                let account = self.accounts.get(&session)?;
                if *account != self.owner {
                    self.blocked.insert(account.clone());
                    self.remove(session);
                    return Some(session);
                }
            }
            _ => {}
        }
        None
    }
}

// The invitation and optional password grant access to this host only.
// Account ownership is independently verified by the existing provider.
use super::{
    accounts::{Identity, PublicKeyAuth},
    providers::{AuthProvider, ClientCredentials, Pending, Proof},
};
use ring::hmac;
#[derive(Clone)]
pub(crate) struct Gate(hmac::Key);
impl Gate {
    pub fn new(secret: [u8; 32], password: &str) -> Self {
        let seed = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        Self(hmac::Key::new(
            hmac::HMAC_SHA256,
            hmac::sign(&seed, password.as_bytes()).as_ref(),
        ))
    }
}
pub(crate) struct Guest(pub Identity, pub Gate);
impl ClientCredentials for Guest {
    fn character(&self) -> &str {
        self.0.character()
    }
    fn prove(&self, binding: [u8; 32]) -> Pending<'_, Proof> {
        Box::pin(async move {
            let mut proof = self.0.prove(binding).await?;
            proof
                .credential
                .extend_from_slice(hmac::sign(&self.1.0, &binding).as_ref());
            Ok(proof)
        })
    }
}
impl AuthProvider for Gate {
    fn authenticate<'a>(&'a self, proof: &'a Proof, binding: [u8; 32]) -> Pending<'a, AccountId> {
        Box::pin(async move {
            anyhow::ensure!(proof.credential.len() == 96, "Invalid room credential");
            hmac::verify(&self.0, &binding, &proof.credential[64..])
                .map_err(|_| anyhow::anyhow!("Room access denied"))?;
            let mut signed = proof.clone();
            signed.credential.truncate(64);
            PublicKeyAuth.authenticate(&signed, binding).await
        })
    }
}
