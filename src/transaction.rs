//! Bounded write sets. Storage depends on an operation's footprint, never world size.

pub(crate) struct Writes<K, V, const N: usize> {
    entries: [Option<(K, V)>; N],
    len: usize,
}

impl<K: Copy + Eq, V: Copy, const N: usize> Default for Writes<K, V, N> {
    fn default() -> Self {
        Self {
            entries: [None; N],
            len: 0,
        }
    }
}

impl<K: Copy + Eq, V: Copy, const N: usize> Writes<K, V, N> {
    /// Read lazily, once per key. Subsequent operators observe earlier planned writes.
    pub(crate) fn get_or_insert(&mut self, key: K, read: impl FnOnce() -> V) -> &mut V {
        let index = self.entries[..self.len]
            .iter()
            .position(|entry| entry.as_ref().is_some_and(|(k, _)| *k == key))
            .unwrap_or_else(|| {
                assert!(
                    self.len < N,
                    "operation exceeded its validated write footprint"
                );
                let index = self.len;
                self.entries[index] = Some((key, read()));
                self.len += 1;
                index
            });
        &mut self.entries[index].as_mut().unwrap().1
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &(K, V)> {
        self.entries[..self.len].iter().flatten()
    }
}
