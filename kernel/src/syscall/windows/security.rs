//! Security attributes for WXE mutexes, events and RPC ports. Keep the per-uid object
//! namespace. A DACL can further restrict opens, never expand that namespace.

use super::{read_user_u16, read_user_u32, read_user_u64};
use crate::syscall::handlers::helpers::copy_user_bytes;
use alloc::vec::Vec;

const INVALID_ACL: u32 = 1336;
const INVALID_DESCRIPTOR: u32 = 1338;
const NOT_SUPPORTED: u32 = 50;
const READ_CONTROL: u32 = 0x20000;
const WRITE_DAC: u32 = 0x40000;
pub(super) const SYNCHRONIZE: u32 = 0x100000;
pub(super) const EVENT_MODIFY_STATE: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Mutex,
    Event,
    Port,
}

impl Kind {
    pub(super) fn all(self) -> u32 {
        match self {
            Self::Mutex => 0x1f0001,
            Self::Event => 0x1f0003,
            Self::Port => 0x1f0001,
        }
    }

    pub(super) fn access(self, requested: u32) -> Option<u32> {
        let mask = self.map(requested);
        (mask & !self.all() == 0).then_some(mask)
    }

    // Map generic bits before comparing requests, ACEs and per-handle rights.
    fn map(self, bits: u32) -> u32 {
        let mut mask = bits & 0x0fff_ffff;
        if bits & 0x1000_0000 != 0 {
            mask |= self.all();
        }
        if bits & 0x2000_0000 != 0 {
            mask |= READ_CONTROL | SYNCHRONIZE;
            if self == Self::Port {
                mask |= 1; // PORT_CONNECT
            }
        }
        if bits & 0x4000_0000 != 0 {
            mask |= READ_CONTROL;
            if self == Self::Event {
                mask |= EVENT_MODIFY_STATE;
            }
        }
        if bits & 0x8000_0000 != 0 {
            mask |= READ_CONTROL | 1;
        }
        mask
    }
}

/// Validate the ABI of SECURITY_ATTRIBUTES separately from its descriptor.
/// An existing named object keeps its original descriptor.
pub(super) fn descriptor_pointer(attrs: u64) -> Result<u64, u32> {
    if attrs == 0 {
        return Ok(0);
    }
    let narrow = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    let slot = if narrow { 4 } else { 8 };
    if read_user_u32(attrs) != Some(3 * slot as u32) {
        return Err(87);
    }
    let ptr = attrs.checked_add(slot).ok_or(87u32)?;
    let inherit = ptr.checked_add(slot).and_then(read_user_u32).ok_or(87u32)?;
    if inherit != 0 {
        return Err(NOT_SUPPORTED);
    }
    if narrow {
        read_user_u32(ptr).map(u64::from).ok_or(87)
    } else {
        read_user_u64(ptr).ok_or(87)
    }
}

enum Trustee {
    Everyone,
    OwnerRights,
    Administrators,
    User(u32),
    Group(u32),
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
            [0, 0, 0, 0, 0, 3, 4, 0, 0, 0] => Self::OwnerRights,
            [0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0] => Self::Administrators,
            [0, 0, 0, 0, 0, 22, 1, 0, 0, 0, r @ ..] if r.len() == 4 => Self::User(rid(r)),
            [0, 0, 0, 0, 0, 22, 2, 0, 0, 0, r @ ..] if r.len() == 4 => Self::Group(rid(r)),
            _ => Self::Other,
        })
    }

    fn matches(&self, uid: u16, gid: u16) -> bool {
        match self {
            // Only the creator's uid can reach this object's namespace.
            Self::Everyone | Self::OwnerRights => true,
            Self::Administrators => uid == 0,
            Self::User(id) => *id == u32::from(uid),
            Self::Group(id) => *id == u32::from(gid),
            Self::Other => false,
        }
    }
}

struct Rule {
    trustee: Trustee,
    mask: u32,
    deny: bool,
}

#[derive(Default)]
pub(super) struct Policy {
    // None is absent/null. Some(empty) contains no grant.
    rules: Option<Vec<Rule>>,
    owner_rights: bool,
    port_integrity: u32,
}

// A local RPC connection both submits requests and reads replies. All
// three "no ... up" bits therefore restrict the single PORT_CONNECT right.
// Only a single effective mandatory label is supported. Never silently
// discard audit ACEs or interpret their SIDs as integrity levels.
fn port_integrity(sd: u64, offset: u32) -> Result<u32, u32> {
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
    Ok(if mask == 0 {
        0
    } else {
        u32::from_le_bytes(bytes[24..28].try_into().unwrap())
    })
}

impl Policy {
    /// Copy the self-relative ACL out of the caller before publishing the
    /// name. Never retain a user address or trust the size across copies.
    pub(super) fn capture(sd: u64, kind: Kind) -> Result<Self, u32> {
        if sd == 0 {
            return Ok(Self::default());
        }
        let header = copy_user_bytes(sd, 20, 20).ok_or(INVALID_DESCRIPTOR)?;
        let control = u16::from_le_bytes([header[2], header[3]]);
        if header[0] != 1 || header[1] != 0 || control & 0x8000 == 0 {
            return Err(INVALID_DESCRIPTOR);
        }
        // Only the default owner and primary group are supported.
        let system = if kind == Kind::Port { 0x2a10 } else { 0 };
        if header[4..12] != [0; 8]
            || control & !(0x8000 | 0x1000 | 0x400 | 0x100 | 0xc | system) != 0
        {
            return Err(NOT_SUPPORTED);
        }
        let sacl = u32::from_le_bytes(header[12..16].try_into().unwrap());
        let port_integrity = if sacl != 0 {
            if kind != Kind::Port || control & 0x10 == 0 {
                return Err(NOT_SUPPORTED);
            }
            port_integrity(sd, sacl)?
        } else {
            0
        };
        let offset = u32::from_le_bytes(header[16..20].try_into().unwrap());
        if offset == 0 {
            return Ok(Self {
                port_integrity,
                ..Self::default()
            });
        }
        if control & 4 == 0 || offset < 20 || offset % 4 != 0 {
            return Err(INVALID_DESCRIPTOR);
        }
        let acl = sd.checked_add(offset as u64).ok_or(INVALID_DESCRIPTOR)?;
        let size = acl
            .checked_add(2)
            .and_then(read_user_u16)
            .ok_or(INVALID_ACL)? as usize;
        if size < 8 || size % 4 != 0 {
            return Err(INVALID_ACL);
        }
        let bytes = copy_user_bytes(acl, size, u16::MAX as usize).ok_or(INVALID_ACL)?;
        if !matches!(bytes[0], 2 | 4) || u16::from_le_bytes([bytes[2], bytes[3]]) as usize != size {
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
            let trustee = Trustee::sid(sid)?;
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
            port_integrity,
        })
    }

    pub(super) fn permits(&self, uid: u16, gid: u16, mut remaining: u32) -> bool {
        // Same as GetTokenInformation(TokenIntegrityLevel) in win32/token.c.
        let caller = if uid == 0 { 0x3000 } else { 0x2000 };
        if caller < self.port_integrity {
            return false;
        }
        let Some(rules) = &self.rules else {
            return true;
        };
        if !self.owner_rights {
            remaining &= !(READ_CONTROL | WRITE_DAC);
        }
        for rule in rules {
            if rule.mask & remaining == 0 || !rule.trustee.matches(uid, gid) {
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
