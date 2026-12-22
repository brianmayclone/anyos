// SPDX-License-Identifier: MIT
//! Convert a complete Win32 Automation vtable to pointer-free metadata for
//! automation_abi.h. A partial table could give an x86 thunk the wrong RET size.

use crate::sltg::{Param, TypeInfo};
use alloc::vec::Vec;

pub const MAX_BYTES: usize = 2304;
const HEADER: usize = 24;
const METHOD: usize = 40;
const FIRST: usize = 7;

fn supported(p: &Param) -> bool {
    if p.stack_bytes != Some(4) {
        return false;
    }
    match p.vt {
        // A typed interface pointer may only be marshalled as null by the codec.
        29 => p.pointers == 1 && p.flags == 1,
        2..=4 | 8 | 10 | 11 | 16..=19 | 22 | 23 | 25 => {
            matches!((p.flags, p.pointers), (1, 0) | (2 | 10, 1))
        }
        _ => false,
    }
}

/// Encode only complete stdcall tables following IUnknown and IDispatch.
/// Header: WXA, version, IID, slots, count, two reserved bytes. Each sorted
/// method has a signed DISPID, slot, INVOKEKIND, argument and DWORD counts,
/// then eight (VARTYPE, PARAMFLAG, pointer depth, DWORD width) descriptors.
pub fn encode(iid: &[u8; 16], info: &TypeInfo<'_>) -> Option<Vec<u8>> {
    let count = info.methods.len();
    let dual = info.flags & 0x40 != 0;
    let automation_dispatch = info.flags & 0x1100 == 0x1100;
    if *iid == [0; 16]
        || !matches!(info.kind, 3 | 4)
        || !(dual || automation_dispatch)
        || !(8..=64).contains(&info.vtable_slots)
        || count != info.vtable_slots as usize - FIRST
    {
        return None;
    }
    let size = HEADER + count * METHOD;
    if size > MAX_BYTES {
        return None;
    }
    let mut blob = alloc::vec![0u8;size];
    blob[..4].copy_from_slice(b"WXA\x01");
    blob[4..20].copy_from_slice(iid);
    blob[20] = info.vtable_slots as u8;
    blob[21] = count as u8;
    for m in &info.methods {
        let slot = m.slot? as usize;
        if !(FIRST..info.vtable_slots as usize).contains(&slot)
            || m.callconv != 4
            || m.result.vt != 25
            || m.result.pointers != 0
            || !matches!(m.invoke, 1 | 2 | 4 | 8)
            || m.params > 8
            || m.params as usize != m.arguments.len()
        {
            return None;
        }
        let start = HEADER + (slot - FIRST) * METHOD;
        let row = &mut blob[start..start + METHOD];
        if row[4] != 0 {
            return None;
        }
        row[..4].copy_from_slice(&m.dispid.to_le_bytes());
        row[4..8].copy_from_slice(&[slot as u8, m.invoke, m.params, m.params]);
        for (i, p) in m.arguments.iter().enumerate() {
            if !supported(p) || (p.flags == 10 && i + 1 != m.arguments.len()) {
                return None;
            }
            row[8 + i * 4..12 + i * 4].copy_from_slice(&[p.vt as u8, p.flags as u8, p.pointers, 1]);
        }
    }
    Some(blob)
}
