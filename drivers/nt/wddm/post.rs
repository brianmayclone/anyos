// SPDX-License-Identifier: MIT
//! A plain picture in the memory of a card, without a driver: what the firmware hands over,
//! and what the driver of the maker hands back when it stops, so that the screen does not
//! stay dark. In Windows its basic display driver draws into the same.
use super::desktop;
use crate::{
    drivers::{
        framebuffer::{self, FramebufferInfo},
        gpu::{firmware, GpuDriver},
        hal,
        pci::PciDevice,
    },
    memory::virtual_mem,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicU32, Ordering};

type Place = (u8, u8, u8);

/// DXGK_DISPLAY_INFORMATION
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Information {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pitch: u32,
    /// D3DDDIFORMAT
    pub(super) format: u32,
    pub(super) address: u64,
    pub(super) target: u32,
    pub(super) acpi: u32,
}
const _: () = assert!(size_of::<Information>() == 0x20);
/// D3DDDIFMT_A8R8G8B8 and D3DDDIFMT_X8R8G8B8
const ALPHA: u32 = 21;
const COLORS: u32 = 22;
/// D3DDDI_ID_UNINITIALIZED
const UNKNOWN: u32 = u32::MAX;

impl Information {
    /// Bytes of a picture that anyOS can draw into. Zero as its width means that there is none.
    fn usable(&self) -> Option<u64> {
        let small = self.width < 320 || self.height < 200;
        let row = self.width.checked_mul(4)?;
        let wrong = small || self.width > 16384 || self.height > 16384 || !matches!(self.format, ALPHA | COLORS)
            || self.pitch < row || self.pitch % 4 != 0 || self.address == 0 || self.address % 4096 != 0;
        (!wrong).then(|| u64::from(self.pitch) * u64::from(self.height))
    }
}

/// The picture of the firmware on the card with the desktop
static FIRMWARE: Spinlock<Option<(Place, Information)>> = Spinlock::new(None);
/// What a driver has left on its card, until `show` or the next start
static LEFT: Spinlock<Option<(Place, Information)>> = Spinlock::new(None);

/// A driver is about to get this card.
#[allow(clippy::type_complexity)]
pub(super) fn begins(at: Place, picture: Option<(Option<Place>, u64, u32, u32, u32, u8)>) {
    *LEFT.lock() = None;
    *FIRMWARE.lock() = picture.filter(|p| p.5 == 32).map(|(_, address, pitch, width, height, _)| {
        (at, Information { width, height, pitch, format: COLORS, address, target: UNKNOWN, acpi: UNKNOWN })
    });
}
/// For a driver that asks for it. Nothing but zeros if this card does not have it.
pub(super) fn firmware(at: Place) -> Information {
    let found = *FIRMWARE.lock();
    // As with a card that is not the first one: there a picture was seen.
    let hides = cfg!(feature = "display-own-output-test");
    let told = found.filter(|(place, _)| *place == at && desktop::from_firmware() && !hides).map_or_else(Information::default, |(_, i)| i);
    crate::serial_println!("NT display: the driver asks for the picture of the firmware and hears {:x?}", told);
    told
}
/// `inside`: whether this range is memory of the card
pub(super) fn left(at: Place, what: &Information, inside: impl Fn(u64, u64) -> bool) {
    if what.usable().is_some_and(|bytes| inside(what.address, bytes)) {
        *LEFT.lock() = Some((at, *what));
    }
}
pub(super) fn waits(at: Place) -> bool {
    LEFT.lock().as_ref().is_some_and(|(place, _)| *place == at)
}

/// The desktop takes what the driver has left.
pub(super) fn show(p: &PciDevice) -> Option<(Box<dyn GpuDriver>, Box<dyn hal::Driver>)> {
    let (at, i) = LEFT.lock().take()?;
    let fb = FramebufferInfo {
        gop_owner: Some(at), addr: i.address, pitch: i.pitch, width: i.width, height: i.height, bpp: 32,
    };
    let found = firmware::left_behind(p, &fb)?;
    if !reach(i.address, i.usable()?) {
        return None;
    }
    framebuffer::update_of(Some(at), fb.addr, fb.pitch, fb.width, fb.height, 32);
    crate::serial_println!("NT display: the card shows a plain picture again, {}x{}", i.width, i.height);
    Some(found)
}

/// The kernel sees picture memory at its physical address. Only a thread with the tables
/// of the kernel can change that.
fn reach(address: u64, bytes: u64) -> bool {
    static WANTED: Spinlock<(u64, u64)> = Spinlock::new((0, 0));
    /// 0 at work, 1 failed, 2 done
    static DONE: AtomicU32 = AtomicU32::new(0);
    extern "C" fn map() {
        let (address, bytes) = *WANTED.lock();
        let done = virtual_mem::map_framebuffer_region(address, bytes);
        DONE.store(1 + u32::from(done), Ordering::Release);
        scheduler::exit_current(0);
    }
    *WANTED.lock() = (address, bytes);
    DONE.store(0, Ordering::Release);
    scheduler::spawn_worker(map, 100, "nt_picture") != 0
        && super::super::context::within(2000, || DONE.load(Ordering::Acquire) != 0)
        && DONE.load(Ordering::Acquire) == 2
}
