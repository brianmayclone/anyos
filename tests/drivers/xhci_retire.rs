// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_retire.rs
//! Simulate command replies after the thread that gave up a slot has left.

#[allow(dead_code)]
#[path = "../../drivers/usb/xhci/commands.rs"]
mod commands;
#[path = "../../drivers/usb/xhci/retire.rs"]
mod retire;

mod talk {
    pub const COMMAND_MS: u64 = 5000;

    pub struct Wait {
        pub elapsed: u64,
    }
    impl Wait {
        pub fn new() -> Self {
            Self { elapsed: 0 }
        }

        pub fn polled(&self, limit: u64) -> bool {
            self.elapsed >= limit
        }
    }
}

type ResultHC<T> = Result<T, &'static str>;
const HALTED: &str = "xHCI: halted";
const TRB_DISABLE_SLOT: u32 = 10;
const CC_SUCCESS: u8 = 1;

struct Slot {
    attachment: u64,
    id: u8,
    addr: u8,
    disabling: Option<(commands::Ticket, talk::Wait)>,
}

#[derive(Default)]
struct Dcbaa(Vec<usize>);

impl Dcbaa {
    fn put64(&mut self, offset: usize, value: u64) {
        assert_eq!(value, 0);
        self.0.push(offset);
    }
}

#[derive(Default)]
struct XhciController {
    slots: Vec<Slot>,
    commands: commands::Commands,
    dcbaa: Dcbaa,
    sent: Vec<(u8, u64)>,
    halted: bool,
    aborts: usize,
    synchronous: Option<u8>,
}

impl XhciController {
    fn new(ids: &[u8]) -> Self {
        let slots = ids
            .iter()
            .map(|&id| Slot {
                id,
                attachment: 100 + u64::from(id),
                addr: id + 20,
                disabling: None,
            })
            .collect();
        Self {
            slots,
            ..Self::default()
        }
    }

    fn command(&mut self, kind: u32, id: u8, param: u64) -> ResultHC<u8> {
        assert_eq!((kind, id, param), (TRB_DISABLE_SLOT, 5, 0));
        self.synchronous.ok_or("no reply")
    }

    fn send(&mut self, ctrl: u32, param: u64, owner: u32) -> ResultHC<commands::Ticket> {
        assert_eq!(
            (ctrl & 0x00ff_ffff, param, owner),
            (TRB_DISABLE_SLOT << 10, 0, 0)
        );
        let entry = 0x1000 + self.sent.len() as u64 * 16;
        let ticket = self
            .commands
            .expect(entry, owner)
            .ok_or("command table full")?;
        self.sent.push(((ctrl >> 24) as u8, entry));
        Ok(ticket)
    }

    fn switch_off(&mut self, _: &str) {
        self.halted = true;
    }

    fn take_back(&mut self, limit: u64) {
        assert_eq!(limit, talk::COMMAND_MS);
        self.aborts += 1;
    }

    fn reply(&mut self, index: usize) {
        let (id, entry) = self.sent[index];
        self.commands.complete(entry, CC_SUCCESS, id);
    }
}

#[test]
fn polling_finishes_after_caller_exit_and_preserves_a_live_neighbor() {
    let mut ctrl = XhciController::new(&[5, 9]);
    ctrl.begin_disable(0).unwrap();
    assert_eq!(ctrl.sent, [(5, 0x1000)]);
    assert_eq!(ctrl.slots[0].addr, 0);
    assert!(ctrl.commands.waiters().iter().all(Option::is_none));
    ctrl.collect_disabled().unwrap();
    assert!(ctrl.dcbaa.0.is_empty());
    assert_eq!(ctrl.slots.len(), 2);
    assert!(ctrl.commands.expect(0x1000, 42).is_none());
    ctrl.reply(0);
    ctrl.collect_disabled().unwrap();
    ctrl.collect_disabled().unwrap();
    assert_eq!(ctrl.dcbaa.0, [5 * 8]);
    assert_eq!(ctrl.slots.len(), 1);
    assert_eq!((ctrl.slots[0].id, ctrl.slots[0].addr), (9, 29));
    assert!(ctrl.commands.expect(0x1000, 42).is_some());
    assert!(!ctrl.halted);
}

#[test]
fn simultaneous_replies_do_not_skip_the_slot_moved_by_removal() {
    let mut ctrl = XhciController::new(&[3, 5, 7]);
    for idx in 0..3 {
        ctrl.begin_disable(idx).unwrap();
    }
    ctrl.reply(2);
    ctrl.reply(0);
    ctrl.collect_disabled().unwrap();
    ctrl.dcbaa.0.sort_unstable();
    assert_eq!(ctrl.dcbaa.0, [3 * 8, 7 * 8]);
    assert_eq!(ctrl.slots.len(), 1);
    assert_eq!(ctrl.slots[0].id, 5);
    ctrl.reply(1);
    ctrl.collect_disabled().unwrap();
    assert!(ctrl.slots.is_empty());
    assert_eq!(ctrl.dcbaa.0.last(), Some(&40));
}

#[test]
fn timeout_requests_abort_and_keeps_context_until_a_reply() {
    let mut ctrl = XhciController::new(&[6]);
    ctrl.begin_disable(0).unwrap();
    ctrl.slots[0].disabling.as_mut().unwrap().1.elapsed = talk::COMMAND_MS - 1;
    ctrl.collect_disabled().unwrap();
    assert_eq!(ctrl.aborts, 0);
    ctrl.slots[0].disabling.as_mut().unwrap().1.elapsed += 1;
    ctrl.collect_disabled().unwrap();
    ctrl.collect_disabled().unwrap();
    assert_eq!(ctrl.aborts, 1);
    assert!(ctrl.dcbaa.0.is_empty());
    assert_eq!(ctrl.slots.len(), 1);
    ctrl.reply(0);
    ctrl.collect_disabled().unwrap();
    assert_eq!(ctrl.dcbaa.0, [6 * 8]);
}

#[test]
fn failed_aborted_or_wrong_slot_reply_keeps_memory() {
    for (code, id) in [(2, 5), (commands::ABORTED, 5), (CC_SUCCESS, 9)] {
        let mut ctrl = XhciController::new(&[5, 9]);
        ctrl.begin_disable(0).unwrap();
        ctrl.commands.complete(ctrl.sent[0].1, code, id);
        assert_eq!(ctrl.collect_disabled(), Err(HALTED));
        assert!(ctrl.halted);
        assert!(ctrl.dcbaa.0.is_empty());
        assert_eq!(ctrl.slots.len(), 2);
    }
}

#[test]
fn full_command_table_keeps_the_context() {
    let mut ctrl = XhciController::new(&[5]);
    for index in 0..8 {
        ctrl.commands.expect(0x2000 + index * 16, 42).unwrap();
    }
    assert_eq!(ctrl.begin_disable(0), Err(HALTED));
    assert!(ctrl.halted);
    assert!(ctrl.sent.is_empty());
    assert!(ctrl.dcbaa.0.is_empty());
    assert_eq!(ctrl.slots.len(), 1);
}

#[test]
fn synchronous_disable_requires_the_same_slot() {
    for reply in [None, Some(9), Some(5)] {
        let mut ctrl = XhciController::new(&[5, 9]);
        ctrl.synchronous = reply;
        ctrl.disable(0);
        if reply == Some(5) {
            assert!(!ctrl.halted);
            assert_eq!(ctrl.dcbaa.0, [40]);
            assert_eq!(ctrl.slots.len(), 1);
            assert_eq!(ctrl.slots[0].id, 9);
        } else {
            assert!(ctrl.halted);
            assert!(ctrl.dcbaa.0.is_empty());
            assert_eq!(ctrl.slots.len(), 2);
            assert_eq!(ctrl.slots[0].addr, 0);
        }
    }
}

#[test]
fn hidden_address_does_not_end_dma_for_a_concurrent_caller() {
    let mut ctrl = XhciController::new(&[5, 6]);
    ctrl.begin_disable(0).unwrap();
    assert_eq!(ctrl.slots[0].addr, 0);
    assert_eq!(ctrl.pending_disable(105), Ok(true));
    assert_eq!(ctrl.pending_disable(106), Ok(false));
    ctrl.begin_disable(1).unwrap();
    ctrl.reply(0);
    assert_eq!(ctrl.pending_disable(105), Ok(false));
    assert_eq!(ctrl.pending_disable(106), Ok(true));
    assert_eq!(ctrl.dcbaa.0, [40]);
}
