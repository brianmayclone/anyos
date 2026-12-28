//! Which processes are one program: those that descend from the same start and
//! still belong to the same user. The kernel gives every start a number, so no
//! name, path or signature can claim to be another program.
//!
//! A program that runs the file of another one itself, instead of having it
//! opened, keeps its number: the other one then is a helper, with the same
//! restrictions, and gets nothing that the first one does not have.
use core::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    id: u64,
    uid: u16,
}

impl Launch {
    pub const NONE: Self = Self { id: 0, uid: 0 };

    pub const fn new(id: u64, uid: u16) -> Self {
        Self { id, uid }
    }

    /// Two programs without a number are not the same one.
    pub fn is_same(self, other: Self) -> bool {
        self.id != 0 && self == other
    }
}

/// 64 bits do not run over.
pub(super) fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}
