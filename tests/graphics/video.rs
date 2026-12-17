//! Test the kernel's stream table without a device. These tiny NAL markers
//! test sequencing and buffer ownership only, never bitstream conformance.
extern crate alloc;
use libgpu_abi::{
    encode::*,
    video::{Caps, REQUIRED},
};
#[path = "../../kernel/src/drivers/gpu/video/sessions.rs"]
mod sessions;
use sessions::*;

fn adapter() -> Info {
    Info {
        pci_id: 0x13c0_1002,
        location: 12,
        backend: BACKEND_VCN,
        checks: CHIP_OK | IMAGE_OK,
        caps: Caps {
            flags: REQUIRED,
            max_width: 1920,
            max_height: 1088,
        },
    }
}

struct Recorder;
impl Codec for Recorder {
    fn submit(
        &mut self,
        pixels: &[u32],
        stride: usize,
        key: bool,
        out: &mut [u8],
    ) -> Option<usize> {
        assert_eq!(pixels.len() % stride, 0);
        let packet: &[u8] = if key {
            &[0, 0, 1, 7, 0x80, 0, 0, 1, 8, 0x80, 0, 0, 1, 5, 0x80]
        } else {
            &[0, 0, 1, 1, 0x80]
        };
        out[..packet.len()].copy_from_slice(packet);
        Some(packet.len())
    }
}
fn factory() -> Open {
    Box::new(|_| Some(Box::new(Recorder)))
}

#[test]
fn format_and_fixed_limits() {
    let a = adapter();
    assert_eq!(Info::from_bytes(&a.bytes()), Some(a));
    let diagnostics = Info { checks: CHECK_MASK, caps: Caps::default(), ..a };
    assert_eq!(Info::from_bytes(&diagnostics.bytes()), Some(diagnostics));
    assert!(!diagnostics.caps.supports(16, 16));
    let unknown = Info { checks: CHECK_MASK + 1, ..a };
    assert_eq!(Info::from_bytes(&unknown.bytes()), None);
    let mut invalid = a.bytes();
    invalid[0] += 1;
    assert_eq!(Info::from_bytes(&invalid), None);
    assert_eq!(Shape::new(4096, 2160).unwrap().pixels(), 4096 * 2160);
    for (w, h) in [
        (0, 16),
        (16, 0),
        (4096, 2176),
        (15, 16),
        (u32::MAX, u32::MAX),
    ] {
        assert!(Shape::new(w, h).is_none());
    }
}

#[test]
fn requires_a_live_queue_and_annex_b_headers() {
    let a = adapter();
    let mut table = Registry::new();
    assert!(!table.attach(a, Box::new(|_| None)));
    struct Bad;
    impl Codec for Bad {
        fn submit(&mut self, _: &[u32], _: usize, _: bool, out: &mut [u8]) -> Option<usize> {
            out[..5].copy_from_slice(&[0, 0, 1, 5, 0x80]);
            Some(5)
        }
    }
    assert!(!table.attach(a, Box::new(|_| Some(Box::new(Bad)))));
    assert_eq!(table.caps(a.pci_id, a.location), Caps::default());
    assert!(table.attach(a, factory()));
    assert!(!table.attach(a, factory()));
    assert_eq!(table.caps(a.pci_id, a.location), a.caps);
    assert_eq!(table.caps(a.pci_id, a.location + 1), Caps::default());
}

#[test]
fn owner_isolation_and_session_teardown() {
    let mut table = Registry::new();
    let a = adapter();
    assert!(table.attach(a, factory()));
    let shape = Shape::new(320, 240).unwrap();
    let capacity = shape.max_packet();
    assert!(table.open(0, a.location, shape).is_none());
    assert!(table
        .open(1, a.location, Shape::new(2048, 1024).unwrap())
        .is_none());
    let id = table.open(1, a.location, shape).unwrap();
    assert!(table.open(1, a.location, shape).is_none());
    assert!(!table.close(2, id));
    assert!(table.take(2, id, capacity).is_none());
    assert!(table.take(1, id, capacity - 1).is_none());
    let mut active = table.take(1, id, capacity).unwrap();
    assert!(table.take(1, id, capacity).is_none());
    assert_eq!(active.encode(false).unwrap()[3], 7);
    assert_eq!(active.encode(false).unwrap()[3], 1);
    assert_eq!(active.encode(true).unwrap()[3], 7);
    assert!(table.put(1, id, active));
    let second = table.open(2, a.location, shape).unwrap();
    let stale = table.take(1, id, capacity).unwrap();
    table.release(1);
    assert!(!table.put(1, id, stale));
    assert!(table.close(2, second));
    assert!(!table.close(2, second));
    assert_ne!(table.open(1, a.location, shape), Some(id));
}
