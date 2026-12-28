//! Native register access for firmware-described AMD HID devices.
use super::{amd_pad, gpio, sleep};
use crate::arch::x86::pad_host::DeviceMapping;
use crate::drivers::{hal, pci};

pub(super) struct Pin {
    page: DeviceMapping,
    offset: u32,
    active_high: bool,
    pub armed: bool,
}

impl Pin {
    pub fn claim(target: &gpio::Target) -> Option<Self> {
        let (base, len) = target.regions[0];
        if base != 0xfed8_1500 || (len > 0x300 && len != 0x400) || len & 3 != 0 {
            return None;
        }
        let offset = amd_pad::pin_offset(target.pin, len)?;
        let page = DeviceMapping::new(0xfed8_1000, 4096)?;
        let pin = Self {
            page,
            offset,
            active_high: target.active_high,
            armed: false,
        };
        pin.active()?;
        Some(pin)
    }

    fn active(&self) -> Option<bool> {
        let addr = self.page.base() + u64::from(self.offset);
        amd_pad::asserted(
            unsafe { core::ptr::read_volatile(addr as *const u32) },
            self.active_high,
        )
    }

    pub fn take(&mut self) -> Option<bool> {
        let active = self.armed && self.active()?;
        if active {
            self.armed = false;
        }
        Some(active)
    }
}

struct Mailbox {
    address: u64,
    words: *mut u32,
    outstanding: bool,
}

// SAFETY: the mailbox owns its frame in the permanent kernel physical map.
// Moving the owner does not move the DMA buffer. Only an exclusive borrow
// accesses the words and Drop retains a frame still owned by firmware.
unsafe impl Send for Mailbox {}

impl Mailbox {
    fn new() -> Option<Self> {
        use crate::memory::{physical, physmap};
        let frame = physical::alloc_frame()?;
        let Some(ptr) = physmap::phys_to_virt(frame) else {
            physical::free_frame(frame);
            return None;
        };
        unsafe {
            core::ptr::write_bytes(ptr, 0, 4096);
        }
        Some(Self {
            address: frame.as_u64(),
            words: ptr.cast(),
            outstanding: false,
        })
    }
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        // A timeout or stolen mailbox leaves ownership uncertain. Never
        // recycle a request that firmware might still be reading.
        if !self.outstanding {
            crate::memory::physical::free_frame(crate::memory::address::PhysAddr::new(
                self.address,
            ));
        }
    }
}

pub(super) struct Port(DeviceMapping, Option<Mailbox>);

impl Port {
    pub fn open() -> Option<amd_pad::Arbiter<Self>> {
        let devices = pci::devices();
        let host = devices
            .iter()
            .find(|p| (p.bus, p.device, p.function) == (0, 0, 0))?;
        // Cezanne uses a DMA mailbox rather than the platform doorbell.
        let mailbox = host.device_id == 0x1630;
        if host.vendor_id != 0x1022 {
            return None;
        }
        let mut candidates = devices.iter().filter(|p| {
            p.vendor_id == 0x1022
                && p.class_code == 0x10
                && if mailbox {
                    matches!(p.device_id, 0x15df | 0x1649)
                } else {
                    matches!(p.device_id, 0x1649 | 0x15c7 | 0x17e0)
                }
        });
        let p = candidates.next()?;
        if candidates.next().is_some()
            || pci::pci_config_read16(p.bus, p.device, p.function, 4) & 2 == 0
            || hal::bound_pci_devices()
                .iter()
                .any(|d| (p.bus, p.device, p.function) == (d.bus, d.device, d.function))
        {
            return None;
        }
        let page = DeviceMapping::new(amd_pad::platform_page(p.bars[2], p.bars[3])?, 4096)?;
        let buffer = if mailbox { Some(Mailbox::new()?) } else { None };
        Some(amd_pad::Arbiter::new(Self(page, buffer)))
    }
}

impl amd_pad::Doorbell for Port {
    fn status(&mut self) -> u32 {
        let base = self.0.base();
        let Some(buf) = self.1.as_mut() else {
            return unsafe { core::ptr::read_volatile((base + 0xa40) as *const u32) };
        };
        let read = |offset: u64| unsafe { core::ptr::read_volatile((base + offset) as *const u32) };
        let response = read(0x570);
        if !buf.outstanding || response & (1 << 31) == 0 {
            return response;
        }
        let addr = u64::from(read(0x574)) | (u64::from(read(0x578)) << 32);
        if addr != buf.address || response & (1 << 30) != 0 {
            return u32::MAX;
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        let payload = unsafe { core::ptr::read_volatile(buf.words.add(1)) };
        buf.outstanding = false;
        amd_pad::mailbox_reply(buf.address, addr, response, payload)
    }
    fn issue(&mut self, release: bool) {
        let base = self.0.base();
        let write = |offset: u64, value: u32| unsafe {
            core::ptr::write_volatile((base + offset) as *mut u32, value)
        };
        if let Some(buf) = self.1.as_mut() {
            unsafe {
                core::ptr::write_volatile(buf.words, 12);
                core::ptr::write_volatile(buf.words.add(1), 0);
                core::ptr::write_volatile(buf.words.add(2), release as u32);
            }
            buf.outstanding = true;
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            write(0x574, buf.address as u32);
            write(0x578, (buf.address >> 32) as u32);
            write(0x570, 0x64 << 16);
        } else {
            write(0xa40, release as u32);
            write(0xa24, 1);
        }
    }
    fn pause(&mut self) {
        sleep(1);
    }
}
