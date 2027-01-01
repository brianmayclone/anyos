//! Calls of a Windows graphics driver in a program to its half in the kernel:
//! service 0x0343 of `win32/display_driver.c`. What they mean and how they are
//! checked is in drivers/nt/wddm/user.rs.
use crate::memory::user_vmap::{PE32_LARGE_LIMIT, WINDOWS_STACK_TOP};
use crate::drivers::nt::display::{self, Keeper, Memory, Sound, Shares, User, CALLS, PRIVATE_LIMIT};
use crate::syscall::{handlers::helpers, linux::vulkan_service};
use crate::task::{abi::AbiPersonality, capabilities::CAP_DISPLAY, scheduler};
use crate::memory::{address::PhysAddr, physical, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const ACCESS_DENIED: u32 = 0xc000_0022;
const INVALID_HANDLE: u32 = 0xc000_0008;

/// Pages of a program that a card may use, also after the program has let go of them.
struct Held {
    owner: u64,
    frames: Vec<u64>,
    /// How many of them count for the program, at least those in `frames`
    counted: usize,
}
static SHARES: Spinlock<Shares> = Spinlock::new(Shares::new());
impl Keeper for Held {
    fn shorten(&mut self, pages: usize) {
        while self.frames.len() > pages {
            self.frames.pop().into_iter().for_each(|frame| { virtual_mem::release_shared_frame(PhysAddr::new(frame)); });
        }
        SHARES.lock().give_back(self.owner, self.counted - self.frames.len());
        self.counted = self.frames.len();
    }
    fn ended(&mut self, stay: bool) {
        // Each of the second kind matters, of the first a few show that it happens.
        static LEFT: [AtomicU32; 2] = [AtomicU32::new(40), AtomicU32::new(400)];
        if let Ok(left) = LEFT[usize::from(stay)].fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)) {
            let how = if stay { "stay, the card may still write there" } else { "go back, the card is done with them" };
            let end = if left == 1 { ", and more of this is not written" } else { "" };
            crate::serial_println!("NT display: {} lent pages {}{}", self.frames.len(), how, end);
        }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.shorten(0);
    }
}

impl Sound for Spinlock<super::event::Event> {
    fn ring(self: Arc<Self>) {
        super::waits::signal(&self, true);
    }
}

/// The calling program.
struct Caller;
impl User for Caller {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>> {
        helpers::copy_user_bytes(at, bytes, PRIVATE_LIMIT as usize)
    }
    fn write(&self, at: u64, data: &[u8]) -> bool {
        // A list without entries has nothing to write.
        data.is_empty() || helpers::copy_to_user_bytes(at, data, PRIVATE_LIMIT as usize)
    }
}

impl Memory for Caller {
    fn show(&self, pieces: &[(u64, u64)], write: bool, combine: bool) -> Option<u64> {
        vulkan_service::show_window(pieces, write, combine)
    }
    fn hide(&self, mut at: u64, pieces: &[(u64, u64)]) -> bool {
        let mut all = true;
        for &(from, bytes) in pieces {
            all &= vulkan_service::hide_window(at, from, bytes);
            at += bytes;
        }
        all
    }
    fn hold(&self, at: u64) -> Option<(Vec<u64>, Box<dyn Keeper + Send>)> {
        /// 256 MiB. The driver only tells afterwards how much it needs.
        const MOST: usize = 65536;
        /// The last memory of the computer stays free.
        const FREE: usize = 16384;
        let pd = scheduler::current_thread_page_directory()?;
        const STEP: usize = 256;
        // Freed by the program, they would count for nobody.
        let share = physical::total_frames() / 2;
        let mut held = Held { owner: pd.as_u64(), frames: Vec::new(), counted: 0 };
        while held.frames.len() < MOST {
            if held.frames.len() == held.counted {
                if physical::free_frame_count() <= FREE || !SHARES.lock().take(held.owner, STEP, share) {
                    break;
                }
                held.counted += STEP;
            }
            let Some(page) = at.checked_add(held.frames.len() as u64 * 4096) else { break };
            // Brings in a page that was never used.
            if !helpers::is_user_range_writable(page, 4096) || held.frames.try_reserve(1).is_err() {
                break;
            }
            let Some(frame) = virtual_mem::pin_guest_page(pd, page) else { break };
            held.frames.push(frame.as_u64());
        }
        let count = held.frames.len();
        held.shorten(count);
        let mut pages = Vec::new();
        pages.try_reserve_exact(count).ok()?;
        pages.extend_from_slice(&held.frames);
        (count != 0).then(|| (pages, Box::new(held) as Box<dyn Keeper + Send>))
    }
    fn bring(&self, page: u64, write: bool) -> bool {
        if write { helpers::is_user_range_writable(page, 1) } else { helpers::is_user_range_accessible(page, 1) }
    }
    fn event(&self, handle: u64) -> Result<Arc<dyn Sound>, u32> {
        match super::handles::completion_event(handle) {
            Ok(event) => Ok(event),
            Err(5) => Err(ACCESS_DENIED),
            Err(_) => Err(INVALID_HANDLE),
        }
    }
    fn end(&self) -> u64 {
        if scheduler::current_thread_abi() == AbiPersonality::WindowsI386 { PE32_LARGE_LIMIT } else { WINDOWS_STACK_TOP }
    }
}

/// The first calls and refusals of the system, by name. A driver of a card
/// maker is closed, and its questions are all there is to go by.
fn note(op: u32, status: u32) {
    static LEFT: [AtomicU32; 2] = [AtomicU32::new(200), AtomicU32::new(400)];
    let left = &LEFT[(status != 0) as usize];
    if left.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
        let name = CALLS.get(op as usize).map_or("unknown", |c| c.name);
        crate::serial_println!("NT display: T{} {} {:#x}", scheduler::current_tid(), name, status);
    }
}

/// In a kernel for tests: the structure of a refused call, or nobody knows what was asked.
#[cfg(feature = "display-real-card-test")]
fn show(op: u32, at: u64, narrow: bool) {
    static LEFT: AtomicU32 = AtomicU32::new(60);
    let Some(call) = CALLS.get(op as usize) else { return };
    // A maker's own questions are refused by the dozen and would use up all lines.
    if call.name != "D3DKMTEscape" && LEFT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
        let bytes = if narrow { call.narrow } else { call.wide }.min(384) as usize;
        let words: Vec<u32> = Caller.read(at, bytes).unwrap_or_default()
            .chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        crate::serial_println!("NT display: refused {} {:x?}", call.name, words);
        // What was to happen with the addresses is not in the structure itself.
        if call.name == "D3DKMTUpdateGpuVirtualAddress" {
            let list = match (words.get(4), words.get(5)) {
                (Some(&low), Some(&high)) => u64::from(low) | if narrow { 0 } else { u64::from(high) << 32 },
                _ => return,
            };
            let first: Vec<u64> = Caller.read(list, 64).unwrap_or_default()
                .chunks_exact(8).map(|w| w.iter().rev().fold(0, |sum, b| sum << 8 | u64::from(*b))).collect();
            crate::serial_println!("NT display: the first change was {:x?}", first);
        }
    }
}

/// Returns an NTSTATUS.
pub(super) fn call(op: u32, at: u64) -> u32 {
    // The graphics service gives up all rights and still needs the card.
    let service = crate::drivers::gpu::service::is_worker;
    if scheduler::current_thread_capabilities() & CAP_DISPLAY == 0 && !service() {
        return ACCESS_DENIED;
    }
    let Some(program) = scheduler::current_thread_page_directory() else { return ACCESS_DENIED };
    let narrow = scheduler::current_thread_abi() == AbiPersonality::WindowsI386;
    #[cfg(feature = "display-real-card-test")]
    let begun = super::display_times::begin();
    let status = display::serve(op, at, narrow, program.as_u64(), &Caller);
    #[cfg(feature = "display-real-card-test")]
    super::display_times::end(op, begun);
    note(op, status);
    #[cfg(feature = "display-real-card-test")]
    if status != 0 {
        show(op, at, narrow);
    }
    status
}

/// The program has ended.
pub(super) fn cleanup(pd: u64) {
    display::ended(pd);
}
