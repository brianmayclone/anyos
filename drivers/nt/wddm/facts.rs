// SPDX-License-Identifier: MIT
//! The calls of programs that ask how the card is doing, or give it hints. They
//! belong to `render.rs` and use its way to read a structure.
use super::{
    render::{Call, Result},
    user::{Op, User, INVALID_PARAMETER, NOT_SUPPORTED},
};

/// Where the card stopped because of a wrong address, see D3DKMT_DEVICEPAGEFAULT_STATE
#[derive(Clone, Copy)]
pub struct Fault {
    pub draw: u64,
    pub stage: u32,
    pub slot: u32,
    pub flags: u32,
    pub address: u64,
}
/// Nothing is known about it, or there was none.
const UNKNOWN: Fault = Fault { draw: u64::MAX, stage: 0, slot: u32::MAX, flags: 0, address: 0 };
/// Screens that Windows numbers on one card, D3DKMDT_MAX_VIDPN_SOURCES
const SCREENS: u32 = 16;

/// What else a program may ask about its devices and memory
pub trait Facts {
    /// `D3DKMT_DEVICEEXECUTION_STATE`: 1 is active.
    fn state(&self, device: u32) -> Result<u32>;
    fn fault(&self, device: u32) -> Result<Option<Fault>>;
    /// Pictures that may wait to be shown, after a new limit if there is one
    fn waiting_pictures(&self, device: u32, limit: Option<u32>) -> Result<u32>;
    /// Bytes that the program may use, that it uses and that it wants to keep, on
    /// the card or `shared`
    fn memory(&self, adapter: u32, shared: bool) -> Result<[u64; 3]>;
    /// Needs a device. Only the number is kept, nothing is set aside.
    fn keep(&self, adapter: u32, shared: bool, bytes: u64) -> Result<()>;
    /// All of them belong to the device.
    fn known(&self, device: u32, allocations: &[u32]) -> Result<()>;
    fn known_context(&self, context: u32) -> Result<()>;
}

pub(super) fn run<U: User>(op: Op, c: &Call<U>, cards: &impl Facts) -> Result<()> {
    let (first, second) = (c.word([0; 2]), c.word([4; 2]));
    match op {
        Op::GetDeviceState => {
            const EXECUTION: u32 = 1;
            const PRESENT: u32 = 2;
            const RESET: u32 = 3;
            const PRESENT_DWM: u32 = 4;
            const PAGE_FAULT: u32 = 5;
            const PRESENT_QUEUE: u32 = 6;
            let state = cards.state(first)?;
            match second {
                EXECUTION => c.give([8; 2], &state.to_le_bytes()),
                // No picture was lost, and no mode of a screen.
                RESET => c.give([8; 2], &[0; 4]),
                PRESENT | PRESENT_DWM | PRESENT_QUEUE if c.word([8; 2]) >= SCREENS => Err(INVALID_PARAMETER),
                // Programs show nothing on a screen with their devices yet: no
                // pictures, no times, and none that waits.
                PRESENT => c.give([16; 2], &[0; 32]),
                PRESENT_DWM => c.give([16; 2], &[0; 40]),
                PRESENT_QUEUE => c.give([12; 2], &[0]),
                PAGE_FAULT => {
                    let Fault { draw, stage, slot, flags, address } = cards.fault(first)?.unwrap_or(UNKNOWN);
                    // The error is the common one, DXGK_GENERAL_ERROR_PAGE_FAULT.
                    let words = [stage, slot, flags, 0].map(u32::to_le_bytes).concat();
                    c.give([8; 2], &[&draw.to_le_bytes()[..], &words, &address.to_le_bytes()].concat())
                }
                _ => Err(NOT_SUPPORTED),
            }
        }
        Op::SetQueuedLimit => {
            const SET: u32 = 1;
            const GET: u32 = 2;
            match second {
                SET => cards.waiting_pictures(first, Some(c.word([8; 2]))).map(|_| ()),
                GET => c.give([8; 2], &cards.waiting_pictures(first, None)?.to_le_bytes()),
                _ => Err(NOT_SUPPORTED),
            }
        }
        // anyOS never takes memory away from a program that still runs, so the
        // callback is never called. The name only has to be there.
        Op::RegisterTrimNotification => {
            let device = c.word([8; 2]);
            if c.pointer([16, 12]) == 0 {
                return Err(INVALID_PARAMETER);
            }
            cards.known(device, &[])?;
            c.give_pointer([32, 20], device.into())
        }
        Op::UnregisterTrimNotification => if c.pointer([0; 2]) != 0 { Ok(()) } else { Err(INVALID_PARAMETER) },
        Op::QueryVideoMemoryInfo => {
            let (shared, part) = (c.word([12, 8]), c.word([48; 2]));
            if !own(c) {
                return Err(NOT_SUPPORTED); // another program
            }
            if shared > 1 || part != 0 {
                return Err(INVALID_PARAMETER);
            }
            let [budget, used, kept] = cards.memory(c.word([8, 4]), shared == 1)?;
            c.give([16; 2], &[budget, used, kept, budget / 2].map(u64::to_le_bytes).concat())
        }
        Op::ChangeVideoMemoryReservation => {
            let (shared, wish) = (c.word([12, 8]), c.long([16; 2]));
            if !own(c) {
                return Err(NOT_SUPPORTED);
            }
            let adapter = c.word([8, 4]);
            let [budget, ..] = cards.memory(adapter, shared == 1)?;
            if shared > 1 || wish > budget / 2 {
                return Err(INVALID_PARAMETER);
            }
            cards.keep(adapter, shared == 1, wish)
        }
        // The caches of the processor and the card see the same.
        Op::InvalidateCache => cards.known(first, &[second]),
        // Only hints, as long as all of them are in one place.
        Op::SetAllocationPriority if second == 0 => cards.known(first, &c.handles([8; 2], [16, 12])?),
        Op::GetContextSchedulingPriority => {
            cards.known_context(first)?;
            c.give([4; 2], &[0; 4])
        }
        // All work has the same rank. What a program wishes is only a hint.
        Op::SetContextSchedulingPriority | Op::SetContextInProcessSchedulingPriority => {
            let highest = if op == Op::SetContextSchedulingPriority { 31 } else { 7 };
            if (-7..=highest).contains(&(second as i32)) { cards.known_context(first) } else { Err(INVALID_PARAMETER) }
        }
        _ => Err(NOT_SUPPORTED),
    }
}
/// The program names no process, or itself with `GetCurrentProcess`.
fn own<U: User>(c: &Call<U>) -> bool {
    let process = c.pointer([0; 2]);
    process == 0 || process == if c.narrow { u32::MAX.into() } else { u64::MAX }
}
