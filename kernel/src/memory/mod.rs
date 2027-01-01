//! Memory management subsystem.
//!
//! Provides physical frame allocation, virtual memory paging, kernel heap,
//! and typed address wrappers for safe physical/virtual address manipulation.

pub mod address;
pub mod buddy;
pub mod heap;
#[cfg(target_arch = "x86_64")]
pub mod numa;
#[cfg(target_arch = "x86_64")]
pub mod ops;
pub mod physical;
#[cfg(target_arch = "x86_64")]
pub mod pager;
pub mod physmap;
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) mod shortage;
pub mod slab;
#[cfg(target_arch = "x86_64")]
pub(crate) mod stacks;
pub mod swap;
#[cfg(target_arch = "x86_64")]
pub mod virtual_mem;
#[cfg(target_arch = "aarch64")]
pub mod virtual_mem_stub;
#[cfg(target_arch = "aarch64")]
pub use virtual_mem_stub as virtual_mem;
pub mod user_vmap;
#[cfg(target_arch = "x86_64")]
pub mod user_copy;
pub mod vma;

/// Size of a single memory page/frame in bytes (4 KiB).
pub const FRAME_SIZE: usize = 4096;
