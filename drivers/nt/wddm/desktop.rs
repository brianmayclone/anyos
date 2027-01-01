// SPDX-License-Identifier: MIT
//! The desktop on a card with a Windows driver, switched while anyOS runs.
//!
//! The compositor draws into memory of the computer. The control thread of the
//! card hands what has changed to the driver. While the driver starts, that
//! memory is already there, so nobody waits for the card. If no picture comes
//! within a few seconds, or the driver ends later, the driver of anyOS gets the
//! card back and the desktop moves again.
use super::{
    adapter::Adapter,
    output::Output,
    post,
    present::{Picture, Rect},
};
use super::super::memory::{self, Run};
use crate::{
    drivers::{
        framebuffer,
        gpu::{adapters, damage::Damage, GpuDriver},
        hal, pci,
        pci::PciDevice,
        pci_drivers,
    },
    memory::FRAME_SIZE,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub(in crate::drivers::nt) mod handoff;
pub(in crate::drivers::nt) use super::abi::FIRST_MS;

type Place = (u8, u8, u8);
/// A driver that shows nothing for this long has failed.
const PATIENCE_MS: u32 = 6_000;
/// Refused pictures in a row before the driver counts as stopped
const REFUSALS: u32 = 5;
/// There while no picture has come back after a driver
const FAILED: &str = "/System/Drivers/nt.failed";
/// The mapping window of the compositor
const MOST: usize = 64 << 20;

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub(in crate::drivers::nt) enum Phase {
    /// The desktop is on a driver of anyOS.
    Own,
    Starting,
    Shown,
    /// Somebody brings the desktop back.
    Returning,
    /// The driver of anyOS is back.
    Failed,
}
static PHASE: AtomicU32 = AtomicU32::new(Phase::Own as u32);
/// Counts the moves to a Windows driver, so that nobody ends the next one.
static TURN: AtomicU32 = AtomicU32::new(0);
pub(in crate::drivers::nt) fn turn() -> u32 {
    TURN.load(Ordering::Acquire)
}
fn enter(phase: Phase) {
    PHASE.store(phase as u32, Ordering::Release);
}
/// The card showed the picture of the firmware before. That cannot come back: only
/// another start of its driver brings a picture again.
static FIRMWARE: AtomicBool = AtomicBool::new(false);
pub(in crate::drivers::nt) fn from_firmware() -> bool {
    FIRMWARE.load(Ordering::Acquire)
}
/// What showed the picture of the firmware, until the new driver changes the mode
struct Former {
    shows: Box<dyn GpuDriver>,
    driver: Box<dyn hal::Driver>,
    picture: (Option<Place>, u64, u32, u32, u32, u8),
    bus_master: bool,
}
static FORMER: Spinlock<Option<Former>> = Spinlock::new(None);
/// A driver had the card in its start, so that picture is only most likely still there.
static TOUCHED: AtomicBool = AtomicBool::new(false);
/// The picture of the firmware is still there, because no driver has set another mode, or
/// its driver has left one. A reset would take it away for good.
pub(in crate::drivers::nt) fn untouched(p: &PciDevice) -> bool {
    post::waits(place(p)) || FORMER.lock().is_some() && CANVAS.lock().as_ref().is_some_and(|c| c.place == place(p))
}
/// Such a card was not reset after a driver had it, so it must not reach the memory.
pub(in crate::drivers::nt) fn touched(p: &PciDevice) -> bool {
    TOUCHED.load(Ordering::Acquire) && wanted(place(p)).is_some()
}
/// The driver starts the card now.
pub(super) fn touch(at: Place) {
    if wanted(at).is_some() {
        TOUCHED.store(true, Ordering::Release);
    }
}
/// What a driver has made of the screen
static SCREEN: AtomicU32 = AtomicU32::new(LIT);
const LIT: u32 = 0;
const UNSURE: u32 = 1;
const DARK: u32 = 2;
pub(in crate::drivers::nt) fn dark() -> bool {
    SCREEN.load(Ordering::Acquire) != LIT
}
/// Whether the power button turns the computer off by itself, because nobody sees the menu
/// that it opens. If there may still be a picture, only a second press within ten seconds.
pub(crate) fn button_turns_off() -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::arch::x86::pit::real_ms_since_boot().max(1);
    match SCREEN.load(Ordering::Acquire) {
        LIT => false,
        DARK => true,
        _ => {
            let before = LAST.swap(now, Ordering::AcqRel);
            before != 0 && now.saturating_sub(before) < 10_000
        }
    }
}
/// The driver had the card and set no mode of its own. Most likely the picture of before is
/// still there, but nobody can be sure.
pub(in crate::drivers::nt) fn unsure(p: &PciDevice) -> bool {
    touched(p) && FORMER.lock().is_some() && !post::waits(place(p))
}
/// The card whose driver has left the screen dark, or none any more. `libdevices` finds this
/// at the next start and leaves that driver off, also if somebody has switched the computer
/// off in order. The name is the one of the record of the card.
pub(in crate::drivers::nt) fn note_dark(card: Option<&PciDevice>) {
    use crate::fs::vfs;
    let screen = match card {
        None => LIT,
        Some(p) if unsure(p) => UNSURE,
        Some(_) => DARK,
    };
    SCREEN.store(screen, Ordering::Release);
    if let Some(p) = card {
        let _ = record_dark(p);
    } else {
        let _ = vfs::delete(FAILED);
        vfs::sync_all();
    }
}

pub(in crate::drivers::nt) fn record_dark(p: &PciDevice) -> bool {
    use crate::fs::{file::FileFlags, vfs};
    let name = alloc::format!("{:02x}-{:02x}-{:x}", p.bus, p.device, p.function);
    let matches = || vfs::read_file_to_vec(FAILED).is_ok_and(|bytes| bytes == name.as_bytes());
    if matches() {
        let Ok(fd) = vfs::open(FAILED, FileFlags::READ_ONLY) else { return false };
        let synced = vfs::fsync(fd).is_ok();
        return vfs::close(fd).is_ok() && synced;
    }
    let Ok(fd) = vfs::open(FAILED, FileFlags::CREATE_WRITE) else { return false };
    let written = vfs::write(fd, name.as_bytes()).ok() == Some(name.len());
    let synced = written && vfs::fsync(fd).is_ok();
    let closed = vfs::close(fd).is_ok();
    vfs::sync_all();
    synced && closed && matches()
}

fn is(phase: Phase) -> bool {
    PHASE.load(Ordering::Acquire) == phase as u32
}

/// The picture of the desktop, for the compositor and for the card
struct Canvas {
    place: Place,
    width: u32,
    height: u32,
    memory: Run,
    changed: Spinlock<Damage>,
    refused: AtomicU32,
    /// The compositor draws here.
    mapped: AtomicBool,
}
unsafe impl Send for Canvas {}
unsafe impl Sync for Canvas {}

static CANVAS: Spinlock<Option<Arc<Canvas>>> = Spinlock::new(None);
/// The picture memory that the compositor may still have in its tables
static LAST: Spinlock<Option<Arc<Canvas>>> = Spinlock::new(None);

/// Keep the memory of the last picture. What was kept before is freed out of
/// the locks, because that may wait for other processors.
fn keep(canvas: Option<Arc<Canvas>>) {
    let before = core::mem::replace(&mut *LAST.lock(), canvas);
    drop(before);
}

impl Canvas {
    fn new(place: Place, (width, height): (u32, u32)) -> Option<Arc<Self>> {
        let bytes = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if bytes == 0 || bytes > MOST {
            return None;
        }
        Some(Arc::new(Self {
            place,
            width,
            height,
            memory: Run::new(bytes)?,
            changed: Spinlock::new(Damage::default()),
            refused: AtomicU32::new(0),
            mapped: AtomicBool::new(false),
        }))
    }
    fn change(&self, x: u32, y: u32, width: u32, height: u32) {
        self.changed.lock().add(x, y, width, height, (self.width, self.height));
    }
}

/// What the compositor and the rest of the kernel see as the card
struct Desktop(Arc<Canvas>);

impl GpuDriver for Desktop {
    fn name(&self) -> &str {
        "Windows display driver"
    }
    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)> {
        ((width, height, bpp) == (self.0.width, self.0.height, 32)).then(|| self.get_mode())
    }
    fn get_mode(&self) -> (u32, u32, u32, u32) {
        (self.0.width, self.0.height, self.0.width * 4, self.0.memory.physical() as u32)
    }
    fn supported_modes(&self) -> &[(u32, u32)] {
        &[]
    }
    fn supports_direct_scanout(&self) -> bool {
        true
    }
    fn framebuffer_kernel_addr(&self) -> u64 {
        self.0.memory.ptr as u64
    }
    fn capture_mapping(&self) -> Option<*const u8> {
        Some(self.0.memory.ptr)
    }
    fn framebuffer_pages(&self) -> Vec<u64> {
        let (base, bytes) = (self.0.memory.physical(), self.0.width as usize * self.0.height as usize * 4);
        (0..bytes.div_ceil(FRAME_SIZE) as u64).map(|i| base + i * FRAME_SIZE as u64).collect()
    }
    fn compositor_remapped(&mut self) -> Vec<u64> {
        self.0.mapped.store(true, Ordering::Release);
        Vec::new()
    }
    fn update_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.0.change(x, y, width, height);
    }
}

fn place(p: &PciDevice) -> Place {
    (p.bus, p.device, p.function)
}
/// The desktop waits for a picture of this card, or has it.
pub(super) fn wanted(at: Place) -> Option<(u32, u32)> {
    CANVAS.lock().as_ref().filter(|c| c.place == at).map(|c| (c.width, c.height))
}
/// Let the desktop draw into `canvas`. Gives back what it used before. False if
/// the compositor does not follow: then everything is as before.
fn move_to(canvas: Arc<Canvas>) -> Result<Option<Box<dyn GpuDriver>>, String> {
    let (width, height, at) = (canvas.width, canvas.height, canvas.memory.ptr as u64);
    let place = canvas.place;
    let before = framebuffer::info().map(|f| (f.gop_owner, f.addr, f.pitch, f.width, f.height, f.bpp));
    let old = adapters::exchange(Some(Box::new(Desktop(canvas.clone()))));
    let last = CANVAS.lock().replace(canvas.clone());
    framebuffer::update_of(Some(place), at, width * 4, width, height, 32);
    for round in 0..300 {
        if canvas.mapped.load(Ordering::Acquire) || !crate::syscall::handlers::has_compositor() {
            keep(last);
            return Ok(old);
        }
        // It may just be starting and not listen yet.
        if round % 30 == 0 {
            crate::syscall::handlers::display::notify_new_card(width, height);
        }
        super::super::context::pause(10);
    }
    crate::serial_println!("NT display: the compositor does not follow");
    let unused = adapters::exchange(old);
    *CANVAS.lock() = last;
    if let Some((owner, addr, pitch, width, height, bpp)) = before {
        framebuffer::update_of(owner, addr, pitch, width, height, bpp);
        crate::syscall::handlers::display::notify_new_card(width, height);
    }
    // It may have mapped the memory after all.
    core::mem::forget(canvas);
    drop(unused);
    Err("the desktop did not follow".into())
}

/// The driver has started and has a monitor: set the mode that fits the monitor, or one
/// like before, move the desktop if the size differs, and show everything once. Runs on the control thread.
pub(super) fn show(adapter: &Adapter, output: u32, size: (u32, u32)) -> Result<Output, String> {
    // From here on there is no way back to the picture of the firmware.
    let former = FORMER.lock().take();
    drop(former);
    let natural = adapter.natural.load(Ordering::Acquire);
    let natural = ((natural >> 32) as u32, natural as u32);
    let fits = natural.0 as usize * natural.1 as usize * 4;
    let wanted = if (1..=MOST).contains(&fits) { natural } else { size };
    #[cfg(feature = "display-stages-test")]
    super::stages::run(adapter, output, wanted)?;
    let mut screen = Output::start(adapter, 0, output, wanted)?;
    screen.take_turns(adapter);
    if (screen.width, screen.height) != size {
        let at = adapter.at();
        let canvas = Canvas::new(at, (screen.width, screen.height)).ok_or("not enough memory for the picture")?;
        if !is(Phase::Starting) {
            return Err("the picture came too late".into());
        }
        drop(move_to(canvas)?);
    }
    let Some(canvas) = CANVAS.lock().clone() else { return Err("the desktop has another card".into()) };
    canvas.change(0, 0, canvas.width, canvas.height);
    if draw(adapter, &screen)? {
        crate::serial_println!("NT display: the desktop is on this card, {}x{}", screen.width, screen.height);
        let (from, to) = (Phase::Starting as u32, Phase::Shown as u32);
        if PHASE.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return Err("the picture came too late".into());
        }
    }
    Ok(screen)
}

/// Hand over what has changed. False if there was nothing.
fn draw(adapter: &Adapter, screen: &Output) -> Result<bool, String> {
    // What changes meanwhile comes with the next picture.
    if !screen.step(adapter)? {
        return Ok(false);
    }
    let Some(canvas) = CANVAS.lock().clone().filter(|c| c.place == adapter.at()) else { return Ok(false) };
    let mut changed = [[0i32; 4]; 8];
    let mut count = 0;
    for r in canvas.changed.lock().take() {
        let rect: Rect = [r.x as i32, r.y as i32, (r.x + r.width()) as i32, (r.y + r.height()) as i32];
        changed[count] = rect;
        count += 1;
    }
    if count == 0 {
        return Ok(false);
    }
    let points = canvas.width as usize * canvas.height as usize;
    let points = unsafe { core::slice::from_raw_parts(canvas.memory.ptr as *const u32, points) };
    let picture = Picture { points, width: canvas.width, height: canvas.height };
    match screen.show(adapter, &picture, &changed[..count]) {
        Ok(()) => canvas.refused.store(0, Ordering::Relaxed),
        Err(why) => {
            canvas.change(0, 0, canvas.width, canvas.height);
            if canvas.refused.fetch_add(1, Ordering::Relaxed) + 1 >= REFUSALS {
                return Err(why);
            }
        }
    }
    Ok(true)
}
/// One round of the control thread. False once the driver shows nothing more.
pub(super) fn serve(adapter: &Adapter, screen: &mut Output) -> bool {
    // The card may also be reset while it draws.
    let done = renew(adapter, screen).and_then(|_| draw(adapter, screen));
    let done = done.map(|_| true).or_else(|why| if renew(adapter, screen)? { Ok(true) } else { Err(why) });
    done.unwrap_or_else(|why: String| {
        crate::serial_println!("NT display: {}", why);
        false
    })
}
/// True if the output has a new picture, which then gets all of the desktop.
fn renew(adapter: &Adapter, screen: &mut Output) -> Result<bool, String> {
    let new = screen.renew(adapter)?;
    if let Some(canvas) = CANVAS.lock().clone().filter(|_| new) {
        canvas.refused.store(0, Ordering::Relaxed);
        canvas.change(0, 0, canvas.width, canvas.height);
    }
    Ok(new)
}

/// Whether the desktop is on this card
pub(in crate::drivers::nt) fn on(p: &PciDevice) -> bool {
    adapters::shows(p) || CANVAS.lock().as_ref().is_some_and(|c| c.place == place(p))
}
/// Take the card with the desktop from its driver. False if that driver could
/// not get it back: then nothing has changed.
pub(in crate::drivers::nt) fn begin(p: &PciDevice) -> bool {
    if !adapters::shows(p) || hal::pci_driver_name(p).is_none() {
        return false;
    }
    // A driver of anyOS that draws with the card is worth more than one that only shows.
    let mode = crate::drivers::gpu::with_gpu(|g| (!g.has_3d()).then(|| (g.get_mode(), g.live_scanout()))).flatten();
    let Some((size, firmware)) = mode.map(|(m, live)| ((m.0, m.1), live)) else { return false };
    let picture = framebuffer::info().map(|f| (f.gop_owner, f.addr, f.pitch, f.width, f.height, f.bpp));
    // Cards of AMD, Intel and NVIDIA are known by their kind only. What shows the picture of
    // the firmware on them is kept and comes back, so no driver has to name the card. But
    // it must be the picture of this card.
    let alone = || pci::devices().iter().filter(|q| q.class_code == 3).count() == 1;
    let its = firmware && picture.is_some_and(|f| f.0.map_or_else(alone, |owner| owner == place(p)));
    // The card of that test takes the place of one that no driver names.
    let named = !cfg!(feature = "display-firmware-picture-test") && pci_drivers::has_exact_driver(p);
    if !its && !named {
        return false;
    }
    let Some(canvas) = Canvas::new(place(p), size) else { return false };
    TURN.fetch_add(1, Ordering::AcqRel);
    FIRMWARE.store(firmware, Ordering::Release);
    TOUCHED.store(false, Ordering::Release);
    post::begins(place(p), picture.filter(|_| firmware));
    enter(Phase::Starting);
    let Ok(old) = move_to(canvas) else {
        enter(Phase::Own);
        return false;
    };
    let driver = hal::take_pci_driver(p);
    if let (true, Some(picture)) = (firmware, picture) {
        let (Some(shows), Some(driver)) = (old, driver) else { return true };
        let bus_master = pci::pci_config_read32(p.bus, p.device, p.function, 4) & 4 != 0;
        *FORMER.lock() = Some(Former { shows, driver, picture, bus_master });
        return true;
    }
    // The old driver no longer reaches the memory that it may free.
    pci::bus_master(p, false);
    drop((old, driver));
    true
}
/// A live EFI output can survive the driver's mode set but stay black.
/// Leave it intact when the card cannot be reset independently. Once a
/// reset starts even an error cannot make the old mapping safe again.
pub(in crate::drivers::nt) fn firmware_flr(p: &PciDevice) -> Option<bool> {
    let owner = FORMER.lock().as_ref()?.picture.0;
    let mapped = CANVAS.lock().as_ref().is_some_and(|c| c.place == place(p) && c.mapped.load(Ordering::Acquire));
    let displays = pci::devices().iter().filter(|q| q.class_code == 3).count();
    if !handoff::candidate(p.vendor_id, place(p), owner, displays, mapped) || !is(Phase::Starting) {
        return None;
    }
    let same = || pci::revalidate(p).is_some_and(|now| now.bars == p.bars);
    if !same() {
        drop(FORMER.lock().take());
        post::begins(place(p), None);
        SCREEN.store(DARK, Ordering::Release);
        return Some(false);
    }
    let reset = pci::reset_function(p, super::super::context::pause, || {
        drop(FORMER.lock().take());
        post::begins(place(p), None);
        SCREEN.store(DARK, Ordering::Release);
        crate::serial_println!("NT display: firmware FLR after RAM handoff");
        true
    })?;
    let ok = reset && same();
    crate::serial_println!("NT display: firmware FLR returned {}", ok);
    Some(ok)
}

/// Another start of the driver after the picture was lost. The desktop has gone on
/// drawing into its memory, so it only needs a card that shows it again.
pub(in crate::drivers::nt) fn begin_again() {
    TURN.fetch_add(1, Ordering::AcqRel);
    if let Some(c) = CANVAS.lock().as_ref() {
        c.refused.store(0, Ordering::Relaxed);
    }
    enter(Phase::Starting);
}
/// Wait for the first picture. True if it came.
pub(in crate::drivers::nt) fn wait(p: &PciDevice) -> bool {
    let mut gone = 0;
    let most = if from_firmware() { FIRST_MS } else { super::abi::first_picture(p.vendor_id) };
    for _ in 0..most / 20 {
        // For a moment a new thread has its work but is not in the list yet.
        gone = if super::super::serves(p) { 0 } else { gone + 1 };
        if !is(Phase::Starting) || gone > 5 {
            break;
        }
        super::super::context::pause(20);
    }
    is(Phase::Shown)
}
/// Begin the way back. False if another thread is at it, or nothing is to do.
pub(in crate::drivers::nt) fn leave() -> bool {
    let next = |now| {
        let away = now == Phase::Starting as u32 || now == Phase::Shown as u32;
        away.then_some(Phase::Returning as u32)
    };
    PHASE.fetch_update(Ordering::AcqRel, Ordering::Acquire, next).is_ok()
}
/// The driver of anyOS takes the card again. The Windows driver is stopped and
/// the device was reset. Nobody gets it if it is not `free`, because a
/// thread of that driver may still write to it. A plain picture needs no driver, so the
/// desktop goes back to that in any case. The computer never restarts by
/// itself: that would cost unsaved work.
pub(in crate::drivers::nt) fn give_back(p: &PciDevice, free: bool) -> bool {
    let left = post::waits(place(p));
    let former = FORMER.lock().take().filter(|_| !left);
    let (ours, driver) = match former {
        Some(f) => {
            let touched = TOUCHED.load(Ordering::Acquire);
            crate::serial_println!("NT display: {}", match touched {
                true => "the driver set no mode, the desktop goes back to the picture of before",
                false => "the card was not started, its picture is still there",
            });
            pci::bus_master(p, f.bus_master && !touched);
            let ours = adapters::exchange(Some(f.shows));
            let (owner, at, pitch, width, height, depth) = f.picture;
            framebuffer::update_of(owner, at, pitch, width, height, depth);
            (ours, Some(f.driver))
        }
        None if left => {
            // Its driver is gone, and the memory that it used is free.
            pci::bus_master(p, false);
            match post::show(p) {
                Some((shows, driver)) => (adapters::exchange(Some(shows)), Some(driver)),
                None => (adapters::exchange(None), None),
            }
        }
        // Keeps the memory until the compositor has the new one. A driver for the
        // firmware's picture would only find one that is gone.
        None => {
            let ours = adapters::exchange(None);
            (ours, (free && !from_firmware()).then(|| pci_drivers::probe_exact(p)).flatten())
        }
    };
    let mode = crate::drivers::gpu::with_gpu(|g| g.get_mode());
    let (Some(driver), Some((width, height, ..))) = (driver, mode) else {
        // The screen stays dark, but programs and the power button work. The
        // desktop goes on drawing into its memory.
        crate::serial_println!("NT display: no driver can show a picture");
        drop(adapters::exchange(ours));
        enter(Phase::Failed);
        note_dark(Some(p));
        return false;
    };
    crate::serial_println!("NT display: the desktop is back on {}", driver.name());
    hal::register_pci_binding(driver, p.clone());
    crate::syscall::handlers::display::notify_new_card(width, height);
    super::super::context::pause(500);
    // A compositor that was just starting did not listen the first time.
    crate::syscall::handlers::display::notify_new_card(width, height);
    super::super::context::pause(200);
    let last = CANVAS.lock().take();
    keep(last);
    drop(ours);
    enter(Phase::Failed);
    true
}
/// Watches the driver as long as it has the desktop.
pub(in crate::drivers::nt) fn guard() {
    if scheduler::spawn_worker(watch, super::super::context::WATCHERS, "nt_desktop") == 0 {
        crate::serial_println!("NT display: nobody watches the driver");
    }
}
extern "C" fn watch() {
    let device = || {
        let at = CANVAS.lock().as_ref()?.place;
        pci::devices().into_iter().find(|p| place(p) == at)
    };
    let turn = turn();
    if let Some(p) = device() {
        let (mut last, mut still) = (None, 0);
        // The first beat comes a moment after the first picture.
        while self::turn() == turn && super::super::serves(&p) && still < PATIENCE_MS {
            let passed = super::super::context::step(250);
            let now = super::adapter::beat(place(&p));
            still = if now == last { still + passed } else { 0 };
            last = now;
        }
        super::super::cards::desktop_lost(&p, turn);
    }
    scheduler::exit_current(0);
}
