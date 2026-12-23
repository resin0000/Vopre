//! A signal for the models of `vopre-core`, which are neither `Clone` nor `PartialEq`.

use nsh_core::prelude::*;

pub(super) struct Watched<T: 'static> {
    value: Stored<T>,
    changes: Signal<u64>,
}

impl<T> Clone for Watched<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Watched<T> {}

impl<T> Watched<T> {
    pub fn new(value: T) -> Self {
        Self {
            value: stored(value),
            changes: signal(0),
        }
    }

    /// `f` of the value; a binding or an effect follows it.
    pub fn with<R>(self, f: impl FnOnce(&T) -> R) -> R {
        self.changes.with(|_| ());
        self.value.with(|value| f(value))
    }

    /// Changes the value and tells whoever read it.
    pub fn change<R>(self, f: impl FnOnce(&mut T) -> R) -> R {
        let result = self.value.with(f);
        self.changes.update(|n| *n += 1);
        result
    }
}
