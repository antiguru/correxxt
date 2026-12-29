//! A table of per-method rows indexed by [`MethodId`].

use correxxt_cast::CastFrom;
use correxxt_classes::MethodId;
use rustc_hash::FxHashMap;

/// Rows keyed by [`MethodId`]: a vector indexed by the id for the identities
/// filed before [`MethodRows::seal`], and a map for those filed after, so an
/// identity minted at run time leaves nothing behind once its row is removed.
#[derive(Clone)]
pub(crate) struct MethodRows<T> {
    dense: Vec<Option<T>>,
    sealed: bool,
    minted: FxHashMap<MethodId, T>,
    /// Bumped by every write a row can change through: see
    /// [`MethodRows::version`].
    version: u64,
}

impl<T: Copy> MethodRows<T> {
    pub(crate) fn new() -> Self {
        MethodRows {
            dense: Vec::new(),
            sealed: false,
            minted: FxHashMap::default(),
            version: 0,
        }
    }

    /// A count that changes whenever a row may have: every insert, removal,
    /// retain and mutable borrow takes a new one.
    #[inline]
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Stops the vector growing: every later row past its end goes in the map.
    pub(crate) fn seal(&mut self) {
        self.sealed = true;
    }

    #[inline]
    pub(crate) fn get(&self, method: MethodId) -> Option<&T> {
        match self.dense.get(usize::cast_from(method.0)) {
            Some(row) => row.as_ref(),
            None if self.minted.is_empty() => None,
            None => self.minted.get(&method),
        }
    }

    pub(crate) fn get_mut(&mut self, method: MethodId) -> Option<&mut T> {
        self.debug_assert_not_minted_below(method);
        self.version += 1;
        match self.dense.get_mut(usize::cast_from(method.0)) {
            Some(row) => row.as_mut(),
            None => self.minted.get_mut(&method),
        }
    }

    /// The table's invariant: no map row has an id the vector covers, which
    /// is what lets a lookup the vector answers skip the map.
    fn debug_assert_not_minted_below(&self, method: MethodId) {
        debug_assert!(
            usize::cast_from(method.0) >= self.dense.len() || !self.minted.contains_key(&method),
            "minted row {method:?} sits below the vector's end"
        );
    }

    pub(crate) fn insert(&mut self, method: MethodId, row: T) {
        self.version += 1;
        let index = usize::cast_from(method.0);
        if index < self.dense.len() {
            self.dense[index] = Some(row);
        } else if self.sealed {
            self.minted.insert(method, row);
        } else {
            self.dense.resize(index + 1, None);
            self.dense[index] = Some(row);
        }
    }

    /// Registers a row only when its identity has no row yet.
    pub(crate) fn insert_if_absent(&mut self, method: MethodId, row: T) {
        if self.get(method).is_none() {
            self.insert(method, row);
        }
    }

    pub(crate) fn remove(&mut self, method: MethodId) {
        self.debug_assert_not_minted_below(method);
        self.version += 1;
        match self.dense.get_mut(usize::cast_from(method.0)) {
            Some(row) => *row = None,
            None => {
                self.minted.remove(&method);
            }
        }
    }

    /// Drops every row `keep` answers false for.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.retain_entries(|_, row| keep(row));
    }

    /// Drops every identity and row `keep` answers false for.
    pub(crate) fn retain_entries(&mut self, mut keep: impl FnMut(MethodId, &T) -> bool) {
        self.version += 1;
        for (index, row) in self.dense.iter_mut().enumerate() {
            if row.as_ref().is_some_and(|row| {
                !keep(
                    MethodId(u32::try_from(index).expect("a row a MethodId placed")),
                    row,
                )
            }) {
                *row = None;
            }
        }
        self.minted.retain(|method, row| keep(*method, row));
    }

    /// Visits every registered identity and its row, skipping vacant slots.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (MethodId, &T)> {
        self.dense
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                row.as_ref().map(|row| {
                    (
                        MethodId(u32::try_from(index).expect("a row a MethodId placed")),
                        row,
                    )
                })
            })
            .chain(self.minted.iter().map(|(method, row)| (*method, row)))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.minted.is_empty() && self.dense.iter().all(Option::is_none)
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> impl Iterator<Item = &T> {
        self.dense.iter().flatten().chain(self.minted.values())
    }

    /// The vector's length and the map's, for the tests that pin that neither
    /// grows with the identities a program mints and drops.
    #[cfg(test)]
    pub(crate) fn extent(&self) -> (usize, usize) {
        (self.dense.len(), self.minted.len())
    }
}

#[cfg(test)]
mod tests;
