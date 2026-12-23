//! The desktop on a picture that a driver module shows. The module sets the
//! screen mode and keeps the memory. Writes reach the screen by themselves.
use super::GpuDriver;
use crate::drivers::framebuffer;
use crate::memory::{address::VirtAddr, virtual_mem, FRAME_SIZE};
use alloc::{boxed::Box, string::String, vec::Vec};

/// The mapping window of the compositor
const MOST: usize = 64 << 20;

struct Picture<H> {
    name: String,
    /// Mapped in every address space
    kernel: u64,
    pages: Vec<u64>,
    mode: [(u32, u32); 1],
    pitch: u32,
    /// Keeps the module loaded.
    _hold: H,
}

impl<H: Send> GpuDriver for Picture<H> {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)> {
        (bpp == 32 && (width, height) == self.mode[0]).then(|| self.get_mode())
    }
    fn get_mode(&self) -> (u32, u32, u32, u32) {
        let (width, height) = self.mode[0];
        (width, height, self.pitch, u32::try_from(self.pages[0]).unwrap_or(0))
    }
    fn supported_modes(&self) -> &[(u32, u32)] {
        &self.mode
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
}

/// `kernel` is a write-combining mapping of the whole picture, 32 bits each.
/// `owner` is the card. Only before the desktop has started.
pub(crate) fn show<H: Send + 'static>(
    name: String, kernel: u64, (width, height): (u32, u32), pitch: u32, owner: (u8, u8, u8), hold: H,
) -> bool {
    let bytes = pitch as usize * height as usize;
    let row = width.checked_mul(4);
    if width == 0 || bytes == 0 || bytes > MOST || pitch % 4 != 0 || row.is_none_or(|r| r > pitch)
        || kernel % FRAME_SIZE as u64 != 0
    {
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
    crate::serial_println!("[OK] Desktop on {}: {}x{}, pitch {}", name, width, height, pitch);
    super::register(Box::new(Picture { name, kernel, pages, mode: [(width, height)], pitch, _hold: hold }), None);
    framebuffer::update_of(Some(owner), kernel, pitch, width, height, 32);
    super::update_cursor_bounds(width, height);
    crate::drivers::input::vmmouse::update_screen_size(width, height);
    crate::drivers::vmmdev::set_screen_size(width as u16, height as u16);
    true
}
