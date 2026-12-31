//! Calls of a Windows graphics driver in a program to its half in the kernel:
//! service 0x0343 of `win32/display_driver.c`. What they mean and how they are
//! checked is in drivers/nt/wddm/user.rs.
use crate::drivers::nt::display::{self, Memory, User, CALLS, PRIVATE_LIMIT};
use crate::syscall::{handlers::helpers, linux::vulkan_service};
use crate::task::{abi::AbiPersonality, capabilities::CAP_DISPLAY, scheduler};
use crate::memory::{address::PhysAddr, physical, virtual_mem};
use alloc::{boxed::Box, vec::Vec};
use core::any::Any;
use core::sync::atomic::{AtomicU32, Ordering};

const ACCESS_DENIED: u32 = 0xc000_0022;

/// Pages of a program that a card may use, also after the program has let go of them.
struct Held(Vec<u64>);
impl Drop for Held {
    fn drop(&mut self) {
        self.0.iter().for_each(|&frame| virtual_mem::release_shared_frame(PhysAddr::new(frame)));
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
    fn hold(&self, at: u64) -> Option<(Vec<u64>, Box<dyn Any + Send>)> {
        /// 256 MiB. The driver only tells afterwards how much it needs.
        const MOST: usize = 65536;
        /// The last memory of the computer stays free.
        const FREE: usize = 16384;
        let pd = scheduler::current_thread_page_directory()?;
        let mut held = Held(Vec::new());
        while held.0.len() < MOST && (held.0.len() % 256 != 0 || physical::free_frame_count() > FREE) {
            let Some(page) = at.checked_add(held.0.len() as u64 * 4096) else { break };
            // Brings in a page that was never used.
            if !helpers::is_user_range_writable(page, 4096) || held.0.try_reserve(1).is_err() {
                break;
            }
            let Some(frame) = virtual_mem::pin_guest_page(pd, page) else { break };
            held.0.push(frame.as_u64());
        }
        let pages = held.0.clone();
        (!pages.is_empty()).then(|| (pages, Box::new(held) as Box<dyn Any + Send>))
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

/// Returns an NTSTATUS.
pub(super) fn call(op: u32, at: u64) -> u32 {
    // The graphics service gives up all rights and still needs the card.
    let service = crate::drivers::gpu::service::is_worker;
    if scheduler::current_thread_capabilities() & CAP_DISPLAY == 0 && !service() {
        return ACCESS_DENIED;
    }
    let Some(program) = scheduler::current_thread_page_directory() else { return ACCESS_DENIED };
    let narrow = scheduler::current_thread_abi() == AbiPersonality::WindowsI386;
    let status = display::serve(op, at, narrow, program.as_u64(), &Caller);
    note(op, status);
    status
}

/// The program has ended.
pub(super) fn cleanup(pd: u64) {
    display::ended(pd);
}
