// SPDX-License-Identifier: MIT
//! What happened between us and the card while it draws its test pictures. Two rare failures
//! on a real card began with the first one, and the log did not say which step took so long.
//! It is told only if a picture is slow or wrong.
use super::{abi_full::Place, schedule::abi::{Notice, Preempt, SubmitVirtual}};
use crate::{arch::x86::pit, sync::spinlock::Spinlock};
use alloc::{format, string::String, vec::Vec};

/// The last ones are enough to see where it stands.
const MOST: usize = 64;
const EACH_LINE: usize = 8;
/// A picture of the test takes about 50 ms on a real card.
pub(super) const SLOW_MS: u64 = 250;

#[derive(Clone, Copy)]
enum Step {
    Given { number: u32, node: u32, again: bool },
    Stop { number: u32, node: u32 },
    Reset,
    Told(Notice),
    Ours(&'static str),
}
/// When it began, and the steps since then with their time in units of 100 ns
static STEPS: Spinlock<Option<(u64, Vec<(u64, Step)>)>> = Spinlock::new(None);

pub(super) fn begins() {
    *STEPS.lock() = Some((pit::elapsed_100ns(), Vec::with_capacity(MOST)));
}
fn note(step: Step) {
    let now = pit::elapsed_100ns();
    if let Some((_, all)) = STEPS.lock().as_mut() {
        if all.len() == MOST {
            all.remove(0);
        }
        all.push((now, step));
    }
}
pub(super) fn ours(what: &'static str) {
    note(Step::Ours(what));
}
pub(super) fn told(notice: &Notice) {
    note(Step::Told(*notice));
}
/// Before the driver is called
/// # Safety
/// `argument` is what this function of the driver takes.
pub(super) unsafe fn called(function: &Place, argument: u64) {
    match function {
        Place::SubmitCommandVirtual => {
            let s = &*(argument as *const SubmitVirtual);
            note(Step::Given { number: s.number, node: s.node, again: s.flags & super::schedule::abi::SUBMIT_AGAIN != 0 });
        }
        Place::PreemptCommand => {
            let p = &*(argument as *const Preempt);
            note(Step::Stop { number: p.number, node: p.node });
        }
        Place::ResetFromTimeout => note(Step::Reset),
        _ => {}
    }
}
/// Nothing is noted from here on. `tell`: into the log
pub(super) fn ends(tell: bool) {
    let Some((start, all)) = STEPS.lock().take().filter(|_| tell) else { return };
    for (i, some) in all.chunks(EACH_LINE).enumerate() {
        let line: String = some.iter().map(|(at, step)| {
            let ms = (at - start) / 10_000;
            match step {
                Step::Given { number, node, again } => format!(" {ms}:work {number} to {node}{}", if *again { " again" } else { "" }),
                Step::Stop { number, node } => format!(" {ms}:stop {number} to {node}"),
                Step::Reset => format!(" {ms}:reset"),
                Step::Told(Notice::Done { number, node, .. }) => format!(" {ms}:done {number} at {node}"),
                Step::Told(Notice::Stopped { request, last, node, .. }) => format!(" {ms}:stopped {request} at {node} after {last}"),
                Step::Told(Notice::Failed { number, status, .. }) => format!(" {ms}:failed {number} {status:#x}"),
                Step::Told(Notice::PageFault { number, .. }) => format!(" {ms}:fault {number}"),
                Step::Ours(what) => format!(" {ms}:{what}"),
            }
        }).collect();
        crate::serial_println!("NT display: test picture, steps {} (ms:what):{}", i * EACH_LINE, line);
    }
}
