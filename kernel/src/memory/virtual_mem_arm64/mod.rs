//! Page tables of ARM64.
//!
//! TTBR0 holds the tables of the current program, TTBR1 those of the kernel.
//! boot.S maps the RAM and the devices of the kernel with 1 GiB blocks. All
//! other pages have 4 KiB.
//!
//! Entries go to shared code with the flags of `arch::arm64::pte`. Only this
//! module writes them, always under PAGE_TABLE_LOCK. When a function that
//! changes an entry returns, no processor uses the old translation any more:
//! TLBI reaches all of them and DSB waits for the end. So a frame can be
//! released at once, and nothing has to be deferred as on x86-64.

use crate::arch::arm64::{mmu, pte};
use crate::boot_info::BootInfo;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::{physical, physmap, FRAME_SIZE};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const PAGE_PRESENT: u64 = pte::soft::PRESENT;
pub const PAGE_WRITABLE: u64 = pte::soft::WRITABLE;
pub const PAGE_USER: u64 = pte::soft::USER;
pub const PAGE_NX: u64 = pte::soft::NX;
/// Part of an entry that stands for a block of boot.S. Never set in a table.
const PAGE_HUGE: u64 = 1 << 7;
pub const PTE_BORROWED: u64 = pte::soft::BORROWED;
pub const PTE_VRAM: u64 = PTE_BORROWED;
pub const PTE_GUARD: u64 = pte::soft::GUARD;
pub const PTE_COW: u64 = pte::soft::COW;
const PTE_COW_READONLY: u64 = pte::soft::COW_READONLY;
const PTE_COW_SETTLING: u64 = pte::soft::COW_SETTLING;
const PTE_FILE_COW: u64 = pte::soft::FILE_COW;
pub const PTE_SHARED: u64 = pte::soft::SHARED;
pub(crate) const PTE_SHARED_READONLY: u64 = pte::soft::SHARED_READONLY;
pub(crate) const PTE_USER_NONE: u64 = pte::soft::USER_NONE;
pub(crate) const PTE_PRIVATE_DEVICE: u64 = pte::soft::PRIVATE_DEVICE;
pub(crate) const PTE_GUEST_RAM: u64 = pte::soft::GUEST_RAM;

const ADDR_MASK: u64 = pte::ADDRESS;
const ENTRIES_PER_TABLE: usize = 512;
/// End of the addresses of programs, the same as on x86-64.
const USER_END: u64 = 1 << 47;

/// boot.S maps VA 0xFFFF_0000_8000_0000 to PA 0x4000_0000.
pub const PHYS_TO_VIRT_OFFSET: u64 = 0xFFFF_0000_4000_0000;
const KERNEL_RAM: core::ops::Range<u64> = 0xFFFF_0000_8000_0000..0xFFFF_0000_C000_0000;

mod faults;
pub(crate) mod blocks;
mod demand;
pub(crate) mod debug_access;
mod device_pages;
mod fork;
mod image_frames;
mod mapping;
mod readers;
mod reclaim;
mod rights;
mod spaces;
mod tables;
mod user_pages;
mod written;

pub(crate) use faults::*;
pub(crate) use demand::*;
pub(crate) use device_pages::*;
pub(crate) use fork::*;
pub(crate) use image_frames::*;
pub(crate) use mapping::*;
pub(crate) use reclaim::*;
pub(crate) use rights::*;
pub(crate) use spaces::*;
pub(crate) use tables::*;
pub(crate) use user_pages::*;
pub(crate) use written::*;

// The same code as on x86-64.
#[cfg(feature = "kunit")]
#[path = "../virtual_mem/cow_test.rs"]
mod cow_test;
#[cfg(feature = "kunit")]
pub(crate) use cow_test::*;
#[cfg(feature = "kunit")]
mod closed_test;
#[cfg(feature = "kunit")]
pub(crate) use closed_test::closed_page_stays_closed;
#[cfg(feature = "kunit")]
mod parallel_test;
#[cfg(feature = "kunit")]
pub(crate) use parallel_test::one_page_on_all_processors;
#[path = "../virtual_mem/access.rs"]
mod access;
#[path = "../virtual_mem/file_cow.rs"]
pub(crate) mod file_cow;
#[path = "../virtual_mem/foreign.rs"]
pub(crate) mod foreign;
#[path = "../virtual_mem/forking.rs"]
mod forking;
pub(crate) use forking::is_forking;
pub use forking::{ForkGate, LayoutChange};
include!("../virtual_mem/frames.rs");
