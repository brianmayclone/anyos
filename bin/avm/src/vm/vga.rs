use alloc::vec::Vec;

use super::{exit_reason, VmExitInfo};

pub(super) const VGA_FB_BASE: u64 = 0xfd00_0000;
pub(super) const VGA_FB_SIZE: u64 = 16 * 1024 * 1024;

const BGA_INDEX_PORT: u16 = 0x01ce;
const BGA_DATA_PORT: u16 = 0x01cf;
/// The same register. UEFI firmware uses this one because its address is even.
const BGA_DATA_PORT_EVEN: u16 = 0x01d0;

const BGA_INDEX_ID: usize = 0;
const BGA_INDEX_XRES: usize = 1;
const BGA_INDEX_YRES: usize = 2;
const BGA_INDEX_BPP: usize = 3;
const BGA_INDEX_ENABLE: usize = 4;
const BGA_INDEX_BANK: usize = 5;
const BGA_INDEX_VIRT_WIDTH: usize = 6;
const BGA_INDEX_VIRT_HEIGHT: usize = 7;
const BGA_INDEX_X_OFFSET: usize = 8;
const BGA_INDEX_Y_OFFSET: usize = 9;
const BGA_REG_COUNT: usize = 16;

const BGA_ID: u16 = 0xb0c5;
const BGA_ENABLE: u16 = 0x0001;
const MAX_WIDTH: u16 = 1920;
const MAX_HEIGHT: u16 = 1080;
const PREVIEW_MAX_W: usize = 40;
const PREVIEW_MAX_H: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GuestFramebuffer {
    index: u16,
    crtc_index: u8,
    crtc: [u8; 32],
    regs: [u16; BGA_REG_COUNT],
    buffer: Vec<u8>,
    dirty_writes: u32,
    last_publish_ms: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct VgaAction {
    pub(super) read_value: Option<u32>,
    pub(super) publish: bool,
}

impl Default for GuestFramebuffer {
    fn default() -> Self {
        let mut regs = [0u16; BGA_REG_COUNT];
        regs[BGA_INDEX_ID] = BGA_ID;
        regs[BGA_INDEX_XRES] = 1024;
        regs[BGA_INDEX_YRES] = 768;
        regs[BGA_INDEX_BPP] = 32;
        regs[BGA_INDEX_VIRT_WIDTH] = 1024;
        regs[BGA_INDEX_VIRT_HEIGHT] = 768;
        Self {
            index: BGA_INDEX_ID as u16,
            crtc_index: 0,
            crtc: [0; 32],
            regs,
            buffer: alloc::vec![0; 1024 * 768 * 4],
            dirty_writes: 0,
            last_publish_ms: 0,
        }
    }
}

impl GuestFramebuffer {
    fn text_origin(&self) -> usize {
        usize::from(u16::from_be_bytes([self.crtc[12], self.crtc[13]]))
    }

    pub(super) fn io_action(&mut self, exit: &VmExitInfo) -> Option<VgaAction> {
        if exit.reason != exit_reason::IO_INSTRUCTION {
            return None;
        }
        // VGA text consoles scroll in hardware by changing the display
        // origin. Linux uses both outb and a combined index/data outw.
        if matches!(exit.io_port, 0x3d4 | 0x3d5) {
            let index_port = exit.io_port == 0x3d4;
            if exit.is_read != 0 {
                let data = u32::from(self.crtc[self.crtc_index as usize]);
                let value = if index_port {
                    u32::from(self.crtc_index) | (data << 8)
                } else {
                    data
                };
                return Some(VgaAction {
                    read_value: Some(mask_width(value, exit.access_size)),
                    publish: false,
                });
            }
            if index_port {
                self.crtc_index = (exit.io_data & 31) as u8;
            }
            if !index_port || exit.access_size >= 2 {
                let shift = if index_port { 8 } else { 0 };
                self.crtc[self.crtc_index as usize] = (exit.io_data >> shift) as u8;
            }
            return Some(VgaAction::default());
        }
        if !is_bga_port(exit.io_port) {
            return None;
        }
        if exit.is_read != 0 {
            let value = if exit.io_port == BGA_INDEX_PORT {
                self.index as u32
            } else {
                self.read_selected_reg() as u32
            };
            return Some(VgaAction {
                read_value: Some(mask_width(value, exit.access_size)),
                publish: false,
            });
        }

        if exit.io_port == BGA_INDEX_PORT {
            self.index = (exit.io_data as u16) & 0x0f;
        } else {
            self.write_selected_reg(exit.io_data as u16);
        }
        Some(VgaAction::default())
    }

    pub(super) fn mmio_action(&mut self, exit: &VmExitInfo) -> Option<VgaAction> {
        if exit.reason != exit_reason::EPT_VIOLATION || !is_vga_mmio_region(exit.guest_phys_addr) {
            return None;
        }
        let offset = exit.guest_phys_addr.saturating_sub(VGA_FB_BASE) as usize;
        if exit.is_read != 0 {
            return Some(VgaAction {
                read_value: Some(self.read_fb(offset, exit.access_size)),
                publish: false,
            });
        }
        self.write_fb(offset, exit.access_size, exit.io_data);
        Some(VgaAction {
            read_value: None,
            publish: self.note_dirty_write(),
        })
    }

    pub(super) fn preview_rgb565(&self) -> (u16, u16, Vec<u16>) {
        let width = self.width().max(1) as usize;
        let height = self.height().max(1) as usize;
        let preview_w = width.min(PREVIEW_MAX_W).max(1);
        let preview_h = height.min(PREVIEW_MAX_H).max(1);
        let mut pixels = Vec::with_capacity(preview_w * preview_h);
        for y in 0..preview_h {
            let sy = y * height / preview_h;
            for x in 0..preview_w {
                let sx = x * width / preview_w;
                pixels.push(self.pixel_rgb565(sx, sy));
            }
        }
        (preview_w as u16, preview_h as u16, pixels)
    }

    fn read_selected_reg(&self) -> u16 {
        let index = self.index as usize;
        if index == 10 {
            return (VGA_FB_SIZE / 65536) as u16;
        }
        if self.regs[BGA_INDEX_ENABLE] & 2 != 0 {
            match index {
                BGA_INDEX_XRES => return MAX_WIDTH,
                BGA_INDEX_YRES => return MAX_HEIGHT,
                BGA_INDEX_BPP => return 32,
                _ => {}
            }
        }
        if index < self.regs.len() {
            self.regs[index]
        } else {
            0
        }
    }

    fn write_selected_reg(&mut self, value: u16) {
        let index = self.index as usize;
        match index {
            BGA_INDEX_ID => {
                if (0xb0c0..=BGA_ID).contains(&value) {
                    self.regs[BGA_INDEX_ID] = value;
                }
            }
            BGA_INDEX_XRES => self.regs[BGA_INDEX_XRES] = value.clamp(1, MAX_WIDTH),
            BGA_INDEX_YRES => self.regs[BGA_INDEX_YRES] = value.clamp(1, MAX_HEIGHT),
            BGA_INDEX_BPP => self.regs[BGA_INDEX_BPP] = normalize_bpp(value),
            BGA_INDEX_ENABLE => {
                self.regs[BGA_INDEX_ENABLE] = value;
                if value & BGA_ENABLE != 0 {
                    self.resize_for_mode();
                }
            }
            BGA_INDEX_BANK
            | BGA_INDEX_VIRT_WIDTH
            | BGA_INDEX_VIRT_HEIGHT
            | BGA_INDEX_X_OFFSET
            | BGA_INDEX_Y_OFFSET => self.regs[index] = value,
            _ if index < self.regs.len() => self.regs[index] = value,
            _ => {}
        }
    }

    fn resize_for_mode(&mut self) {
        let width = self.width() as usize;
        let height = self.height() as usize;
        let len = width
            .saturating_mul(height)
            .saturating_mul(self.bytes_per_pixel());
        self.buffer.resize(len.min(VGA_FB_SIZE as usize), 0);
        self.regs[BGA_INDEX_VIRT_WIDTH] = self.regs[BGA_INDEX_XRES];
        self.regs[BGA_INDEX_VIRT_HEIGHT] = self.regs[BGA_INDEX_YRES];
        self.dirty_writes = self.dirty_writes.saturating_add(1);
    }

    fn width(&self) -> u16 {
        self.regs[BGA_INDEX_XRES].clamp(1, MAX_WIDTH)
    }

    fn height(&self) -> u16 {
        self.regs[BGA_INDEX_YRES].clamp(1, MAX_HEIGHT)
    }

    fn bytes_per_pixel(&self) -> usize {
        match self.regs[BGA_INDEX_BPP] {
            8 => 1,
            15 | 16 => 2,
            24 => 3,
            _ => 4,
        }
    }

    fn read_fb(&self, offset: usize, access_size: u8) -> u32 {
        let mut value = 0u32;
        for index in 0..(access_size as usize).min(4) {
            if let Some(byte) = self.buffer.get(offset + index) {
                value |= (*byte as u32) << (index * 8);
            }
        }
        value
    }

    fn write_fb(&mut self, offset: usize, access_size: u8, value: u64) {
        for index in 0..(access_size as usize).min(8) {
            if let Some(byte) = self.buffer.get_mut(offset + index) {
                *byte = ((value >> (index * 8)) & 0xff) as u8;
            }
        }
    }

    fn note_dirty_write(&mut self) -> bool {
        self.dirty_writes = self.dirty_writes.saturating_add(1);
        if self.dirty_writes < 4096 {
            return false;
        }
        self.dirty_writes = 0;
        true
    }

    fn pixel_rgb565(&self, x: usize, y: usize) -> u16 {
        let bpp = self.bytes_per_pixel();
        let offset = (y * self.width() as usize + x).saturating_mul(bpp);
        let (r, g, b) = match self.regs[BGA_INDEX_BPP] {
            8 => {
                let v = self.buffer.get(offset).copied().unwrap_or(0);
                (v, v, v)
            }
            15 => {
                let raw = self.read_u16(offset);
                (
                    (((raw >> 10) & 0x1f) << 3) as u8,
                    (((raw >> 5) & 0x1f) << 3) as u8,
                    ((raw & 0x1f) << 3) as u8,
                )
            }
            16 => {
                let raw = self.read_u16(offset);
                (
                    (((raw >> 11) & 0x1f) << 3) as u8,
                    (((raw >> 5) & 0x3f) << 2) as u8,
                    ((raw & 0x1f) << 3) as u8,
                )
            }
            24 | 32 => (
                self.buffer.get(offset + 2).copied().unwrap_or(0),
                self.buffer.get(offset + 1).copied().unwrap_or(0),
                self.buffer.get(offset).copied().unwrap_or(0),
            ),
            _ => (0, 0, 0),
        };
        rgb565(r, g, b)
    }

    fn read_u16(&self, offset: usize) -> u16 {
        let lo = self.buffer.get(offset).copied().unwrap_or(0) as u16;
        let hi = self.buffer.get(offset + 1).copied().unwrap_or(0) as u16;
        lo | (hi << 8)
    }
}

pub(super) fn is_vga_mmio_region(gpa: u64) -> bool {
    (VGA_FB_BASE..VGA_FB_BASE + VGA_FB_SIZE).contains(&gpa)
}

/// The firmware chooses the address of the video memory, a BIOS as well as UEFI.
/// It is placed there at the first access, which is then repeated.
#[cfg(not(target_os = "linux"))]
pub(super) fn place_memory(
    instance: &mut super::VmInstance,
    exit: &VmExitInfo,
) -> Result<bool, crate::errors::VmError> {
    // A directly started kernel has no video memory.
    let present = instance.flash_memory_addr != 0 || !instance.video_at.is_empty();
    if !present || exit.reason != exit_reason::EPT_VIOLATION {
        return Ok(false);
    }
    let Some(base) = instance.pci.video_memory() else { return Ok(false) };
    if exit.guest_phys_addr.wrapping_sub(base) >= VGA_FB_SIZE || instance.video_at.contains(&base) {
        return Ok(false);
    }
    let Some(slot) = super::VIDEO_SLOTS.nth(instance.video_at.len()) else { return Ok(false) };
    let vm = libavm::AvmVm::from_raw_handle(instance.vm_handle);
    let memory = instance.guest_memory_addr + instance.guest_memory_size + 4096;
    vm.set_user_memory_region(&libavm::AvmUserspaceMemoryRegion {
        slot,
        flags: 0,
        guest_phys_addr: base,
        memory_size: VGA_FB_SIZE,
        userspace_addr: memory as u64,
    })
    .map_err(|_| crate::errors::VmError::BackendUnavailable("cannot place the video memory"))?;
    instance.video_at.push(base);
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn handle_vga_exit(
    instance: &mut super::VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &VmExitInfo,
) -> Result<bool, crate::errors::VmError> {
    if let Some(action) = instance.display.io_action(exit) {
        if let Some(value) = action.read_value {
            super::vcpu::write_io_read_value(vcpu, exit.access_size, value)?;
        }
        super::vcpu::advance_guest_rip(vcpu, exit.instruction_len)?;
        return Ok(true);
    }
    if exit.reason != exit_reason::EPT_VIOLATION || !is_vga_mmio_region(exit.guest_phys_addr) {
        return Ok(false);
    }
    super::mmio::handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        Ok(instance.display.mmio_action(access).and_then(|action| action.read_value))
    })?;
    Ok(true)
}

fn is_bga_port(port: u16) -> bool {
    matches!(port, BGA_INDEX_PORT | BGA_DATA_PORT | BGA_DATA_PORT_EVEN)
}

fn normalize_bpp(value: u16) -> u16 {
    match value {
        8 | 15 | 16 | 24 | 32 => value,
        _ => 32,
    }
}

fn mask_width(value: u32, access_size: u8) -> u32 {
    match access_size {
        1 => value & 0xff,
        2 => value & 0xffff,
        _ => value,
    }
}

fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) & 0xf8) << 8) | (((g as u16) & 0xfc) << 3) | ((b as u16) >> 3)
}

#[cfg(test)]
mod tests {
    use super::{GuestFramebuffer, BGA_DATA_PORT, BGA_DATA_PORT_EVEN, BGA_INDEX_PORT, VGA_FB_BASE};
    use crate::vm::{exit_reason, VmExitInfo};

    fn outw(fb: &mut GuestFramebuffer, port: u16, value: u16) {
        let _ = fb.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port: port,
            access_size: 2,
            io_data: value as u64,
            ..VmExitInfo::default()
        });
    }

    #[test]
    fn bga_mode_resize_tracks_guest_resolution() {
        let mut fb = GuestFramebuffer::default();
        outw(&mut fb, BGA_INDEX_PORT, 1);
        outw(&mut fb, BGA_DATA_PORT, 640);
        outw(&mut fb, BGA_INDEX_PORT, 2);
        outw(&mut fb, BGA_DATA_PORT_EVEN, 480);
        outw(&mut fb, BGA_INDEX_PORT, 3);
        outw(&mut fb, BGA_DATA_PORT, 32);
        outw(&mut fb, BGA_INDEX_PORT, 4);
        outw(&mut fb, BGA_DATA_PORT, 1);
        assert_eq!(fb.buffer.len(), 640 * 480 * 4);
    }

    #[test]
    fn mmio_write_updates_preview_pixels() {
        let mut fb = GuestFramebuffer::default();
        let _ = fb.mmio_action(&VmExitInfo {
            reason: exit_reason::EPT_VIOLATION,
            guest_phys_addr: VGA_FB_BASE,
            access_size: 4,
            io_data: 0x00_33_66_99,
            ..VmExitInfo::default()
        });
        let (_, _, pixels) = fb.preview_rgb565();
        assert_eq!(pixels[0], 0x3333);
    }
}

/// Decode a scan line and compare with the previous private frame in the
/// same pass. Ignore the reserved X byte. No checksum collisions can drop
/// small changes such as a blinking cursor.
fn xrgb_row(src: &[u8], dst: &mut [u32]) -> bool {
    let mut changes = 0u32;
    for (p, bytes) in dst.iter_mut().zip(src.chunks_exact(4)) {
        let next = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 255]);
        changes |= *p ^ next;
        *p = next;
    }
    changes != 0
}

#[test]
fn xrgb_detects_single_pixel_updates_but_ignores_padding() {
    let mut pixels = [0; 3];
    let mut bytes = [0u8; 12];
    assert!(xrgb_row(&bytes, &mut pixels));
    assert_eq!(pixels, [0xff000000; 3]);
    bytes[3] = 128;
    assert!(!xrgb_row(&bytes, &mut pixels));
    bytes[10] = 255;
    assert!(xrgb_row(&bytes, &mut pixels));
    assert_eq!(pixels[2], 0xffff0000);
    assert!(!xrgb_row(&bytes, &mut pixels));
}

impl super::VmInstance {
    /// Return dimensions and whether the caller needs to publish the
    /// packed frame. Only the calling thread executes guest vCPUs.
    #[cfg(not(target_os = "linux"))]
    /// The picture contains the pointer of the guest.
    pub fn has_pointer(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.has_pointer())
    }

    /// The guest reports what it changed, so that looking for a new picture
    /// costs nothing.
    pub fn reports_changes(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.shows())
    }

    /// Ask the guest to draw in the size of its window. Only the virtio card
    /// can do that.
    pub fn resize_display(&mut self, width: u16, height: u16) {
        if let Some(gpu) = &mut self.gpu {
            gpu.resize(width.into(), height.into());
        }
    }

    /// The size that the guest was asked to draw in.
    pub fn window(&self) -> Option<(u32, u32)> {
        self.gpu.as_ref().map(|gpu| gpu.size)
    }

    pub fn render_frame(&mut self, pixels: &mut [u32]) -> Option<(usize, usize, bool)> {
        if let Some(frame) = self.gpu.as_mut().and_then(|gpu| gpu.render(pixels)) {
            return Some(frame);
        }
        if self.guest_memory_addr == 0
            || self.allocation_size < self.guest_memory_size + 4096 + VGA_FB_SIZE as usize
        {
            return None;
        }
        let ram = self.guest_memory_addr as *const u8;
        let display = &self.display;
        if display.regs[BGA_INDEX_ENABLE] & 1 == 0 {
            let text = unsafe { core::slice::from_raw_parts(ram.add(0xb8000), 0x8000) };
            text_mode(text, display.text_origin(), pixels.get_mut(..640 * 400)?);
            return Some((640, 400, true));
        }
        let (w, h) = (display.width() as usize, display.height() as usize);
        let bpp = display.bytes_per_pixel();
        let stride = usize::from(display.regs[BGA_INDEX_VIRT_WIDTH]).max(w) * bpp;
        let x = usize::from(display.regs[BGA_INDEX_X_OFFSET]) * bpp;
        let y = usize::from(display.regs[BGA_INDEX_Y_OFFSET]);
        let vram = unsafe {
            core::slice::from_raw_parts(
                ram.add(self.guest_memory_size + 4096),
                VGA_FB_SIZE as usize,
            )
        };
        // Check the entire address range before modifying the previous frame.
        // A mode change may temporarily leave an out-of-range scanout offset.
        if (y + h - 1) * stride + x + w * bpp > vram.len() {
            return None;
        }
        let mut changed = bpp != 4;
        for (row, dst) in pixels.get_mut(..w * h)?.chunks_exact_mut(w).enumerate() {
            let offset = (row + y) * stride + x;
            let src = vram.get(offset..offset + w * bpp)?;
            if bpp == 4 {
                changed |= xrgb_row(src, dst);
                continue;
            }
            for (p, s) in dst.iter_mut().zip(src.chunks_exact(bpp)) {
                *p = 0xff000000
                    | match bpp {
                        3 => u32::from_le_bytes([s[0], s[1], s[2], 0]),
                        2 => {
                            let raw = u16::from_le_bytes([s[0], s[1]]) as u32;
                            let g6 = display.regs[BGA_INDEX_BPP] == 16;
                            let g = if g6 {
                                ((raw >> 5) & 63) * 255 / 63
                            } else {
                                ((raw >> 5) & 31) * 255 / 31
                            };
                            let r = (raw >> (10 + g6 as u32)) & 31;
                            (r * 255 / 31) << 16 | g << 8 | (raw & 31) * 255 / 31
                        }
                        _ => s[0] as u32 * 0x010101,
                    };
            }
        }
        Some((w, h, changed))
    }
}

fn text_mode(text: &[u8], origin: usize, pixels: &mut [u32]) {
    const FONT: &[u8] = include_bytes!("../../../../kernel/src/graphics/font_8x16.bin");
    const COLORS: [u32; 16] = [
        0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xaa5500, 0xaaaaaa, 0x555555,
        0x5555ff, 0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
    ];
    // The 32 KiB color text aperture wraps on a word address.
    for i in 0..2000 {
        let offset = ((origin + i) & 0x3fff) * 2;
        let Some(pair) = text.get(offset..offset + 2) else {
            break;
        };
        let start = (i / 80) * 16 * 640 + (i % 80) * 8;
        let fg = COLORS[(pair[1] & 15) as usize] | 0xff000000;
        let bg = COLORS[(pair[1] >> 4) as usize] | 0xff000000;
        let code = pair[0].saturating_sub(32) as usize;
        for row in 0..16 {
            let mask = FONT.get(code * 16 + row).copied().unwrap_or(0);
            for x in 0..8 {
                pixels[start + row * 640 + x] = if mask & (128 >> x) != 0 { fg } else { bg };
            }
        }
    }
}

#[test]
fn text_glyph_uses_vga_attributes() {
    let mut image = alloc::vec![0;640*400];
    text_mode(&[b'A', 0x1e], 0, &mut image);
    assert!(image.contains(&0xffffff55));
    assert!(image.contains(&0xff0000aa));
}

#[test]
fn scrolling_text_respects_crtc_origin_and_wraps_at_end_of_aperture() {
    let mut fb = GuestFramebuffer::default();
    for (io_port, access_size, io_data) in [(0x3d4, 2, 0xff0c), (0x3d4, 1, 13), (0x3d5, 1, 255)] {
        fb.io_action(&VmExitInfo {
            reason: exit_reason::IO_INSTRUCTION,
            io_port,
            access_size,
            io_data,
            ..VmExitInfo::default()
        })
        .unwrap();
    }
    assert_eq!(fb.text_origin(), 0xffff);
    let mut screen = alloc::vec![0; 0x8000];
    screen[0x7fff] = 0x10;
    screen[1] = 0x20;
    let mut pixels = alloc::vec![0; 640 * 400];
    text_mode(&screen, fb.text_origin(), &mut pixels);
    assert_eq!(pixels[0], 0xff0000aa);
    assert_eq!(pixels[8], 0xff00aa00);
}
