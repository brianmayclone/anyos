//! Host services for the AML worker. Each firmware mapping owns its virtual pages.
use super::pit;
use crate::{
    boot_info::{BootInfo, E820Entry, E820_TYPE_ACPI_RECLAIMABLE, E820_TYPE_RESERVED, UEFI_MMIO},
    memory::{
        address::{PhysAddr, VirtAddr},
        virtual_mem,
    },
    sync::spinlock::Spinlock,
};
use alloc::{
    alloc::{alloc, dealloc, Layout},
    vec::Vec,
};
use core::{
    ffi::{c_char, CStr},
    ptr,
};

const BASE: u64 = 0xffff_ffff_d400_0000;
const PAGES: usize = 4096;
use crate::drivers::pci_msi::ecam::{AmlRegion, McfgSegment};

#[derive(Clone, Copy)]
enum PageUse {
    Free,
    Mapped,
    Ecam { bdf: u16, len: u16 },
}
static USED: Spinlock<[PageUse; PAGES]> = Spinlock::new([PageUse::Free; PAGES]);
static ECAM: Spinlock<Option<McfgSegment>> = Spinlock::new(None);

pub(crate) fn set_ecam(segment: McfgSegment) {
    *ECAM.lock() = Some(segment);
}
static FIRMWARE: Spinlock<Vec<E820Entry>> = Spinlock::new(Vec::new());

pub(crate) fn init(info: &BootInfo) {
    FIRMWARE
        .lock()
        .extend_from_slice(unsafe { info.memory_map() });
}

type GpioWindows = [[u64; 2]; 4];
static GPIO_WINDOWS: Spinlock<Option<GpioWindows>> = Spinlock::new(None);

// PCI BARs and motherboard MMIO may occupy holes in the E820 map. Explicit
// loader/runtime reservations and all RAM entries take precedence over _CRS.
fn device_range(start: u64, end: u64) -> bool {
    !FIRMWARE.lock().iter().any(|e| {
        e.base_addr < end
            && start < e.base_addr.saturating_add(e.length)
            && (e.entry_type != E820_TYPE_RESERVED
                || !matches!(e.acpi_extended, UEFI_MMIO | crate::boot_info::UEFI_RESERVED))
    })
}

#[no_mangle]
unsafe extern "C" fn anyos_pad_gpio_regions(regions: *const GpioWindows) -> bool {
    if regions.is_null() {
        return false;
    }
    let ranges = regions.read_unaligned();
    for (idx, &[base, length]) in ranges.iter().enumerate() {
        // INT34BB has three windows. Its unused fourth slot stays empty
        // and can never contain a nonempty SystemMemory mapping.
        if idx == 3 && base == 0 && length == 0 {
            continue;
        }
        let Some(end) = base.checked_add(length) else {
            return false;
        };
        if base < 0xf000_0000
            || end > 1 << 32
            || base & 4095 != 0
            || !(4096..=65536).contains(&length)
            || length & 4095 != 0
            || !device_range(base, end)
            || ranges[..idx]
                .iter()
                .any(|&[other, len]| base < other + len && other < end)
        {
            return false;
        }
    }
    let mut saved = GPIO_WINDOWS.lock();
    if saved.as_ref().is_some_and(|existing| existing != &ranges) {
        return false;
    }
    *saved = Some(ranges);
    true
}

fn firmware_type(start: u64, end: u64) -> Option<(u32, u32)> {
    FIRMWARE
        .lock()
        .iter()
        .find(|e| {
            e.base_addr <= start
                && e.base_addr
                    .checked_add(e.length)
                    .is_some_and(|limit| end <= limit)
        })
        .map(|e| (e.entry_type, e.acpi_extended))
}

// uACPI may retain and modify table data. Take a snapshot so neither
// DataTableRegion nor a BIOS table in ROM requires writable firmware.
#[no_mangle]
unsafe extern "C" fn uacpi_kernel_map(phys: u64, len: usize) -> *mut u8 {
    let failed = usize::MAX as *mut u8;
    let Some(end) = phys.checked_add(len as u64) else {
        return failed;
    };
    if len == 0 || len > 4 * 1024 * 1024 || end > 1 << 52 {
        return failed;
    }
    let rsdp = super::acpi_pm::rsdp_phys().is_some_and(|p| phys >= p && end <= p + 36);
    if !rsdp
        && !(phys >= 0xe0000 && end <= 0x100000)
        && !matches!(
            firmware_type(phys, end),
            Some((E820_TYPE_ACPI_RECLAIMABLE | 4, _))
        )
    {
        return failed;
    }
    let Some(src) = map_range(phys, len, 1) else {
        return failed;
    };
    let copy = uacpi_kernel_alloc(len);
    if !copy.is_null() {
        ptr::copy_nonoverlapping(src as *const u8, copy, len);
    }
    uacpi_kernel_unmap(src as usize, len);
    if copy.is_null() {
        failed
    } else {
        copy
    }
}

#[no_mangle]
extern "C" fn anyos_aml_region_map(phys: u64, len: usize) -> *mut u8 {
    let failed = usize::MAX as *mut u8;
    let Some(end) = phys.checked_add(len as u64) else {
        return failed;
    };
    if len == 0 || end > 1 << 52 {
        return failed;
    }
    let segment = *ECAM.lock();
    if let Some(segment) = segment {
        match segment.aml_region(phys, end) {
            AmlRegion::Outside => {}
            AmlRegion::Denied => {
                crate::serial_verbose_println!("AML region: invalid PCI header {:#x}+{}", phys, len);
                return failed;
            }
            AmlRegion::Header => {
                // Reserve an opaque handle, never map firmware-reserved pages.
                // The low byte is the conventional PCI register offset.
                let bdf = ((phys - segment.base_address) >> 12) as u16;
                let mut used = USED.lock();
                let Some(page) = used.iter().position(|v| matches!(v, PageUse::Free)) else {
                    return failed;
                };
                used[page] = PageUse::Ecam { bdf, len: len as u16 };
                return (BASE + page as u64 * 4096 + (phys & 255)) as *mut u8;
            }
        }
    }
    let flags = match firmware_type(phys, end) {
        Some((4, _)) => 3,
        Some((E820_TYPE_RESERVED, UEFI_MMIO)) => 0x13,
        _ if GPIO_WINDOWS.lock().as_ref().is_some_and(|r| {
            r.iter()
                .any(|&[base, length]| phys >= base && end <= base + length)
        }) =>
        {
            0x13
        }
        _ => {
            crate::serial_verbose_println!("AML region: blocked {:#x}+{} MCFG={:?}", phys, len,
                segment.map(|s| s.base_address));
            return failed;
        }
    };
    map_range(phys, len, flags).map_or(failed, |p| p as *mut u8)
}

// Only default AML handlers receive these handles. Never dereference one.
fn ecam_handle(ptr: *mut u8) -> Option<(u16, usize)> {
    let page = (ptr as u64).checked_sub(BASE)? / 4096;
    match USED.lock().get(page as usize)? {
        PageUse::Ecam { bdf, len } => Some((*bdf, *len as usize)),
        _ => None,
    }
}

extern "C" {
    fn uacpi_system_memory_read(ptr: *mut u8, off: usize, width: u8, out: *mut u64) -> u32;
    fn uacpi_system_memory_write(ptr: *mut u8, off: usize, width: u8, value: u64) -> u32;
}

#[no_mangle]
unsafe extern "C" fn anyos_aml_memory_read(ptr: *mut u8, off: usize, width: u8, out: *mut u64) -> u32 {
    if let Some((bdf, len)) = ecam_handle(ptr) {
        if !McfgSegment::aml_read(ptr as usize, len, off, width) {
            return 7; // UACPI_STATUS_INVALID_ARGUMENT
        }
        let reg = (ptr as usize & 255) + off;
        let Some(value) = crate::drivers::pci::config_access(
            (bdf >> 8) as u8, ((bdf >> 3) & 31) as u8, (bdf & 7) as u8,
            reg as u8, width, None,
        ) else {
            return 8;
        };
        out.write_unaligned(u64::from(value));
        return 0;
    }
    uacpi_system_memory_read(ptr, off, width, out)
}

#[no_mangle]
unsafe extern "C" fn anyos_aml_memory_write(ptr: *mut u8, off: usize, width: u8, value: u64) -> u32 {
    if ecam_handle(ptr).is_some() {
        return 8; // UACPI_STATUS_UNIMPLEMENTED
    }
    uacpi_system_memory_write(ptr, off, width, value)
}

pub(crate) struct DeviceMapping {
    base: u64,
    len: usize,
}

impl DeviceMapping {
    pub(crate) fn new(phys: u64, len: usize) -> Option<Self> {
        let end = phys.checked_add(len as u64)?;
        if len == 0 || end > 1 << 52 || phys & 4095 != 0 || len & 4095 != 0 {
            return None;
        }
        // PCI/ACPI MMIO may lie in a firmware address hole or an explicit
        // reserved window. Never claim system RAM or ACPI tables as registers.
        if !device_range(phys, end) {
            return None;
        }
        Some(Self {
            base: map_range(phys, len, 0x13)?,
            len,
        })
    }

    pub(crate) fn base(&self) -> u64 {
        self.base
    }
}

impl Drop for DeviceMapping {
    fn drop(&mut self) {
        uacpi_kernel_unmap(self.base as usize, self.len);
    }
}

fn map_range(phys: u64, len: usize, flags: u64) -> Option<u64> {
    let offset = phys & 4095;
    let pages = (offset as usize + len).div_ceil(4096);
    if pages > PAGES {
        return None;
    }
    let first = {
        let mut used = USED.lock();
        let mut count = 0;
        let Some(last) = used.iter().position(|busy| {
            count = if matches!(busy, PageUse::Free) { count + 1 } else { 0 };
            count == pages
        }) else {
            return None;
        };
        let first = last + 1 - pages;
        used[first..=last].fill(PageUse::Mapped);
        first
    };
    let virt = BASE + first as u64 * 4096;
    for n in 0..pages {
        let delta = n as u64 * 4096;
        if !virtual_mem::map_page(
            VirtAddr::new(virt + delta),
            PhysAddr::new(phys - offset + delta),
            flags | virtual_mem::page_nx_flag(),
        ) {
            release(first, n, pages);
            return None;
        }
    }
    Some(virt + offset)
}

fn release(first: usize, mapped: usize, reserved: usize) {
    for page in first..first + mapped {
        virtual_mem::unmap_page(VirtAddr::new(BASE + page as u64 * 4096));
    }
    if mapped != 0 {
        super::smp::tlb_shootdown_full();
    }
    USED.lock()[first..first + reserved].fill(PageUse::Free);
}

#[no_mangle]
extern "C" fn uacpi_kernel_unmap(addr: usize, len: usize) {
    if !(BASE..BASE + PAGES as u64 * 4096).contains(&(addr as u64)) {
        unsafe { uacpi_kernel_free(addr as *mut u8) };
        return;
    }
    let offset = addr as u64 - BASE;
    if ecam_handle(addr as *mut u8).is_some() {
        USED.lock()[(offset / 4096) as usize] = PageUse::Free;
        return;
    }
    let pages = ((offset as usize & 4095) + len).div_ceil(4096);
    release((offset / 4096) as usize, pages, pages);
}

#[no_mangle]
unsafe extern "C" fn uacpi_kernel_alloc(size: usize) -> *mut u8 {
    let Some(len) = size.checked_add(16) else {
        return ptr::null_mut();
    };
    let Ok(layout) = Layout::from_size_align(len, 16) else {
        return ptr::null_mut();
    };
    let base = alloc(layout);
    if base.is_null() {
        return base;
    }
    (base as *mut usize).write(len);
    base.add(16)
}

#[no_mangle]
unsafe extern "C" fn uacpi_kernel_free(addr: *mut u8) {
    if !addr.is_null() {
        let base = addr.sub(16);
        dealloc(
            base,
            Layout::from_size_align_unchecked((base as *const usize).read(), 16),
        );
    }
}
#[no_mangle]
unsafe extern "C" fn uacpi_kernel_log(level: u32, message: *const c_char) {
    if level <= 2 && !message.is_null() {
        if let Ok(s) = CStr::from_ptr(message).to_str() {
            if s.contains("unable to attach") || s.contains("unable to map") {
                crate::serial_verbose_println!("AML attach: {}", s.trim_end());
            } else {
                crate::serial_verbose_println!("ACPI AML: {}", s.trim_end());
            }
        }
    }
}
#[no_mangle]
extern "C" fn uacpi_kernel_get_nanoseconds_since_boot() -> u64 {
    pit::elapsed_100ns() * 100
}
#[no_mangle]
extern "C" fn uacpi_kernel_sleep(ms: u64) {
    let mut remaining = ms;
    while remaining > 0 {
        let chunk = remaining.min(60_000) as u32;
        crate::task::scheduler::sleep_until(
            pit::get_ticks().wrapping_add((chunk * pit::TICK_HZ).div_ceil(1000)),
        );
        remaining -= u64::from(chunk);
    }
}
#[no_mangle]
extern "C" fn uacpi_kernel_stall(us: u8) {
    let start = pit::elapsed_100ns();
    while pit::elapsed_100ns().wrapping_sub(start) < u64::from(us) * 10 {
        core::hint::spin_loop();
    }
}
#[no_mangle]
extern "C" fn uacpi_kernel_get_thread_id() -> usize {
    crate::task::scheduler::current_tid() as usize
}
