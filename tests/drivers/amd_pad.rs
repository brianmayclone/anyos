#[path = "../../drivers/input/amd_pad.rs"]
mod amd;
use amd::{Arbiter, Doorbell};
use std::cell::RefCell;
use std::collections::VecDeque;
const READY: u32 = 1 << 31;

struct Fake<'a> {
    replies: VecDeque<u32>,
    log: &'a RefCell<Vec<&'static str>>,
}
impl Doorbell for Fake<'_> {
    fn status(&mut self) -> u32 {
        self.replies.pop_front().unwrap_or(0)
    }
    fn issue(&mut self, release: bool) {
        self.log
            .borrow_mut()
            .push(if release { "release" } else { "request" });
    }
    fn pause(&mut self) {}
}

#[test]
fn pin_not_irq_and_no_control_registers() {
    assert_eq!(amd::pin_offset(67, 0x300), Some(0x60c));
    for pin in [63, 190, 191, 192, 256, u16::MAX] {
        assert_eq!(amd::pin_offset(pin, 0x300), None);
    }
    assert_eq!(amd::pin_offset(67, 268), None);
    assert_eq!(amd::pin_offset(67, 0x400), Some(0x60c));
    for pin in [190, 191, 192, 255, 256] {
        assert_eq!(amd::pin_offset(pin, 0x400), None);
    }
    assert_eq!(amd::asserted(0, false), Some(true));
    assert_eq!(amd::asserted(1 << 16, false), Some(false));
    assert_eq!(amd::asserted(0, true), Some(false));
    assert_eq!(amd::asserted(1 << 16, true), Some(true));
    for v in [u32::MAX, 1 << 23, 1 << 25] {
        assert_eq!(amd::asserted(v, false), None);
        assert_eq!(amd::asserted(v, true), None);
    }
}
#[test]
fn busy_then_granted_releases_even_on_transfer_error() {
    let log = RefCell::new(vec![]);
    let mut a = Arbiter::new(Fake {
        log: &log,
        replies: [READY, READY | 1, READY, 0, READY, READY, READY].into(),
    });
    assert!(!a.transfer(|| {
        log.borrow_mut().push("read");
        false
    }));
    assert_eq!(*log.borrow(), ["request", "request", "read", "release"]);
}
#[test]
fn no_access_after_timeout_recovery_or_denial() {
    for replies in [
        vec![],
        vec![u32::MAX],
        vec![READY],
        vec![READY, READY | 3],
        vec![READY, READY | 1].repeat(4),
    ] {
        let log = RefCell::new(vec![]);
        let mut a = Arbiter::new(Fake {
            log: &log,
            replies: replies.into(),
        });
        assert!(!a.transfer(|| panic!()));
        assert!(!a.transfer(|| panic!()));
        assert!(log.borrow().len() <= 4);
    }
}
#[test]
fn lost_release_blocks_cleanup_command() {
    let log = RefCell::new(vec![]);
    let mut a = Arbiter::new(Fake {
        log: &log,
        replies: [READY, READY, READY].into(),
    });
    assert!(!a.transfer(|| true));
    assert!(!a.transfer(|| panic!()));
    assert_eq!(*log.borrow(), ["request", "release"]);
}
#[test]
fn success_requires_confirmed_release() {
    let log = RefCell::new(vec![]);
    let mut a = Arbiter::new(Fake {
        log: &log,
        replies: [READY; 8].into(),
    });
    for _ in 0..2 {
        assert!(a.transfer(|| true))
    }
    assert_eq!(*log.borrow(), ["request", "release", "request", "release"]);
}

#[test]
fn psp_register_page_masks_bar_type() {
    assert_eq!(amd::platform_page(0xf8000000, u32::MAX), Some(0xf8010000));
    assert_eq!(amd::platform_page(0xf8000004, 1), Some(0x1f8010000));
    for low in [0, 4, u32::MAX, 0xf8000001, 0xf8000002, 0xf8004004] {
        assert_eq!(amd::platform_page(low, 0), None);
    }
    assert_eq!(amd::platform_page(4, 0x100000), None);
}

#[test]
fn mailbox_requires_ownership_and_preserves_errors() {
    assert_eq!(amd::mailbox_reply(4096, 4096, READY, 0), READY);
    assert_eq!(amd::mailbox_reply(4096, 4096, READY, 1), READY | 1);
    assert_eq!(amd::mailbox_reply(4096, 4096, READY | 3, 0), READY | 3);
    for status in [READY | 256, READY | (1 << 30), u32::MAX] {
        assert_eq!(amd::mailbox_reply(4096, 4096, status, 0), u32::MAX);
    }
    assert_eq!(amd::mailbox_reply(4096, 8192, READY, 0), u32::MAX);
}
