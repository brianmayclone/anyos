//! Serialize all display and render work under the original GPU mutex. Only
//! the display driver may program modes, expose a framebuffer or move a cursor.
use super::routing::{self, choice::{self, Card, Renderer, Wish}};
use super::wishes;
use super::{GpuDriver, GPU, GPU_OWNERS, GPU_POISONED};
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use libgpu_abi::adapter::*;

pub struct Devices {
    pub display: Option<Box<dyn GpuDriver>>,
    pub display_id: Option<u16>,
    pub offload: Option<Box<dyn GpuDriver>>,
    pub offload_id: Option<u16>,
    /// The card with the screen and the other one
    cards: [Option<Card>; 2],
}

/// The second card is at work, for the crash handler.
static OFFLOADING: AtomicBool = AtomicBool::new(false);
/// Its driver crashed. Nobody calls it again before the next start.
static OFFLOAD_FAILED: AtomicBool = AtomicBool::new(false);
/// Address of the second card until it can no longer reach memory by itself
static OFFLOAD_AT: AtomicU32 = AtomicU32::new(NOWHERE);
const NOWHERE: u32 = u32::MAX;

/// Marks work of the second card. A crash leaves the mark behind.
pub fn working(secondary: bool) {
    OFFLOADING.store(secondary, Ordering::Release);
}

/// After a crash with the GPU locked: whether only the second card is lost.
pub fn offload_crashed() -> bool {
    let only = OFFLOADING.swap(false, Ordering::AcqRel);
    if only {
        OFFLOAD_FAILED.store(true, Ordering::Release);
        cut_off();
    }
    only
}

/// Takes a crashed second card off the memory. The rest of the computer goes on
/// and uses again what programs give back, so this comes before any of that.
/// False: not possible at this moment.
pub fn cut_off() -> bool {
    if !OFFLOAD_FAILED.load(Ordering::Acquire) {
        return true;
    }
    let at = OFFLOAD_AT.load(Ordering::Acquire);
    if at == NOWHERE {
        return true;
    }
    let done = crate::drivers::pci::try_disable_bus_master(((at >> 8) as u8, (at >> 3 & 31) as u8, (at & 7) as u8));
    if done {
        OFFLOAD_AT.store(NOWHERE, Ordering::Release);
    }
    done
}

impl Devices {
    pub const fn new() -> Self {
        Self {
            display: None,
            display_id: None,
            offload: None,
            offload_id: None,
            cards: [None; 2],
        }
    }

    pub fn show(&mut self, driver: Box<dyn GpuDriver>, id: Option<u16>, card: Option<Card>) {
        self.display = Some(driver);
        self.display_id = id;
        self.cards[0] = card;
    }

    fn add(&mut self, driver: Box<dyn GpuDriver>, card: Card) {
        self.offload = Some(driver);
        self.offload_id = Some(card.bdf);
        self.cards[1] = Some(card);
    }

    pub fn target(&mut self, secondary: bool) -> Option<&mut Box<dyn GpuDriver>> {
        if secondary {
            self.offload.as_mut().filter(|_| !OFFLOAD_FAILED.load(Ordering::Acquire))
        } else {
            self.display.as_mut()
        }
    }

    fn failed(&self, secondary: bool) -> bool {
        let driver = if secondary { &self.offload } else { &self.display };
        secondary && OFFLOAD_FAILED.load(Ordering::Acquire)
            || driver.as_ref().is_some_and(|d| !super::validate_gpu_vtable(d.as_ref()) || d.stopped())
    }

    fn renderer(&self, secondary: bool) -> Renderer {
        let driver = if secondary { &self.offload } else { &self.display };
        Renderer {
            card: self.cards[secondary as usize],
            usable: !self.failed(secondary) && driver.as_ref().is_some_and(|d| d.has_3d()),
        }
    }

    /// Whether the calling program draws on the second card, unless it has
    /// chosen one itself or already uses one.
    pub fn auto(&self) -> bool {
        self.second(wishes::of(owner()), is_desktop())
    }

    fn second(&self, wish: Wish, desktop: bool) -> bool {
        choice::second(self.renderer(false), self.renderer(true), wish, desktop)
    }
}

// Existing emergency, boot and cursor paths intentionally see scanout only.
impl core::ops::Deref for Devices {
    type Target = Option<Box<dyn GpuDriver>>;
    fn deref(&self) -> &Self::Target {
        &self.display
    }
}
impl core::ops::DerefMut for Devices {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.display
    }
}

pub fn id(pci: &PciDevice) -> u16 {
    routing::bdf(pci.bus, pci.device, pci.function)
}

fn card(pci: &PciDevice) -> Card {
    Card { bdf: id(pci), vendor: pci.vendor_id, device: pci.device_id }
}

pub fn card_at(bdf: u16) -> Option<Card> {
    crate::drivers::pci::devices().iter().find(|p| p.class_code == 3 && id(p) == bdf).map(card)
}

/// The calling program draws the desktop.
pub fn is_desktop() -> bool {
    crate::syscall::handlers::is_compositor()
}

/// The card with the desktop
pub fn screen() -> Option<Card> {
    let known = GPU.lock().cards[0];
    known.or_else(|| card_at(display_owner()?))
}

pub fn owner() -> u64 {
    crate::memory::virtual_mem::current_cr3() & !0xfff
}

pub fn display_owner() -> Option<u16> {
    crate::drivers::framebuffer::info()?
        .gop_owner
        .map(|(b, d, f)| routing::bdf(b, d, f))
}

/// The desktop is on this card.
pub(crate) fn shows(pci: &PciDevice) -> bool {
    let devices = GPU.lock();
    devices.display.is_some() && devices.display_id == Some(id(pci))
}
/// Another driver for the card with the desktop. Gives back the last one.
pub(crate) fn exchange(driver: Option<Box<dyn GpuDriver>>) -> Option<Box<dyn GpuDriver>> {
    core::mem::replace(&mut GPU.lock().display, driver)
}

pub fn render_only(pci: &PciDevice) -> bool {
    if super::is_available() {
        return true;
    }
    if let Some(owner) = display_owner() {
        return id(pci) != owner;
    }
    // With legacy firmware a non-VGA function must not replace a VGA console.
    pci.subclass != 0
        && crate::drivers::pci::devices()
            .iter()
            .any(|d| d.class_code == 3 && d.subclass == 0)
}

pub fn attach(pci: &PciDevice, driver: Box<dyn GpuDriver>) -> bool {
    let mut devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire)
        || devices.offload.is_some()
        || devices.display_id == Some(id(pci))
        || !driver.has_3d()
        || !driver.isolated_3d()
    {
        return false;
    }
    devices.add(driver, card(pci));
    OFFLOAD_AT.store(id(pci).into(), Ordering::Release);
    crate::serial_println!(
        "[OK] GPU: offscreen renderer {:02x}:{:02x}.{}",
        pci.bus,
        pci.device,
        pci.function
    );
    true
}

pub fn select(target: u64) -> bool {
    let devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) {
        return false;
    }
    let choice = if target == AUTO as u64 {
        None
    } else {
        let Ok(bdf) = u16::try_from(target) else {
            return false;
        };
        if devices.display_id == Some(bdf) && devices.display.is_some() {
            Some(false)
        } else if devices.offload_id == Some(bdf) && devices.offload.is_some() && !devices.failed(true) {
            Some(true)
        } else {
            return false;
        }
    };
    // Unlock before `devices`, which lets interrupts in again
    let chosen = GPU_OWNERS.lock().choose(owner(), choice);
    chosen
}

/// Name and finished work of a card with the Windows driver of its maker. Asked
/// before the lock of the GPU, because it may read the packages.
fn maker(_bdf: u16) -> Option<(alloc::string::String, u64)> {
    #[cfg(all(target_arch = "x86_64", not(test)))]
    return crate::drivers::nt::cards::at_work(((_bdf >> 8) as u8, (_bdf >> 3 & 31) as u8, (_bdf & 7) as u8));
    #[cfg(any(not(target_arch = "x86_64"), test))]
    None
}
fn name(info: &mut AdapterInfo, text: &str) {
    let mut n = text.len().min(info.driver.len());
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    info.driver = [0; 32];
    info.driver[..n].copy_from_slice(&text.as_bytes()[..n]);
}

pub fn info(index: u16) -> Option<AdapterInfo> {
    let mut pci = crate::drivers::pci::devices();
    pci.retain(|d| d.class_code == 3);
    pci.sort_unstable_by_key(id);
    let p = pci.get(index as usize)?;
    let mut info = AdapterInfo {
        bdf: id(p),
        vendor: p.vendor_id,
        device: p.device_id,
        revision: p.revision_id,
        subclass: p.subclass,
        ..AdapterInfo::default()
    };
    if choice::kind(info.bdf, info.vendor, info.device) == choice::Kind::Integrated {
        info.flags |= INTEGRATED;
    }
    let maker = maker(info.bdf);
    if let Some((text, _)) = &maker {
        info.flags |= MAKER;
        name(&mut info, text);
    }
    let devices = GPU.lock();
    if wishes::card() == Some(card(p)) {
        info.flags |= PREFERRED;
    }
    if GPU_POISONED.load(Ordering::Acquire) {
        return Some(info);
    }
    let secondary = devices.offload_id == Some(info.bdf);
    let driver = if secondary {
        devices.offload.as_ref()
    } else if devices.display_id == Some(info.bdf) {
        info.flags |= DISPLAY;
        devices.display.as_ref()
    } else {
        None
    };
    if let Some(g) = driver {
        if !super::validate_gpu_vtable(g.as_ref()) {
            return Some(info);
        }
        let (choice, pinned) = GPU_OWNERS.lock().get(owner(), devices.auto());
        if choice == secondary {
            info.flags |= RENDER;
            if pinned {
                info.flags |= PINNED;
            }
        }
        if devices.failed(secondary) {
            info.flags |= FAILED;
        } else if g.has_3d() {
            info.flags |= HAS_3D;
        }
        if g.isolated_3d() {
            info.flags |= ISOLATED;
        }
        if maker.is_none() {
            name(&mut info, g.name());
        }
    }
    Some(info)
}

pub fn stats(bdf: u16) -> Option<Stats> {
    // Its version is in the notes of the package.
    if let Some((_, done)) = maker(bdf) {
        return Some(Stats { submissions: done, ..Stats::default() });
    }
    let devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) {
        return None;
    }
    let driver = if devices.offload_id == Some(bdf) {
        devices.offload.as_ref().filter(|_| !OFFLOAD_FAILED.load(Ordering::Acquire))?
    } else if devices.display_id == Some(bdf) {
        devices.display.as_ref()?
    } else {
        // A measured capacity is useful even without a render driver.
        // Leave the driver version and all utilization counters unknown.
        #[cfg(all(target_arch = "x86_64", not(test)))]
        {
            drop(devices);
            let p = crate::drivers::pci::devices().into_iter().find(|p| {
                id(p) == bdf && (p.vendor_id, p.device_id, p.class_code) == (0x10de, 0x1d34, 3)
            })?;
            let loc = u32::from_le_bytes([p.bus, p.device, p.function, p.revision_id]);
            let size = super::video::probe::nvidia_memory(0x1d34_10de, loc)?;
            return Some(Stats { vram_total: size, ..Stats::default() });
        }
        #[cfg(any(not(target_arch = "x86_64"), test))]
        return None;
    };
    if !super::validate_gpu_vtable(driver.as_ref()) {
        return None;
    }
    let mut stats = driver.stats();
    // Bound drivers here are built into the kernel. A separately packaged
    // driver must supply its own version rather than using the OS build.
    if let Some(version) = option_env!("ANYOS_VERSION") {
        let n = version.len().min(stats.version.len());
        stats.version[..n].copy_from_slice(&version.as_bytes()[..n]);
    }
    Some(stats)
}

/// Two cards of which one stops in the middle of a session
#[cfg(feature = "kunit")]
pub(crate) fn test_two_cards(ctx: &mut crate::kunit::TestContext) {
    use alloc::sync::Arc;
    struct Fake(&'static str, Arc<AtomicBool>);
    impl GpuDriver for Fake {
        fn name(&self) -> &str { self.0 }
        fn set_mode(&mut self, _: u32, _: u32, _: u32) -> Option<(u32, u32, u32, u32)> { None }
        fn get_mode(&self) -> (u32, u32, u32, u32) { (0, 0, 0, 0) }
        fn supported_modes(&self) -> &[(u32, u32)] { &[] }
        fn has_3d(&self) -> bool { true }
        fn isolated_3d(&self) -> bool { true }
        fn stopped(&self) -> bool { self.1.load(Ordering::Relaxed) }
    }
    const INTEL: Card = Card { bdf: 0x0010, vendor: 0x8086, device: 0x191b };
    const NVIDIA: Card = Card { bdf: 0x0100, vendor: 0x10de, device: 0x1436 };
    let stopped = Arc::new(AtomicBool::new(false));
    let fake = |name, state: &Arc<AtomicBool>| -> Box<dyn GpuDriver> { Box::new(Fake(name, state.clone())) };
    let fine = Arc::new(AtomicBool::new(false));

    let second = |two: &Devices, wish| two.second(wish, false);
    let auto = |two: &Devices| second(two, Wish::Performance);
    let mut two = Devices::new();
    two.show(fake("intel", &fine), Some(INTEL.bdf), Some(INTEL));
    ctx.expect_true(!auto(&two), "a single card draws itself");
    two.add(fake("nvidia", &stopped), NVIDIA);
    ctx.expect_true(auto(&two), "the separate card draws");
    ctx.expect_true(two.target(true).is_some_and(|d| d.name() == "nvidia"), "and gets the work");
    ctx.expect_true(!second(&two, Wish::Card(INTEL)), "the user's card");
    ctx.expect_true(!second(&two, Wish::Saving), "the card that saves power");
    ctx.expect_true(!two.second(Wish::Performance, true), "the desktop stays with the screen");

    let mut routes = routing::Routes::new();
    ctx.expect_true(routes.pin(1, auto(&two)) == Some(true), "the first program is on the separate card");
    stopped.store(true, Ordering::Relaxed);
    ctx.expect_true(!auto(&two), "a card that stopped gets no more programs");
    ctx.expect_true(routes.pin(1, auto(&two)) == Some(true), "the first program does not change its card");
    ctx.expect_true(routes.pin(2, auto(&two)) == Some(false), "the next one draws on the other card");
    stopped.store(false, Ordering::Relaxed);

    // The real state of this computer, put back below
    let before = [OFFLOADING.load(Ordering::Acquire), OFFLOAD_FAILED.load(Ordering::Acquire)];
    working(false);
    ctx.expect_true(!offload_crashed(), "a crash of the card with the screen concerns everything");
    working(true);
    ctx.expect_true(offload_crashed(), "a crash of the other one does not");
    ctx.expect_true(!auto(&two) && two.target(true).is_none(), "nobody reaches it any more");
    ctx.expect_true(two.target(false).is_some_and(|d| d.name() == "intel"), "the screen keeps working");
    OFFLOADING.store(before[0], Ordering::Release);
    OFFLOAD_FAILED.store(before[1], Ordering::Release);
}

/// The card of this computer stands in for a crashed one. The desktop has not
/// started, and nothing uses its own access to memory yet.
#[cfg(feature = "kunit")]
pub(crate) fn test_cut_off(ctx: &mut crate::kunit::TestContext) {
    use crate::drivers::pci;
    let Some(card) = pci::devices().into_iter().find(|p| p.class_code == 3) else {
        ctx.expect_true(false, "a graphics card to test with");
        return;
    };
    let access = |value| pci::config_access(card.bus, card.device, card.function, 4, 2, value);
    let command = || access(None).unwrap_or(0);
    let (old, failed) = (command(), OFFLOAD_FAILED.load(Ordering::Acquire));
    let at = OFFLOAD_AT.swap(id(&card).into(), Ordering::AcqRel);
    access(Some(old | 4));
    ctx.expect_true(command() & 4 != 0, "it can reach memory");
    OFFLOAD_FAILED.store(false, Ordering::Release);
    ctx.expect_true(cut_off() && command() & 4 != 0, "a card that works keeps that");
    OFFLOAD_FAILED.store(true, Ordering::Release);
    ctx.expect_true(cut_off() && command() & 4 == 0, "a crashed one loses it");
    ctx.expect_true(command() | 4 == old | 4, "nothing else changes");
    access(Some(old));
    OFFLOAD_AT.store(at, Ordering::Release);
    OFFLOAD_FAILED.store(failed, Ordering::Release);
}
