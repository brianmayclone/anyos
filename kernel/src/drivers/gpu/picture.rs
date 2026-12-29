//! The desktop on a picture that a driver module shows. The module sets the
//! screen mode and keeps the memory. Writes reach the screen by themselves.
//!
//! If the card can copy, the compositor leaves its finished frame in memory and
//! only names what has changed, which covers fills, moved windows and scrolling
//! alike. The card fetches that. Small areas and everything after a failure are
//! copied here by the processor, so the compositor never has to know.
use super::{displayport::Edid, GpuDriver};
use crate::drivers::framebuffer;
use crate::memory::{address::VirtAddr, virtual_mem, FRAME_SIZE};
use alloc::{boxed::Box, string::String, vec::Vec};
use crate::{drivers::pci::PciDevice, sync::spinlock::Spinlock};
use core::sync::atomic::{fence, AtomicU16, Ordering};

/// The mapping window of the compositor
const MOST: usize = 64 << 20;
/// Bytes below which waiting for the card would take longer than copying
const SMALL: usize = 32 << 10;

/// The copy engine of a card
pub(crate) trait Copier: Send {
    /// Pages of the frame, where it starts in the first one, and bytes per row.
    /// None: true once the card no longer reads the last ones.
    fn source(&mut self, pages: Option<&[u64]>, offset: u32, pitch: u32) -> bool;
    /// Copies the area to the same place on the screen and waits for it.
    fn copy(&mut self, x: u32, y: u32, width: u32, height: u32) -> bool;
    /// A mapping of pages for the processor
    fn map(&self, pages: &[u64]) -> Option<u64>;
    fn unmap(&self, at: u64, pages: usize);
}

/// The sizes that the screen can show, the preferred one first
pub(crate) struct Modes {
    pub sizes: Vec<(u32, u32)>,
    /// How the monitor describes itself
    pub edid: Option<Edid>,
    /// Changes the screen, or leaves it as it is and returns false. May sleep.
    pub set: Box<dyn FnMut(u32, u32) -> bool + Send>,
}

/// The compositor's finished frame, rows without a gap
struct Frame {
    /// After a change of the mode the compositor needs a moment for a new one.
    size: (u32, u32),
    /// Mapping of the pages here, and where the frame starts in it
    map: u64,
    pages: usize,
    offset: u32,
}

struct Picture<H> {
    name: String,
    /// Mapped in every address space
    kernel: u64,
    pages: Vec<u64>,
    mode: (u32, u32),
    modes: Modes,
    owner: (u8, u8, u8),
    pitch: u32,
    copier: Option<Box<dyn Copier>>,
    /// The card has failed or not passed its test. The processor copies.
    broken: bool,
    frame: Option<Frame>,
    copies: u64,
    copied: u64,
    /// Keeps the module loaded.
    _hold: H,
}

impl<H: Send> Picture<H> {
    fn row(&self, frame: &Frame, x: u32, y: u32) -> (*mut u8, *mut u8) {
        let from = frame.map + u64::from(frame.offset) + (u64::from(y) * u64::from(frame.size.0) + u64::from(x)) * 4;
        (from as *mut u8, (self.kernel + super::damage::scanout_offset(self.pitch, x, y)) as *mut u8)
    }

    /// The desktop tells its user.
    fn note(&self) {
        if let Some(card) = *SHOWING.lock() {
            super::firmware::note_lost(card);
        }
    }

    fn copy_here(&self, frame: &Frame, x: u32, y: u32, width: u32, height: u32) {
        for y in y..y + height {
            let (from, to) = self.row(frame, x, y);
            unsafe { core::ptr::copy_nonoverlapping(from, to, width as usize * 4) };
        }
        fence(Ordering::SeqCst); // the write-combining buffers
    }

    /// Whether the card copies exactly what it is told to: a pattern goes through
    /// the frame and is read back from the screen, with the edge around it.
    fn test(&mut self, frame: &Frame) -> bool {
        let (width, height) = (frame.size.0.min(200), frame.size.1.min(40));
        if width < 16 || height < 16 {
            return false;
        }
        let words = |p: *mut u8| unsafe { core::slice::from_raw_parts_mut(p as *mut u32, width as usize) };
        let mut kept = Vec::new();
        if kept.try_reserve_exact((width * height) as usize).is_err() {
            return false;
        }
        for y in 0..height {
            let (from, to) = self.row(frame, 0, y);
            kept.extend_from_slice(words(from));
            for (x, word) in words(from).iter_mut().enumerate() {
                *word = (y * width + x as u32).wrapping_mul(0x9E37_79B1);
            }
            words(to).fill(0x0055_AA33);
        }
        fence(Ordering::SeqCst); // the write-combining buffers
        let (left, top) = (5, 3);
        let done = self.copier.as_mut().is_some_and(|c| c.copy(left, top, width - 12, height - 8));
        let mut good = done;
        for y in 0..height {
            let (from, to) = self.row(frame, 0, y);
            for x in 0..width {
                let inside = (left..left + width - 12).contains(&x) && (top..top + height - 8).contains(&y);
                let wanted = if inside { words(from)[x as usize] } else { 0x0055_AA33 };
                good &= words(to)[x as usize] & 0xFF_FFFF == wanted & 0xFF_FFFF;
            }
            words(from).copy_from_slice(&kept[(y * width) as usize..][..width as usize]);
        }
        crate::serial_println!("[{}] {}: copying by the card {}", if good { "OK" } else { "WARN" }, self.name,
            if good { "works" } else if done { "gives wrong pixels, the processor copies" } else { "fails, the processor copies" });
        good
    }
}

impl<H: Send> GpuDriver for Picture<H> {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)> {
        let new = (width, height);
        if bpp != 32 || (new != self.mode && !(self.modes.sizes.contains(&new) && (self.modes.set)(width, height))) {
            return None;
        }
        if new != self.mode {
            crate::serial_println!("[OK] {}: {}x{}", self.name, width, height);
            self.mode = new;
            framebuffer::update_of(Some(self.owner), self.kernel, self.pitch, width, height, 32);
        }
        Some(self.get_mode())
    }
    fn set_mode_sleeps(&self) -> bool {
        true
    }
    fn get_mode(&self) -> (u32, u32, u32, u32) {
        let (width, height) = self.mode;
        (width, height, self.pitch, u32::try_from(self.pages[0]).unwrap_or(0))
    }
    /// The size that the monitor prefers
    fn display_info(&self, output: u32) -> Option<(u32, u32, bool)> {
        let &(width, height) = self.modes.sizes.first().filter(|_| output == 0)?;
        Some((width, height, true))
    }
    fn new_modes(&mut self, mut modes: Modes) -> bool {
        modes.sizes.retain(|&m| fits(m, self.pitch, self.pages.len() * FRAME_SIZE));
        if modes.sizes.is_empty() {
            return false;
        }
        crate::serial_println!("[OK] {}: a monitor was plugged in, {} sizes", self.name, modes.sizes.len());
        let old = core::mem::replace(&mut self.modes, modes);
        let same = self.modes.edid.as_ref().map(|e| &e.data) == old.edid.as_ref().map(|e| &e.data);
        if !same || !self.modes.sizes.contains(&self.mode) {
            let (width, height) = self.modes.sizes[0];
            // A refusal leaves the desktop in its size, partly out of sight or with an edge.
            self.set_mode(width, height, 32);
        }
        true
    }
    fn monitor_edid(&mut self, output: u32) -> Option<Edid> {
        self.modes.edid.clone().filter(|_| output == 0)
    }
    fn read_edid(&mut self, output: u32) -> Option<[u8; 128]> {
        self.monitor_edid(output)?.data[..128].try_into().ok()
    }
    fn supported_modes(&self) -> &[(u32, u32)] {
        &self.modes.sizes
    }
    fn framebuffer_kernel_addr(&self) -> u64 {
        self.kernel
    }
    fn framebuffer_pages(&self) -> Vec<u64> {
        self.pages.clone()
    }
    fn live_scanout(&self) -> bool {
        true
    }
    fn has_accel(&self) -> bool {
        self.has_dma_back_buffer() && !self.broken
    }
    fn stats(&self) -> libgpu_abi::adapter::Stats {
        libgpu_abi::adapter::Stats { submissions: self.copies, transfer_bytes: self.copied, ..Default::default() }
    }

    fn register_back_buffer(&mut self, pages: &[u64], offset: u32) -> bool {
        if self.broken || offset % 4 != 0 || !self.unregister_back_buffer() {
            return false;
        }
        let Some(map) = self.copier.as_ref().and_then(|c| c.map(pages)) else { return false };
        let frame = Frame { size: self.mode, map, pages: pages.len(), offset };
        let pitch = self.mode.0 * 4;
        self.broken = !self.copier.as_mut().is_some_and(|c| c.source(Some(pages), offset, pitch)) || !self.test(&frame);
        if self.broken {
            self.note();
            // Should the card still read there, that reaches only the screen.
            if let Some(c) = self.copier.as_mut() {
                c.source(None, 0, 0);
                c.unmap(frame.map, frame.pages);
            }
            return false;
        }
        self.frame = Some(frame);
        true
    }
    fn unregister_back_buffer(&mut self) -> bool {
        let Some((frame, c)) = self.frame.take().zip(self.copier.as_mut()) else { return true };
        let free = c.source(None, 0, 0);
        c.unmap(frame.map, frame.pages);
        // A card that keeps the frame gets no other one. Its pages stay with the compositor.
        self.broken |= !free;
        free
    }
    fn has_dma_back_buffer(&self) -> bool {
        self.frame.is_some()
    }
    fn transfer_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        let Some(frame) = self.frame.take() else { return };
        let (right, bottom) = (self.mode.0.min(frame.size.0), self.mode.1.min(frame.size.1));
        if x >= right || y >= bottom {
            self.frame = Some(frame);
            return;
        }
        let (width, height) = (width.min(right - x), height.min(bottom - y));
        let bytes = width as usize * height as usize * 4;
        if self.broken || bytes < SMALL {
            self.copy_here(&frame, x, y, width, height);
        } else if self.copier.as_mut().is_some_and(|c| c.copy(x, y, width, height)) {
            self.copies += 1;
            self.copied += bytes as u64;
            // For computers that nobody looks at: early, then ever more rarely.
            if self.copies >= 8 && self.copies.is_power_of_two() {
                crate::serial_println!("[OK] {}: the card has copied {} areas, {} MiB", self.name, self.copies, self.copied >> 20);
            }
        } else {
            crate::serial_println!("[WARN] {}: the card stopped copying, the processor goes on", self.name);
            self.broken = true;
            self.note();
            // Nobody knows how far it came.
            self.copy_here(&frame, 0, 0, right, bottom);
        }
        self.frame = Some(frame);
    }
}

/// Vendor of the card whose full driver the start menu asked for, or 0
static CHOSEN: AtomicU16 = AtomicU16::new(0);
/// The card that shows the desktop through its driver
static SHOWING: Spinlock<Option<(u8, u8, u8)>> = Spinlock::new(None);

pub(crate) fn choose(params: &str) {
    let vendor = params.split_whitespace().find_map(|p| match p {
        "gpu=i915" => Some(0x8086),
        "gpu=amdgpu" => Some(0x1002),
        "gpu=nvidia-open" => Some(0x10de),
        _ => None,
    });
    CHOSEN.store(vendor.unwrap_or(0), Ordering::Relaxed);
}
/// Whether the desktop is on a module's picture
pub(crate) fn showing() -> bool {
    SHOWING.lock().is_some()
}
/// The card that shows the desktop through a module, and that driver's name
pub(crate) fn driver() -> Option<((u8, u8, u8), String)> {
    let card = (*SHOWING.lock())?;
    let name = super::with_gpu(|gpu| String::from(gpu.name()));
    Some((card, name.unwrap_or_else(|| String::from("Driver module"))))
}
#[cfg(feature = "kunit")]
pub(crate) fn test_show(card: Option<(u8, u8, u8)>) -> Option<(u8, u8, u8)> {
    core::mem::replace(&mut *SHOWING.lock(), card)
}
fn fits((width, height): (u32, u32), pitch: u32, bytes: usize) -> bool {
    width != 0 && height != 0 && width.checked_mul(4).is_some_and(|row| row <= pitch) && pitch as usize * height as usize <= bytes
}
/// Whether a driver module runs this device. Some(false): the full driver of a
/// graphics card was asked for and does not run.
pub(crate) fn module_runs(device: &PciDevice) -> Option<bool> {
    let at = (device.bus, device.device, device.function);
    // Modules name a card for the sleep of the computer once it has started.
    if crate::drivers::module::power::covers(at) || *SHOWING.lock() == Some(at) {
        return Some(true);
    }
    (device.class_code == 3 && device.vendor_id == CHOSEN.load(Ordering::Relaxed)).then_some(false)
}

/// `kernel` is a write-combining mapping of the whole picture, 32 bits each.
/// `owner` is the card. Without `modes` the size is fixed. Only before the desktop
/// has started.
pub(crate) fn show<H: Send + 'static>(
    name: String, kernel: u64, (width, height): (u32, u32), pitch: u32, owner: (u8, u8, u8),
    copier: Option<Box<dyn Copier>>, modes: Option<Modes>, hold: H,
) -> bool {
    let mut modes = modes.unwrap_or_else(|| Modes { sizes: Vec::new(), edid: None, set: Box::new(|_, _| false) });
    modes.sizes.retain(|&m| fits(m, pitch, MOST));
    if !modes.sizes.contains(&(width, height)) {
        modes.sizes.push((width, height));
    }
    let highest = modes.sizes.iter().map(|m| m.1).max().unwrap_or(height);
    let bytes = pitch as usize * highest as usize;
    if !fits((width, height), pitch, MOST) || pitch % 4 != 0 || kernel % FRAME_SIZE as u64 != 0 {
        return false;
    }
    let count = bytes.div_ceil(FRAME_SIZE);
    let mut pages = Vec::new();
    if pages.try_reserve_exact(count).is_err() {
        return false;
    }
    for i in 0..count {
        match virtual_mem::virt_to_phys(VirtAddr::new(kernel + (i * FRAME_SIZE) as u64)) {
            Some(page) if page != 0 => pages.push(page),
            _ => return false,
        }
    }
    crate::serial_println!("[OK] Desktop on {}: {}x{}, pitch {}, {} sizes", name, width, height, pitch, modes.sizes.len());
    super::register(Box::new(Picture {
        name, kernel, pages, mode: (width, height), modes, owner, pitch, copier,
        broken: false, frame: None, copies: 0, copied: 0, _hold: hold,
    }), None);
    framebuffer::update_of(Some(owner), kernel, pitch, width, height, 32);
    *SHOWING.lock() = Some(owner);
    super::update_cursor_bounds(width, height);
    crate::drivers::input::vmmouse::update_screen_size(width, height);
    crate::drivers::vmmdev::set_screen_size(width as u16, height as u16);
    true
}

/// The card stops in the middle of a session and never gives the frame back.
#[cfg(feature = "kunit")]
pub(crate) fn test_card_keeps_frame(ctx: &mut crate::kunit::TestContext) {
    use alloc::{sync::Arc, vec};
    use core::sync::atomic::AtomicUsize;
    struct Stuck(u64, Arc<AtomicUsize>);
    impl Copier for Stuck {
        fn source(&mut self, pages: Option<&[u64]>, _: u32, _: u32) -> bool {
            pages.is_some() || self.1.fetch_add(1, Ordering::Relaxed) > 9
        }
        fn copy(&mut self, _: u32, _: u32, _: u32, _: u32) -> bool {
            false
        }
        fn map(&self, _: &[u64]) -> Option<u64> {
            Some(self.0)
        }
        fn unmap(&self, _: u64, _: usize) {}
    }
    const SIZE: (u32, u32) = (128, 128);
    let (frame, mut screen) = (vec![7u32; 128 * 128], vec![0u32; 128 * 128]);
    let (map, asked) = (frame.as_ptr() as u64, Arc::new(AtomicUsize::new(0)));
    let mut picture = Picture {
        name: String::from("test"), kernel: screen.as_mut_ptr() as u64, pages: vec![0], mode: SIZE,
        modes: Modes { sizes: vec![SIZE], edid: None, set: Box::new(|_, _| false) }, owner: (0, 0, 0), pitch: 128 * 4,
        copier: Some(Box::new(Stuck(map, asked.clone()))), broken: true,
        frame: Some(Frame { size: SIZE, map, pages: 16, offset: 0 }), copies: 0, copied: 0, _hold: (),
    };
    picture.transfer_rect(0, 0, 128, 128);
    ctx.expect_true(screen.iter().all(|&p| p == 7), "the processor copies");
    ctx.expect_true(!picture.unregister_back_buffer(), "the compositor has to keep the memory");
    ctx.expect_true(!picture.has_dma_back_buffer(), "nobody copies from the old frame any more");
    screen.fill(0);
    picture.transfer_rect(0, 0, 128, 128);
    ctx.expect_true(screen.iter().all(|&p| p == 0), "the screen belongs to the compositor");
    ctx.expect_true(!picture.register_back_buffer(&[0], 0), "the card gets no other frame");
    ctx.expect_true(picture.unregister_back_buffer(), "nothing is left to release");
    ctx.expect_true(asked.load(Ordering::Relaxed) == 1, "the desktop waits for the card only once");
}
