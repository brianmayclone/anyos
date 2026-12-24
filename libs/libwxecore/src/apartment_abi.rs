// SPDX-License-Identifier: MIT
//! Pointer-free description of a complete Win32 vtable for calls between the
//! apartments of one process. Both sides share memory, so only interface
//! pointers and VARIANTs need attention. See win32/sta_shape.h.

use crate::msft::Target;
use crate::sltg::{Param, TypeInfo};
use alloc::vec::Vec;

pub const MAX_WORDS: usize = 64;
pub const MAX_SLOTS: usize = 256;
pub const MAX_NOTES: usize = 8;

const IN_INTERFACE: u8 = 1;
const OUT_INTERFACE: u8 = 2;
/// The word given in `other` points to the requested IID.
const OUT_REQUESTED: u8 = 3;
const IN_VARIANT: u8 = 4;
const IN_VARIANT_POINTER: u8 = 5;
const OUT_VARIANT: u8 = 6;
const CHANGED_VARIANT: u8 = 7;
/// An array of VARIANTs. Bits of `other`: the word points to the array
/// pointer, it is an input, it is an output.
const VARIANT_ARRAY: u8 = 8;

const IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const IDISPATCH: [u8; 16] = [0, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];

struct Note {
    word: u8,
    kind: u8,
    other: u8,
    iid: [u8; 16],
}

enum Role {
    /// Passed on unchanged.
    Plain,
    Noted(u8, u8, [u8; 16]),
    /// The width is known, but not how to transfer the value.
    Unsupported,
}

fn role(p: &Param, target: Option<&Target>, previous: Option<(&Param, Option<&Target>, u8)>) -> Role {
    // Parameters without a direction are inputs.
    let (input, output) = (p.flags & 3 != 2, p.flags & 2 != 0);
    let pointer = |iid, depth: u8| match p.pointers.checked_sub(depth) {
        Some(0) if !output => Role::Noted(IN_INTERFACE, 0, iid),
        Some(1) if !input => Role::Noted(OUT_INTERFACE, 0, iid),
        _ => Role::Unsupported,
    };
    match (p.vt, target) {
        (9, _) => pointer(IDISPATCH, 0),
        (13, _) => pointer(IUNKNOWN, 0),
        (29, Some(Target::Interface(iid))) => pointer(*iid, 1),
        (29, Some(Target::Record)) => Role::Plain,
        (29, _) => Role::Unsupported,
        (12, _) => match (p.pointers, input, output) {
            (0, ..) => Role::Noted(IN_VARIANT, 0, [0; 16]),
            (1, true, false) => Role::Noted(IN_VARIANT_POINTER, 0, [0; 16]),
            (1, false, true) => Role::Noted(OUT_VARIANT, 0, [0; 16]),
            (1, true, true) => Role::Noted(CHANGED_VARIANT, 0, [0; 16]),
            _ => Role::Unsupported,
        },
        // The IID of a void** is the structure in front of it.
        (24, _) if p.pointers >= 2 => match previous {
            Some((q, Some(Target::Record), word))
                if p.pointers == 2 && !input && q.pointers == 1 && q.flags & 2 == 0 =>
            {
                Role::Noted(OUT_REQUESTED, word, [0; 16])
            }
            _ => Role::Unsupported,
        },
        (0x200c, _) if p.pointers <= 1 => {
            Role::Noted(VARIANT_ARRAY, p.pointers | (input as u8) << 1 | (output as u8) << 2, [0; 16])
        }
        // Arrays of interfaces and unknown elements.
        (0x2000 | 0x2009 | 0x200c | 0x200d, _) => Role::Unsupported,
        _ => Role::Plain,
    }
}

/// Header: WXS, version, IID, first slot, slots, two reserved bytes. Each
/// method in slot order has its argument words, whether it can be called, the
/// number of notes and a reserved byte. A note names a word, its kind, another
/// word and an IID.
pub fn encode(
    iid: &[u8; 16],
    info: &TypeInfo<'_>,
    targets: &[(u16, u8, Target)],
) -> Option<Vec<u8>> {
    let slots = info.vtable_slots as usize;
    let first = slots.checked_sub(info.methods.len())?;
    if !matches!(first, 3 | 7) || slots > MAX_SLOTS || info.methods.is_empty() {
        return None;
    }
    let mut blob = Vec::new();
    blob.extend_from_slice(b"WXS\x01");
    blob.extend_from_slice(iid);
    blob.extend_from_slice(&(first as u16).to_le_bytes());
    blob.extend_from_slice(&(slots as u16).to_le_bytes());
    for (i, m) in info.methods.iter().enumerate() {
        let slot = m.slot?;
        if slot as usize != first + i || m.callconv != 4 {
            return None;
        }
        let mut callable = m.result.pointers == 0 && !matches!(m.result.stack_bytes, Some(8..) | None);
        let mut words = 0usize;
        let mut notes: Vec<Note> = Vec::new();
        let mut previous = None;
        for (index, p) in m.arguments.iter().enumerate() {
            let target = targets.iter().find(|t| (t.0, t.1 as usize) == (slot, index)).map(|t| &t.2);
            match role(p, target, previous) {
                Role::Plain => {}
                Role::Noted(kind, other, iid) => notes.push(Note { word: words as u8, kind, other, iid }),
                Role::Unsupported => callable = false,
            }
            previous = Some((p, target, words as u8));
            // An unknown width would unbalance the stack of the caller.
            words += (p.stack_bytes? as usize).div_ceil(4);
            if words > MAX_WORDS {
                return None;
            }
        }
        if notes.len() > MAX_NOTES {
            callable = false;
        }
        if !callable {
            notes.clear();
        }
        blob.extend_from_slice(&[words as u8, callable as u8, notes.len() as u8, 0]);
        for n in notes {
            blob.extend_from_slice(&[n.word, n.kind, n.other, 0]);
            blob.extend_from_slice(&n.iid);
        }
    }
    Some(blob)
}
