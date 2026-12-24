//! Keep the Intel panel on its firmware mode. Plane surface registers are
//! GPU addresses. They cannot stand in for the CPU-visible framebuffer.
//! Keep pitch, ownership and the full physical address supplied at boot.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;
#[cfg(target_arch = "x86_64")]
#[path = "blt.rs"]
mod blt;
#[cfg(target_arch = "x86_64")]
#[path = "legacy.rs"]
mod legacy;
#[cfg(target_arch = "x86_64")]
#[path = "execlists.rs"]
mod execlists;
#[cfg(target_arch = "x86_64")]
#[path = "cursor.rs"]
mod cursor;
#[cfg(target_arch = "x86_64")]
#[path = "trial.rs"]
pub(crate) mod trial;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "native.rs"]
pub(crate) mod native;

#[cfg(test)]
std::thread_local! {
    static TEST_FALLBACK: core::cell::Cell<Option<&'static str>> = const { core::cell::Cell::new(None) };
    static TEST_REPORT: core::cell::Cell<Vec<String>> = const { core::cell::Cell::new(Vec::new()) };
}

/// Last diagnostic for the integrated Intel display (00:02.0). Reading
/// this never acquires the GPU mutex or accesses PCI/MMIO.
pub(crate) fn fallback_reason() -> Option<&'static str> {
    #[cfg(all(target_arch = "x86_64", not(test)))]
    { *native::FALLBACK.lock() }
    #[cfg(all(not(target_arch = "x86_64"), not(test)))]
    { None }
    #[cfg(test)]
    { TEST_FALLBACK.get() }
}

/// What the display showed when its picture was refused.
#[cfg(target_arch = "x86_64")]
fn keep_report(lines: alloc::vec::Vec<alloc::string::String>) {
    #[cfg(not(test))]
    { *native::REPORT.lock() = lines; }
    #[cfg(test)]
    TEST_REPORT.set(lines);
}

#[cfg(target_arch = "x86_64")]
fn lost_blitter(reason: &'static str) {
    #[cfg(not(test))]
    { *native::FALLBACK.lock() = Some(reason); }
    #[cfg(test)]
    TEST_FALLBACK.set(Some(reason));
}

/// A render-only adapter may have no connection to the panel. Require
/// explicit GOP ownership before the HAL tries a non-VGA display.
pub fn owns_non_vga_display(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x8086
        && pci.class_code == 3
        && matches!(pci.subclass, 0x02 | 0x80)
        && crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner)
            == Some((pci.bus, pci.device, pci.function))
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    if pci.vendor_id != 0x8086 || (pci.subclass != 0 && !owns_non_vga_display(pci)) {
        return false;
    }
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if let Some(fb) = crate::drivers::framebuffer::info().filter(|_| !super::is_available()) {
        if blt::Encoding::for_id(pci.device_id) == Some(blt::Encoding::Wide) {
            // The blitter follows in native::start, once the disk can note
            // the attempt.
            return super::firmware::register(pci, "Intel firmware framebuffer", "intel", "Intel");
        }
        if let Some(lease) = native::acquire(pci, fb) {
            return register_with_bcs(pci, lease);
        }
    }
    super::firmware::register(pci, "Intel firmware framebuffer", "intel", "Intel")
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Intel firmware display")
    } else {
        None
    }
}

#[cfg(target_arch = "x86_64")]
#[path = "bcs.rs"]
pub(crate) mod bcs;

/// Grant acceleration only after testing the dedicated scratch page.
#[cfg(target_arch = "x86_64")]
pub(crate) fn register_with_bcs<L: bcs::Lease + 'static>(pci: &PciDevice, lease: L) -> bool {
    pci.vendor_id == 0x8086
        && (pci.subclass == 0 || owns_non_vga_display(pci))
        && super::firmware::register_2d(
            pci,
            "Intel firmware framebuffer",
            "intel",
            "Intel",
            move |device, fb| bcs::probe(device, fb, lease),
        )
}
