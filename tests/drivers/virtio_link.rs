//! rustc --edition 2021 --test tests/drivers/virtio_link.rs
//! Model the carrier register and inject an interrupt during its read.
#[path = "../../kernel/src/drivers/network/virtio_net/link.rs"]
mod link;
use link::Link;

const CFG: u64 = 0x1_2000_0000;
const HZ: u32 = 250;

fn unexpected(addr: u64) -> u16 {
    panic!("unexpected register read at {addr:#x}")
}

#[test]
fn queue_interrupts_do_not_poll_and_config_changes_survive_a_read() {
    for isr in [2, 3] {
        let link = Link::new();
        link.try_access().unwrap().configure(true, CFG, |addr| {
            assert_eq!(addr, CFG + 6);
            1
        });
        assert!(link.up());
        link.refresh(1, HZ, |_| 0);
        assert!(!link.up());
        link.interrupt(1);
        link.refresh(2, HZ, unexpected);
        link.interrupt(isr);
        assert!(!link.up());
        link.refresh(3, HZ, |addr| {
            assert_eq!(addr, CFG + 6);
            link.interrupt(isr);
            1
        });
        assert!(link.up());
        link.refresh(4, HZ, |_| 0);
        assert!(!link.up());
        link.refresh(5, HZ, unexpected);
    }
}

#[test]
fn missed_interrupt_is_recovered_after_one_second_across_tick_wrap() {
    let link = Link::new();
    link.try_access().unwrap().configure(true, CFG, |_| 0);
    let start = u32::MAX - 30;
    link.refresh(start, HZ, |_| 1);
    assert!(link.up());
    link.refresh(start.wrapping_add(HZ - 1), HZ, unexpected);
    link.refresh(start.wrapping_add(HZ), HZ, |_| 0);
    assert!(!link.up());
    link.refresh(start.wrapping_add(HZ + 1), HZ, unexpected);
}

#[test]
fn removal_can_retry_after_the_read_and_restart_uses_the_new_address() {
    let link = Link::new();
    link.try_access().unwrap().configure(true, CFG, |_| 1);
    link.refresh(1, HZ, |_| {
        assert!(link.up());
        assert!(link.try_access().is_none());
        0
    });
    assert!(!link.up());
    link.interrupt(2);
    link.refresh(2, HZ, |_| 1);
    assert!(link.up());
    link.try_access().unwrap().disable();
    assert!(!link.up());
    link.interrupt(3);
    link.refresh(500, HZ, unexpected);
    let next = CFG + 0x1000;
    link.try_access().unwrap().configure(true, next, |addr| {
        assert_eq!(addr, next + 6);
        1
    });
    assert!(link.up());
    link.refresh(501, HZ, |addr| {
        assert_eq!(addr, next + 6);
        0
    });
    assert!(!link.up());
}

#[test]
fn missing_feature_means_up_but_missing_config_and_invalid_status_mean_down() {
    let link = Link::new();
    assert!(!link.up());
    link.try_access().unwrap().configure(false, 0, unexpected);
    assert!(link.up());
    link.interrupt(2);
    link.refresh(HZ, HZ, unexpected);
    assert!(link.up());
    link.try_access().unwrap().configure(true, 0, unexpected);
    assert!(!link.up());
    link.refresh(2 * HZ, HZ, unexpected);
    link.try_access().unwrap().configure(true, CFG, |_| u16::MAX);
    assert!(!link.up());
    link.refresh(2 * HZ + 1, HZ, |_| 3);
    assert!(link.up());
    link.interrupt(2);
    link.refresh(2 * HZ + 2, HZ, |_| u16::MAX);
    assert!(!link.up());
}
