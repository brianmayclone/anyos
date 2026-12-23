//! Limits of a thread below the rights of its user, for sandboxes.
//!
//! A restriction only ever gets tighter. New threads and child processes
//! inherit it. It also binds uid 0, which otherwise passes every file check.

use crate::fs::permissions::{PERM_CREATE, PERM_DELETE, PERM_MODIFY};

/// Identities of a user that access rules can name
pub const USER: u32 = 1;
pub const GROUP: u32 = 2;
pub const ADMINISTRATORS: u32 = 4;
pub const AUTHENTICATED: u32 = 8;
pub const EVERYONE: u32 = 16;
pub const ALL: u32 = 31;

/// How far below its user a thread may write
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub enum Level {
    #[default]
    Full,
    Low,
    Untrusted,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Restriction {
    /// Identities that can no longer grant anything
    denied: u32,
    /// Every access has to be granted to one of these as well
    only: Option<u32>,
    level: Level,
}

/// A user as file permissions see it
#[derive(Clone, Copy)]
pub struct Caller {
    pub uid: u16,
    /// Member of the group of the file
    pub member: bool,
}

impl Restriction {
    pub const NONE: Self = Self { denied: 0, only: None, level: Level::Full };

    pub fn new(denied: u32, only: Option<u32>, level: Level) -> Self {
        Self { denied: denied & ALL, only: only.map(|set| set & ALL), level }
    }

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    /// Both restrictions at once
    pub fn with(self, other: Self) -> Self {
        Self {
            denied: self.denied | other.denied,
            only: match (self.only, other.only) {
                (Some(a), Some(b)) => Some(a & b),
                (a, b) => a.or(b),
            },
            level: self.level.max(other.level),
        }
    }

    /// May this caller use a file of `owner` in all `needed` ways?
    pub fn permits_file(self, caller: Caller, owner: u16, mode: u16, needed: u16) -> bool {
        // Files carry no label of their own, so they all belong to a full level.
        if self.level != Level::Full && needed & (PERM_MODIFY | PERM_DELETE | PERM_CREATE) != 0 {
            return false;
        }
        let granted = |set| rights(set, caller, owner, mode) & needed == needed;
        granted(ALL & !self.denied) && self.only.is_none_or(granted)
    }
}

/// Rights that the identities in `set` have. A class of the mode that would
/// apply to the full user still limits the classes behind it.
fn rights(set: u32, caller: Caller, owner: u16, mode: u16) -> u16 {
    if caller.uid == 0 && set & ADMINISTRATORS != 0 {
        return 0xF;
    }
    let mut limit = 0xF;
    for (applies, identity, shift) in [
        (caller.uid == owner, USER, 8),
        (caller.member, GROUP, 4),
        (true, EVERYONE, 0),
    ] {
        if applies {
            limit &= mode >> shift & 0xF;
            if set & identity != 0 {
                return limit;
            }
        }
    }
    0
}
