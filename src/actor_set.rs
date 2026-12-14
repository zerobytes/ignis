//! Bounded actor membership.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct ActorSet(#[serde(with = "words")] [u64; WORDS]);
const WORDS: usize = crate::targeting::MAX_ACTORS / 64;
const _: () = assert!(crate::targeting::MAX_ACTORS == WORDS * 64);
impl Default for ActorSet {
    fn default() -> Self {
        Self::EMPTY
    }
}
impl ActorSet {
    pub const EMPTY: Self = Self([0; WORDS]);
    pub fn contains(self, actor: usize) -> bool {
        actor < crate::targeting::MAX_ACTORS && self.0[actor / 64] & (1u64 << (actor % 64)) != 0
    }
    pub fn insert(&mut self, actor: usize) {
        assert!(
            actor < crate::targeting::MAX_ACTORS,
            "validated actor set capacity"
        );
        self.0[actor / 64] |= 1u64 << (actor % 64);
    }
    pub fn remove(&mut self, actor: usize) {
        if actor < crate::targeting::MAX_ACTORS {
            self.0[actor / 64] &= !(1u64 << (actor % 64));
        }
    }
    pub fn is_empty(self) -> bool {
        self.0.iter().all(|word| *word == 0)
    }
}
impl std::ops::BitOr for ActorSet {
    type Output = Self;
    fn bitor(mut self, rhs: Self) -> Self {
        for (a, b) in self.0.iter_mut().zip(rhs.0) {
            *a |= b;
        }
        self
    }
}

impl From<u16> for ActorSet {
    fn from(value: u16) -> Self {
        let mut result = Self::EMPTY;
        result.0[0] = u64::from(value);
        result
    }
}

/// The words as a sequence; a shorter one (older, smaller storage) is padded.
mod words {
    use super::WORDS;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(w: &[u64; WORDS], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(w.iter())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u64; WORDS], D::Error> {
        let v = Vec::<u64>::deserialize(d)?;
        if v.len() > WORDS {
            return Err(serde::de::Error::custom("actor set larger than actor storage"));
        }
        let mut out = [0; WORDS];
        out[..v.len()].copy_from_slice(&v);
        Ok(out)
    }
}
