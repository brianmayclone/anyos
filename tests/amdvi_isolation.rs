//! rustc --edition 2021 --test tests/amdvi_isolation.rs
extern crate alloc;
#[path = "../kernel/src/arch/x86/amdvi/isolation.rs"]
mod isolation;
#[path = "../kernel/src/arch/x86/amdvi/ivrs.rs"]
mod ivrs;
use isolation::*;
fn link(bytes: &[u32]) -> ivrs::Result<Link> {
    inspect(|i| bytes[i as usize / 4])
}
fn config(root: bool) -> Vec<u32> {
    let mut m = vec![0; 1024];
    m[1] = 1 << 20;
    m[0x34 / 4] = 0x70;
    m[0x70 / 4] = 0x4005;
    m[0x40 / 4] = 0x10 | (2 << 16) | if root { 4 << 20 } else { 0 };
    m[64] = 0x1000d;
    m[65] = 0x1d001d;
    m
}
#[test]
fn root_acs_and_peer_policy() {
    let root = link(&config(true)).unwrap();
    let mut gpu = config(false);
    gpu[65] = 0;
    assert_eq!(blocked(root, link(&gpu).unwrap(), 0x5e), Ok(0));
    gpu[64] = 0;
    assert_eq!(blocked(root, link(&gpu).unwrap(), 2), Ok(2));
    for v in [0x1c001d, 0x1d0019, 0x5d005d, 0] {
        let mut r = config(true);
        r[65] = v;
        assert!(blocked(link(&r).unwrap(), link(&gpu).unwrap(), 2).is_err());
    }
}
#[test]
fn previously_active_devices_refused() {
    let root = link(&config(true)).unwrap();
    for (cap, idx, val) in [
        (0xf, 1, 1 << 31),
        (0x10, 2, 1),
        (0x13, 1, 1),
        (0x1b, 1, 1 << 16),
    ] {
        let mut gpu = config(false);
        gpu[64] |= 0x200 << 20;
        gpu[128] = 0x10000 | cap;
        gpu[128 + idx] = val;
        assert!(blocked(root, link(&gpu).unwrap(), 2).is_err());
    }
    for (i, v) in [(1, 4), (0x48 / 4, 1 << 21)] {
        let mut gpu = config(false);
        gpu[i] |= v;
        assert!(blocked(root, link(&gpu).unwrap(), 2).is_err());
    }
}
#[test]
fn malformed_capability_lists() {
    for (i, v) in [
        (0x70 / 4, 0x7005),
        (0x34 / 4, 0x39),
        (64, 0x1001000d),
        (64, 0xffc1000d),
        (64, u32::MAX),
        (64, 0x2021000d),
    ] {
        let mut m = config(true);
        m[i] = v;
        assert!(link(&m).is_err());
    }
}
#[test]
fn ecam_bus_stride() {
    let base = 0xe0000000;
    assert_eq!(ecam(base, 255, 0x0100), Ok(base + 0x100000));
    assert_eq!(ecam(base, 255, 0x0c06), Ok(base + 0xc06000));
    assert!(ecam(base, 11, 0xc00).is_err());
    assert!(ecam(0, 255, 0).is_err());
}
#[test]
fn private_config_if_supplied() {
    let Some(dir) = std::env::var_os("TEST_AMDVI_PCI") else {
        return;
    };
    for (bridge, gpu, siblings, expected) in [
        ("00:01.1", "01:00.0", 2, 2),
        ("00:08.1", "0c:00.0", 0x5e, 0),
    ] {
        let load = |s: &str| {
            let v = std::fs::read(std::path::Path::new(&dir).join(s)).unwrap();
            inspect(|n| u32::from_le_bytes(v[n as usize..][..4].try_into().unwrap())).unwrap()
        };
        let r = load(bridge);
        let mut g = load(gpu);
        assert!(blocked(r, g, siblings).is_err());
        g.busy = false;
        g.translations = false;
        assert_eq!(blocked(r, g, siblings), Ok(expected));
    }
}
