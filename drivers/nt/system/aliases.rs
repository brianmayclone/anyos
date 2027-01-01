// SPDX-License-Identifier: MIT
//! Explicit NT device aliases share names and handle lifetime with interface
//! links. They never register a PnP class or a native filesystem path.
use super::{context, counted, Interface, INVALID, LIMIT, LINK_LIMIT, NEXT, NOT_FOUND, NO_MEMORY, OK};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::Ordering;

// Reserve the same object names that the display and PCI resolvers open,
// including bus slots that have not been materialized yet.
pub(crate) const DISPLAY: &str = r"\Device\DxgKrnl";
pub(crate) const PCI_PREFIX: &str = r"\Device\NTPNP_PCI";

pub(crate) fn pci_index(name: &str) -> Option<usize> {
    let digits = name.get(PCI_PREFIX.len()..)?;
    if !name[..PCI_PREFIX.len()].eq_ignore_ascii_case(PCI_PREFIX) || digits.len() != 4 {
        return None;
    }
    usize::from_str_radix(digits, 16).ok()
}

const BAD_NAME: u32 = 0xc000_0033;
const COLLISION: u32 = 0xc000_0035;
const BAD_PATH: u32 = 0xc000_0039;

pub(crate) unsafe fn path(input: *const u8, limit: usize) -> Result<Vec<u16>, u32> {
    let units = counted(input, limit).ok_or(INVALID)?;
    if units.first() != Some(&92) || units.contains(&0)
        || units[1..].split(|u| *u == 92).any(|part| part.is_empty())
        || core::char::decode_utf16(units.iter().copied()).any(|unit| unit.is_err())
    {
        return Err(BAD_NAME);
    }
    Ok(units)
}

fn ascii(a: u16, b: u16) -> bool {
    a == b || (a < 128 && b < 128 && (a as u8).eq_ignore_ascii_case(&(b as u8)))
}

fn dos(name: &[u16]) -> Option<&[u16]> {
    for prefix in [r"\??\", r"\DosDevices\"] {
        if name.len() > prefix.len() && prefix.encode_utf16().zip(name).all(|(a, &b)| ascii(a, b)) {
            return Some(&name[prefix.len()..]);
        }
    }
    None
}

pub(crate) fn same(a: &[u16], b: &[u16], insensitive: bool) -> bool {
    if !insensitive { return a == b; }
    let (a, b) = match (dos(a), dos(b)) {
        (Some(a), Some(b)) => (a, b),
        _ => (a, b),
    };
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| ascii(x, y))
}

pub(crate) unsafe extern "win64" fn create_link(link: *const u8, target: *const u8) -> u32 {
    if context::irql() != 0 { return INVALID; }
    let Some(domain) = context::domain() else { return INVALID };
    let name = match path(link, LINK_LIMIT) { Ok(text) => text, Err(e) => return e };
    let Ok(text) = String::from_utf16(&name) else { return BAD_NAME };
    if text.eq_ignore_ascii_case(DISPLAY) || pci_index(&text).is_some() { return COLLISION; }
    // ZwQuerySymbolicLinkObject can also return the trailing UTF-16 zero.
    let target = match path(target, 32766) { Ok(text) => text, Err(e) => return e };
    let mut list = domain.interfaces.lock();
    if domain.dead() { return INVALID; }
    if list.iter().any(|e| (e.active || e.target.is_none()) && same(&e.name, &name, true)) {
        return COLLISION;
    }
    if list.len() >= LIMIT || list.try_reserve(1).is_err() { return NO_MEMORY; }
    list.push(Interface {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        class: [0; 16],
        device: 0,
        reference: Vec::new(),
        name,
        active: true,
        handles: Vec::new(),
        target: Some(target),
    });
    OK
}

pub(crate) unsafe extern "win64" fn delete_link(link: *const u8) -> u32 {
    if context::irql() != 0 { return INVALID; }
    let Some(domain) = context::domain() else { return INVALID };
    let name = match path(link, LINK_LIMIT) { Ok(text) => text, Err(e) => return e };
    let mut list = domain.interfaces.lock();
    let Some(i) = list.iter().position(|e| e.target.is_some() && e.matches_link(&name, true))
        else { return NOT_FOUND };
    list[i].active = false;
    if list[i].retired() { list.swap_remove(i); }
    OK
}

/// Resolve exact aliases only. Existing PCI and display lookups determine
/// whether the final target exists. A repeated name implies a cycle.
pub(crate) unsafe fn resolve_link(input: *const u8) -> Result<String, u32> {
    let name = path(input, 32766)?;
    let Some(domain) = context::domain() else { return String::from_utf16(&name).map_err(|_| BAD_NAME) };
    let list = domain.interfaces.lock();
    let mut current = name.as_slice();
    for _ in 0..=list.len() {
        let Some(next) = list.iter().find(|e| e.target.is_some() && e.matches_link(current, true))
            .and_then(|e| e.target.as_deref()) else {
                return String::from_utf16(current).map_err(|_| BAD_NAME);
            };
        current = next;
    }
    Err(BAD_PATH)
}
