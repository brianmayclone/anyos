//! Limits of a thread below the rights of its user, for sandboxes.
//!
//! A process has a restriction that only ever gets tighter. New threads and
//! child processes inherit it. It also binds uid 0, which otherwise passes
//! every file check. A thread can run with other limits for a while, see
//! `Limits`.

use crate::fs::permissions::{PERM_CREATE, PERM_DELETE, PERM_MODIFY};

/// Identities of a user that access rules can name
pub const USER: u32 = 1;
pub const GROUP: u32 = 2;
pub const ADMINISTRATORS: u32 = 4;
pub const AUTHENTICATED: u32 = 8;
pub const EVERYONE: u32 = 16;
/// This logon session
pub const LOGON: u32 = 32;
/// Those who use a desktop
pub const INTERACTIVE: u32 = 64;
pub const ALL: u32 = 127;

/// Integrity levels as in Windows. Objects without a label are `MEDIUM`.
pub const UNTRUSTED: u32 = 0;
pub const LOW: u32 = 0x1000;
pub const MEDIUM: u32 = 0x2000;
pub const HIGH: u32 = 0x3000;
/// The level of the user is not lowered
pub const FULL: u32 = 0x4000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Restriction {
    /// Identities that can no longer grant anything
    denied: u32,
    /// Every access has to be granted to one of these as well
    only: Option<u32>,
    level: u32,
}

/// A user as file permissions see it
#[derive(Clone, Copy)]
pub struct Caller {
    pub uid: u16,
    /// Member of the group of the file
    pub member: bool,
}

impl Restriction {
    pub const NONE: Self = Self { denied: 0, only: None, level: FULL };
    /// No identity is left that could grant anything.
    pub const NOTHING: Self = Self { denied: ALL, only: None, level: UNTRUSTED };

    pub fn new(denied: u32, only: Option<u32>, level: u32) -> Self {
        Self { denied: denied & ALL, only: only.map(|set| set & ALL), level: level.min(FULL) }
    }

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    pub fn denies(self, identity: u32) -> bool {
        self.denied & identity != 0
    }

    fn without(self, identity: u32) -> Self {
        Self { denied: self.denied & !identity, ..self }
    }

    /// Both restrictions at once
    pub fn with(self, other: Self) -> Self {
        Self {
            denied: self.denied | other.denied,
            only: match (self.only, other.only) {
                (Some(a), Some(b)) => Some(a & b),
                (a, b) => a.or(b),
            },
            level: self.level.min(other.level),
        }
    }

    /// May this caller use a file of `owner` in all `needed` ways?
    pub fn permits_file(self, caller: Caller, owner: u16, mode: u16, needed: u16) -> bool {
        // Files carry no label of their own, so they are all medium.
        if self.level < MEDIUM && needed & (PERM_MODIFY | PERM_DELETE | PERM_CREATE) != 0 {
            return false;
        }
        self.each(|set| rights(set, caller, owner, mode) & needed == needed)
    }

    /// Asks for a grant to the remaining identities and, if there are any
    /// restricting ones, for a second grant to those.
    pub fn each(self, granted: impl Fn(u32) -> bool) -> bool {
        granted(ALL & !self.denied) && self.only.is_none_or(granted)
    }

    pub fn level(self, uid: u16) -> u32 {
        self.level.min(if crate::task::users::windows_setup::installer(uid) { HIGH } else { MEDIUM })
    }

    /// Nothing that everybody may use is left either. Such a process works
    /// with the handles it was given.
    pub fn is_locked(self) -> bool {
        !self.each(|set| set & EVERYONE != 0)
    }

    /// Identities denied, restricting ones and a mark that they exist in
    /// one byte each, the level in the upper half.
    pub fn from_bits(bits: u64) -> Self {
        let only = (bits >> 16 & 1 != 0).then_some((bits >> 8) as u32 & 0xFF);
        Self::new(bits as u32 & 0xFF, only, (bits >> 32) as u32)
    }

    pub fn bits(self) -> u64 {
        u64::from(self.denied | self.only.map_or(0, |set| set << 8 | 1 << 16)) | u64::from(self.level) << 32
    }
}

/// What a job takes from its processes. The lower byte has the values of
/// JOB_OBJECT_UILIMIT. Display mode, system parameters, desktops and the end
/// of the session need no check: a Windows program cannot change them for
/// others anyway.
pub const JOB_HANDLES: u32 = 1;
pub const JOB_READ_CLIPBOARD: u32 = 2;
pub const JOB_WRITE_CLIPBOARD: u32 = 4;
pub const JOB_GLOBAL_ATOMS: u32 = 0x20;
/// PROCESS_CREATION_CHILD_PROCESS_RESTRICTED: the process itself starts no
/// other. Kept with the job limits, though it needs no job.
pub const JOB_CHILDLESS: u32 = 0x200;
pub const JOB_ALL: u32 = 0x2FF;

/// Limits of a thread
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Of its process. New threads and child processes start with these.
    pub process: Restriction,
    /// Now in force. Whoever starts a process may give its first thread more
    /// than the process, but not more than the starter has itself.
    pub current: Restriction,
    /// Impersonation level of the token it runs with, 0 without one
    pub acting: u8,
    /// `JOB_` bits of its process, passed on to child processes
    pub job: u32,
    /// Innermost job of its process, see `jobs`
    pub member: u32,
    /// User and group of its process while it runs as another user
    pub home: Option<(u16, u16)>,
    /// The call that this other user comes from, 0 if none
    pub loan: u64,
    /// The caller itself is not limited in this way, see `shown`
    pub lent: bool,
    /// Listeners of this process take only connections of the same user on
    /// this computer. No sandbox, so it is not part of `Restriction`. It is
    /// never taken back.
    pub local_only: bool,
    /// Only the calls in `draw_only`, never taken back either.
    pub draw_only: bool,
    /// A program of anyOS that a foreign one started with `aos`. It has the
    /// rights of an ordinary user and cannot become another one.
    pub command: bool,
    /// The sign-in, with the user in the lower half, that asked for this approved
    /// installation, 0 for all other programs. It
    /// can read the files of this account and otherwise has the rights there
    /// that everybody has, see `permissions::reads_for_asker`. What it starts
    /// has the same, services have not.
    pub asker: u32,
}

/// A number for one call that a server may act for
pub fn new_loan() -> u64 {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

impl Limits {
    pub const NONE: Self = Self { process: Restriction::NONE, current: Restriction::NONE, acting: 0, job: 0, member: 0, home: None, loan: 0, lent: false, local_only: false, draw_only: false, command: false, asker: 0 };

    /// Other limits for this thread. What was given up for good stays so.
    pub fn replace(&mut self, limits: Self) {
        *self = Self { local_only: self.local_only || limits.local_only, draw_only: self.draw_only || limits.draw_only, command: self.command || limits.command, ..limits };
    }

    /// What the process of a new thread gave up while the thread was made.
    pub fn give_up_with(&mut self, process: &Self) {
        self.local_only |= process.local_only;
        self.draw_only |= process.draw_only;
    }

    pub fn inherited(self) -> Self {
        Self { process: self.process, current: self.process, acting: 0, job: self.job, member: self.member, home: None, loan: 0, lent: false, local_only: self.local_only, draw_only: self.draw_only, command: self.command, asker: self.asker }
    }

    /// What a token of this thread says. A service that acts for an ordinary user
    /// has the rights of an administrator taken away, which that user does not
    /// have anyway. Programs take a token with a limit for one of a sandbox.
    pub fn shown(&self) -> Restriction {
        if self.lent { self.current.without(ADMINISTRATORS) } else { self.current }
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
