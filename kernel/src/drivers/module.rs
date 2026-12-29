//! Loads relocatable driver modules and provides their kernel services.
//!
//! Modules run with full kernel rights. `/System/etc/modules.conf` names one
//! module per line, each stored as `/System/Drivers/modules/NAME.mod`. Without
//! that file nothing is loaded, and the text mode boot entry ignores it. For
//! driver development `live` can also do that later and unload them again, and
//! `own` starts the drivers that the owner of the computer installed.
//! The C side of the interface is `drivers/module/include/anyos_module.h`.
#[path = "../../../drivers/module/image.rs"]
mod image;
pub(crate) mod graphics_trial;
pub(super) mod kept;
pub(crate) mod device;
pub(crate) mod host;
pub(crate) mod live;
pub(crate) mod own;
pub mod program;
mod services;
#[cfg(feature = "signed-drivers")]
mod signed;
#[cfg(feature = "kept-drivers")]
pub(crate) mod stay;
mod store;
#[cfg(feature = "visit-drivers")]
pub(crate) mod trying;
pub(crate) mod visit;
pub(crate) use services::power;
mod window;

use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, virtual_mem,
};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use image::{Module, PAGE};
use live::{Image, Origin};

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
    let prepared = live::prepare();
    if prepared {
        live::start_host_driver();
    }
    let has = |mode: &str| params.split_whitespace().any(|p| p == mode);
    // The text mode has its own sign-in, so it ends a visit.
    let test = if has("setup") { None } else { visit::start(!has("nogui")) };
    let config = if has("nogui") || has("setup") { None } else { configuration() };
    let mut local = graphics_trial::begin(params, config.as_deref(), test.is_some());
    let mut names = config.unwrap_or_default();
    if has("nogui") || has("setup") {
        return;
    }
    // A visit can begin at any time and may bring a driver.
    let prepared = prepared || cfg!(feature = "signed-drivers") && window::prepare();
    // The start menu asks for the full driver of a card, for this start only.
    let chosen = params.split_whitespace().find_map(|p| match p {
        "gpu=i915" => Some("i915"),
        "gpu=amdgpu" => Some("amdgpu"),
        "gpu=nvidia-open" => Some("nvidia"),
        _ => None,
    });
    // A visit can ask for the same, unless the start menu says something else.
    let test = test.filter(|_| !params.split_whitespace().any(|p| p.starts_with("gpu=")));
    let test = test.or_else(|| local.as_ref().map(|_| graphics_trial::NAME));
    if let Some(name) = test {
        let usual = graphics_trial::every_start();
        let source = match local {
            _ if usual => "chosen for every start",
            Some(_) => "local graphics trial",
            None => "driver visit",
        };
        crate::serial_println!("{}: this start {} {}", source, if usual { "uses" } else { "tests" }, name);
        #[cfg(not(test))]
        {
            crate::drivers::gpu::picture::choose(&format!("gpu={name}"));
            // Like the entry in the start menu. It may be all there is to see.
            if !usual {
                crate::drivers::rsod::enable_boot_log();
            }
        }
    }
    let chosen = chosen.or(test);
    if let Some(name) = chosen.filter(|name| !names.iter().any(|n| n == name)) {
        names.push(name.into());
    }
    if chosen.is_some() {
        services::display::STATE.store(services::display::WANTED, Ordering::SeqCst);
    }
    let without = has("nodrivers");
    let own = !without && own::any();
    #[cfg(feature = "kept-drivers")]
    if !without && stay::any() {
        // In a thread, after those of anyOS.
        stay::start();
    }
    if names.is_empty() && !own {
        return;
    }
    if !prepared && !window::prepare() {
        crate::serial_println!("Module: no address space for mappings");
        return;
    }
    for name in &names {
        if !live::valid(name) {
            crate::serial_println!("Module: invalid name in modules.conf");
            continue;
        }
        // Keep the exact module bytes whose digest matched the request.
        let checked = if name == graphics_trial::NAME { local.take() } else { None };
        match checked.map_or_else(|| read(name), Ok).and_then(|file| link(&file, Origin::Shipped, |_| Ok(()))) {
            Err(why) => crate::serial_println!("Module {}: {}", name, why),
            Ok(image) => live::start(name, image, Origin::Shipped),
        }
    }
    if let Some(name) = chosen {
        live::wait_started(name);
        // From here on the desktop uses the picture there is.
        if services::display::STATE.swap(services::display::CLOSED, Ordering::SeqCst) != services::display::CLOSED {
            crate::serial_println!("Module {}: no picture for the desktop", name);
        }
    }
    if own {
        own::start(&names.iter().map(String::as_str).collect::<Vec<_>>());
    }
}

/// The names in modules.conf.
fn shipped() -> Vec<String> {
    configuration().unwrap_or_default()
}

/// An absent file means no configured modules. An unreadable one blocks a local trial.
fn configuration() -> Option<Vec<String>> {
    use crate::fs::vfs::{self, FsError};
    const PATH: &str = "/System/etc/modules.conf";
    let list = match vfs::read_file_to_vec(PATH) {
        Ok(list) => list,
        Err(FsError::NotFound) if matches!(vfs::lstat(PATH), Err(FsError::NotFound)) => {
            return Some(Vec::new());
        }
        Err(_) => return None,
    };
    let list = String::from_utf8_lossy(&list);
    Some(list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect())
}

/// Links a copy that never runs, to see whether the driver fits. Returns the
/// kernel it was built for.
fn kernel_of(file: &[u8]) -> Result<String, String> {
    /// Any address that reaches the kernel like the real one.
    const BASE: u64 = 0xffff_ffff_b000_0000;
    let module = Module::parse(file)?;
    let bytes = module.layout.pages() * PAGE;
    let mut copy: Vec<u8> = Vec::new();
    copy.try_reserve_exact(bytes).map_err(|_| "out of memory")?;
    copy.resize(bytes, 0);
    module.link(&mut copy, BASE, &services::lookup)?;
    module.export("anyos_module_init", BASE).ok_or("no anyos_module_init")?;
    let Some(at) = module.export("anyos_module_kernel", BASE) else { return Ok(String::new()) };
    let text = copy.get((at - BASE) as usize..).unwrap_or(&[]).split(|&b| b == 0).next();
    Ok(String::from_utf8_lossy(text.unwrap_or(&[])).into_owned())
}

fn read(name: &str) -> Result<Vec<u8>, String> {
    let path = format!("/System/Drivers/modules/{name}.mod");
    crate::fs::vfs::read_file_to_vec(&path).map_err(|_| "file not found".into())
}

/// No processor can reach the pages any more when their frames are freed. The
/// addresses are not used again, so a forgotten pointer hits an empty page.
fn unmap(base: u64, frames: &[PhysAddr]) {
    for i in 0..frames.len() {
        virtual_mem::unmap_page(VirtAddr::new(base + (i * PAGE) as u64));
    }
    crate::arch::x86::smp::flush_shared_kernel_mappings();
    frames.iter().for_each(|&f| physical::free_frame(f));
}

/// Map, link and protect the image. `check` can still refuse it. A driver that
/// the owner of the computer installed finds only free devices.
fn link(file: &[u8], origin: Origin, check: impl FnOnce(&Image) -> Result<(), String>) -> Result<Image, String> {
    let module = Module::parse(file)?;
    let layout = module.layout;
    // Calls into the kernel have a range of 2 GiB, so the image shares the
    // address range of the smaller driver format.
    let base = super::kdrv::reserve_image(layout.pages()).ok_or("driver address range is full")?;
    let nx = virtual_mem::page_nx_flag();
    let mut frames: Vec<PhysAddr> = Vec::new();
    frames.try_reserve_exact(layout.pages()).map_err(|_| "out of memory")?;
    for i in 0..layout.pages() {
        let Some(frame) = physical::alloc_frame() else {
            unmap(base, &frames);
            return Err("out of memory".into());
        };
        if !virtual_mem::map_page(VirtAddr::new(base + (i * PAGE) as u64), frame, WRITE | nx) {
            physical::free_frame(frame);
            unmap(base, &frames);
            return Err("page mapping failed".into());
        }
        frames.push(frame);
    }
    let bytes = unsafe { core::slice::from_raw_parts_mut(base as *mut u8, layout.pages() * PAGE) };
    bytes.fill(0);
    let lookup = match origin {
        Origin::Shipped => services::lookup,
        Origin::Own => services::lookup_own,
        #[cfg(feature = "signed-drivers")]
        Origin::Signed => services::lookup_visit,
    };
    let image = module.link(bytes, base, &lookup).and_then(|()| {
        let text = |at: u64| {
            let text = bytes.get((at - base) as usize..).unwrap_or(&[]).split(|&b| b == 0).next();
            String::from_utf8_lossy(text.unwrap_or(&[])).into_owned()
        };
        let image = Image {
            base,
            frames: Vec::new(),
            init: module.export("anyos_module_init", base).ok_or("no anyos_module_init")?,
            exit: module.export("anyos_module_exit", base),
            kernel: module.export("anyos_module_kernel", base).map_or(String::new(), text),
            sections: module.places().map(|at| base + at as u64).collect(),
        };
        check(&image).map(|()| image)
    });
    let mut image = match image {
        Ok(image) => image,
        Err(why) => {
            unmap(base, &frames);
            return Err(why);
        }
    };
    // From here on no page is both writable and executable.
    for (i, &frame) in frames.iter().take(layout.code + layout.constants).enumerate() {
        let flags = if i < layout.code { 0 } else { nx };
        if !virtual_mem::map_page(VirtAddr::new(base + (i * PAGE) as u64), frame, flags) {
            unmap(base, &frames);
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
    image.frames = frames;
    Ok(image)
}
