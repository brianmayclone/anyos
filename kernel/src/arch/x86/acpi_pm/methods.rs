// SPDX-License-Identifier: MIT
//! Methods of the firmware for the driver of a graphics card, see
//! `drivers/platform/acpi_graphics.h`. The interpreter belongs to the power
//! worker, so others hand in a call and look for its answer. Whoever stops
//! waiting leaves nothing behind: the call keeps its own memory.
use super::{events, sleep};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum End {
    Done,
    /// The firmware does not describe the card.
    NoDevice,
    NoMethod,
    Invalid,
    Failed,
}
pub(crate) struct Answer {
    pub end: End,
    /// The arguments in the result, and how many bytes they have altogether
    pub data: Vec<u8>,
    pub count: u32,
    pub bytes: usize,
}
pub(crate) struct Call {
    /// `_ADR` of each device on the way from the root of the bus to the card
    pub path: Vec<u32>,
    /// Ends with a zero.
    pub method: Vec<u8>,
    pub input: Vec<u8>,
    pub count: u32,
    /// Most bytes of the result that are wanted
    pub room: usize,
    pub answer: Spinlock<Option<Answer>>,
}
static WAITING: Spinlock<VecDeque<Arc<Call>>> = Spinlock::new(VecDeque::new());

extern "C" {
    fn anyos_graphics_method(
        step: *const u32, steps: u32, method: *const u8, input: *const u8, bytes: usize, count: u32,
        to: *mut u8, room: usize, used: *mut usize, results: *mut u32,
    ) -> u32;
}

/// Whether the power worker would carry out a call of this thread. It would wait for
/// itself if that is the worker, and for ever once the computer is being switched off.
pub(crate) fn served(thread: u32, worker: u32, switching_off: bool) -> bool {
    worker != 0 && thread != worker && !switching_off
}
/// False if nobody would carry it out.
pub(crate) fn hand_in(call: &Arc<Call>) -> bool {
    if !served(scheduler::current_tid(), events::worker(), sleep::switching_off())
        || !events::ready() || !events::methods() || call.method.last() != Some(&0)
    {
        return false;
    }
    {
        let mut waiting = WAITING.lock();
        if waiting.len() >= 16 {
            return false;
        }
        waiting.push_back(call.clone());
    }
    events::wake();
    true
}
/// Called by the power worker.
pub(super) fn work() {
    loop {
        let next = WAITING.lock().pop_front();
        let Some(call) = next else { return };
        // Nobody waits for it any more.
        if Arc::strong_count(&call) == 1 {
            continue;
        }
        let mut data = Vec::new();
        let room = if data.try_reserve_exact(call.room).is_ok() { call.room } else { 0 };
        data.resize(room, 0);
        let (mut bytes, mut count) = (0, 0);
        let since = pit::real_ms_since_boot();
        let end = unsafe {
            anyos_graphics_method(
                call.path.as_ptr(), call.path.len() as u32, call.method.as_ptr(), call.input.as_ptr(),
                call.input.len(), call.count, data.as_mut_ptr(), room, &mut bytes, &mut count,
            )
        };
        data.truncate(bytes);
        // The firmware works to the end, also if the driver waits no longer.
        let took = pit::real_ms_since_boot().saturating_sub(since);
        if took >= 1000 || Arc::strong_count(&call) == 1 {
            let name = core::str::from_utf8(&call.method).unwrap_or("").trim_end_matches('\0');
            let late = if Arc::strong_count(&call) == 1 { ", too late for the driver" } else { "" };
            crate::serial_println!("[ACPI] method {} for a graphics driver took {} ms{}", name, took, late);
        }
        let end = match end {
            0 => End::Done,
            1 => End::NoDevice,
            2 => End::NoMethod,
            3 => End::Invalid,
            _ => End::Failed,
        };
        *call.answer.lock() = Some(Answer { end, data, count, bytes });
    }
}
