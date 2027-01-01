// SPDX-License-Identifier: MIT
//! A driver asks whether its caller may do something. Follows Microsoft's description of
//! the access check in MS-DTYP. `tests/drivers/nt/access.rs` runs it on the host.
use super::{
    rtl::part,
    storport::{field, set},
    wddm,
};
use alloc::vec::Vec;

const DENIED: u32 = 0xc000_0022;
const NO_PRIVILEGE: u32 = 0xc000_0061;
const READ_CONTROL: u32 = 0x2_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;
const SYSTEM_SECURITY: u32 = 0x100_0000;
const MAXIMUM: u32 = 0x200_0000;
const GENERIC_ALL: u32 = 0x1000_0000;

/// On whose behalf a driver works just now
pub struct Caller {
    pub system: bool,
    /// Its own identifier first, then its groups
    pub sids: Vec<Vec<u8>>,
    /// Integrity level
    pub level: u32,
}

/// Single rights in place of the four general ones: read, write, execute, all
fn single(mask: u32, mapping: &[u32; 4]) -> u32 {
    (0..4).filter(|i| mask & 1 << (31 - i) != 0).fold(mask & 0x0fff_ffff, |m, i| m | mapping[i])
}

/// The entries of a list: kind, flags, mask, identifier. One that leaves the list ends it.
unsafe fn entries(list: *const u8) -> Vec<(u8, u8, u32, &'static [u8])> {
    let (bytes, count) = (usize::from(field::<u16>(list, 2)), field::<u16>(list, 4));
    let (mut all, mut at) = (Vec::new(), 8);
    for _ in 0..count {
        if at + 16 > bytes {
            break;
        }
        let size = usize::from(field::<u16>(list, at + 2));
        let sid = 8 + 4 * usize::from(list.add(at + 9).read());
        // Other kinds have more in front of the identifier, and are not for this check.
        let known = matches!(list.add(at).read(), 0 | 1 | 0x11);
        if size < 16 || at + size > bytes || known && 8 + sid > size {
            break;
        }
        if known {
            let sid = core::slice::from_raw_parts(list.add(at + 8), sid);
            all.push((list.add(at).read(), list.add(at + 1).read(), field(list, at + 4), sid));
        }
        at += size;
    }
    all
}

/// The rights that a program gets, or why it gets none
unsafe fn check(who: &Caller, d: *const u8, want: u32, mapping: &[u32; 4]) -> Result<u32, u32> {
    let want = single(want, mapping);
    let most = want & MAXIMUM != 0;
    let mut open = want & !MAXIMUM;
    let mut granted = 0;
    if open & SYSTEM_SECURITY != 0 {
        if !who.system {
            return Err(NO_PRIVILEGE);
        }
        granted |= SYSTEM_SECURITY;
    }
    let owner = part(d, 0);
    let mine = !owner.is_null() && {
        let bytes = core::slice::from_raw_parts(owner, 8 + 4 * usize::from(owner.add(1).read()));
        who.sids.iter().any(|s| s == bytes)
    };
    // What the identifiers and privileges give without a list
    let own = if mine { READ_CONTROL | WRITE_DAC } else { 0 } | if who.system { WRITE_OWNER } else { 0 };
    granted |= if most { own } else { own & open };

    // A label above the level of the caller leaves only what its rules do not name, whatever
    // the list says: 1 forbids to write, 2 to read, 4 to execute. Other rights are not left.
    let label = part(d, 2);
    let mut denied = 0;
    if !label.is_null() {
        for (_, _, mask, sid) in entries(label).iter().filter(|(kind, flags, ..)| *kind == 0x11 && flags & 8 == 0) {
            if sid.last_chunk::<4>().map_or(0, |l| u32::from_le_bytes(*l)) > who.level {
                let left = [(2, mapping[0]), (1, mapping[1]), (4, mapping[2])];
                denied |= !left.iter().filter(|(rule, _)| mask & rule == 0).fold(0, |all, (_, rights)| all | rights);
            }
        }
    }
    granted &= !denied;
    if open & denied != 0 {
        return Err(DENIED);
    }

    let list = part(d, 3);
    if list.is_null() {
        // No list at all: everything is allowed.
        granted |= if most { single(GENERIC_ALL, mapping) & !denied } else { open };
    } else {
        for (kind, flags, mask, sid) in entries(list) {
            // Kinds 0 and 1 allow and deny. Some entries are only for what is made inside.
            if kind > 1 || flags & 8 != 0 || !who.sids.iter().any(|s| s == sid) {
                continue;
            }
            let mask = single(mask, mapping);
            if kind == 0 {
                granted |= mask & !denied;
            } else {
                denied |= mask & !granted;
            }
        }
    }
    open &= !granted;
    if open != 0 || granted == 0 {
        return Err(DENIED);
    }
    Ok(if most { granted } else { want & granted })
}

/// `SeAccessCheck`
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn access(
    d: *const u8, _subject: u64, _locked: u8, want: u32, before: u32, privileges: *mut u64,
    mapping: *const [u32; 4], mode: u8, granted: *mut u32, status: *mut u32,
) -> u8 {
    if !privileges.is_null() {
        privileges.write(0);
    }
    let mapping = mapping.read_unaligned();
    let result = if mode == 0 {
        // The kernel asks for itself.
        let most = if want & MAXIMUM != 0 { GENERIC_ALL } else { 0 };
        Ok(single(want & !MAXIMUM | most, &mapping) | before)
    } else if d.is_null() {
        Err(DENIED)
    } else if want == 0 {
        if before == 0 { Err(DENIED) } else { Ok(before) }
    } else {
        check(&wddm::caller(), d, want, &mapping).map(|g| g | before)
    };
    granted.write(result.unwrap_or(0));
    status.write(result.err().unwrap_or(0));
    result.is_ok().into()
}

/// `ObGetObjectSecurity`. The objects that drivers get here have no descriptor, which the
/// function tells with a null. `SeAccessCheck` then refuses programs.
unsafe extern "win64" fn descriptor(object: u64, out: *mut u64, allocated: *mut u8) -> u32 {
    crate::serial_println!("NT driver: object {:#x} has no security descriptor", object);
    set(out.cast(), 0, 0u64);
    allocated.write(0);
    0
}
/// `ObReleaseObjectSecurity`: nothing was given out above.
extern "win64" fn descriptor_end(_descriptor: u64, _allocated: u8) {}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "ObGetObjectSecurity" => descriptor as *const () as usize,
        "ObReleaseObjectSecurity" => descriptor_end as *const () as usize,
        "SeAccessCheck" => access as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
