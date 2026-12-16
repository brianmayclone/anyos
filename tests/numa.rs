//! rustc --edition 2021 --test tests/numa.rs -o build/numa-test && build/numa-test
extern crate alloc;
#[path = "../kernel/src/memory/numa/topology.rs"]
mod topology;
use topology::Topology;

fn finish(mut b: Vec<u8>, sig: &[u8; 4]) -> Vec<u8> {
    let len = b.len() as u32;
    b[..4].copy_from_slice(sig);
    b[4..8].copy_from_slice(&len.to_le_bytes());
    b[8] = 3;
    b[9] = 0;
    b[9] = 0u8.wrapping_sub(b.iter().fold(0u8, |a, b| a.wrapping_add(*b)));
    b
}
fn ram(domain: u32, base: u64, len: u64) -> [u8; 40] {
    let mut b = [0; 40];
    b[0] = 1;
    b[1] = 40;
    b[28] = 1;
    b[2..6].copy_from_slice(&domain.to_le_bytes());
    b[8..16].copy_from_slice(&base.to_le_bytes());
    b[16..24].copy_from_slice(&len.to_le_bytes());
    b
}
fn srat() -> Vec<u8> {
    let mut b = vec![0; 48];
    b.extend([0, 16, 2, 63, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    b.extend([0, 16, 1, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    b.extend([
        2, 24, 0, 0, 0, 0, 0, 0, 255, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    b.extend(ram(0, 1 << 40, 1 << 30));
    b.extend(ram(2, 0, 1 << 31));
    finish(b, b"SRAT")
}

#[test]
fn sparse_domains_and_high_addresses() {
    let mut t = Topology::from_srat(&srat()).unwrap();
    assert_eq!(t.count(), 2);
    assert_eq!(t.cpu_node(63), Some(0));
    assert_eq!(t.cpu_node(33), None);
    assert_eq!(t.cpu_node(511), Some(1));
    assert_eq!(t.memory_node(0), Some(0));
    assert_eq!(t.memory_node(1 << 31), None);
    assert_eq!(t.memory_node(1 << 40), Some(1));
    assert_eq!(t.memory_node((1 << 40) + (1 << 30)), None);
    assert_eq!(t.distance(0, 1), 20);
    let mut slit = vec![0; 44];
    slit[36] = 3;
    slit.extend([10, 25, 30, 25, 10, 20, 28, 21, 10]);
    let mut table = finish(slit, b"SLIT");
    t.set_slit(&table).unwrap();
    assert_eq!(
        (t.distance(0, 0), t.distance(0, 1), t.distance(1, 0)),
        (10, 28, 30)
    );
    table[36..44].fill(255);
    assert!(t.set_slit(&finish(table, b"SLIT")).is_none());
    assert_eq!(t.distance(1, 0), 30);
}

#[test]
fn invalid_topology_is_ignored() {
    let b = srat();
    for cut in 0..b.len() {
        assert!(Topology::from_srat(&b[..cut]).is_none());
    }
    for entry in [
        vec![1, 0],
        vec![2, 23],
        ram(2, u64::MAX, 1).to_vec(),
        ram(0, 0, 4096).to_vec(),
    ] {
        let mut bad = b.clone();
        bad.extend(entry);
        assert!(Topology::from_srat(&finish(bad, b"SRAT")).is_none());
    }
    let mut bad = b;
    bad[9] ^= 1;
    assert!(Topology::from_srat(&bad).is_none());
}

#[test]
fn mixed_arena_is_never_promoted_to_a_local_arena() {
    let mut b = srat();
    b.extend(ram(0, 1 << 31, 1 << 30));
    let t = Topology::from_srat(&finish(b, b"SRAT")).unwrap();
    assert_eq!(t.section_node(0, 1 << 31), Some(0));
    assert_eq!(t.section_node(1 << 31, 3 << 30), Some(1));
    assert_eq!(t.section_node(1 << 30, 3 << 30), None);
    assert_eq!(t.section_node(4 << 30, 5 << 30), None);
}
