//! VESA VBE framebuffer information storage.
//!
//! Captures framebuffer address, dimensions, pitch, and bit depth from the
//! boot info structure. Used by the compositor and GPU drivers for display setup.
//!
//! GPU drivers that change the active framebuffer (e.g. VirtIO GPU switching to
//! guest RAM) call [`update()`] — registered hooks are notified automatically.

use crate::boot_info::BootInfo;

mod owner;

/// Framebuffer information from VESA VBE mode
pub struct FramebufferInfo {
    pub gop_owner: Option<(u8, u8, u8)>,
    pub addr: u64,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
    pub bpp: u8,
}

static mut FB_INFO: Option<FramebufferInfo> = None;

/// Change hook: called synchronously when [`update()`] stores new FB parameters.
/// Signature: `fn(addr, pitch, width, height)`.
static mut ON_CHANGE: Option<fn(u64, u32, u32, u32)> = None;

/// Initialize framebuffer from boot info
pub fn init(boot_info: &BootInfo) {
    let addr32 = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr).read_unaligned() };
    let addr64 = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr64).read_unaligned() };
    let pitch = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_pitch).read_unaligned() };
    let width = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_width).read_unaligned() };
    let height = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_height).read_unaligned() };
    let bpp = unsafe { core::ptr::addr_of!((*boot_info).framebuffer_bpp).read_unaligned() };
    let boot_mode = unsafe { core::ptr::addr_of!((*boot_info).boot_mode).read_unaligned() };
    let addr = if boot_mode == 1 && addr64 != 0 {
        addr64
    } else {
        addr32 as u64
    };

    if addr == 0 || width == 0 || height == 0 {
        crate::serial_verbose_println!("  Framebuffer: not available (no VESA mode set)");
        return;
    }

    let gop_owner = boot_info.gop_owner();
    if let Some((bus, slot, function)) = gop_owner {
        crate::serial_verbose_println!("GOP owner PCI {:02x}:{:02x}.{}", bus, slot, function);
    }
    unsafe {
        FB_INFO = Some(FramebufferInfo {
            gop_owner,
            addr,
            pitch,
            width,
            height,
            bpp,
        });
    }

    crate::serial_verbose_println!(
        "[OK] Framebuffer: {}x{}x{} at {:#014x}, pitch={}",
        width,
        height,
        bpp,
        addr,
        pitch
    );
}

/// The card with the picture of the firmware, noted once. `FB_INFO` forgets it
/// when the picture changes its size.
static mut FIRMWARE: Option<Option<owner::Place>> = None;

/// Whether this card shows the picture of the firmware, or may show it
pub fn carries(card: (u8, u8, u8), elsewhere: bool) -> bool {
    owner::carries(card, unsafe { *core::ptr::addr_of!(FIRMWARE) }, elsewhere)
}
/// Once, before any driver of a graphics card
pub fn note_owner(devices: &[super::pci::PciDevice]) {
    find_owner(devices);
    unsafe { *core::ptr::addr_of_mut!(FIRMWARE) = info().map(|fb| fb.gop_owner) };
}

/// Some firmware does not tell which card shows the picture. With a second
/// card in the computer no driver would take it then. Needs the list of devices.
fn find_owner(devices: &[super::pci::PciDevice]) {
    let Some(fb) = info().filter(|fb| fb.gop_owner.is_none()) else { return };
    let cards = devices.iter().map(|d| ((d.bus, d.device, d.function), d.bars, d.class_code == 3));
    let Some(owner) = owner::holder(fb.addr, cards) else { return };
    crate::serial_println!("The picture lies in the memory of {:02x}:{:02x}.{}", owner.0, owner.1, owner.2);
    unsafe {
        if let Some(info) = (*core::ptr::addr_of_mut!(FB_INFO)).as_mut() {
            info.gop_owner = Some(owner);
        }
    }
}

/// Take the picture of the emulated card at 00:02.0, which has no UEFI driver.
/// See tests/drivers/intel_boot.py.
#[cfg(feature = "intel-boot-guest-test")]
pub fn take_emulated_intel() {
    use super::pci::{pci_config_read32, pci_config_write32};
    use crate::memory::{address::{PhysAddr, VirtAddr}, virtual_mem};
    let read = |at| pci_config_read32(0, 2, 0, at);
    pci_config_write32(0, 2, 0, 4, read(4) & 0xffff | 6);
    let addr = u64::from(read(0x1c)) << 32 | u64::from(read(0x18) & !15);
    for at in (addr..addr + 4096 * 768).step_by(4096) {
        // Writable, uncached. The boot loader maps only a real GOP.
        assert!(virtual_mem::map_page(VirtAddr::new(at), PhysAddr::new(at), 0x12));
    }
    update(addr, 4096, 1024, 768, 32);
    unsafe {
        if let Some(info) = (*core::ptr::addr_of_mut!(FB_INFO)).as_mut() {
            info.gop_owner = Some((0, 2, 0));
        }
    }
}

/// Update framebuffer parameters at runtime (e.g. GPU driver changed resolution
/// or switched to a different backing buffer). Notifies registered hooks.
pub fn update(addr: u64, pitch: u32, width: u32, height: u32, bpp: u8) {
    update_of(None, addr, pitch, width, height, bpp)
}

/// The same for a picture that this PCI function shows.
pub fn update_of(owner: Option<(u8, u8, u8)>, addr: u64, pitch: u32, width: u32, height: u32, bpp: u8) {
    unsafe {
        FB_INFO = Some(FramebufferInfo {
            gop_owner: owner,
            addr,
            pitch,
            width,
            height,
            bpp,
        });

        if let Some(hook) = ON_CHANGE {
            hook(addr, pitch, width, height);
        }
    }
}

/// The same picture memory got another size at runtime. The kernel's own map of
/// it only covers the mode of the start, so the last picture and the crash
/// screen would write past it. Needs the kernel's page tables.
#[cfg(target_arch = "x86_64")]
pub fn resized(addr: u64, pitch: u32, width: u32, height: u32) {
    let Some(old) = info() else { return };
    // Some drivers have already reported the new mode themselves.
    if old.addr != addr || (old.pitch, old.width, old.height) == (pitch, width, height) {
        return;
    }
    let size = pitch as u64 * height as u64;
    if crate::memory::virtual_mem::map_framebuffer_region(addr, size) {
        update_of(old.gop_owner, addr, pitch, width, height, old.bpp);
    }
}

/// Whether the picture memory at `addr` can be written right now. The kernel
/// sees it at its physical address, but not every address space has that map:
/// Linux and Windows programs and the threads of Windows drivers run without.
/// An interrupt can come in any of them and must ask before it draws. A
/// program may even have a page of its own at the same address.
#[cfg(target_arch = "x86_64")]
pub fn reachable(addr: u64) -> bool {
    use crate::memory::{address::VirtAddr, virtual_mem};
    // The upper half is the same everywhere.
    addr >= 1 << 47 || virtual_mem::virt_to_phys(VirtAddr::new(addr)) == Some(addr)
}

/// An interrupt of the boot screen in an address space without its memory.
#[cfg(all(target_arch = "x86_64", feature = "kunit"))]
pub fn reachable_test(ctx: &mut crate::kunit::TestContext) {
    use crate::memory::virtual_mem;
    let Some(addr) = info().map(|fb| fb.addr) else {
        ctx.expect_true(true, "no picture memory in this machine");
        return;
    };
    let Some(space) = virtual_mem::create_user_page_directory_no_low_identity() else {
        ctx.expect_true(false, "an address space");
        return;
    };
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let old = virtual_mem::current_cr3();
    let set = |cr3: u64| unsafe {
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
    };
    set(virtual_mem::kernel_cr3());
    let kernel = reachable(addr);
    set(space.as_u64());
    let driver = reachable(addr);
    // Must not touch the picture. This stopped the computer before.
    super::boot_console::spin_in_test();
    set(old);
    crate::arch::hal::restore_interrupt_state(saved);
    virtual_mem::destroy_user_page_directory(space);
    ctx.expect_true(kernel, "the kernel reaches the picture");
    ctx.expect_true(!driver, "a driver thread does not reach the picture");
}

/// Register a hook that is called when framebuffer parameters change.
/// Only one hook is supported (boot_console). Called during early boot,
/// before interrupts — no synchronization needed.
pub fn register_change_hook(hook: fn(u64, u32, u32, u32)) {
    unsafe {
        ON_CHANGE = Some(hook);
    }
}

/// Get framebuffer info (returns None if not initialized or no VESA mode)
pub fn info() -> Option<&'static FramebufferInfo> {
    unsafe { FB_INFO.as_ref() }
}

/// Check if framebuffer is available
pub fn is_available() -> bool {
    unsafe { FB_INFO.is_some() }
}
