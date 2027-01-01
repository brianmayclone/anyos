// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_endpoint.rs
#![allow(dead_code)]
use std::cell::RefCell;
use std::collections::VecDeque;
#[path = "../../drivers/usb/xhci/endpoint.rs"]
mod endpoint;
#[path = "../../drivers/usb/xhci/poll.rs"]
mod poll;
use poll::Receive;

type ResultHC<T> = Result<T, &'static str>;
const COMMAND_REFUSED: &str = "refused";
const GONE: &str = "gone";
const TRB_RESET_ENDPOINT: u32 = 14;
const TRB_SET_DEQUEUE: u32 = 16;
mod iso {
    pub const STOP_ENDPOINT: u32 = 15;
}
mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            23
        }
    }
}

struct Ring {
    cycle: u32,
    stream_contexts: Option<()>,
    receiver: u32,
    receive: Receive,
    cancelling: bool,
}
impl Ring {
    fn next_ptr(&self) -> u64 {
        0x1_0000_0040
    }
}
struct Slot {
    id: u8,
    endpoints: [Option<Ring>; 5],
}
struct XhciController {
    slots: [Slot; 1],
    commands: Vec<(u32, u64)>,
    replies: VecDeque<ResultHC<u8>>,
    late: Option<usize>,
    /// What the device had not taken when the endpoint was stopped
    rest: Option<usize>,
    limit: bool,
    removed: bool,
}
impl XhciController {
    fn new(replies: &[ResultHC<u8>]) -> Self {
        let ring = Ring {
            cycle: 1,
            stream_contexts: None,
            receiver: 23,
            cancelling: false,
            receive: Receive::Waiting {
                trb: 32,
                bytes: 4096,
            },
        };
        Self {
            slots: [Slot {
                id: 7,
                endpoints: [None, None, None, None, Some(ring)],
            }],
            commands: vec![],
            replies: replies.iter().copied().collect(),
            late: None,
            rest: None,
            limit: false,
            removed: false,
        }
    }
    fn attend(&mut self) -> ResultHC<()> {
        Ok(())
    }
    fn ring(&mut self) -> &mut Ring {
        self.slots[0].endpoints[4].as_mut().unwrap()
    }
    fn send(&mut self, word: u32, param: u64, owner: u32) -> ResultHC<usize> {
        assert_eq!(owner, 23);
        assert!(self.ring().cancelling);
        self.commands.push((word, param));
        Ok(self.commands.len())
    }
    fn endpoint_command(&mut self, _: u32, _: u8, _: usize, _: u64) -> ResultHC<u8> {
        panic!("waited with the controller lock held")
    }
}

thread_local! { static CTRL: RefCell<XhciController> = RefCell::new(XhciController::new(&[])); }

mod talk {
    use super::*;
    #[derive(Clone, Copy)]
    pub struct Device {
        pub host: Host,
    }
    #[derive(Clone, Copy)]
    pub struct Host;
    pub struct Wait;
    impl Wait {
        pub fn new() -> Self {
            Self
        }
        pub fn passed(&self, _: u64) -> bool {
            CTRL.with_borrow(|ctrl| assert!(ctrl.limit, "unexpected timeout check"));
            true
        }
        pub fn rest(&self) {
            panic!("unexpected sleep")
        }
    }
    impl Device {
        pub fn give_up(self) {
            CTRL.with_borrow_mut(|ctrl| {
                assert!(ctrl.ring().cancelling);
                assert_ne!(ctrl.ring().receive, Receive::Idle);
                ctrl.removed = true;
            })
        }
        pub fn wait_disabled(self) {
            panic!("unexpected concurrent removal")
        }

        pub fn with<R>(
            self,
            action: impl FnOnce(&mut XhciController, usize) -> ResultHC<R>,
        ) -> ResultHC<R> {
            CTRL.with_borrow_mut(|ctrl| {
                if ctrl.removed {
                    return Err(GONE);
                }
                action(ctrl, 0)
            })
        }
    }
    impl Host {
        pub fn wait_command(self, ticket: usize, kind: u32, id: u32) -> ResultHC<u8> {
            CTRL.with_borrow_mut(|ctrl| {
                assert_eq!(ticket, ctrl.commands.len());
                assert_eq!(ctrl.commands[ticket - 1].0, id << 24 | 4 << 16 | kind << 10);
                if kind == iso::STOP_ENDPOINT {
                    let late = ctrl.late.take();
                    if let Some(rest) = ctrl.rest {
                        ctrl.ring().receive.stopped(32, rest);
                    }
                    ctrl.ring()
                        .receive
                        .complete(32, late.unwrap_or(4096), late.is_some());
                }
                ctrl.replies.pop_front().unwrap()
            })
        }
    }
}

fn cancel(ctrl: &mut XhciController) -> ResultHC<Receive> {
    CTRL.with_borrow_mut(|c| std::mem::swap(ctrl, c));
    let result = talk::Device { host: talk::Host }.cancel_bulk(4);
    CTRL.with_borrow_mut(|c| std::mem::swap(ctrl, c));
    result
}

#[test]
fn stop_and_advance_to_the_next_cycle_before_reuse() {
    for cycle in [0, 1] {
        let mut ctrl = XhciController::new(&[Ok(7), Ok(7)]);
        ctrl.ring().cycle = cycle;
        assert_eq!(cancel(&mut ctrl), Ok(Receive::Failed));
        assert_eq!(
            ctrl.commands,
            [(0x07043c00, 0), (0x07044000, 0x1_0000_0040 | cycle as u64)]
        );
        assert_eq!(ctrl.ring().receive, Receive::Idle);
        assert!(!ctrl.ring().cancelling);
    }
}

#[test]
fn late_completion_counts_and_a_halt_can_race_with_stop() {
    let mut ctrl = XhciController::new(&[Err(COMMAND_REFUSED), Ok(7), Ok(7)]);
    ctrl.late = Some(96);
    assert_eq!(cancel(&mut ctrl), Ok(Receive::Ready(4000)));
    assert_eq!(ctrl.commands[1], (0x07043800, 0));
    assert_eq!(ctrl.ring().receive, Receive::Idle);
}

#[test]
fn unconfirmed_dequeue_never_releases_the_ring() {
    for replies in [
        vec![Err("timeout")],
        vec![Ok(6)],
        vec![Ok(7), Ok(6)],
        vec![Ok(7), Err(COMMAND_REFUSED)],
    ] {
        let mut ctrl = XhciController::new(&replies);
        assert!(cancel(&mut ctrl).is_err());
        assert!(ctrl.ring().cancelling);
        assert_ne!(ctrl.ring().receive, Receive::Idle);
    }
    let mut ctrl = XhciController::new(&[]);
    ctrl.ring().stream_contexts = Some(());
    assert!(cancel(&mut ctrl).is_err());
    assert!(ctrl.commands.is_empty());
}

#[test]
fn inherited_stopped_ring_requires_a_confirmed_dequeue() {
    let mut ctrl = XhciController::new(&[Err(COMMAND_REFUSED), Err(COMMAND_REFUSED), Ok(7)]);
    ctrl.ring().cancelling = true;
    ctrl.ring().receive = Receive::Failed;
    assert_eq!(cancel(&mut ctrl), Ok(Receive::Failed));
    assert_eq!(ctrl.commands[2].0, 0x07044000);
    assert_eq!(ctrl.ring().receive, Receive::Idle);
    assert!(!ctrl.ring().cancelling);
}

#[test]
fn failed_bulk_keeps_ring_busy_until_dequeue_or_disable() {
    for reply in [Err(COMMAND_REFUSED), Ok(6), Ok(7)] {
        CTRL.with_borrow_mut(|ctrl| {
            *ctrl = XhciController::new(&[Ok(7), reply]);
            ctrl.ring().receive = Receive::Failed;
        });
        let device = talk::Device { host: talk::Host };
        assert_eq!(device.part_end(4, 1000, false), Err("xHCI: bulk transfer failed"));
        CTRL.with_borrow_mut(|ctrl| {
            assert_eq!(
                ctrl.commands,
                [(0x07043800, 0), (0x07044000, 0x1_0000_0041)]
            );
            assert_eq!(ctrl.removed, reply != Ok(7));
            assert_eq!(ctrl.ring().receive == Receive::Idle, reply == Ok(7));
        });
    }
}

#[test]
fn ready_before_poll_does_not_need_recovery() {
    CTRL.with_borrow_mut(|ctrl| {
        *ctrl = XhciController::new(&[]);
        ctrl.ring().receive = Receive::Ready(4000);
    });
    let device = talk::Device { host: talk::Host };
    assert_eq!(device.part_end(4, 1000, false), Ok(4000));
    CTRL.with_borrow_mut(|ctrl| {
        assert!(ctrl.commands.is_empty());
        assert_eq!(ctrl.ring().receive, Receive::Idle);
    });
}

#[test]
fn inherited_late_success_cannot_bypass_dequeue_confirmation() {
    for reply in [Err(COMMAND_REFUSED), Ok(6), Ok(7)] {
        CTRL.with_borrow_mut(|ctrl| {
            *ctrl = XhciController::new(&[Ok(7), reply]);
            ctrl.ring().cancelling = true;
            ctrl.ring().receive = Receive::Ready(4000);
        });
        let result = talk::Device { host: talk::Host }.part_end(4, 1000, false);
        if reply == Ok(7) {
            assert_eq!(result, Ok(4000));
        } else {
            assert_eq!(result, Err("xHCI: completion timeout"));
        }
        CTRL.with_borrow_mut(|ctrl| {
            assert_eq!(
                ctrl.commands,
                [(0x07043c00, 0), (0x07044000, 0x1_0000_0041)]
            );
            assert_eq!(ctrl.removed, reply != Ok(7));
            assert_eq!(ctrl.ring().receive == Receive::Idle, reply == Ok(7));
        });
    }
}

/// A printer without paper took 512 bytes of 4096, or none.
#[test]
fn a_pause_counts_what_was_taken_and_only_for_who_asked() {
    let end = |rest, rests, cancelling, replies: &[ResultHC<u8>]| {
        CTRL.with_borrow_mut(|ctrl| {
            *ctrl = XhciController::new(replies);
            (ctrl.rest, ctrl.limit) = (rest, true);
            ctrl.ring().cancelling = cancelling;
        });
        let result = talk::Device { host: talk::Host }.part_end(4, 1000, rests);
        (result, CTRL.with_borrow(|ctrl| ctrl.removed))
    };
    let late = Err("xHCI: completion timeout");
    let done = [Ok(7), Ok(7)];
    assert_eq!(end(Some(3584), true, false, &done), (Ok(512), false));
    assert_eq!(end(Some(4096), true, false, &done), (Ok(0), false));
    // Drives and drivers of others rely on an error.
    assert_eq!(end(Some(3584), false, false, &done), (late, false));
    // What an ended program sent is nothing that this one may count.
    assert_eq!(end(Some(3584), true, true, &done), (late, false));
    // Without a report nobody knows how much it was.
    assert_eq!(end(None, true, false, &done), (late, false));
    // The ring is not free, so the memory may still be in use.
    assert_eq!(end(Some(3584), true, false, &[Ok(7), Err(COMMAND_REFUSED)]), (late, true));
}
