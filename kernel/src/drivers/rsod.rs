//! Allocation-free boot diagnostics and fatal error display on the active framebuffer.

use crate::arch::x86::idt::InterruptFrame;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

/// Re-entrancy guard: prevents infinite RSOD recursion when the RSOD
/// itself triggers a fault (e.g. framebuffer not mapped in current CR3).
static RSOD_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Switch to kernel CR3 so the framebuffer identity mapping is available.
/// The framebuffer at physical ~0xFD000000 is identity-mapped in the kernel
/// PML4 but NOT in user process page tables.
struct OriginalCr3(u64);

impl Drop for OriginalCr3 {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                core::arch::asm!("mov cr3, {}", in(reg) self.0);
            }
        }
    }
}

fn ensure_kernel_cr3() -> OriginalCr3 {
    let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
    let current_cr3: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) current_cr3);
    }
    if kernel_cr3 != 0 && current_cr3 != kernel_cr3 {
        unsafe {
            core::arch::asm!("mov cr3, {}", in(reg) kernel_cr3);
        }
        return OriginalCr3(current_cr3);
    }
    OriginalCr3(0)
}

/// Embedded 8x16 bitmap font (ASCII 32-126, same data as boot_console)
static FONT_DATA: &[u8] = include_bytes!("../graphics/font_8x16.bin");
const FONT_W: u32 = 8;
const FONT_H: u32 = 16;

// Colors
const BG_COLOR: u32 = 0xFF10141D;
const TEXT_COLOR: u32 = 0xFFF6F8FF;
const DIM_COLOR: u32 = 0xFFABBACE;
const HEADER_BG: u32 = 0xFF1D2636;
const ACCENT: u32 = 0xFFFF906B;

static BOOT_LOG: AtomicBool = AtomicBool::new(false);
static BOOT_DONE: AtomicBool = AtomicBool::new(false);
static STAGE: AtomicPtr<&'static str> = AtomicPtr::new(core::ptr::null_mut());
static PCI_ID: AtomicU32 = AtomicU32::new(0);

pub fn enable_boot_log() {
    BOOT_LOG.store(true, Ordering::Relaxed);
}

pub fn finish_boot() {
    BOOT_DONE.store(true, Ordering::Release);
}

pub fn stage(name: &'static &'static str) {
    probe(name, 0, 0);
}

pub fn probe(name: &'static &'static str, vendor: u16, device: u16) {
    if BOOT_DONE.load(Ordering::Acquire) || RSOD_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    PCI_ID.store(0, Ordering::Relaxed);
    STAGE.store(core::ptr::from_ref(name).cast_mut(), Ordering::Release);
    PCI_ID.store((vendor as u32) << 16 | device as u32, Ordering::Release);
    if !BOOT_LOG.load(Ordering::Relaxed) {
        return;
    }
    let Some(mut w) = RsodWriter::new() else {
        return;
    };
    let top = w.fb_height.saturating_sub(108);
    w.fill_rect(0, top, w.fb_width, 108, HEADER_BG);
    w.cursor_y = top + 14;
    w.set_color(DIM_COLOR);
    let _ = write!(w, "anyOS   /   VERBOSE BOOT");
    w.draw_string_2x(MARGIN_X, top + 44, name, TEXT_COLOR);
    if vendor != 0 {
        w.cursor_y = top + 84;
        w.cursor_x = MARGIN_X;
        let _ = write!(w, "PCI {:04X}:{:04X}", vendor, device);
    }
    // Leave time for a phone camera to capture the last pre-probe frame.
    // The timer interrupt may not be enabled yet.
    use crate::arch::x86::pit::{rdtsc, tsc_hz};
    let start = rdtsc();
    let delay = tsc_hz() / 5;
    while rdtsc().wrapping_sub(start) < delay {
        core::hint::spin_loop();
    }
}

/// Say on the boot screen what the start is waiting for. `title` and `advice`
/// are for the user, `details` for a photo.
pub fn waiting(title: &str, advice: &str, details: &str) {
    let Some(mut w) = RsodWriter::new() else {
        return;
    };
    let top = w.fb_height.saturating_sub(108 + 20 * details.lines().count().clamp(1, 8) as u32);
    w.fill_rect(0, top, w.fb_width, w.fb_height - top, HEADER_BG);
    w.draw_string_2x(MARGIN_X, top + 16, title, TEXT_COLOR);
    w.cursor_y = top + 60;
    w.cursor_x = MARGIN_X;
    let _ = writeln!(w, "{}", advice);
    w.set_color(DIM_COLOR);
    let _ = write!(w, "{}", details);
    flush_display(&w);
}

fn describe_stage(w: &mut RsodWriter) {
    let pci = PCI_ID.load(Ordering::Acquire);
    let ptr = STAGE.load(Ordering::Acquire);
    if !ptr.is_null() && !BOOT_DONE.load(Ordering::Acquire) {
        // Only immutable, statically allocated string references are published.
        let _ = write!(w, "Boot phase: {}", unsafe { *ptr });
        if pci != 0 {
            let _ = write!(w, "    PCI {:04X}:{:04X}", pci >> 16, pci & 0xffff);
        }
        w.newline();
    }
}

// Layout
const MARGIN_X: u32 = 40;

/// RSOD writer state — tracks cursor position for formatted output.
/// No heap allocation, writes directly to framebuffer.
struct RsodWriter {
    fb_addr: u64,
    fb_pitch: u32,
    fb_width: u32,
    fb_height: u32,
    cursor_x: u32,
    cursor_y: u32,
    color: u32,
    margin: u32,
    large: bool,
}

impl RsodWriter {
    fn new() -> Option<Self> {
        // Use address and dimensions from the same framebuffer registration.
        // Querying a GPU during its own failure can hang or mix two modes.
        let fb = crate::drivers::framebuffer::info()?;
        let (fb_addr, fb_pitch, fb_width, fb_height) = (fb.addr, fb.pitch, fb.width, fb.height);
        if fb_addr == 0
            || fb_addr % 4 != 0
            || fb.bpp != 32
            || fb_pitch % 4 != 0
            || fb_width <= MARGIN_X * 2
            || fb_height < 108
            || fb_width > fb_pitch / 4
            || fb_addr
                .checked_add(fb_pitch as u64 * fb_height as u64)
                .is_none()
        {
            return None;
        }

        Some(RsodWriter {
            fb_addr,
            fb_pitch,
            fb_width,
            fb_height,
            cursor_x: MARGIN_X,
            cursor_y: 0,
            margin: MARGIN_X,
            large: false,
            color: TEXT_COLOR,
        })
    }

    fn put_pixel(&self, x: u32, y: u32, color: u32) {
        if x >= self.fb_width || y >= self.fb_height {
            return;
        }
        let offset = y as u64 * self.fb_pitch as u64 + x as u64 * 4;
        let ptr = (self.fb_addr + offset) as *mut u32;
        unsafe {
            ptr.write_volatile(color);
        }
    }

    fn fill_rect(&self, x: u32, y: u32, w: u32, h: u32, color: u32) {
        for dy in 0..h {
            let py = y + dy;
            if py >= self.fb_height {
                break;
            }
            let row_base = self.fb_addr + py as u64 * self.fb_pitch as u64;
            for dx in 0..w {
                let px = x + dx;
                if px >= self.fb_width {
                    break;
                }
                let ptr = (row_base + px as u64 * 4) as *mut u32;
                unsafe {
                    ptr.write_volatile(color);
                }
            }
        }
    }

    fn clear(&self) {
        self.fill_rect(0, 0, self.fb_width, self.fb_height, BG_COLOR);
    }

    fn begin_report(&mut self, title: &str) {
        self.clear();
        crate::drivers::gpu::bochs_vga::show_first_page();
        let top = self.fb_height.saturating_sub(600) / 3 + 24;
        self.margin = MARGIN_X.max(self.fb_width.saturating_sub(960) / 2);
        self.cursor_x = self.margin;
        self.cursor_y = top + 68;
        self.fill_rect(self.margin, top, 5, 36, ACCENT);
        self.draw_string_2x(self.margin + 22, top + 2, title, TEXT_COLOR);
        self.large = self.fb_width >= 900 && self.fb_height >= 650;
        let _ = writeln!(self, "Photograph this screen, then restart manually.");
        self.cursor_y += 16;
        self.fill_rect(
            self.margin,
            self.cursor_y,
            self.fb_width - 2 * self.margin,
            2,
            HEADER_BG,
        );
        self.cursor_y += 24;
        self.set_color(ACCENT);
        describe_stage(self);
        self.cursor_y += 8;
        self.set_color(TEXT_COLOR);
    }

    /// Draw a character at 1x scale
    fn draw_char_1x(&self, x: u32, y: u32, ch: u8, color: u32) {
        let c = ch as u32;
        if c < 32 || c > 126 {
            return;
        }
        let idx = (c - 32) as usize;
        let glyph_off = idx * FONT_H as usize;
        if glyph_off + FONT_H as usize > FONT_DATA.len() {
            return;
        }

        for row in 0..FONT_H {
            let bits = FONT_DATA[glyph_off + row as usize];
            for col in 0..FONT_W {
                if bits & (0x80 >> col) != 0 {
                    self.put_pixel(x + col, y + row, color);
                }
            }
        }
    }

    /// Draw a character at 2x scale (for headers)
    fn draw_char_2x(&self, x: u32, y: u32, ch: u8, color: u32) {
        let c = ch as u32;
        if c < 32 || c > 126 {
            return;
        }
        let idx = (c - 32) as usize;
        let glyph_off = idx * FONT_H as usize;
        if glyph_off + FONT_H as usize > FONT_DATA.len() {
            return;
        }

        for row in 0..FONT_H {
            let bits = FONT_DATA[glyph_off + row as usize];
            for col in 0..FONT_W {
                if bits & (0x80 >> col) != 0 {
                    let px = x + col * 2;
                    let py = y + row * 2;
                    self.put_pixel(px, py, color);
                    self.put_pixel(px + 1, py, color);
                    self.put_pixel(px, py + 1, color);
                    self.put_pixel(px + 1, py + 1, color);
                }
            }
        }
    }

    /// Draw a string at 2x scale
    fn draw_string_2x(&self, x: u32, y: u32, text: &str, color: u32) {
        let mut cx = x;
        for byte in text.bytes() {
            if cx + FONT_W * 2 > self.fb_width {
                break;
            }
            self.draw_char_2x(cx, y, byte, color);
            cx += FONT_W * 2;
        }
    }

    fn set_color(&mut self, color: u32) {
        self.color = color;
    }

    fn newline(&mut self) {
        self.cursor_x = self.margin;
        self.cursor_y += if self.large { 38 } else { 20 };
        // If we run off the bottom, stop (don't scroll — this is a crash screen)
    }

    fn blank_line(&mut self) {
        self.newline();
    }
}

impl fmt::Write for RsodWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let scale = if self.large { 2 } else { 1 };
        for byte in s.bytes() {
            if byte == b'\n' {
                self.newline();
                continue;
            }
            if self.cursor_x + scale * FONT_W > self.fb_width - self.margin {
                self.newline();
            }
            if self.cursor_y + scale * FONT_H > self.fb_height {
                return Err(fmt::Error);
            }
            if self.large {
                self.draw_char_2x(self.cursor_x, self.cursor_y, byte, self.color);
            } else {
                self.draw_char_1x(self.cursor_x, self.cursor_y, byte, self.color);
            }
            self.cursor_x += scale * FONT_W;
        }
        Ok(())
    }
}

/// Display an RSOD for a kernel panic (called from panic handler).
pub fn show_panic(message: &fmt::Arguments) {
    draw_panic(message);
    #[cfg(target_arch = "x86_64")]
    crate::drivers::module::visit::crashed();
}
fn draw_panic(message: &fmt::Arguments) {
    // Prevent recursive RSOD (if rendering itself faults)
    if RSOD_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }

    // Switch to kernel CR3 — framebuffer is only mapped in kernel page tables
    let _original = ensure_kernel_cr3();

    let mut w = match RsodWriter::new() {
        Some(w) => w,
        None => return, // No framebuffer available
    };

    w.begin_report("anyOS stopped  /  Kernel panic");
    let _ = writeln!(w, "Error: {}", message);
    flush_display(&w);
    w.large = false;
    w.blank_line();

    // System info
    w.set_color(DIM_COLOR);
    write_system_info(&mut w);
    w.blank_line();

    // Thread info
    w.set_color(TEXT_COLOR);
    write_thread_info(&mut w);
    w.blank_line();

    // Flush the framebuffer to the display (required for VMware SVGA which
    // needs an explicit UPDATE command to refresh the screen).
    flush_display(&w);
}

/// Display an RSOD for a fatal CPU exception (called from ISR handler).
pub fn show_exception(frame: &InterruptFrame, exception_name: &str) {
    draw_exception(frame, exception_name);
    #[cfg(target_arch = "x86_64")]
    crate::drivers::module::visit::crashed();
}
fn draw_exception(frame: &InterruptFrame, exception_name: &str) {
    // Prevent recursive RSOD (if rendering itself faults)
    if RSOD_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }

    // Switch to kernel CR3 — framebuffer is only mapped in kernel page tables
    let original = ensure_kernel_cr3();

    let mut w = match RsodWriter::new() {
        Some(w) => w,
        None => return,
    };

    w.begin_report("anyOS stopped  /  CPU exception");
    let _ = writeln!(w, "Error: {} (vector {})", exception_name, frame.int_no);
    #[cfg(target_arch = "x86_64")]
    if let Some((name, at)) = crate::drivers::module::live::module_at(frame.rip) {
        let _ = writeln!(w, "In the driver: {} + {:#x}", name, at);
        crate::serial_println!("  In the driver: {} + {:#x}", name, at);
    }
    w.blank_line();

    w.large = false;
    // Registers
    w.set_color(TEXT_COLOR);
    let _ = write!(w, "--- Registers ---\n");
    w.set_color(TEXT_COLOR);
    let _ = write!(
        w,
        "RIP = {:#018x}    CS  = {:#06x}    SS  = {:#06x}\n",
        frame.rip, frame.cs, frame.ss
    );
    let _ = write!(
        w,
        "RSP = {:#018x}    RBP = {:#018x}    RFLAGS = {:#018x}\n",
        frame.rsp, frame.rbp, frame.rflags
    );
    let _ = write!(
        w,
        "RAX = {:#018x}    RBX = {:#018x}    RCX = {:#018x}\n",
        frame.rax, frame.rbx, frame.rcx
    );
    let _ = write!(
        w,
        "RDX = {:#018x}    RSI = {:#018x}    RDI = {:#018x}\n",
        frame.rdx, frame.rsi, frame.rdi
    );
    let _ = write!(
        w,
        "R8  = {:#018x}    R9  = {:#018x}    R10 = {:#018x}\n",
        frame.r8, frame.r9, frame.r10
    );
    let _ = write!(
        w,
        "R11 = {:#018x}    R12 = {:#018x}    R13 = {:#018x}\n",
        frame.r11, frame.r12, frame.r13
    );
    let _ = write!(
        w,
        "R14 = {:#018x}    R15 = {:#018x}\n",
        frame.r14, frame.r15
    );

    // Error code + INT number
    let _ = write!(
        w,
        "INT = {}    ERR = {:#018x}\n",
        frame.int_no, frame.err_code
    );

    // CR2 (for page faults), CR3
    let cr2: u64;
    let cr3: u64;
    unsafe {
        core::arch::asm!("mov {}, cr2", out(reg) cr2);
        core::arch::asm!("mov {}, cr3", out(reg) cr3);
    }
    let cr3 = if original.0 != 0 { original.0 } else { cr3 };
    let _ = write!(w, "CR2 = {:#018x}    CR3 = {:#018x}\n", cr2, cr3);
    w.blank_line();

    // Never follow suspect stack pointers in the emergency renderer.
    flush_display(&w);

    // System + thread info
    w.set_color(DIM_COLOR);
    write_system_info(&mut w);
    write_thread_info(&mut w);
    // Flush the framebuffer to the display (required for VMware SVGA).
    flush_display(&w);
}

/// Write system info (uptime, CPU count, memory)
fn write_system_info(w: &mut RsodWriter) {
    let ticks = crate::arch::x86::pit::get_ticks();
    let uptime_secs = (ticks / 1000) as u32;
    let uptime_mins = uptime_secs / 60;
    let uptime_hours = uptime_mins / 60;
    let cpu_count = crate::arch::x86::smp::cpu_count();
    let cpu_id = crate::arch::x86::smp::current_cpu_id();
    if crate::memory::physical::is_allocator_locked() {
        return;
    }
    let free_frames = crate::memory::physical::free_frames();
    let total_frames = crate::memory::physical::total_frames();
    let free_mb = (free_frames * 4096) / (1024 * 1024);
    let total_mb = (total_frames * 4096) / (1024 * 1024);

    let _ = write!(
        w,
        "Uptime: {}h {}m {}s    CPU: {}/{} (current/total)    ",
        uptime_hours,
        uptime_mins % 60,
        uptime_secs % 60,
        cpu_id,
        cpu_count
    );
    let _ = write!(w, "Memory: {} MiB free / {} MiB total\n", free_mb, total_mb);
}

/// Write current thread info.
///
/// Uses ONLY lock-free accessors (`debug_*` variants) to avoid deadlock.
/// The SCHEDULER lock may already be held when RSOD fires (panic/exception
/// inside schedule_inner, OOM under lock, etc.). Calling the normal
/// `current_thread_name()` / `is_current_thread_user()` would re-acquire
/// the lock on the same CPU → cpu=N owner=N self-deadlock.
fn write_thread_info(w: &mut RsodWriter) {
    let tid = crate::task::scheduler::debug_current_tid();
    if tid == 0 {
        return;
    }
    let name_buf = crate::task::scheduler::debug_current_thread_name();
    let name_len = name_buf.iter().position(|&b| b == 0).unwrap_or(32);
    let name = core::str::from_utf8(&name_buf[..name_len]).unwrap_or("???");
    let is_user = crate::task::scheduler::debug_is_current_user();
    let mode = if is_user { "user" } else { "kernel" };

    let _ = write!(w, "Thread: TID={} name=\"{}\" mode={}\n", tid, name, mode);
}

/// Flush the RSOD framebuffer writes to the display.
///
/// VMware SVGA requires an explicit UPDATE command via the FIFO to refresh
/// screen contents. Without this, direct framebuffer writes are invisible.
/// For Bochs VGA this is a no-op (framebuffer writes are auto-detected).
fn flush_display(w: &RsodWriter) {
    // Try to get GPU lock (non-blocking to avoid deadlock)
    if let Some(mut guard) = crate::drivers::gpu::try_lock_gpu() {
        if let Some(gpu) = guard.as_mut() {
            gpu.update_rect(0, 0, w.fb_width, w.fb_height);
        }
    }
}
