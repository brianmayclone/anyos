//! QEMU virt. UEFI enters with an identity map and initialized PL011.
//! The kernel's boot.S owns the EL2 to EL1 transition and page tables.
use super::{boot, screen, serial_print, AllocateType, FramebufferFormat, KernelImage,
            MemoryAttribute, MemoryType, E820_RESERVED, E820_USABLE};
use core::{arch::asm, ptr};
use uefi::mem::memory_map::{MemoryDescriptor, MemoryMapMut, MemoryMapOwned};

pub(super) const MEMORY_MAP_ADDR: u64 = 0x403f_9000;
pub(super) const BOOT_INFO_ADDR: u64 = 0x403f_f000;
const BASE: u64 = 0x4040_0000;
/// Below the memory map: a mark and 32 random bytes. Must match the kernel.
const SEED_ADDR: u64 = 0x403f_8000;
const SEED_MARK: u64 = u64::from_le_bytes(*b"anyOSrng");

/// Pass on random numbers of the firmware, if it has any.
fn seed() -> Option<()> {
    let handle = boot::get_handle_for_protocol::<uefi::proto::rng::Rng>().ok()?;
    let mut random = boot::open_protocol_exclusive::<uefi::proto::rng::Rng>(handle).ok()?;
    let mut bytes = [0u8; 32];
    random.get_rng(None, &mut bytes).ok()?;
    let page = boot::allocate_pages(AllocateType::Address(SEED_ADDR), MemoryType::LOADER_DATA, 1).ok()?;
    unsafe {
        page.cast::<u64>().write(SEED_MARK);
        page.add(8).cast::<[u8; 32]>().write(bytes);
    }
    Some(())
}

pub(super) fn serial_init() {}

pub(super) fn serial_write_byte(b: u8) {
    let uart = 0x0900_0000 as *mut u32;
    unsafe {
        while uart.add(6).read_volatile() & 32 != 0 { core::hint::spin_loop(); }
        uart.write_volatile(u32::from(b));
    }
}

pub(super) fn halt(message: &str) -> ! {
    serial_print(message);
    loop { unsafe { asm!("wfe", options(nomem, nostack)); } }
}

pub(super) fn sorted(mut map: MemoryMapOwned) -> MemoryMapOwned {
    map.sort();
    map
}

pub(super) fn memory_type(d: &MemoryDescriptor, kind: u32) -> u32 {
    if d.att.contains(MemoryAttribute::RUNTIME) { return E820_RESERVED; }
    if d.ty == MemoryType::LOADER_DATA { E820_USABLE } else { kind }
}

// Stage the file separately. Firmware allocates the destination only after
// validating the entire program table, including the zero-filled portions.
pub(super) fn allocate_kernel_region(size: usize) -> Option<u64> {
    let p = boot::allocate_pages(AllocateType::AnyPages, MemoryType::LOADER_DATA,
                                size.div_ceil(4096)).ok()?;
    Some(p.as_ptr() as u64)
}

pub(super) fn prepare(image: KernelImage, screen: screen::Screen) -> Option<(KernelImage, u64)> {
    let source = image.phys_start as *mut u8;
    let file = unsafe { core::slice::from_raw_parts(source, image.size) };
    let Some(elf) = super::elf::parse(file, 183, BASE, BASE + (128 << 20)) else {
        serial_print("[UEFI] Invalid ARM64 kernel ELF\n");
        screen.failure("Invalid ARM64 kernel ELF", "Replace System/kernel.bin on the EFI partition");
        return None;
    };
    if screen.format != FramebufferFormat::Bgr {
        serial_print("[UEFI] ARM64 needs a BGRX framebuffer\n");
        return None;
    }
    let (entry, end) = (elf.entry, elf.end);
    if seed().is_none() { serial_print("[UEFI] No random numbers from the firmware\n"); }
    let bytes = (end - MEMORY_MAP_ADDR) as usize;
    let Ok(buffer) = boot::allocate_pages(AllocateType::Address(MEMORY_MAP_ADDR),
                                        MemoryType::LOADER_DATA, bytes.div_ceil(4096)) else {
        serial_print("[UEFI] ARM64 kernel address range unavailable\n");
        return None;
    };
    unsafe {
        ptr::write_bytes(buffer.as_ptr(), 0, bytes);
        for segment in elf.segments {
            ptr::copy_nonoverlapping(segment.bytes.as_ptr(), segment.address as *mut u8,
                                     segment.bytes.len());
        }
        boot::free_pages(ptr::NonNull::new(source)?, image.size.div_ceil(4096)).ok()?;
    }
    Some((KernelImage { phys_start: BASE, size: (end - BASE) as usize }, entry))
}

/// No stack or Rust accesses after turning off the current translation regime.
pub(super) unsafe fn jump(entry: u64, image: KernelImage) -> ! {
    asm!(
        "msr daifset, #15", "mrs x3, ctr_el0", "ubfx x3, x3, #16, #4",
        "mov x4, #4", "lsl x4, x4, x3",
        "2:", "dc civac, x5", "add x5, x5, x4", "cmp x5, x2", "b.lo 2b",
        "dsb sy", "ic iallu", "dsb sy", "isb",
        "mrs x3, CurrentEL", "cmp x3, #8", "b.eq 3f",
        "mrs x3, sctlr_el1", "bic x3, x3, #1", "bic x3, x3, #4", "bic x3, x3, #4096",
        "msr sctlr_el1, x3", "isb", "br x1",
        "3:", "mrs x3, sctlr_el2", "bic x3, x3, #1", "bic x3, x3, #4", "bic x3, x3, #4096",
        "msr sctlr_el2, x3", "isb", "br x1",
        in("x0") BOOT_INFO_ADDR, in("x1") entry, in("x2") BASE + image.size as u64,
        in("x5") SEED_ADDR, options(noreturn, nostack)
    )
}
