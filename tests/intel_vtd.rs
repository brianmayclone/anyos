//! rustc --edition 2021 --test tests/intel_vtd.rs
#[path = "../kernel/src/arch/x86/vtd/layout.rs"]
mod layout;
use layout::*;

const NIC: u8 = 3 << 3;
const DISK: u8 = (31 << 3) | 2;
const ROOT: u64 = 0x9000;

fn finish(mut data: Vec<u8>) -> Vec<u8> {
    let len = (data.len() as u32).to_le_bytes();
    data[4..8].copy_from_slice(&len);
    data[9] = 0;
    data[9] = data.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
    data
}

fn table(all: bool) -> Vec<u8> {
    let mut d = vec![0; 48];
    d[..4].copy_from_slice(b"DMAR");
    d[36] = 47;
    d.extend_from_slice(&[0, 0, if all { 24 } else { 40 }, 0, all as u8, 0, 0, 0]);
    d.extend_from_slice(&0xfed9_0000u64.to_le_bytes());
    d.extend_from_slice(&[3, 8, 0, 0, 0, 255, 31, 0]);
    if !all {
        d.extend_from_slice(&[1, 8, 0, 0, 0, 0, 3, 0]);
        d.extend_from_slice(&[1, 8, 0, 0, 0, 0, 31, 2]);
    }
    finish(d)
}

#[test]
fn rejects_partial_or_ambiguous_dmar() {
    let d = table(true);
    for n in 0..d.len() {
        assert!(parse(&d[..n]).is_err());
    }
    let mut broken = d.clone();
    broken[36] -= 1;
    assert!(parse(&broken).is_err());
    for (offset, value) in [
        (36, 255),
        (50, 0),
        (50, 23),
        (54, 1),
        (56, 1),
        (65, 0),
        (65, 9),
    ] {
        let mut malformed = d.clone();
        malformed[offset] = value;
        assert!(parse(&finish(malformed)).is_err());
    }
    let mut duplicate = d.clone();
    duplicate.extend_from_slice(&d[48..]);
    assert!(parse(&finish(duplicate)).is_err());
    let mut with_rmrr = d;
    with_rmrr.extend_from_slice(&[1, 0, 24, 0]);
    with_rmrr.extend_from_slice(&[0; 20]);
    assert!(parse(&finish(with_rmrr)).is_err());
}

#[test]
fn checks_exact_requester_scope() {
    let scoped = table(false);
    let u = parse(&scoped).unwrap();
    assert!(u.covers(NIC) && u.covers(DISK));
    assert!(!u.covers(NIC + 1));
    assert!(parse(&table(true)).unwrap().covers(NIC + 1));
    for (offset, value) in [(72, 2), (77, 1), (78, 32), (79, 8), (52, 1)] {
        let mut d = scoped.clone();
        d[offset] = value;
        assert!(parse(&finish(d)).is_err());
    }
}

fn caps(width: u64) -> Capabilities {
    Capabilities::new(0x10, width << 8, 0xf40).unwrap()
}

#[test]
fn requires_supported_legacy_invalidation_and_pass_through() {
    let c = caps(6);
    assert_eq!(c.iotlb, 0xf8);
    assert!(c.flush_tables);
    assert_eq!(c.aw, 2);
    assert_eq!(c.drain, 0);
    let c = Capabilities::new(0x20, (3 << 54) | (2 << 8), 0xf41).unwrap();
    assert!(!c.flush_tables);
    assert_eq!(c.aw, 1);
    assert_eq!(c.drain, 3 << 48);
    for (v, cap, ecap) in [
        (0, 512, 0xf40),
        (0x60, 512, 0xf40),
        (16, 0, 0xf40),
        (16, 512, 0xf00),
        (16, 512, 0x140),
        (16, 512, 0x10040),
    ] {
        assert!(Capabilities::new(v, cap, ecap).is_err());
    }
}

fn pt() -> Tables {
    Tables([[0; 512]; PAGES])
}

// Walk the physical pointers written into the tables, independently of
// the kernel's builder. Check upstream permission bits at every level.
fn walk(t: &Tables, iova: u64, rid: u8, write: bool) -> Option<u64> {
    let at = |ptr: u64| &t.0[((ptr & !4095) - ROOT) as usize / 4096];
    let root = t.0[0][0];
    assert_eq!(root & 4095, 1);
    let ctx = at(root);
    let mut next = ctx[2 * rid as usize];
    if next & 1 == 0 {
        return None;
    }
    if next & 12 == 8 {
        return Some(iova);
    }
    let high = ctx[2 * rid as usize + 1];
    assert_eq!(high >> 8, 2);
    let levels = (high & 7) + 2;
    for level in (0..levels).rev() {
        next = at(next)[((iova >> (12 + 9 * level)) & 511) as usize];
        if next & (1 << write as u8) == 0 {
            return None;
        }
    }
    Some((next & !4095) | (iova & 4095))
}

#[test]
fn translates_only_the_nic_ring_and_packet_pages() {
    for width in [2, 6] {
        let mut t = pt();
        let mut found = [false; 256];
        found[NIC as usize] = true;
        found[DISK as usize] = true;
        let pages = (0..514u64).map(|p| {
            (
                0x400000 + p * 8192,
                match p {
                    0 | 257 => Access::ReadWrite,
                    1..=256 => Access::Write,
                    _ => Access::Read,
                },
            )
        });
        let n = t
            .populate(
                ROOT,
                parse(&table(false)).unwrap(),
                caps(width),
                NIC,
                &found,
                pages,
            )
            .unwrap();
        assert_eq!(n, 514);
        for i in 0..514 {
            for w in [true, false] {
                let allowed = i == 0 || i == 257 || (w && i <= 256) || (!w && i > 257);
                assert_eq!(
                    walk(&t, BASE + i * 4096 + 17, NIC, w),
                    allowed.then_some(0x400000 + i * 8192 + 17)
                );
            }
        }
        for iova in [ROOT, 0x400000, BASE - 1, BASE + 514 * 4096, BASE + 0x400000] {
            assert_eq!(walk(&t, iova, NIC, true), None);
            assert_eq!(walk(&t, iova, NIC, false), None);
            assert_eq!(walk(&t, iova, DISK, true), Some(iova));
            assert_eq!(walk(&t, iova, NIC + 1, false), None);
        }
    }
}

#[test]
fn rejects_bad_pages_and_out_of_scope_devices() {
    let u = parse(&table(false)).unwrap();
    let found = [true; 256];
    for frame in [0, ROOT, ROOT + 4096, 123, 1 << 48, u.registers] {
        assert!(pt()
            .populate(
                ROOT,
                u,
                caps(2),
                NIC,
                &found,
                [(frame, Access::Read)].into_iter()
            )
            .is_err());
    }
    let pages = || (0..1025u64).map(|i| (0x100000 + i * 4096, Access::Read));
    assert!(pt()
        .populate(ROOT, u, caps(2), NIC, &found, pages())
        .is_err());
    assert!(pt()
        .populate(ROOT, u, caps(2), NIC, &found, pages().take(0))
        .is_err());
    assert!(pt()
        .populate(ROOT, u, caps(2), NIC + 1, &found, pages().take(1))
        .is_err());
}
