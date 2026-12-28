//! rustc --edition 2021 --test tests/compat/windows_msft.rs
//! Set WXE_TEST_LATE_TLB to late.tlb from build-pe-late.sh for its check.
//! Set WXE_TEST_ISBEW64_TLB to a private fixture path for the ignored check.
extern crate alloc;
#[path = "../../libs/libwxecore/src/automation_abi.rs"]
mod automation_abi;
#[path = "../../libs/libwxecore/src/msft.rs"]
mod msft;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/sltg.rs"]
mod sltg;
#[allow(dead_code)]
#[path = "../../libs/libwxecore/src/typelib.rs"]
mod typelib;

const IID: [u8; 16] = [0x51; 16];
const DIR: usize = 88;
const TYPE: usize = DIR + 15 * 16;
const GUID: usize = TYPE + 100;
const NAMES: usize = GUID + 24;
const DESC: usize = NAMES + 40;
const BODY: usize = DESC + 16;
const RECORD: usize = BODY + 4;

fn d(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

fn fixture() -> Vec<u8> {
    let mut b = vec![0; RECORD + 48 + 12];
    b[..4].copy_from_slice(b"MSFT");
    d(&mut b, 4, 0x10002);
    d(&mut b, 20, 0x41);
    d(&mut b, 32, 1);
    for (i, pos, size) in [(0, TYPE, 100), (5, GUID, 24), (7, NAMES, 40), (9, DESC, 16)] {
        d(&mut b, DIR + i * 16, pos as u32);
        d(&mut b, DIR + i * 16 + 4, size);
    }
    d(&mut b, TYPE, 4);
    d(&mut b, TYPE + 4, BODY as u32);
    d(&mut b, BODY, 48);
    d(&mut b, TYPE + 24, 1);
    d(&mut b, TYPE + 48, 0x1140);
    d(&mut b, TYPE + 76, 32 << 16 | 1);
    b[GUID..GUID + 16].copy_from_slice(&IID);
    for (off, s) in [(NAMES, "ITest"), (NAMES + 20, "Read")] {
        b[off + 8] = s.len() as u8;
        b[off + 12..off + 12 + s.len()].copy_from_slice(s.as_bytes());
    }
    d(&mut b, DESC, 26);
    d(&mut b, DESC + 4, 8);
    d(&mut b, DESC + 8, 26);
    d(&mut b, DESC + 12, 0x80080008);
    for (off, value) in [
        (0, 48),
        (4, 0x80190019),
        (12, 28),
        (16, 0x409),
        (20, 2),
        (24, 0x80030003),
        (32, 1),
        (36, 8),
        (44, 2),
        (48, 42),
        (52, 20),
        (56, 0),
    ] {
        d(&mut b, RECORD + off, value);
    }
    b
}

#[test]
fn dual_interface_preserves_abi() {
    let b = fixture();
    let info = msft::lookup(&b, &IID).unwrap();
    assert_eq!(
        (info.name, info.vtable_slots, info.kind, info.flags),
        ("ITest", 8, 4, 0x1140)
    );
    let m = &info.methods[0];
    assert_eq!(
        (m.name, m.slot, m.dispid, m.invoke, m.callconv),
        ("Read", Some(7), 42, 1, 4)
    );
    assert_eq!(
        m.arguments[0],
        sltg::Param {
            vt: 3,
            flags: 1,
            pointers: 0,
            stack_bytes: Some(4)
        }
    );
    assert_eq!(
        m.arguments[1],
        sltg::Param {
            vt: 8,
            flags: 2,
            pointers: 1,
            stack_bytes: Some(4)
        }
    );
    assert_eq!(automation_abi::encode(&IID, &info).unwrap().len(), 64);
}
#[test]
fn missing_iid_truncation_and_invalid_offsets_fail_closed() {
    let b = fixture();
    assert!(msft::lookup(&b, &[0; 16]).is_none());
    assert!(msft::lookup(&b, &[3; 16]).is_none());
    for end in 0..b.len() {
        assert!(msft::lookup(&b[..end], &IID).is_none(), "end {end}");
    }
    for (off, value) in [
        (4, 0),
        (20, 0x43),
        (32, u32::MAX),
        (84, 100),
        (DIR + 4, 0),
        (DIR + 5 * 16, TYPE as u32),
        (GUID + 16, 100),
        (TYPE + 44, 24),
        (TYPE + 52, u32::MAX),
        (TYPE + 24, 65535),
        (TYPE + 4, 0),
        (BODY, u32::MAX),
        (RECORD, 12),
        (RECORD + 12, 32),
        (RECORD + 16, 0x401),
        (RECORD + 20, 4),
        (RECORD + 36, 9),
        (RECORD + 36, 16),
        (DESC + 12, 0),
        (RECORD + 56, 4),
    ] {
        let mut invalid = b.clone();
        d(&mut invalid, off, value);
        assert!(msft::lookup(&invalid, &IID).is_none(), "bad offset {off}");
    }
}
fn two_records() -> Vec<u8> {
    let mut b = fixture();
    b.truncate(RECORD + 48);
    b.extend_from_within(RECORD..);
    d(&mut b, TYPE + 24, 2);
    d(&mut b, TYPE + 76, 36 << 16 | 1);
    d(&mut b, BODY, 96);
    d(&mut b, RECORD + 48, 0x10030);
    for n in [42u32, 43, 20, 20, 0, 48] {
        b.extend(n.to_le_bytes());
    }
    b
}

#[test]
fn repeated_vtable_slots_are_rejected() {
    let mut b = two_records();
    assert!(msft::lookup(&b, &IID).is_none());
    d(&mut b, RECORD + 48 + 12, 29);
    assert!(msft::lookup(&b, &IID).is_none());
    d(&mut b, RECORD + 48 + 12, 32);
    assert_eq!(msft::lookup(&b, &IID).unwrap().methods.len(), 2);
}

#[test]
fn only_low_bit_can_mark_a_slot() {
    let mut b = fixture();
    d(&mut b, RECORD + 12, 29);
    assert_eq!(msft::lookup(&b, &IID).unwrap().methods[0].slot, Some(7));
    for offset in [30, 31, 33] {
        d(&mut b, RECORD + 12, offset);
        assert!(msft::lookup(&b, &IID).is_none());
    }
}

#[test]
fn shared_name_requires_distinct_property_accessors_and_matching_dispid() {
    let mut b = two_records();
    d(&mut b, RECORD + 48 + 12, 32);
    d(&mut b, RECORD + 96 + 12, u32::MAX);
    for (first, second) in [(2, 4), (4, 2), (2, 8), (8, 2), (4, 8), (8, 4)] {
        d(&mut b, RECORD + 16, 0x401 | (first << 3));
        d(&mut b, RECORD + 48 + 16, 0x401 | (second << 3));
        d(&mut b, RECORD + 96 + 4, 43);
        assert!(msft::lookup(&b, &IID).is_none());
        d(&mut b, RECORD + 96 + 4, 42);
        let info = msft::lookup(&b, &IID).unwrap();
        assert_eq!(info.methods[1].name, "Read");
    }
    for (first, second) in [(1, 2), (2, 1), (2, 2), (4, 4), (8, 8)] {
        d(&mut b, RECORD + 16, 0x401 | (first << 3));
        d(&mut b, RECORD + 48 + 16, 0x401 | (second << 3));
        assert!(msft::lookup(&b, &IID).is_none());
    }
}
#[test]
#[ignore = "requires WXE_TEST_ISBEW64_TLB"]
fn real_installer_metadata() {
    let file = std::env::var_os("WXE_TEST_ISBEW64_TLB").unwrap();
    let b = std::fs::read(file).unwrap();
    let iid = [
        0x16, 0x51, 0x64, 0x36, 0x66, 0x77, 0xcf, 0x46, 0x82, 0x35, 0xb3, 0x63, 0xbd, 0xcb, 0xc5,
        0xf3,
    ];
    let info = msft::lookup(&b, &iid).unwrap();
    assert_eq!(
        (info.name, info.vtable_slots, info.methods.len()),
        ("IISBEW64Utils", 15, 8)
    );
    let m = &info.methods[6];
    assert_eq!((m.name, m.slot, m.dispid), ("GetWINSYSDIR32", Some(13), 7));
    assert_eq!(
        m.arguments,
        [sltg::Param {
            vt: 8,
            flags: 2,
            pointers: 1,
            stack_bytes: Some(4)
        }]
    );
    assert_eq!(automation_abi::encode(&iid, &info).unwrap().len(), 344);
}

/// IHeir of windows_late.idl: inherited methods, an enumeration as a LONG and
/// the interface behind a typed result.
#[test]
#[ignore = "requires WXE_TEST_LATE_TLB"]
fn inherited_methods_and_references() {
    let b = std::fs::read(std::env::var_os("WXE_TEST_LATE_TLB").unwrap()).unwrap();
    let iid = |n| {
        [
            n, 0x7a, 0x10, 0x5e, 0x1c, 0x93, 0x4b, 0x4d, 0x8f, 0x20, 0x6d, 0x51, 0x0a, 0x7e, 0xc3,
            0x02,
        ]
    };
    let (id, major, minor, _) = msft::library_summary(&b).unwrap();
    assert_eq!((id, major, minor), (iid(0x40), 1, 3));
    let (info, results) = msft::lookup_local(&b, &iid(0x42)).unwrap();
    let names: Vec<_> = info.methods.iter().map(|m| (m.slot.unwrap(), m.name)).collect();
    assert_eq!(
        names,
        [(7, "Title"), (8, "Join"), (9, "Bump"), (10, "Fail"), (11, "Self")]
    );
    assert_eq!(info.methods[1].arguments[2].vt, 3);
    assert_eq!(results, [(11, iid(0x42))]);
    // Without its base the table is incomplete.
    assert_eq!(msft::lookup(&b, &iid(0x42)).unwrap().methods.len(), 3);
    for end in 0..b.len() {
        let _ = msft::lookup_local(&b[..end], &iid(0x42));
    }
}
