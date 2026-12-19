//! rustc --edition 2021 --test tests/ahci_polled.rs -o build/ahci_polled && build/ahci_polled
//! Drive the kernel's single-slot DMA handoff with simulated completions.
//! No controller, VM or disk image is needed.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

const BOUNCE_BUF_SIZE: usize = 512 * 1024;
const PAGE: usize = 4096;
static WAITER: AtomicBool = AtomicBool::new(false);

mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            1
        }
        pub fn contention_backoff(_: &mut u32) {
            crate::WAITER.store(true, std::sync::atomic::Ordering::Release);
            std::thread::yield_now();
        }
    }
}

#[path = "../drivers/storage/ahci/polled_slot.rs"]
mod polled_slot;
use polled_slot::PolledSlot;

#[test]
fn same_port_cannot_reuse_table_or_bounce_during_io() {
    // Primary-HBA extra ports and secondary HBAs both use this protocol.
    let mut buffer = vec![0u8; BOUNCE_BUF_SIZE];
    let mut other_buffer = vec![0u8; BOUNCE_BUF_SIZE];
    let dma = buffer.as_mut_ptr() as usize;
    let slot = unsafe { PolledSlot::new(dma as u64) };
    let other = unsafe { PolledSlot::new(other_buffer.as_mut_ptr() as u64) };
    for kind in ["read", "write", "flush"] {
        WAITER.store(false, Ordering::Release);
        let done = AtomicBool::new(false);
        let (ready, rx) = sync_channel(0);
        thread::scope(|s| {
            let first = s.spawn(|| {
                let mut out = [0u8; PAGE];
                assert!(slot.read(&mut out, || {
                    // The disk has delivered a swap page. Pause before the
                    // driver copies it out, and submit another I/O operation.
                    unsafe { std::ptr::write_bytes(dma as *mut u8, 0x43, PAGE) };
                    ready.send(()).unwrap();
                    let deadline = Instant::now() + Duration::from_secs(3);
                    while !WAITER.load(Ordering::Acquire) && !done.load(Ordering::Acquire) {
                        assert!(Instant::now() < deadline, "no competing request");
                        thread::yield_now();
                    }
                    assert!(
                        WAITER.load(Ordering::Acquire),
                        "concurrent {kind} bypassed the slot"
                    );
                    true
                }));
                assert!(
                    out.iter().all(|&b| b == 0x43),
                    "corrupted first read during {kind}"
                );
            });
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(other.flush(|| true), "another port must still progress");
            assert!(!WAITER.load(Ordering::Acquire));
            match kind {
                "read" => {
                    let mut out = [0u8; PAGE];
                    assert!(slot.read(&mut out, || {
                        unsafe { std::ptr::write_bytes(dma as *mut u8, 0x71, PAGE) };
                        true
                    }));
                    assert!(out.iter().all(|&b| b == 0x71));
                }
                "write" => assert!(slot.write_checked(
                    &[0x59; PAGE],
                    || true,
                    || {
                        unsafe { std::slice::from_raw_parts(dma as *const u8, PAGE) }
                            .iter()
                            .all(|&b| b == 0x59)
                    }
                )),
                "flush" => assert!(slot.flush(|| true)),
                _ => unreachable!(),
            }
            done.store(true, Ordering::Release);
            first.join().unwrap();
        });
    }

    // Failed commands must release the slot and leave the destination intact.
    let mut out = [0xc3; PAGE];
    assert!(!slot.read(&mut out, || false));
    assert_eq!(out, [0xc3; PAGE]);
    assert!(!slot.write_checked(&out, || true, || false));
    assert!(!slot.flush(|| false));
    assert!(slot.flush(|| true));
    let mut too_large = vec![0; BOUNCE_BUF_SIZE + 1];
    assert!(!slot.read(&mut too_large, || unreachable!()));
    assert!(!slot.write_checked(&too_large, || true, || unreachable!()));
}

#[test]
fn retired_write_cannot_touch_dma_buffer() {
    let mut buffer = vec![0x5au8; BOUNCE_BUF_SIZE];
    let slot = unsafe { PolledSlot::new(buffer.as_mut_ptr() as u64) };
    assert!(!slot.write_checked(&[0x42; PAGE], || false, || unreachable!()));
    assert_eq!(&buffer[..PAGE], &[0x5a; PAGE]);
}
