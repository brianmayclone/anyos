//! Loads relocatable driver modules and provides their kernel services.
//!
//! Modules run with full kernel rights. `/System/etc/modules.conf` names one
//! module per line, each stored as `/System/Drivers/modules/NAME.mod`. Without
//! that file nothing is loaded, and the text mode boot entry ignores it.
//! The C side of the interface is `drivers/module/include/anyos_module.h`.
#[path = "../../../drivers/module/image.rs"]
mod image;
pub(crate) mod device;
mod services;
pub(crate) use services::power;
mod window;

use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, virtual_mem,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use image::{Module, PAGE};

const WRITE: u64 = 1 << 1;

/// Address range of all loaded modules, empty as long as there is none.
static FIRST: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST: AtomicU64 = AtomicU64::new(0);

/// Module code may use SSE registers, the rest of the kernel never does.
pub fn contains(rip: u64) -> bool {
    (FIRST.load(Ordering::Relaxed)..LAST.load(Ordering::Relaxed)).contains(&rip)
}

/// Runs before the first process exists, see `window::prepare`.
pub fn start(params: &str) {
    if params.split_whitespace().any(|p| p == "nogui") {
        return;
    }
    let Ok(list) = crate::fs::vfs::read_file_to_vec("/System/etc/modules.conf") else { return };
    let list = String::from_utf8_lossy(&list);
    let mut names = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(first) = names.next() else { return };
    if !window::prepare() {
        crate::serial_println!("Module: no address space for mappings");
        return;
    }
    for name in core::iter::once(first).chain(names) {
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            crate::serial_println!("Module: invalid name in modules.conf");
            continue;
        }
        let path = format!("/System/Drivers/modules/{name}.mod");
        let file = crate::fs::vfs::read_file_to_vec(&path).map_err(|_| "file not found".into());
        match file.and_then(|file| load(&file)) {
            Err(why) => crate::serial_println!("Module {}: {}", name, why),
            Ok(entry) => services::run(entry),
        }
    }
}

/// Map, link and protect the image. Returns its entry point.
fn load(file: &[u8]) -> Result<u64, String> {
    let module = Module::parse(file)?;
    let layout = module.layout;
    // Calls into the kernel have a range of 2 GiB, so the image shares the
    // address range of the smaller driver format.
    let base = super::kdrv::reserve_image(layout.pages()).ok_or("driver address range is full")?;
    let nx = virtual_mem::page_nx_flag();
    let mut frames: Vec<PhysAddr> = Vec::new();
    frames.try_reserve_exact(layout.pages()).map_err(|_| "out of memory")?;
    let undo = |frames: &[PhysAddr]| {
        for i in 0..frames.len() {
            virtual_mem::unmap_page(VirtAddr::new(base + (i * PAGE) as u64));
        }
        crate::arch::x86::smp::flush_shared_kernel_mappings();
        frames.iter().for_each(|&f| physical::free_frame(f));
    };
    for i in 0..layout.pages() {
        let Some(frame) = physical::alloc_frame() else {
            undo(&frames);
            return Err("out of memory".into());
        };
        if !virtual_mem::map_page(VirtAddr::new(base + (i * PAGE) as u64), frame, WRITE | nx) {
            physical::free_frame(frame);
            undo(&frames);
            return Err("page mapping failed".into());
        }
        frames.push(frame);
    }
    let bytes = unsafe { core::slice::from_raw_parts_mut(base as *mut u8, layout.pages() * PAGE) };
    bytes.fill(0);
    let entry = module.link(bytes, base, &services::lookup).and_then(|()| {
        module.export("anyos_module_init", base).ok_or("no anyos_module_init".into())
    });
    let entry = match entry {
        Ok(entry) => entry,
        Err(why) => {
            undo(&frames);
            return Err(why);
        }
    };
    // From here on no page is both writable and executable.
    for (i, &frame) in frames.iter().take(layout.code + layout.constants).enumerate() {
        let flags = if i < layout.code { 0 } else { nx };
        if !virtual_mem::map_page(VirtAddr::new(base + (i * PAGE) as u64), frame, flags) {
            undo(&frames);
            return Err("page protection failed".into());
        }
    }
    crate::arch::x86::smp::flush_shared_kernel_mappings();
    crate::serial_println!(
        "Module: {} KiB code, {} KiB constants, {} KiB data at {:#x}",
        layout.code * 4,
        layout.constants * 4,
        layout.data * 4,
        base
    );
    FIRST.fetch_min(base, Ordering::Relaxed);
    LAST.fetch_max(base + (layout.code * PAGE) as u64, Ordering::Relaxed);
    Ok(entry)
}
