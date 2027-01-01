// SPDX-License-Identifier: MIT
//! Immutable display parameters shared by Zw and RTL calls in one driver domain.
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, vec::Vec};

pub(super) const PARAMETERS: u64 = 0x5e77_1010;
type Values = Vec<(String, String)>;

pub(super) struct Parameters(Spinlock<Option<(u64, Values)>>);

impl Parameters {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new(None))
    }

    /// Called once, before entering the image for the first time.
    pub(super) fn bind(&self, object: u64, values: &[(String, String)]) {
        let copy = values.to_vec();
        *self.0.lock() = Some((object, copy));
    }

    pub(super) fn owns(&self, object: u64) -> bool {
        self.0.lock().as_ref().is_some_and(|(own, _)| *own == object)
    }

    pub(super) fn read<T>(&self, f: impl FnOnce(&Values) -> Option<T>) -> Option<T> {
        self.0.lock().as_ref().and_then(|(_, values)| f(values))
    }

    /// Never carry the lock into driver callbacks or reads of the query table.
    pub(super) fn rtl(&self, relative: u32, path: u64) -> Result<Option<Values>, u32> {
        const HANDLE: u32 = 0x4000_0000;
        if relative & HANDLE == 0 || path != PARAMETERS {
            return Ok(None);
        }
        self.read(|v| Some(v.clone())).map(Some).ok_or(0xc000_0008)
    }
}
