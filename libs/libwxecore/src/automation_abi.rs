// SPDX-License-Identifier: MIT
//! Convert a complete Win32 Automation vtable to pointer-free metadata for
//! automation_abi.h. A partial table could give an x86 thunk the wrong RET size.

use crate::sltg::{Param, TypeInfo};
use alloc::vec::Vec;

pub const MAX_BYTES: usize = 2304;
const HEADER: usize = 24;
const METHOD: usize = 40;
const FIRST: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Broker,
    Sta,
    TypeInfo,
}

fn supported(p: &Param, format: Format) -> bool {
    if p.stack_bytes != Some(4) {
        return false;
    }
    let local = format != Format::Broker;
    match p.vt {
        // The broker copies a LONG into its own call frame and commits the
        // updated value only after validating a successful reply.
        3 if format == Format::Broker && p.flags == 3 => p.pointers == 1,
        // Only direct ITypeInfo::Invoke may handle writable Automation values.
        // Never expose these pointer shapes to either proxy transport.
        12 if format == Format::TypeInfo => p.pointers == 1 && matches!(p.flags, 3 | 10 | 17),
        8 if format == Format::TypeInfo && p.flags == 3 => p.pointers == 1,
        // An in-process apartment can transfer references directly. Neither
        // form has a process wire representation.
        12 if local => p.pointers == 1 && p.flags == 17,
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
    encode_for(iid, info, Format::Broker, FIRST, &[])
}

/// Metadata for PE32 in-process STA calls. Distinct magic prevents
/// accidental use by the broker even for otherwise compatible signatures.
pub fn encode_local(
    iid: &[u8; 16],
    info: &TypeInfo<'_>,
    results: &[(u16, [u8; 16])],
) -> Option<Vec<u8>> {
    // Without inherited methods the table tells which interface it extends.
    // encode_for accepts IUnknown only for complete Automation interfaces.
    let first = (info.vtable_slots as usize).checked_sub(info.methods.len())?;
    encode_for(iid, info, Format::Sta, first, results)
}

pub fn encode_sltg_local(iid: &[u8; 16], image: &[u8]) -> Option<Vec<u8>> {
    let shape = crate::sltg::lookup_local(image, iid)?;
    encode_for(
        iid,
        &shape.info,
        Format::Sta,
        shape.first as usize,
        &shape.results,
    )
}

/// Operation 12 describes a dual interface for direct ITypeInfo calls.
/// Its metadata is not valid for inter-apartment or broker invocation.
pub fn encode_sltg_typeinfo(iid: &[u8; 16], image: &[u8]) -> Option<Vec<u8>> {
    let shape = crate::sltg::lookup_local(image, iid)?;
    encode_for(
        iid,
        &shape.info,
        Format::TypeInfo,
        shape.first as usize,
        &shape.results,
    )
}

// VT_USERDEFINED alone does not identify a GUID. Only interpret these inputs
// as GUIDs in a complete IServiceProvider contract on a three-slot IUnknown
// base. The optional registration extension must include its matching revoke.
pub(crate) fn service_provider(info: &TypeInfo<'_>) -> bool {
    if info.kind != 3 || !matches!(info.methods.len(), 1 | 3) {
        return false;
    }
    let arg = |vt, flags, pointers| Param {
        vt,
        flags,
        pointers,
        stack_bytes: Some(4),
    };
    let guid = || arg(29, 1, 1);
    info.methods.iter().all(|m| {
        if m.invoke != 1 || m.result.stack_bytes != Some(4) {
            return false;
        }
        match (m.slot, m.name) {
            (Some(3), "QueryService") => m.arguments == [guid(), guid(), arg(24, 2, 2)],
            (Some(4), "Register") => m.arguments == [guid(), guid(), arg(13, 1, 0), arg(3, 2, 1)],
            (Some(5), "Revoke") => m.arguments == [arg(3, 1, 0)],
            _ => false,
        }
    })
}

fn encode_for(
    iid: &[u8; 16],
    info: &TypeInfo<'_>,
    format: Format,
    first: usize,
    results: &[(u16, [u8; 16])],
) -> Option<Vec<u8>> {
    if format == Format::TypeInfo && first != FIRST {
        return None;
    }
    let local = format != Format::Broker;
    let count = info.methods.len();
    let dual = info.flags & 0x40 != 0;
    let automation_dispatch = info.flags & 0x1100 == 0x1100;
    let service = local && first == 3 && service_provider(info);
    if *iid == [0; 16]
        || !matches!(info.kind, 3 | 4)
        || !(service
            || dual
            || automation_dispatch
            || (first == 3 && local && info.kind == 3 && info.flags & 0x100 != 0))
        || !(first == FIRST || (local && first == 3 && !dual && !automation_dispatch))
        || !(first + 1..=64).contains(&(info.vtable_slots as usize))
        || count != info.vtable_slots as usize - first
    {
        return None;
    }
    // WXL2 appends a GUID per typed result in ascending slot order.
    // The local trailer must fit in the unused tail of the fixed method array.
    if results.len() > count || (!local && !results.is_empty()) {
        return None;
    }
    let end = HEADER + count * METHOD;
    let size = end + 16 * results.len();
    if size > MAX_BYTES {
        return None;
    }
    let mut blob = alloc::vec![0u8;size];
    blob[..4].copy_from_slice(match format {
        Format::Broker => b"WXA\x01",
        Format::Sta => b"WXL\x02",
        Format::TypeInfo => b"WXT\x02",
    });
    blob[4..20].copy_from_slice(iid);
    blob[20] = info.vtable_slots as u8;
    blob[21] = count as u8;
    blob[22] = results.len() as u8;
    let mut typed = 0;
    for m in &info.methods {
        let slot = m.slot? as usize;
        if !(first..info.vtable_slots as usize).contains(&slot)
            || m.callconv != 4
            || m.result.vt != 25
            || m.result.pointers != 0
            || !matches!(m.invoke, 1 | 2 | 4 | 8)
            || m.params > 8
            || m.params as usize != m.arguments.len()
        {
            return None;
        }
        let start = HEADER + (slot - first) * METHOD;
        let row = &mut blob[start..start + METHOD];
        if row[4] != 0 {
            return None;
        }
        row[..4].copy_from_slice(&m.dispid.to_le_bytes());
        row[4..8].copy_from_slice(&[slot as u8, m.invoke, m.params, m.params]);
        for (i, p) in m.arguments.iter().enumerate() {
            if (!service && !supported(p, format)) || (p.flags == 10 && i + 1 != m.arguments.len())
            {
                return None;
            }
            if p.vt == 29 && p.pointers == 2 {
                typed += 1;
            }
            let vt = if service && p.vt == 29 {
                72
            } else {
                p.vt as u8
            };
            row[8 + i * 4..12 + i * 4].copy_from_slice(&[vt, p.flags as u8, p.pointers, 1]);
        }
    }
    if typed != results.len() {
        return None;
    }
    let mut prev = 0;
    for (i, &(slot, guid)) in results.iter().enumerate() {
        let slot = slot as usize;
        if slot <= prev || !(first..first + count).contains(&slot) || guid == [0; 16] {
            return None;
        }
        prev = slot;
        let start = HEADER + (slot - first) * METHOD;
        let n = blob[start + 6] as usize;
        if n == 0 || blob[start + 4 + n * 4] != 29 || blob[start + 6 + n * 4] != 2 {
            return None;
        }
        blob[end + 16 * i..end + 16 * (i + 1)].copy_from_slice(&guid);
    }
    Some(blob)
}

#[cfg(test)]
mod local_tests {
    use super::*;
    use crate::sltg::Method;

    const IID: [u8; 16] = [1; 16];

    fn param(vt: u16, pointers: u8, flags: u16) -> Param {
        Param {
            vt,
            pointers,
            flags,
            stack_bytes: Some(4),
        }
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
    fn broker_inout_long_is_a_single_pointer() {
        let t = shape(alloc::vec![param(8, 1, 2), param(3, 1, 3)]);
        let bytes = encode(&IID, &t).unwrap();
        assert_eq!(&bytes[HEADER + 8..HEADER + 16], &[8, 2, 1, 1, 3, 3, 1, 1]);
        assert!(encode_local(&IID, &t, &[]).is_none());
        for p in [param(3, 0, 3), param(3, 2, 3), param(8, 1, 3), param(2, 1, 3)] {
            assert!(encode(&IID, &shape(alloc::vec![p])).is_none());
        }
    }

    #[test]
    fn interface_references_and_optional_variants_require_local_metadata() {
        for p in [param(13, 0, 1), param(12, 1, 17)] {
            let t = shape(alloc::vec![p]);
            assert!(encode(&IID, &t).is_none());
            let local = encode_local(&IID, &t, &[]).unwrap();
            assert_eq!(&local[..4], b"WXL\x02");
            assert_eq!(local.len(), HEADER + METHOD);
        }
        let t = shape(alloc::vec![param(8, 0, 1)]);
        let wire = encode(&IID, &t).unwrap();
        let local = encode_local(&IID, &t, &[]).unwrap();
        assert_eq!(&wire[..4], b"WXA\x01");
        assert_eq!(&wire[4..], &local[4..]);
    }

    #[test]
    fn writable_automation_values_are_typeinfo_only() {
        for args in [
            alloc::vec![param(3, 0, 1), param(12, 1, 10)],
            alloc::vec![param(8, 1, 3)],
            alloc::vec![param(12, 1, 3), param(12, 1, 3)],
        ] {
            let t = shape(args);
            assert!(encode(&IID, &t).is_none());
            assert!(encode_local(&IID, &t, &[]).is_none());
            let blob = encode_for(&IID, &t, Format::TypeInfo, FIRST, &[]).unwrap();
            assert_eq!(&blob[..4], b"WXT\x02");
            for (p, bytes) in t.methods[0]
                .arguments
                .iter()
                .zip(blob[32..].chunks_exact(4))
            {
                assert_eq!(bytes, [p.vt as u8, p.flags as u8, p.pointers, 1]);
            }
        }
        let t = shape(alloc::vec![param(3, 0, 1)]);
        let blob = encode_for(&IID, &t, Format::TypeInfo, FIRST, &[]).unwrap();
        assert_eq!(&blob[..4], b"WXT\x02");
        assert_eq!(&blob[4..], &encode_local(&IID, &t, &[]).unwrap()[4..]);
    }

    #[test]
    fn typeinfo_checks_pointer_depth_direction_and_retval_position() {
        for args in [
            alloc::vec![param(8, 0, 3)],
            alloc::vec![param(8, 2, 3)],
            alloc::vec![param(12, 0, 3)],
            alloc::vec![param(12, 2, 10)],
            alloc::vec![param(12, 1, 2)],
            alloc::vec![param(12, 1, 10), param(3, 0, 1)],
            alloc::vec![param(3, 1, 3)],
        ] {
            assert!(encode_for(&IID, &shape(args), Format::TypeInfo, FIRST, &[]).is_none());
        }
        let mut t = shape(alloc::vec![param(12, 1, 3)]);
        t.methods[0].arguments[0].stack_bytes = Some(8);
        assert!(encode_for(&IID, &t, Format::TypeInfo, FIRST, &[]).is_none());
    }

    #[test]
    fn typed_result_requires_matching_iid() {
        let t = shape(alloc::vec![param(29, 2, 10)]);
        assert!(encode(&IID, &t).is_none());
        assert!(encode_local(&IID, &t, &[]).is_none());
        assert!(encode_for(&IID, &t, Format::Sta, 7, &[(8, IID)]).is_none());
        assert!(encode_for(&IID, &t, Format::Sta, 7, &[(7, [0; 16])]).is_none());
        let blob = encode_for(&IID, &t, Format::Sta, 7, &[(7, IID)]).unwrap();
        assert_eq!(blob[22], 1);
        assert_eq!(blob[64..], IID);
    }

    #[test]
    fn query_service_requires_exact_local_contract() {
        let mut t = shape(alloc::vec![
            param(29, 1, 1),
            param(29, 1, 1),
            param(24, 2, 2)
        ]);
        t.flags = 0;
        t.vtable_slots = 4;
        t.methods[0].slot = Some(3);
        t.methods[0].name = "QueryService";
        assert!(encode(&IID, &t).is_none());
        let blob = encode_for(&IID, &t, Format::Sta, 3, &[]).unwrap();
        assert_eq!(encode_local(&IID, &t, &[]).unwrap(), blob);
        assert_eq!(&blob[32..44], &[72, 1, 1, 1, 72, 1, 1, 1, 24, 2, 2, 1]);
        let m = &mut t.methods[0];
        m.arguments[2].flags = 10;
        assert!(encode_for(&IID, &t, Format::Sta, 3, &[]).is_none());
        t.methods[0].arguments[2] = param(24, 2, 2);
        t.methods[0].arguments[0].stack_bytes = Some(8);
        assert!(encode_for(&IID, &t, Format::Sta, 3, &[]).is_none());
        t.methods[0].arguments[0] = param(29, 1, 1);
        t.methods[0].invoke = 2;
        assert!(encode_for(&IID, &t, Format::Sta, 3, &[]).is_none());
        t.methods[0].invoke = 1;
        t.methods[0].name = "QueryOther";
        assert!(encode_for(&IID, &t, Format::Sta, 3, &[]).is_none());
    }

    #[test]
    fn unknown_base_only_for_validated_local_interfaces() {
        let mut t = shape(alloc::vec![param(11, 0, 1)]);
        t.flags = 0x190;
        t.methods[0].slot = Some(3);
        t.vtable_slots = 4;
        assert!(encode(&IID, &t).is_none());
        // msft::lookup_local has checked that the base is IUnknown.
        let blob = encode_local(&IID, &t, &[]).unwrap();
        assert_eq!(blob, encode_for(&IID, &t, Format::Sta, 3, &[]).unwrap());
        assert_eq!(blob[20] - blob[21], 3);
        t.methods[0].slot = Some(4);
        assert!(encode_for(&IID, &t, Format::Sta, 3, &[]).is_none());
    }

    #[test]
    fn local_does_not_allow_arbitrary_pointer_shapes() {
        for p in [
            param(12, 0, 17),
            param(12, 2, 17),
            param(12, 1, 18),
            param(13, 1, 1),
            param(13, 0, 2),
            param(29, 1, 10),
            param(29, 2, 2),
            param(29, 2, 1),
            param(29, 3, 10),
            param(3, 2, 10),
        ] {
            assert!(encode_local(&IID, &shape(alloc::vec![p]), &[]).is_none());
        }
        let t = shape(alloc::vec![param(29, 2, 10), param(13, 0, 1)]);
        assert!(encode_local(&IID, &t, &[]).is_none());
        let mut bad_width = shape(alloc::vec![param(13, 0, 1)]);
        bad_width.methods[0].arguments[0].stack_bytes = Some(8);
        assert!(encode_local(&IID, &bad_width, &[]).is_none());
    }
}
