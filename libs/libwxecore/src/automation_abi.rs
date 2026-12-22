// SPDX-License-Identifier: MIT
//! Convert a complete Win32 Automation vtable to pointer-free metadata for
//! automation_abi.h. A partial table could give an x86 thunk the wrong RET size.

use crate::sltg::{Param, TypeInfo};
use alloc::vec::Vec;

pub const MAX_BYTES: usize = 2304;
const HEADER: usize = 24;
const METHOD: usize = 40;
const FIRST: usize = 7;

fn supported(p: &Param, local: bool) -> bool {
    if p.stack_bytes != Some(4) {
        return false;
    }
    match p.vt {
        // An in-process apartment can transfer references directly. Neither
        // form has a process wire representation.
        13 if local => p.pointers == 0 && p.flags == 1,
        29 if local && p.pointers == 2 => p.flags == 10,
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
    encode_for(iid, info, false)
}

/// Metadata for PE32 in-process STA calls. Distinct magic prevents
/// accidental use by the broker even for otherwise compatible signatures.
pub fn encode_local(iid: &[u8; 16], info: &TypeInfo<'_>) -> Option<Vec<u8>> {
    encode_for(iid, info, true)
}

fn encode_for(iid: &[u8; 16], info: &TypeInfo<'_>, local: bool) -> Option<Vec<u8>> {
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
    blob[..4].copy_from_slice(if local { b"WXL\x01" } else { b"WXA\x01" });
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
            if !supported(p, local) || (p.flags == 10 && i + 1 != m.arguments.len()) {
                return None;
            }
            row[8 + i * 4..12 + i * 4].copy_from_slice(&[p.vt as u8, p.flags as u8, p.pointers, 1]);
        }
    }
    Some(blob)
}

#[cfg(test)]
mod local_tests {
    use super::*;
    use crate::sltg::Method;

    const IID: [u8; 16] = [1; 16];

    fn param(vt: u16, pointers: u8, flags: u16) -> Param {
        Param { vt, pointers, flags, stack_bytes: Some(4) }
    }

    fn shape(args: Vec<Param>) -> TypeInfo<'static> {
        TypeInfo {
            name: "ILocal",
            kind: 3,
            flags: 0x1190,
            vtable_slots: 8,
            methods: alloc::vec![Method {
                name: "Call",
                slot: Some(7),
                dispid: 4,
                invoke: 1,
                params: args.len() as u8,
                arguments: args,
                callconv: 4,
                result: param(25, 0, 0),
            }],
        }
    }

    #[test]
    fn interface_references_require_local_metadata() {
        for p in [param(13, 0, 1), param(29, 2, 10)] {
            let t = shape(alloc::vec![p]);
            assert!(encode(&IID, &t).is_none());
            let local = encode_local(&IID, &t).unwrap();
            assert_eq!(&local[..4], b"WXL\x01");
            assert_eq!(local.len(), HEADER + METHOD);
        }
        let t = shape(alloc::vec![param(8, 0, 1)]);
        let wire = encode(&IID, &t).unwrap();
        let local = encode_local(&IID, &t).unwrap();
        assert_eq!(&wire[..4], b"WXA\x01");
        assert_eq!(&wire[4..], &local[4..]);
    }

    #[test]
    fn local_does_not_allow_arbitrary_pointer_shapes() {
        for p in [
            param(13, 1, 1),
            param(13, 0, 2),
            param(29, 1, 10),
            param(29, 2, 2),
            param(29, 2, 1),
            param(29, 3, 10),
            param(3, 2, 10),
        ] {
            assert!(encode_local(&IID, &shape(alloc::vec![p])).is_none());
        }
        let t = shape(alloc::vec![param(29, 2, 10), param(13, 0, 1)]);
        assert!(encode_local(&IID, &t).is_none());
        let mut bad_width = shape(alloc::vec![param(13, 0, 1)]);
        bad_width.methods[0].arguments[0].stack_bytes = Some(8);
        assert!(encode_local(&IID, &bad_width).is_none());
    }
}
