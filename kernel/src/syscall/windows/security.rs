//! Security attributes for WXE synchronization objects, services and RPC ports. Keep the per-uid object
//! namespace. A DACL can further restrict opens, never expand that namespace.

use super::{read_user_u16, read_user_u32, read_user_u64};
use crate::syscall::handlers::helpers::copy_user_bytes;
use crate::task::restriction::{Restriction, ADMINISTRATORS, AUTHENTICATED, EVERYONE, GROUP, INTERACTIVE, LOGON, MEDIUM, USER};
use crate::task::users::windows_setup::installer;
use alloc::vec::Vec;

const INVALID_ACL: u32 = 1336;
const INVALID_DESCRIPTOR: u32 = 1338;
const NOT_SUPPORTED: u32 = 50;
const READ_CONTROL: u32 = 0x20000;
const WRITE_DAC: u32 = 0x40000;
pub(super) const SYNCHRONIZE: u32 = 0x100000;
/// Asks for every right the object's access list grants the caller.
pub(super) const MAXIMUM_ALLOWED: u32 = 0x200_0000;
pub(super) const EVENT_MODIFY_STATE: u32 = 2;
pub(super) const SEMAPHORE_MODIFY_STATE: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Mutex,
    Event,
    Semaphore,
    Port,
    Service,
    Thread,
    Section,
    Pipe,
}

impl Kind {
    pub(super) fn all(self) -> u32 {
        match self {
            Self::Mutex => 0x1f0001,
            Self::Event | Self::Semaphore => 0x1f0003,
            Self::Port => 0x1f0001,
            Self::Service => 0xf01ff,
            Self::Thread => 0x1fffff,
            Self::Section => 0xf001f,
            Self::Pipe => 0x1f01ff,
        }
    }

    /// Whether an object of this kind reports its access list.
    fn described(self) -> bool {
        matches!(self, Self::Pipe | Self::Section | Self::Event | Self::Mutex | Self::Semaphore)
    }

    pub(super) fn access(self, requested: u32) -> Option<u32> {
        let mask = self.map(requested);
        (mask & !self.all() == 0).then_some(mask)
    }

    /// The rights of a copied handle. DuplicateHandle leaves out bits that the
    /// object type does not know, where opening an object refuses them.
    pub(super) fn copied(self, requested: u32) -> u32 {
        self.map(requested) & self.all()
    }

    // Map generic bits before comparing requests, ACEs and per-handle rights.
    fn map(self, bits: u32) -> u32 {
        let mut mask = bits & 0x0fff_ffff;
        if bits & 0x1000_0000 != 0 {
            mask |= self.all();
        }
        if self == Self::Pipe {
            if bits & 0x8000_0000 != 0 { mask |= 0x12_0089; } // FILE_GENERIC_READ
            if bits & 0x4000_0000 != 0 { mask |= 0x12_0116; } // FILE_GENERIC_WRITE
            if bits & 0x2000_0000 != 0 { mask |= 0x12_00a0; } // FILE_GENERIC_EXECUTE
            return mask;
        }
        if self == Self::Section {
            if bits & 0x8000_0000 != 0 {
                mask |= READ_CONTROL | 5; // SECTION_QUERY | SECTION_MAP_READ
            }
            if bits & 0x4000_0000 != 0 {
                mask |= READ_CONTROL | 2; // SECTION_MAP_WRITE
            }
            if bits & 0x2000_0000 != 0 {
                mask |= READ_CONTROL | 8; // SECTION_MAP_EXECUTE
            }
            return mask;
        }
        if self == Self::Thread {
            if bits & 0x8000_0000 != 0 {
                mask |= READ_CONTROL | 0x48; // GET_CONTEXT | QUERY_INFORMATION
            }
            if bits & 0x4000_0000 != 0 {
                mask |= READ_CONTROL | 0xb7;
            }
            if bits & 0x2000_0000 != 0 {
                mask |= READ_CONTROL | SYNCHRONIZE;
            }
            // Full query/set implies the respective limited right.
            mask |= (mask & 0x60) << 5;
            return mask;
        }
        if bits & 0x2000_0000 != 0 {
            mask |= if self == Self::Service {
                READ_CONTROL | 0x170
            } else {
                READ_CONTROL | SYNCHRONIZE
            };
            if self == Self::Port {
                mask |= 1; // PORT_CONNECT
            }
        }
        if bits & 0x4000_0000 != 0 {
            mask |= READ_CONTROL;
            if self == Self::Semaphore {
                mask |= SEMAPHORE_MODIFY_STATE;
            } else if matches!(self, Self::Event | Self::Service) {
                mask |= EVENT_MODIFY_STATE;
            }
        }
        if bits & 0x8000_0000 != 0 {
            mask |= READ_CONTROL | if self == Self::Service { 0x8d } else { 1 };
        }
        mask
    }
}

/// Read SECURITY_ATTRIBUTES separately from its descriptor.
/// An existing named object keeps its original descriptor.
pub(super) fn attributes(attrs: u64) -> Result<(u64, bool), u32> {
    if attrs == 0 {
        return Ok((0, false));
    }
    let narrow = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    let slot = if narrow { 4 } else { 8 };
    // Windows does not check nLength, and .NET leaves it at zero when it maps
    // a file. The structure still has to be readable.
    read_user_u32(attrs).ok_or(87u32)?;
    let ptr = attrs.checked_add(slot).ok_or(87u32)?;
    let inherit = ptr.checked_add(slot).and_then(read_user_u32).ok_or(87u32)?;
    let descriptor = if narrow {
        read_user_u32(ptr).map(u64::from)
    } else {
        read_user_u64(ptr)
    }.ok_or(87u32)?;
    Ok((descriptor, inherit != 0))
}

/// Only the compositor can establish a logged-in desktop generation. A UID
/// alone (including UID zero) is not sufficient, nor can a PE claim a SID.
/// Keep unknown, guest and anonymous accounts out of Authenticated Users.
pub(super) fn authenticated(uid: u16) -> bool {
    let active = crate::syscall::handlers::sys_desktop_session(0);
    if active == 0 || active as u16 != uid {
        return false;
    }
    let Some(pd) = super::current_process_pd() else { return false };
    if !super::WXE_PROCESSES.lock().iter().any(|p| p.pd == pd && p.ui.session == active) {
        return false;
    }
    let Some(account) = crate::task::users::lookup_uid(uid) else { return false };
    let name = account.username_str();
    !name.is_empty() && !["guest", "anonymous", "nobody"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Which names of objects and pipes the current thread can find. Every account
/// has names of its own. Root and approved installations manage the machine
/// together, so they share the names that are global in Windows: an installer
/// and its service find each other. Sandboxes of both and threads that act for
/// a user do not take part. The access list of an object still decides. Shared
/// memory without a list stays apart: with it one could change the data of a
/// program that does not expect it.
#[derive(Clone, Copy)]
pub(super) struct Names {
    pub(super) uid: u16,
    pub(super) manages: bool,
}

impl Names {
    pub(super) fn current() -> Self {
        let uid = crate::task::scheduler::current_thread_uid();
        Self { uid, manages: crate::task::users::windows_setup::manages() }
    }

    /// Whether others that manage the machine find what this thread creates.
    pub(super) fn shares(self, name: &str) -> bool {
        self.manages && name.starts_with("Global\\")
    }

    /// The same for a pipe. All their names are global.
    pub(super) fn shares_pipes(self) -> bool {
        self.manages
    }

    /// Whether the thread finds something that `owner` created.
    pub(super) fn finds(self, owner: u16, shared: bool) -> bool {
        owner == self.uid || shared && self.manages
    }

    /// Position of the one to use. A shared one comes first, so that all who
    /// manage the machine get the same.
    pub(super) fn choose(self, found: impl Iterator<Item = (u16, bool)>) -> Option<usize> {
        let mut own = None;
        for (i, (owner, shared)) in found.enumerate() {
            if self.finds(owner, shared) {
                if shared && self.manages {
                    return Some(i);
                }
                own = own.or(Some(i));
            }
        }
        own
    }
}

enum Trustee {
    Authenticated,
    Interactive,
    Everyone,
    OwnerRights,
    Administrators,
    User(u32),
    Group(u32),
    Logon(u32),
    /// Any account of a person. Only the lists of services know this group.
    Person,
    Other,
}

impl Trustee {
    // Match the identities exposed by win32/token.c. In particular there
    // is no implicit SYSTEM, service, domain or impersonation identity.
    fn sid(bytes: &[u8]) -> Result<Self, u32> {
        if bytes.len() < 8
            || bytes[0] != 1
            || bytes[1] > 15
            || bytes.len() != 8 + 4 * bytes[1] as usize
        {
            return Err(INVALID_ACL);
        }
        let rid = |r: &[u8]| u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        Ok(match &bytes[2..] {
            [0, 0, 0, 0, 0, 1, 0, 0, 0, 0] => Self::Everyone,
            [0, 0, 0, 0, 0, 5, 11, 0, 0, 0] => Self::Authenticated,
            [0, 0, 0, 0, 0, 5, 4, 0, 0, 0] => Self::Interactive,
            [0, 0, 0, 0, 0, 3, 4, 0, 0, 0] => Self::OwnerRights,
            [0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0] => Self::Administrators,
            [0, 0, 0, 0, 0, 22, 1, 0, 0, 0, r @ ..] if r.len() == 4 => Self::User(rid(r)),
            [0, 0, 0, 0, 0, 22, 2, 0, 0, 0, r @ ..] if r.len() == 4 => Self::Group(rid(r)),
            // S-1-5-5-0-session, see TokenLogonSid in win32/token.c
            [0, 0, 0, 0, 0, 5, 5, 0, 0, 0, 0, 0, 0, 0, r @ ..] if r.len() == 4 => Self::Logon(rid(r)),
            _ => Self::Other,
        })
    }

    /// Lists of services name people by these groups: authenticated, interactive
    /// and all users. Whether somebody is signed in at this computer is checked
    /// when the service starts.
    fn of_service(bytes: &[u8]) -> Result<Self, u32> {
        Ok(match (Self::sid(bytes)?, &bytes[2..]) {
            (Self::Authenticated, _)
            | (_, [0, 0, 0, 0, 0, 5, 4, 0, 0, 0] | [0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 33, 2, 0, 0]) => Self::Person,
            (other, _) => other,
        })
    }

    /// The identity that has to be in force for this trustee, if the caller has it
    fn identity(&self, uid: u16, gid: u16, owner: Option<u32>, logged_in: bool) -> Option<u32> {
        let (applies, identity) = match self {
            Self::Everyone => (true, EVERYONE),
            // As on Windows, those who manage the machine always belong to it,
            // whoever uses the desktop.
            Self::Authenticated => (logged_in || installer(uid), AUTHENTICATED),
            // Services run in session 0, away from the desktops.
            Self::Interactive => (logged_in && crate::syscall::handlers::sys_desktop_session(0) != 0, INTERACTIVE),
            Self::OwnerRights => (owner.is_some(), owner.unwrap_or(0)),
            Self::Administrators => (installer(uid), ADMINISTRATORS),
            Self::User(id) => (*id == u32::from(uid), USER),
            Self::Group(id) => (*id == u32::from(gid), GROUP),
            Self::Logon(id) => (logged_in && *id == crate::syscall::handlers::sys_desktop_session(0), LOGON),
            Self::Person => (uid >= 1000 || installer(uid), AUTHENTICATED),
            Self::Other => (false, 0),
        };
        applies.then_some(identity)
    }
}

struct Rule {
    trustee: Trustee,
    mask: u32,
    deny: bool,
}

pub(super) struct Policy {
    // None is absent/null. Some(empty) contains no grant.
    rules: Option<Vec<Rule>>,
    owner_rights: bool,
    label: MandatoryLabel,
    // Pipes report their descriptor: the list as given, if there was one.
    acl: Option<Vec<u8>>,
    // The owner is the Administrators group and not the creating user.
    admin_owner: bool,
}

// A local RPC connection both submits requests and reads replies. All
// three "no ... up" bits therefore restrict the single PORT_CONNECT right.
// Only a single effective mandatory label is supported. Never silently
// discard audit ACEs or interpret their SIDs as integrity levels.
#[derive(Clone, Copy)]
pub(super) struct MandatoryLabel {
    level: u32,
    restricted: u32,
}

impl MandatoryLabel {
    /// An object without a label is medium and cannot be changed from below.
    pub(super) fn absent(kind: Kind) -> Self {
        // DELETE, WRITE_DAC and WRITE_OWNER, then what changes this kind
        let restricted = 0x000d_0000 | match kind {
            Kind::Mutex => 1,
            Kind::Event => EVENT_MODIFY_STATE,
            Kind::Semaphore => SEMAPHORE_MODIFY_STATE,
            Kind::Section => 0x12,
            Kind::Pipe => 0x116,
            Kind::Thread => 0xb7,
            Kind::Service => 0x1f2,
            Kind::Port => 0,
        };
        Self { level: MEDIUM, restricted }
    }

    /// Of a new object whose descriptor names no label. What a process below
    /// medium creates has its own level, so that it can use the object again.
    fn created(kind: Kind) -> Self {
        let (uid, _, limits) = crate::task::scheduler::current_thread_credentials();
        Self::absent(kind).lowered(limits.level(uid))
    }

    fn lowered(self, level: u32) -> Self {
        Self { level: self.level.min(level), ..self }
    }
}

fn label(sd: u64, offset: u32, kind: Kind) -> Result<MandatoryLabel, u32> {
    if offset < 20 || offset % 4 != 0 {
        return Err(INVALID_DESCRIPTOR);
    }
    let acl = sd.checked_add(offset as u64).ok_or(INVALID_DESCRIPTOR)?;
    let bytes = copy_user_bytes(acl, 28, 28).ok_or(INVALID_ACL)?;
    if !matches!(bytes[0], 2 | 4)
        || bytes[1..8] != [0, 28, 0, 1, 0, 0, 0]
        || bytes[8] != 17 // SYSTEM_MANDATORY_LABEL_ACE_TYPE
        || bytes[9] & !7 != 0
        || bytes[10..12] != [20, 0]
    {
        return Err(NOT_SUPPORTED);
    }
    let mask = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    if mask & !7 != 0 || bytes[16..24] != [1, 1, 0, 0, 0, 0, 0, 16] {
        return Err(INVALID_ACL);
    }
    let level = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
    let mut restricted = 0;
    match kind {
        Kind::Port if mask != 0 => restricted = u32::MAX,
        Kind::Pipe => {
            if mask & 1 != 0 {
                // DELETE, WRITE_DAC, WRITE_OWNER and file-specific writes,
                // including FILE_CREATE_PIPE_INSTANCE.
                restricted |= 0x000d_0116;
            }
            if mask & 2 != 0 {
                restricted |= kind.map(0x8000_0000);
            }
            if mask & 4 != 0 {
                restricted |= 0x20; // FILE_EXECUTE
            }
        }
        Kind::Section | Kind::Event => {
            // Mandatory policy is checked before, and independently of,
            // the discretionary ACL, including the owner's implicit rights.
            if mask & 1 != 0 {
                // DELETE, WRITE_DAC, WRITE_OWNER, plus object-specific writes.
                restricted |= 0x000d_0000 | if kind == Kind::Section {
                    0x12 // MAP_WRITE and EXTEND_SIZE
                } else {
                    EVENT_MODIFY_STATE
                };
            }
            if mask & 2 != 0 {
                restricted |= kind.map(0x8000_0000); // Generic read
            }
            if mask & 4 != 0 {
                restricted |= if kind == Kind::Section { 8 } else { SYNCHRONIZE };
            }
        }
        _ => {}
    }
    Ok(MandatoryLabel { level, restricted })
}

/// Whether the Administrators group owns a new object. A caller can name
/// itself or, as an administrator, this group. WXE has no restore privilege.
fn admin_owner(owner: Trustee) -> Result<bool, u32> {
    let uid = crate::task::scheduler::current_thread_uid();
    match owner {
        Trustee::User(id) if id == u32::from(uid) => Ok(false),
        Trustee::Administrators if installer(uid) => Ok(true),
        _ => Err(1307), // ERROR_INVALID_OWNER
    }
}

/// The owner or group a self-relative descriptor names by its offset.
fn principal(sd: u64, offset: &[u8]) -> Result<Trustee, u32> {
    let offset = u32::from_le_bytes(offset.try_into().unwrap());
    if offset < 20 || offset % 4 != 0 {
        return Err(INVALID_DESCRIPTOR);
    }
    trustee(sd.checked_add(offset.into()).ok_or(INVALID_DESCRIPTOR)?)
}

fn trustee(at: u64) -> Result<Trustee, u32> {
    let head = copy_user_bytes(at, 8, 8).ok_or(INVALID_DESCRIPTOR)?;
    let len = 8 + 4 * usize::from(head[1].min(15));
    Trustee::sid(&copy_user_bytes(at, len, 68).ok_or(INVALID_DESCRIPTOR)?).map_err(|_| INVALID_DESCRIPTOR)
}

impl Policy {
    /// Of an object created without a descriptor
    pub(super) fn standard(label: MandatoryLabel) -> Self {
        Self { rules: None, owner_rights: false, label, acl: None, admin_owner: false }
    }

    /// Copy the self-relative ACL out of the caller before publishing the
    /// name. Never retain a user address or trust the size across copies.
    pub(super) fn capture(sd: u64, kind: Kind) -> Result<Self, u32> {
        if sd == 0 {
            return Ok(Self::standard(MandatoryLabel::created(kind)));
        }
        let header = copy_user_bytes(sd, 20, 20).ok_or(INVALID_DESCRIPTOR)?;
        let control = u16::from_le_bytes([header[2], header[3]]);
        if header[0] != 1 || header[1] != 0 {
            return Err(INVALID_DESCRIPTOR);
        }
        let own = matches!(kind, Kind::Pipe | Kind::Section | Kind::Event | Kind::Mutex | Kind::Semaphore);
        if control & 0x8000 == 0 && own {
            // Absolute SECURITY_DESCRIPTOR stores four native pointers
            // after the aligned header. Copy once before following the DACL.
            let narrow = crate::task::scheduler::current_thread_abi()
                == crate::task::abi::AbiPersonality::WindowsI386;
            let slot = if narrow { 4 } else { 8 };
            let bytes = copy_user_bytes(sd, slot * 5, 40).ok_or(INVALID_DESCRIPTOR)?;
            if bytes[..4] != header[..4] {
                return Err(INVALID_DESCRIPTOR);
            }
            let pointer = |field: usize| {
                let mut raw = [0; 8];
                raw[..slot].copy_from_slice(&bytes[field * slot..(field + 1) * slot]);
                u64::from_le_bytes(raw)
            };
            // Owner, group, system list, discretionary list
            if control & !0x150f != 0 || pointer(3) != 0 {
                return Err(NOT_SUPPORTED);
            }
            let admin_owner = pointer(1) != 0 && admin_owner(trustee(pointer(1))?)?;
            if pointer(2) != 0 {
                // The primary group grants nothing. Pipes report it.
                Self::check_group(kind, trustee(pointer(2))?)?;
            }
            let acl = pointer(4);
            if acl == 0 {
                return Ok(Self {
                    admin_owner,
                    acl: (control & 4 != 0).then(Vec::new),
                    ..Self::standard(MandatoryLabel::created(kind))
                });
            }
            if control & 4 == 0 || acl % 4 != 0 {
                return Err(INVALID_DESCRIPTOR);
            }
            return Ok(Self { admin_owner, ..Self::capture_acl(acl, kind, MandatoryLabel::created(kind))? });
        }
        if control & 0x8000 == 0 {
            return Err(INVALID_DESCRIPTOR);
        }
        let admin_owner = own && header[4..8] != [0; 4] && admin_owner(principal(sd, &header[4..8])?)?;
        if own && header[8..12] != [0; 4] {
            Self::check_group(kind, principal(sd, &header[8..12])?)?;
        }
        // SE_OWNER_DEFAULTED and SE_GROUP_DEFAULTED only describe the source.
        let system = if matches!(kind, Kind::Port | Kind::Section | Kind::Event | Kind::Pipe) { 0x2a10 } else { 0 };
        if (!own && header[4..12] != [0; 8])
            || control & !(0x8000 | 0x1000 | 0x400 | 0x100 | 0xc | system | if own { 3 } else { 0 }) != 0
        {
            return Err(NOT_SUPPORTED);
        }
        let sacl = u32::from_le_bytes(header[12..16].try_into().unwrap());
        let label = if sacl != 0 {
            if system == 0 || control & 0x10 == 0 {
                return Err(NOT_SUPPORTED);
            }
            label(sd, sacl, kind)?
        } else {
            MandatoryLabel::created(kind)
        };
        let offset = u32::from_le_bytes(header[16..20].try_into().unwrap());
        if offset == 0 {
            return Ok(Self {
                admin_owner,
                // A present null list grants everything, an absent one is
                // the default list.
                acl: (own && control & 4 != 0).then(Vec::new),
                ..Self::standard(label)
            });
        }
        if control & 4 == 0 || offset < 20 || offset % 4 != 0 {
            return Err(INVALID_DESCRIPTOR);
        }
        let acl = sd.checked_add(offset as u64).ok_or(INVALID_DESCRIPTOR)?;
        Ok(Self { admin_owner, ..Self::capture_acl(acl, kind, label)? })
    }

    /// Pipes report their descriptor. Its group is always the caller's own.
    fn check_group(kind: Kind, group: Trustee) -> Result<(), u32> {
        let gid = u32::from(crate::task::scheduler::current_thread_gid());
        let other = kind == Kind::Pipe && !matches!(group, Trustee::Group(id) if id == gid);
        if other { Err(NOT_SUPPORTED) } else { Ok(()) }
    }

    /// This policy with the access list of another one.
    pub(super) fn with_list(&self, other: Self) -> Self {
        Self { label: self.label, admin_owner: self.admin_owner, ..other }
    }

    /// A self-relative descriptor of an object with the requested parts: owner
    /// (1), group (2) and discretionary list (4).
    pub(super) fn describe(&self, kind: Kind, uid: u16, gid: u16, info: u32) -> Vec<u8> {
        let sid = |authority: u8, rids: &[u32]| {
            let mut out = alloc::vec![1, rids.len() as u8, 0, 0, 0, 0, 0, authority];
            rids.iter().for_each(|r| out.extend_from_slice(&r.to_le_bytes()));
            out
        };
        let user = sid(22, &[1, uid.into()]);
        let mut sd = alloc::vec![0u8; 20];
        let mut control = 0x8000u16;
        let mut put = |sd: &mut Vec<u8>, field: usize, part: &[u8]| {
            let at = sd.len() as u32;
            sd[field..field + 4].copy_from_slice(&at.to_le_bytes());
            sd.extend_from_slice(part);
        };
        if info & 1 != 0 {
            put(&mut sd, 4, &if self.admin_owner { sid(5, &[32, 544]) } else { user.clone() });
        }
        if info & 2 != 0 {
            put(&mut sd, 8, &sid(22, &[2, gid.into()]));
        }
        if info & 4 != 0 {
            control |= 4;
            match &self.acl {
                Some(acl) if acl.is_empty() => {}
                Some(acl) => put(&mut sd, 16, acl),
                None => {
                    // Without a list the object is open to its own user.
                    let mut acl = alloc::vec![2, 0, 32, 0, 1, 0, 0, 0, 0, 0, 24, 0];
                    acl.extend_from_slice(&kind.all().to_le_bytes());
                    acl.extend_from_slice(&user);
                    put(&mut sd, 16, &acl);
                }
            }
        }
        sd[0] = 1;
        sd[2..4].copy_from_slice(&control.to_le_bytes());
        sd
    }

    fn capture_acl(acl: u64, kind: Kind, label: MandatoryLabel) -> Result<Self, u32> {
        let size = acl
            .checked_add(2)
            .and_then(read_user_u16)
            .ok_or(INVALID_ACL)? as usize;
        if size < 8 || size % 4 != 0 {
            return Err(INVALID_ACL);
        }
        let bytes = copy_user_bytes(acl, size, u16::MAX as usize).ok_or(INVALID_ACL)?;
        Self::parse_acl(&bytes, kind, label)
    }

    fn parse_acl(bytes: &[u8], kind: Kind, label: MandatoryLabel) -> Result<Self, u32> {
        let size = bytes.len();
        if size < 8 || size % 4 != 0 || !matches!(bytes[0], 2 | 4)
            || u16::from_le_bytes([bytes[2], bytes[3]]) as usize != size
        {
            return Err(INVALID_ACL);
        }
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        if count > (size - 8) / 16 {
            return Err(INVALID_ACL);
        }
        // Limit retained kernel memory per named object.
        if count > 256 {
            return Err(NOT_SUPPORTED);
        }
        let mut rules = Vec::with_capacity(count);
        let mut owner_rights = false;
        let mut rest = &bytes[8..];
        for _ in 0..count {
            let ace = rest.get(..8).ok_or(INVALID_ACL)?;
            let len = u16::from_le_bytes([ace[2], ace[3]]) as usize;
            let sid = rest.get(8..len).ok_or(INVALID_ACL)?;
            let trustee = if matches!(kind, Kind::Service) { Trustee::of_service(sid)? } else { Trustee::sid(sid)? };
            if ace[0] > 1 || ace[1] & !0x1f != 0 {
                return Err(NOT_SUPPORTED);
            }
            if ace[1] & 8 == 0 {
                // INHERIT_ONLY_ACE does not apply here.
                let mask = u32::from_le_bytes(ace[4..8].try_into().unwrap());
                owner_rights |= matches!(trustee, Trustee::OwnerRights);
                rules.push(Rule {
                    trustee,
                    mask: kind.map(mask),
                    deny: ace[0] == 1,
                });
            }
            rest = &rest[len..];
        }
        Ok(Self {
            rules: Some(rules),
            owner_rights,
            label,
            acl: kind.described().then(|| bytes.to_vec()),
            admin_owner: false,
        })
    }

    pub(super) fn permits(&self, uid: u16, gid: u16, limits: Restriction, remaining: u32) -> bool {
        // Per-user namespace objects are visible only to their owner.
        self.check(uid, gid, limits, true, false, remaining)
    }

    /// Whether an endpoint of the account `server` is open to the caller. One
    /// account does not see the endpoints of another. The exception are those
    /// of the system and of approved installations with an access list that
    /// grants it to the caller: this is how a service of the machine serves its
    /// users. Root needs no list. `machine` says that one of them opened it.
    pub(super) fn admits(&self, server: u16, machine: bool, uid: u16, gid: u16, limits: Restriction, right: u32) -> bool {
        if server == uid {
            return self.permits(uid, gid, limits, right);
        }
        machine && (self.explicit() || uid == 0) && self.check(uid, gid, limits, false, false, right)
    }

    /// Whether there is an access list and not only the default.
    pub(super) fn explicit(&self) -> bool {
        self.rules.is_some()
    }

    /// The same, or the creator said that there are no limits at all.
    pub(super) fn chosen(&self) -> bool {
        self.explicit() || self.acl.is_some()
    }

    // A synchronized object uses the caller's own desktop token. RPC ports
    // and services have separate principals, never infer them from this token.
    // The owner can be the other account that manages the machine, see `Names`.
    pub(super) fn permits_sync(&self, owner: u16, uid: u16, gid: u16, limits: Restriction, logged_in: bool, remaining: u32) -> bool {
        let owns = owner == uid || self.admin_owner && installer(uid);
        // Without a list only administrators get at the object of another account.
        let default = owns || self.explicit() || installer(uid) && limits.each(|set| set & ADMINISTRATORS != 0);
        default && self.check(uid, gid, limits, owns, logged_in, remaining)
    }

    fn check(&self, uid: u16, gid: u16, limits: Restriction, owner: bool, logged_in: bool, remaining: u32) -> bool {
        // Same as GetTokenInformation(TokenIntegrityLevel) in win32/token.c.
        let level = limits.level(uid);
        if level < self.label.level && remaining & self.label.restricted != 0 {
            return false;
        }
        limits.each(|set| self.grants(set, uid, gid, owner, logged_in, remaining))
    }

    fn grants(&self, set: u32, uid: u16, gid: u16, owner: bool, logged_in: bool, mut remaining: u32) -> bool {
        let Some(rules) = &self.rules else {
            // The default is a grant to the user and to administrators.
            return set & USER != 0 || (installer(uid) && set & ADMINISTRATORS != 0);
        };
        // The owner is one identity of the caller, which has to be in force.
        let owner = owner.then_some(if self.admin_owner { ADMINISTRATORS } else { USER });
        if owner.is_some_and(|owner| set & owner != 0) && !self.owner_rights {
            remaining &= !(READ_CONTROL | WRITE_DAC);
        }
        for rule in rules {
            let Some(identity) = rule.trustee.identity(uid, gid, owner, logged_in) else { continue };
            // A disabled identity still counts for denial.
            if rule.mask & remaining == 0 || (!rule.deny && set & identity == 0) {
                continue;
            }
            if rule.deny {
                return false;
            }
            remaining &= !rule.mask;
        }
        remaining == 0
    }
}

// Machine services have a common namespace. Only administrators can create them,
// and WXE does not support ownership transfer. Intersect this mask with
// the caller's existing machine-hive permissions, never confer uid 0.
pub(super) fn service_mask(sd: u64, size: u64, out: u64) -> Result<(), u32> {
    use crate::task::scheduler::current_thread_credentials;
    if !(20..=8192).contains(&size) {
        return Err(INVALID_DESCRIPTOR);
    }
    let bytes = copy_user_bytes(sd, size as usize, 8192).ok_or(INVALID_DESCRIPTOR)?;
    let policy = service_policy(&bytes)?;
    let (uid, gid, limits) = current_thread_credentials();
    let mut access = 0;
    for bit in 0..20 {
        let right = 1 << bit;
        if right & Kind::Service.all() != 0 && policy.check(uid, gid, limits, installer(uid), false, right) {
            access |= right;
        }
    }
    if !super::write_user_u32(out, access) {
        return Err(87);
    }
    Ok(())
}

/// Whether the stored list of a service lets this ordinary account start it.
/// Without a list, or with one that cannot be read, it does not.
pub(super) fn may_start_service(bytes: &[u8], uid: u16, gid: u16) -> bool {
    const SERVICE_START: u32 = 0x10;
    service_policy(bytes).is_ok_and(|policy| {
        policy.explicit() && policy.check(uid, gid, Restriction::NONE, false, false, SERVICE_START)
    })
}

fn service_policy(bytes: &[u8]) -> Result<Policy, u32> {
    if !(20..=8192).contains(&bytes.len()) {
        return Err(INVALID_DESCRIPTOR);
    }
    let size = bytes.len();
    let control = u16::from_le_bytes([bytes[2], bytes[3]]);
    if bytes[0..2] != [1, 0] || control & 0x8004 != 0x8004
        || control & !0x950c != 0 || bytes[4..16] != [0; 12]
    {
        return Err(INVALID_DESCRIPTOR);
    }
    Ok(match u32::from_le_bytes(bytes[16..20].try_into().unwrap()) {
        0 if size == 20 => Policy::standard(MandatoryLabel::absent(Kind::Service)),
        20 => Policy::parse_acl(&bytes[20..], Kind::Service, MandatoryLabel::absent(Kind::Service))?,
        _ => return Err(INVALID_DESCRIPTOR),
    })
}
