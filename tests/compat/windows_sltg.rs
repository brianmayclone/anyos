//! rustc --edition 2021 --test tests/compat/windows_sltg.rs
extern crate alloc;
#[path = "../../libs/libwxecore/src/sltg.rs"]
mod sltg;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/automation_abi.rs"]
mod automation_abi;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/msft.rs"]
mod msft;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/typelib.rs"]
mod typelib;

const IID: [u8; 16] = [0x42; 16];
const TYPE: usize = 36 + 16 + 24 + 9;
const BODY: usize = TYPE + 34 + 9;
const TAIL: usize = BODY + 56;
const LIB: usize = TAIL + 54;
fn w(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}
fn d(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

fn fixture() -> Vec<u8> {
    let mut b = vec![0u8; LIB + 112];
    b[..4].copy_from_slice(b"SLTG");
    w(&mut b, 4, 3);
    w(&mut b, 6, 9);
    w(&mut b, 8, 24);
    w(&mut b, 10, 2);
    // Library directory entry precedes the type entry but is stored last.
    w(&mut b, 40, 9);
    d(&mut b, 44, (LIB - TYPE) as u32);
    w(&mut b, 48, 13);
    w(&mut b, 50, 1);
    b[52..76].copy_from_slice(b"\x01CompObj\0dir\0ABCDEFGHIJ\0");
    w(&mut b, TYPE, 0x501);
    d(&mut b, TYPE + 10, 34);
    w(&mut b, TYPE + 26, 0x1140 << 3);
    b[TYPE + 29] = 3;
    d(&mut b, BODY - 4, 56);
    for (pos, next, name, dispid, slot) in [
        (BODY, 22, 6, 0xffff_fffd, 29),
        (BODY + 22, 0xffff, 11, 45, 32),
    ] {
        b[pos] = 0x4c;
        b[pos + 1] = 0x12;
        w(&mut b, pos + 2, next);
        w(&mut b, pos + 4, name);
        d(&mut b, pos + 6, dispid);
        w(&mut b, pos + 14, 0xffff);
        b[pos + 16] = 4;
        b[pos + 17] = 128;
        w(&mut b, pos + 18, 25);
        w(&mut b, pos + 20, slot);
    }
    // Double input by value followed by an indirect output LONG* descriptor.
    w(&mut b, BODY + 14, 44);
    b[BODY + 16] = 2 * 8 + 4;
    for (i, v) in [0xffff, 5, 0xfffe, 52, 0x4080 | 26, 3].iter().enumerate() {
        w(&mut b, BODY + 44 + 2 * i, *v);
    }
    w(&mut b, TAIL, 2);
    w(&mut b, TAIL + 40, 36);
    w(&mut b, LIB, 0x51cc);
    b[LIB + 6..LIB + 12].fill(0xff);
    w(&mut b, LIB + 16, 1);
    w(&mut b, LIB + 110, 1);
    b.extend(10u16.to_le_bytes());
    b.extend(b"ABCDEFGHIJ");
    b.extend(0xffffu16.to_le_bytes());
    b.extend([0; 14]);
    b.extend(IID);
    b.extend(4u16.to_le_bytes());
    let jump = (b.len() + 4 - LIB) as u32;
    b.extend(jump.to_le_bytes());
    b.extend(0xffffu16.to_le_bytes());
    b.extend([0; 0x216]);
    b.extend(b"ITest\0Read\0Close\0");
    let len = (b.len() - LIB) as u32;
    d(&mut b, 36, len);
    b
}

#[test]
fn library_identity_follows_variable_strings() {
    let mut b = fixture();
    assert_eq!(sltg::library_id(&b), None); // null LIBID
    let id = core::array::from_fn::<_, 16, _>(|i| i as u8);
    let attrs = LIB + 12;
    w(&mut b, attrs + 14, 0x1234);
    w(&mut b, attrs + 16, 0x5678);
    b[attrs + 18..attrs + 34].copy_from_slice(&id);
    let expected = Some((id, 0x1234, 0x5678));
    assert_eq!(sltg::library_id(&b), expected);
    assert_eq!(sltg::library_summary(&b), Some((id, 0x1234, 0x5678, 1)));

    // Vary all three strings, leaving the fixed attributes unaligned.
    let strings = b"\x01\0x\x03\0doc\x05\0a.hlp";
    let extra = strings.len() - 6;
    b.splice(LIB + 6..attrs, strings.iter().copied());
    let length = b.len() - LIB;
    d(&mut b, 36, length as u32);
    let jump = LIB + 112 + 46 + extra;
    d(&mut b, jump, (jump + 4 - LIB) as u32);
    assert_eq!(sltg::library_id(&b), expected);
    assert_eq!(sltg::lookup(&b, &IID).unwrap().name, "ITest");
    for len in 0..b.len() {
        assert!(sltg::library_id(&b[..len]).is_none());
    }
    w(&mut b, LIB + 6, 0xfffe);
    assert_eq!(sltg::library_id(&b), None);
}

#[test]
fn dual_interface_preserves_abi() {
    let b = fixture();
    let t = sltg::lookup(&b, &IID).unwrap();
    assert_eq!(
        (t.name, t.kind, t.flags, t.vtable_slots),
        ("ITest", 4, 0x1140, 9)
    );
    assert_eq!(t.methods.len(), 2);
    let f = &t.methods[0];
    assert_eq!(
        (f.name, f.slot, f.dispid, f.invoke, f.params, f.callconv),
        ("Read", Some(7), -3, 1, 2, 4)
    );
    assert_eq!(f.result.vt, 25);
    assert_eq!(
        f.arguments,
        [
            sltg::Param {
                vt: 5,
                pointers: 0,
                flags: 1,
                stack_bytes: Some(8)
            },
            sltg::Param {
                vt: 3,
                pointers: 1,
                flags: 10,
                stack_bytes: Some(4)
            }
        ]
    );
    assert_eq!(t.methods[1].name, "Close");
    assert_eq!(t.methods[1].slot, Some(8));
    assert!(sltg::lookup(&b, &[0x43; 16]).is_none());
}
#[test]
fn dispatch_only_has_no_virtual_slot() {
    let mut b = fixture();
    b[BODY] = 0xcb;
    w(&mut b, BODY + 20, 0xffff);
    assert_eq!(sltg::lookup(&b, &IID).unwrap().methods[0].slot, None);
}
#[test]
fn reject_truncation_and_invalid_references() {
    let b = fixture();
    for len in 0..b.len() {
        assert!(sltg::lookup(&b[..len], &IID).is_none());
    }
    for (pos, v) in [
        (4, 65535),
        (10, 0),
        (50, 2),
        (48, 24),
        (BODY + 2, 0),
        (BODY + 24, 22),
        (BODY + 4, 0xfffe),
        (BODY + 14, 55),
        (BODY + 50, 0xffff),
        (BODY + 20, 32),
        (BODY + 20, 30),
        (BODY + 20, 36),
        (TAIL, 2049),
        (LIB + 16, 3),
        (LIB + 110, 2),
        (LIB + 158, 1),
    ] {
        let mut bad = b.clone();
        w(&mut bad, pos, v);
        assert!(sltg::lookup(&bad, &IID).is_none(), "offset {pos}");
    }
}
#[test]
fn mutation_remains_bounded() {
    let mut b = fixture();
    for i in 0..b.len() {
        b[i] ^= 255;
        let _ = sltg::lookup(&b, &IID);
        b[i] ^= 255;
    }
}

#[test]
fn dual_flag_publishes_dispatch_even_with_an_interface_directory_entry() {
    let mut b = fixture();
    w(&mut b, LIB + 156, 3);
    assert_eq!(sltg::lookup(&b, &IID).unwrap().kind, 4);
    w(&mut b, TYPE + 26, 0x1100 << 3);
    assert_eq!(sltg::lookup(&b, &IID).unwrap().kind, 3);
    w(&mut b, LIB + 156, 4);
    assert!(sltg::lookup(&b, &IID).is_none());
}

#[test]
fn void_valid_only_as_result_or_behind_pointer() {
    let mut b = fixture();
    w(&mut b, BODY + 46, 24);
    assert!(sltg::lookup(&b, &IID).is_none());
    w(&mut b, BODY + 46, 0xe00 | 24);
    w(&mut b, BODY + 18, 24);
    let t = sltg::lookup(&b, &IID).unwrap();
    let f = &t.methods[0];
    assert_eq!(f.arguments[0].stack_bytes, Some(4));
    assert_eq!(f.result.stack_bytes, Some(0));
    w(&mut b, BODY + 52, 0x4080 | 24);
    assert!(sltg::lookup(&b, &IID).is_none());
}

#[test]
fn local_input_interface_uses_its_own_reference_table() {
    // ITest inherits IDispatch and takes itself as the second argument.
    let mut b = fixture();
    b.extend(br"*\G{00020430-0000-0000-C000-000000000046}#1.0#");
    let len = (b.len() - LIB) as u32;
    d(&mut b, 36, len);
    let mut table = vec![0; 79 + 16];
    table[0] = 0xdf;
    d(&mut table, 68, 16);
    for value in [br"*\R11*#4".as_slice(), br"*\Rffff*#0"] {
        table.extend((value.len() as u16).to_le_bytes());
        table.extend(value);
    }
    table.push(0xdf);
    let mut base = vec![0; 22];
    w(&mut base, 0, 0x4a);
    w(&mut base, 2, 0xffff);
    w(&mut b, BODY + 2, 44);
    w(&mut b, BODY + 14, 66);
    w(&mut b, BODY + 50, 74);
    w(&mut b, BODY + 52, 0xe1d);
    w(&mut b, BODY + 54, 4);
    w(&mut b, TAIL + 4, 1);
    w(&mut b, TAIL + 8, 22);
    d(&mut b, BODY - 4, 78);
    d(&mut b, TYPE + 2, 34);
    d(&mut b, TYPE + 10, (34 + table.len()) as u32);
    d(&mut b, 44, (LIB - TYPE + table.len() + base.len()) as u32);
    let arg = BODY + 52 + table.len() + base.len();
    b.splice(BODY..BODY, base);
    b.splice(TYPE + 34..TYPE + 34, table);
    let resolve = |b: &[u8]| sltg::parameter_iid(b, &IID, 7, 1);
    assert_eq!(resolve(&b), Some(IID));
    assert!(sltg::lookup_local(&b, &IID).unwrap().results.is_empty());
    assert_eq!(sltg::parameter_iid(&b, &IID, 7, 0), None);
    assert_eq!(sltg::parameter_iid(&b, &IID, 8, 1), None);
    assert_eq!(sltg::parameter_iid(&b, &IID, 7, usize::MAX), None);
    for href in [0, 1, 5, 8, 0xfffc] {
        w(&mut b, arg + 2, href);
        assert_eq!(resolve(&b), None);
    }
    w(&mut b, arg + 2, 4);
    for vt in [29, 0x4e1d, 0x8e1d, 0xe03] {
        w(&mut b, arg, vt);
        assert_eq!(resolve(&b), None);
    }
}
