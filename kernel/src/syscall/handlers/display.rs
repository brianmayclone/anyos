//! Display, GPU, audio, and compositor syscall handlers.
//!
//! Covers screen info, resolution management, GPU acceleration (2D/3D),
//! VRAM mapping, audio output, compositor registration, framebuffer
//! mapping, input polling, screen capture, and boot readiness.

#[allow(unused_imports)]
use super::helpers::{
    copy_to_user_bytes, copy_user_bytes, is_user_range_accessible, is_valid_user_ptr,
};
#[allow(unused_imports)]
use super::{is_compositor, is_display_owner, COMPOSITOR_PD, COMPOSITOR_TID, DISPLAY_OWNER_PD};

use core::sync::atomic::Ordering;

// Only expose elapsed time to the system scheduler. No input data is retained.
static LAST_DESKTOP_INPUT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

// A single snapshot ties a content-free clipboard counter to its login.
// A process left behind on logout must not observe the next user's changes.
static CLIPBOARD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub(crate) fn desktop_clipboard_sequence(session: u32) -> u32 {
    let value = CLIPBOARD.load(Ordering::Acquire);
    if session != 0 && value >> 32 == session as u64 { value as u32 } else { 0 }
}

static SESSION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The sign-in that a program gets from its creator: the one of the desktop if
/// that starts it, otherwise `None`, and it keeps the one of the creator.
/// Takes no lock, the scheduler asks for every new thread.
pub(crate) fn given_sign_in() -> Option<u32> {
    is_compositor().then(|| SESSION.load(Ordering::Acquire))
}

/// Only the compositor can publish the foreground user. The high half is
/// a generation so even a logout followed by login as the same user
/// invalidates existing remote connections. Zero means no desktop.
pub fn sys_desktop_session(op: u32) -> u32 {
    use core::sync::atomic::AtomicU32;
    use crate::task::scheduler;
    static GENERATION: AtomicU32 = AtomicU32::new(0);
    static FRAME: AtomicU32 = AtomicU32::new(0);
    // A counter is enough for consumers to skip duplicate captures.
    // It never grants access to the framebuffer.
    if op == 3 {
        return FRAME.load(Ordering::Acquire);
    }
    if op == 5 {
        if !scheduler::current_thread_is_root() || SESSION.load(Ordering::Acquire) == 0 {
            return 0;
        }
        return super::sys_uptime_ms().wrapping_sub(LAST_DESKTOP_INPUT.load(Ordering::Relaxed));
    }
    // Programs with windows end when this changes.
    if op == 8 {
        return COMPOSITOR_TID.load(Ordering::Acquire);
    }
    if op != 0 && !is_compositor() {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    if matches!(op, 1 | 2) {
        super::capture::logout();
    }
    match op {
        0 => {
            let id = SESSION.load(Ordering::Acquire);
            if id == 0 { return 0; }
            let owner = COMPOSITOR_TID.load(Ordering::Acquire);
            match scheduler::thread_page_directory(owner) {
                Some(pd) if pd.as_u64() == COMPOSITOR_PD.load(Ordering::Acquire) => id,
                _ => 0,
            }
        }
        1 => {
            let generation = GENERATION.fetch_add(1, Ordering::Relaxed) % 65534 + 1;
            let id = generation << 16 | scheduler::current_thread_uid() as u32;
            LAST_DESKTOP_INPUT.store(super::sys_uptime_ms(), Ordering::Relaxed);
            CLIPBOARD.store((id as u64) << 32 | 1, Ordering::Release);
            SESSION.store(id, Ordering::Release);
            id
        }
        2 => {
            CLIPBOARD.store(0, Ordering::Release);
            let ended = SESSION.swap(0, Ordering::AcqRel);
            // What somebody approved for this user does not outlive the sign-in.
            #[cfg(target_arch = "x86_64")]
            scheduler::terminate_approved(ended);
            0
        }
        4 => FRAME.fetch_add(1, Ordering::Release).wrapping_add(1),
        6 => {
            // Only the compositor reaches this branch. Zero is reserved
            // for callers without an active desktop.
            let id = SESSION.load(Ordering::Acquire);
            if id == 0 { return 0; }
            let next = desktop_clipboard_sequence(id).wrapping_add(1).max(1);
            CLIPBOARD.store((id as u64) << 32 | next as u64, Ordering::Release);
            next
        }
        _ => 0,
    }
}

/// Operation 7 of SYS_DESKTOP_SESSION: where the window of a native Windows
/// host belongs inside a window of another process. Compositor only.
pub fn sys_embedded_placement(host: u32, out: u64) -> u32 {
    (is_compositor() && crate::syscall::windows::embedded_placement(host, out)) as u32
}

// =========================================================================
// Screen info / Resolution
// =========================================================================

#[cfg(target_arch = "x86_64")]
pub fn sys_screen_size(buf_ptr: u64) -> u32 {
    if buf_ptr == 0 {
        return u32::MAX;
    }
    match crate::drivers::gpu::with_gpu(|g| g.get_mode()) {
        Some((w, h, _pitch, _addr)) => {
            let mut out = [0u8; 8];
            out[0..4].copy_from_slice(&w.to_le_bytes());
            out[4..8].copy_from_slice(&h.to_le_bytes());
            if !copy_to_user_bytes(buf_ptr, &out, 8) {
                return u32::MAX;
            }
            0
        }
        None => {
            // Fallback to boot framebuffer info
            match crate::drivers::framebuffer::info() {
                Some(fb) => {
                    let mut out = [0u8; 8];
                    out[0..4].copy_from_slice(&fb.width.to_le_bytes());
                    out[4..8].copy_from_slice(&fb.height.to_le_bytes());
                    if !copy_to_user_bytes(buf_ptr, &out, 8) {
                        return u32::MAX;
                    }
                    0
                }
                None => u32::MAX,
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_screen_size(buf_ptr: u64) -> u32 {
    if buf_ptr == 0 {
        return u32::MAX;
    }
    match crate::drivers::framebuffer::info() {
        Some(fb) => {
            let mut out = [0u8; 8];
            out[0..4].copy_from_slice(&fb.width.to_le_bytes());
            out[4..8].copy_from_slice(&fb.height.to_le_bytes());
            if !copy_to_user_bytes(buf_ptr, &out, 8) {
                return u32::MAX;
            }
            0
        }
        None => u32::MAX,
    }
}

/// sys_set_resolution - Change display resolution via GPU driver.
///
/// IMPORTANT: set_mode() allocates low-identity framebuffer pages via
/// alloc_contiguous() and zeroes them using identity-mapped access
/// (fb_phys as *mut u8). During a syscall, the CPU uses the user process's CR3,
/// which only identity-maps the first 64 MiB (PD[0..31]). We switch to the
/// kernel CR3 for the duration of set_mode() so legacy GPU code uses the
/// kernel's identity window consistently.
#[cfg(target_arch = "x86_64")]
pub fn sys_set_resolution(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 {
        return u32::MAX;
    }
    if let Some(Some(result)) = crate::drivers::gpu::with_gpu(|g| {
        g.set_mode_sleeps().then(|| g.set_mode(width, height, 32))
    }) {
        let Some((w, h, _, _)) = result else { return u32::MAX };
        notify_resolution_changed(w, h, false);
        return 0;
    }
    if width > 4096 || height > 4096 {
        return u32::MAX;
    }

    // Switch to kernel CR3 with interrupts disabled to prevent context-switch
    // races (another CPU could restore a different CR3 via the scheduler).
    let result: Option<Option<(u32, u32, u32, u32)>>;
    unsafe {
        let rflags: u64;
        core::arch::asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
        core::arch::asm!("cli", options(nostack));
        let old_cr3 = crate::memory::virtual_mem::current_cr3();
        let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
        core::arch::asm!("mov cr3, {}", in(reg) kernel_cr3, options(nostack));

        result = crate::drivers::gpu::with_gpu(|g| g.set_mode(width, height, 32));

        core::arch::asm!("mov cr3, {}", in(reg) old_cr3, options(nostack));
        core::arch::asm!("push {}; popfq", in(reg) rflags);
    }

    match result {
        Some(Some((w, h, _, _))) => {
            notify_resolution_changed(w, h, false);
            0
        }
        _ => u32::MAX,
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_set_resolution(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 {
        return u32::MAX;
    }
    match crate::drivers::framebuffer::info() {
        Some(fb) if fb.width == width && fb.height == height => 0,
        _ => u32::MAX,
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn notify_resolution_changed(width: u32, height: u32, managed: bool) {
    notify_mode(width, height, managed, false);
}
/// Another driver shows the desktop, perhaps in the same size. Every mapping of
/// the picture is new. Called by a thread of the kernel.
#[cfg(target_arch = "x86_64")]
pub(crate) fn notify_new_card(width: u32, height: u32) {
    notify_mode(width, height, false, true);
}
#[cfg(target_arch = "x86_64")]
fn notify_mode(width: u32, height: u32, managed: bool, new_card: bool) {
    #[cfg(target_arch = "x86_64")]
    cover_new_mode();
    // Update kernel-side cursor bounds for the new resolution
    crate::drivers::gpu::update_cursor_bounds(width, height);
    // Update VMMDev screen size for absolute mouse coordinate scaling
    crate::drivers::vmmdev::set_screen_size(width as u16, height as u16);
    // Update vmmouse screen size for backdoor coordinate scaling
    crate::drivers::input::vmmouse::update_screen_size(width, height);
    // Notify all subscribers about the resolution change
    crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
        crate::ipc::event_bus::EVT_RESOLUTION_CHANGED,
        width,
        height,
        managed as u32, // LayoutApplied owns the compositor remap.
        new_card as u32,
    ));
}

/// The kernel's own map of the picture follows the mode. The page tables of the
/// kernel have to be active for that, without a switch to another thread.
#[cfg(target_arch = "x86_64")]
fn cover_new_mode() {
    let Some((addr, (width, height, pitch, _))) =
        crate::drivers::gpu::with_gpu(|g| (g.framebuffer_kernel_addr(), g.get_mode()))
    else {
        return;
    };
    unsafe {
        let rflags: u64;
        core::arch::asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
        core::arch::asm!("cli", options(nostack));
        let old_cr3 = crate::memory::virtual_mem::current_cr3();
        core::arch::asm!("mov cr3, {}", in(reg) crate::memory::virtual_mem::kernel_cr3(), options(nostack));
        crate::drivers::framebuffer::resized(addr, pitch, width, height);
        core::arch::asm!("mov cr3, {}", in(reg) old_cr3, options(nostack));
        core::arch::asm!("push {}; popfq", in(reg) rflags);
    }
}

/// sys_list_resolutions - List supported display resolutions.
/// Writes (width, height) pairs as u32 pairs to buf. Returns number of modes.
#[cfg(target_arch = "x86_64")]
pub fn sys_list_resolutions(buf_ptr: u64, buf_len: u32) -> u32 {
    let modes = crate::drivers::gpu::with_gpu(|g| {
        let m = g.supported_modes();
        // Copy to a fixed-size buffer to return outside the lock
        let mut result = [(0u32, 0u32); 32];
        let count = m.len().min(result.len());
        for i in 0..count {
            result[i] = m[i];
        }
        (result, count)
    });

    match modes {
        Some((mode_list, count)) => {
            if buf_ptr != 0 && buf_len > 0 {
                let max_entries = (buf_len as usize / 8).min(count); // 8 bytes per (u32, u32)
                let mut out = [0u8; 32 * 8];
                let mut n = 0usize;
                for i in 0..max_entries {
                    out[n..n + 4].copy_from_slice(&mode_list[i].0.to_le_bytes());
                    out[n + 4..n + 8].copy_from_slice(&mode_list[i].1.to_le_bytes());
                    n += 8;
                }
                if n > 0 {
                    let _ = copy_to_user_bytes(buf_ptr, &out[..n], out.len());
                }
            }
            count as u32
        }
        None => 0, // No GPU driver registered
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_list_resolutions(buf_ptr: u64, buf_len: u32) -> u32 {
    let Some(fb) = crate::drivers::framebuffer::info() else {
        return 0;
    };
    if buf_ptr != 0 && buf_len >= 8 {
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&fb.width.to_le_bytes());
        out[4..8].copy_from_slice(&fb.height.to_le_bytes());
        let _ = copy_to_user_bytes(buf_ptr, &out, 8);
    }
    1
}

/// sys_gpu_info - Get GPU driver info. Writes driver name to buf. Returns name length.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_info(buf_ptr: u64, buf_len: u32) -> u32 {
    let name = crate::drivers::gpu::with_gpu(|g| {
        let mut s = alloc::string::String::new();
        s.push_str(g.name());
        s
    });

    match name {
        Some(n) => {
            if buf_ptr != 0 && buf_len > 0 {
                let bytes = n.as_bytes();
                let copy_len = bytes.len().min(buf_len as usize - 1);
                let mut out = alloc::vec::Vec::with_capacity(copy_len + 1);
                out.extend_from_slice(&bytes[..copy_len]);
                out.push(0); // null-terminate
                let _ = copy_to_user_bytes(buf_ptr, &out, copy_len + 1);
            }
            n.len() as u32
        }
        None => 0,
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_info(buf_ptr: u64, buf_len: u32) -> u32 {
    let name = if crate::drivers::arm::gpu::is_available() {
        "virtio-gpu-mmio"
    } else if crate::drivers::framebuffer::is_available() {
        "framebuffer"
    } else {
        return 0;
    };

    if buf_ptr != 0 && buf_len > 0 {
        let bytes = name.as_bytes();
        let copy_len = bytes.len().min(buf_len as usize - 1);
        let mut out = alloc::vec::Vec::with_capacity(copy_len + 1);
        out.extend_from_slice(&bytes[..copy_len]);
        out.push(0);
        let _ = copy_to_user_bytes(buf_ptr, &out, copy_len + 1);
    }
    name.len() as u32
}

// =========================================================================
// GPU acceleration queries
// =========================================================================

/// SYS_GPU_HAS_ACCEL: Query if GPU acceleration is available.
pub fn sys_gpu_has_accel() -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        // A failed hardware self-check or lost lease revokes acceleration.
        crate::drivers::gpu::with_gpu(|g| g.has_accel() as u32).unwrap_or(0)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        crate::GPU_ACCEL.load(core::sync::atomic::Ordering::Relaxed) as u32
    }
}

/// SYS_GPU_HAS_HW_CURSOR: Query if GPU hardware cursor is available.
pub fn sys_gpu_has_hw_cursor() -> u32 {
    use core::sync::atomic::Ordering;
    if crate::GPU_HW_CURSOR.load(Ordering::Relaxed) {
        1
    } else {
        0
    }
}

// =========================================================================
// Audio
// =========================================================================

/// SYS_AUDIO_WRITE: Write PCM data to audio output.
/// arg1 = pointer to PCM data buffer, arg2 = length in bytes.
/// Returns number of bytes written.
#[cfg(target_arch = "x86_64")]
pub fn sys_audio_write(buf_ptr: u64, buf_len: u32) -> u32 {
    if buf_ptr == 0 || buf_len == 0 {
        return 0;
    }
    // Copy before acquiring the mixer lock. Writes are bounded by one FIFO
    // and may be partial, as with the original DMA ring.
    const MAX_PCM: usize = 16 * 1024;
    let n = (buf_len as usize).min(MAX_PCM) & !3;
    let Some(pcm) = copy_user_bytes(buf_ptr, n, MAX_PCM) else { return 0; };
    crate::drivers::audio::mixer::write(&pcm) as u32
}

#[cfg(target_arch = "aarch64")]
pub fn sys_audio_write(_buf_ptr: u64, _buf_len: u32) -> u32 {
    0
}

/// SYS_AUDIO_CTL: Audio control operations.
/// arg1 = command, arg2 = argument.
///   0 = stop playback for this process
///   1 = set volume (arg2 = 0-100)
///   2 = get volume (returns 0-100)
///   3 = get status (returns 1 if playing, 0 if not)
///   4 = is available (returns 1 if audio hw present)
///   5 = frames pending for this process
///   6 = mixer slot to process ID (same user only)
///   7 = read gain for process ID
///   8 = set gain for process ID, arg3 = 0-100
///   9/10 = read/set selected input amplifier, arg2 = 0-100 on set.
///          Returns (source << 8) | actual level, or MAX if unsupported.
#[cfg(target_arch = "x86_64")]
pub fn sys_audio_ctl(cmd: u32, arg: u32, value: u32) -> u32 {
    match cmd {
        0 => {
            crate::drivers::audio::mixer::stop();
            0
        }
        1 => {
            crate::drivers::audio::set_volume(arg as u8);
            0
        }
        2 => crate::drivers::audio::get_volume() as u32,
        3 => {
            if crate::drivers::audio::mixer::has_pending_data() || crate::drivers::audio::is_playing() {
                1
            } else {
                0
            }
        }
        4 => {
            if crate::drivers::audio::is_available() {
                1
            } else {
                0
            }
        }
        5 => crate::drivers::audio::mixer::queued_frames() as u32,
        6 => crate::drivers::audio::mixer::slot_pid(arg),
        7 => crate::drivers::audio::mixer::gain(arg, None),
        8 => crate::drivers::audio::mixer::gain(arg, Some(value)),
        9 | 10 if cmd == 9 || arg <= 100 => {
            let set = (cmd == 10).then_some(arg as u8);
            crate::drivers::audio::with_audio(|d| d.input_gain(set))
                .flatten()
                .or_else(|| crate::drivers::usb::xhci::microphone::gain(set))
                .map_or(u32::MAX, |(kind, level)| (kind as u32) << 8 | level as u32)
        }
        _ => u32::MAX,
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_audio_ctl(cmd: u32, _arg: u32, _value: u32) -> u32 {
    match cmd {
        4 => 0, // audio not available on ARM64 yet
        _ => u32::MAX,
    }
}

// =========================================================================
// Compositor-privileged syscalls
// =========================================================================

/// Register calling process as the compositor. First caller wins until its
/// process has ended. Only root: between two desktops nobody else may take it.
/// Returns 0 on success, u32::MAX if refused or already registered.
pub fn sys_register_compositor() -> u32 {
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    let tid = crate::task::scheduler::current_tid();
    if COMPOSITOR_TID
        .compare_exchange(0, tid, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        // Store the compositor's page directory so child threads (render thread)
        // are also recognized as compositor by is_compositor().
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            COMPOSITOR_PD.store(pd.as_u64(), Ordering::SeqCst);
        }

        // Boost compositor to realtime priority so UI never stutters
        crate::task::scheduler::set_thread_priority(tid, 127);
        crate::serial_verbose_println!("[OK] Compositor registered (TID={}, priority=127)", tid);

        // Multi-monitor: vmmouse stays enabled. Absolute coords are
        // scoped to scanout 0's framebuffer dimensions, but the
        // compositor's apply_mouse_move_absolute path derives relative
        // deltas from successive absolute samples on multi-monitor
        // setups, so the cursor traverses virtual_desktop_bounds
        // correctly. Disabling vmmouse leaves QEMU with no way to
        // translate the host's absolute pointer position into PS/2
        // deltas without saturating at ±127, producing the runaway
        // drift to the bottom-right corner that we observed in the
        // [mouse-diag] traces under both `-display sdl` multi-window
        // and `-display gtk`.
        #[cfg(target_arch = "x86_64")]
        let advertised = crate::drivers::gpu::with_gpu(|g| g.display_count()).unwrap_or(1);
        #[cfg(target_arch = "aarch64")]
        let advertised = 1;
        if advertised > 1 {
            crate::serial_println!(
                "[OK] multi-monitor ({}): vmmouse stays enabled (delta-derivation in compositor)",
                advertised
            );
        }
        0
    } else {
        u32::MAX // Already registered
    }
}

/// Take over cursor from kernel splash mode. Compositor-only.
/// Disables the kernel's IRQ-driven cursor tracking, drains stale mouse events,
/// and returns the splash cursor position packed as (x << 16) | (y & 0xFFFF).
/// The compositor uses this to initialize its logical cursor to match the HW cursor.
#[cfg(target_arch = "x86_64")]
pub fn sys_cursor_takeover() -> u32 {
    if !is_compositor() {
        return 0;
    }
    let (x, y) = crate::drivers::gpu::splash_cursor_position();
    crate::drivers::gpu::disable_splash_cursor();
    crate::drivers::input::mouse::clear_buffer();
    crate::serial_verbose_println!("Compositor cursor takeover: splash pos ({}, {})", x, y);
    ((x as u16 as u32) << 16) | (y as u16 as u32)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_cursor_takeover() -> u32 {
    if !is_compositor() {
        return 0;
    }
    if let Some((_fb_virt, w, h)) = crate::drivers::arm::gpu::framebuffer_info() {
        let x = (w / 2) as u16 as u32;
        let y = (h / 2) as u16 as u32;
        return (x << 16) | y;
    }
    0
}

/// Map the GPU framebuffer into the compositor's address space.
/// ebx=out_info_ptr (pointer to FbMapInfo struct, 16 bytes).
/// Returns 0 on success, u32::MAX on failure.
///
/// FbMapInfo layout: { fb_vaddr: u32, width: u32, height: u32, pitch: u32 }
#[cfg(target_arch = "x86_64")]
pub fn sys_map_framebuffer(out_info_ptr: u64) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    // Keep the GPU mutex through PTE installation so the mode cannot be
    // retired between reading its page list and mapping those frames.
    use crate::memory::{address::{PhysAddr, VirtAddr}, physical, virtual_mem, FRAME_SIZE};
    const FB_BASE: u64 = 0x2000_0000;
    static LAST_PAGES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    let Some(Some((mode, fb_phys, retired, changed))) = crate::drivers::gpu::with_gpu(|g| {
        let mode = g.get_mode();
        let (_, height, pitch, _) = mode;
        let size = (height as usize).checked_mul(pitch as usize)?;
        if size == 0 || size > 0x0400_0000 {
            return None;
        }
        let count = size.div_ceil(FRAME_SIZE);
        let pages = g.framebuffer_pages();
        if pages.len() < count {
            return None;
        }
        // PAT1 is write-combining on x86. Guest RAM already has a
        // write-back kernel mapping and needs the same memory type.
        let flags = (if g.supports_direct_scanout() { 0x07 } else { 0x0F })
            | virtual_mem::PTE_VRAM;
        let address = |i: usize| VirtAddr::new(FB_BASE + (i * FRAME_SIZE) as u64);
        let prev = LAST_PAGES.load(Ordering::Relaxed);
        // Map the new tail before touching existing PTEs. Only this part
        // may need to allocate new page tables and fail under pressure.
        for i in (0..count).rev() {
            if !virtual_mem::map_page(address(i), PhysAddr::new(pages[i]), flags) {
                for j in i + 1..count {
                    virtual_mem::unmap_page(address(j));
                }
                return None;
            }
        }
        for i in count..prev {
            virtual_mem::unmap_page(address(i));
        }
        LAST_PAGES.store(count, Ordering::Relaxed);
        let first = pages[0];
        Some((mode, first, g.compositor_remapped(), prev != 0))
    }) else {
        return u32::MAX;
    };
    if changed {
        // Other compositor threads may retain translations in a saved PCID.
        virtual_mem::flush_user_translations();
    }
    for phys in retired {
        physical::free_frame(PhysAddr::new(phys));
    }
    let (width, height, pitch, _) = mode;
    let fb_user_base = FB_BASE;

    // Write FbMapInfo struct to user memory
    if out_info_ptr != 0 {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&(fb_user_base as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..16].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(out_info_ptr, &out, 16) {
            return u32::MAX;
        }
    }

    crate::serial_verbose_println!(
        "[OK] Framebuffer mapped to compositor at {:#010x} ({}x{}, pitch={}, phys={:#x})",
        fb_user_base,
        width,
        height,
        pitch,
        fb_phys
    );
    0
}

#[cfg(target_arch = "aarch64")]
pub fn sys_map_framebuffer(out_info_ptr: u64) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    let (fb_phys, _fb_virt, width, height, pitch) =
        match crate::drivers::arm::gpu::framebuffer_mapping_info() {
            Some(info) => info,
            None => return u32::MAX,
        };

    let fb_user_base: u64 = 0x2000_0000;
    let fb_map_size = ((pitch as usize * height as usize) + 0xFFF) & !0xFFF;
    let pages = fb_map_size / crate::memory::FRAME_SIZE;

    for i in 0..pages {
        let phys_addr =
            crate::memory::address::PhysAddr::new(fb_phys + (i * crate::memory::FRAME_SIZE) as u64);
        let virt_addr = crate::memory::address::VirtAddr::new(
            fb_user_base + (i * crate::memory::FRAME_SIZE) as u64,
        );
        let flags = 0x0F | crate::memory::virtual_mem::PTE_VRAM;
        let _ = crate::memory::virtual_mem::map_page(virt_addr, phys_addr, flags);
    }

    if out_info_ptr != 0 {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&(fb_user_base as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..16].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(out_info_ptr, &out, 16) {
            return u32::MAX;
        }
    }

    0
}

/// Submit GPU acceleration commands from the compositor.
/// ebx=cmd_buf_ptr, ecx=cmd_count.
/// Returns number of commands executed, or u32::MAX on error.
///
/// Each command is 36 bytes: { cmd_type: u32, args: [u32; 8] }
/// Command types: 1=UPDATE, 2=FILL_RECT, 3=COPY_RECT, 4=CURSOR_MOVE,
///                5=CURSOR_SHOW, 6=DEFINE_CURSOR, 7=FLIP
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_command(cmd_buf_ptr: u64, cmd_count: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if cmd_count == 0 || cmd_buf_ptr == 0 {
        return 0;
    }

    let count = cmd_count.min(256) as usize; // Cap at 256 commands per call
    let byte_size = count * 36; // 9 u32s * 4 bytes each
    // Copy commands into kernel memory so every crossed page is validated and
    // the command stream cannot be mutated under us (TOCTOU).
    let raw = match copy_user_bytes(cmd_buf_ptr, byte_size, 256 * 36) {
        Some(v) => v,
        None => return 0,
    };
    // A single FILL/COPY with flags (word 8) = 1 is synchronous on a
    // live framebuffer. Never wait for the GPU mutex with the compositor
    // lock held. Zero asks for an immediate CPU retry, MAX retires the path.
    if count == 1 && raw[32..36] == 1u32.to_le_bytes() {
        let cmd: [u32; 9] =
            core::array::from_fn(|i| u32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap()));
        if matches!(cmd[0], 2 | 3) {
            return crate::drivers::gpu::try_scanout_blit(cmd);
        }
    }
    let mut last_cmd_type = 0u32;

    // Decode the immutable kernel copy in place. Keep disjoint updates
    // separate and honour copy, sync and flip ordering within a batch.
    let result = crate::drivers::gpu::with_gpu(|g| {
        let mut executed = 0u32;
        let mut updates = crate::drivers::gpu::damage::Damage::default();
        let mut screen = None;
        let flush = |g: &mut dyn crate::drivers::gpu::GpuDriver,
                     updates: &mut crate::drivers::gpu::damage::Damage| {
            for r in updates.take() {
                g.transfer_rect(r.x, r.y, r.width(), r.height());
                g.flush_display(r.x, r.y, r.width(), r.height());
            }
        };
        for rec in raw.chunks_exact(36) {
            let cmd: [u32; 9] = core::array::from_fn(|i| {
                let p = i * 4;
                u32::from_le_bytes([rec[p], rec[p + 1], rec[p + 2], rec[p + 3]])
            });
            if matches!(cmd[0], 2 | 3 | 7 | 8) {
                flush(g, &mut updates);
            }
            let cmd_type = cmd[0];
            last_cmd_type = cmd_type;
            let ok = match cmd_type {
                1 => {
                    let size = *screen.get_or_insert_with(|| {
                        let (w, h, _, _) = g.get_mode();
                        (w, h)
                    });
                    updates.add(cmd[1], cmd[2], cmd[3], cmd[4], size);
                    true
                }
                2 => {
                    // FILL_RECT(x, y, w, h, color)
                    g.accel_fill_rect(cmd[1], cmd[2], cmd[3], cmd[4], cmd[5])
                }
                3 => {
                    // COPY_RECT(sx, sy, dx, dy, w, h)
                    g.accel_copy_rect(cmd[1], cmd[2], cmd[3], cmd[4], cmd[5], cmd[6])
                }
                4 => {
                    // CURSOR_MOVE(x, y)
                    if !crate::drivers::gpu::is_splash_cursor_active() {
                        g.move_cursor(cmd[1], cmd[2]);
                    }
                    true
                }
                5 => {
                    // CURSOR_SHOW(visible)
                    g.show_cursor(cmd[1] != 0);
                    true
                }
                6 => {
                    // DEFINE_CURSOR(w, h, hotx, hoty, pixels_ptr_lo, pixels_ptr_hi, pixel_count)
                    let w = cmd[1];
                    let h = cmd[2];
                    let hotx = cmd[3];
                    let hoty = cmd[4];
                    let ptr = (cmd[5] as u64) | ((cmd[6] as u64) << 32);
                    let count = cmd[7] as usize;
                    if w == 0 || h == 0 || count == 0 || ptr == 0 {
                        false
                    } else if w.checked_mul(h) != Some(count as u32) {
                        false
                    } else if count > 256 * 256 {
                        false
                    } else if let Some(bytes) = copy_user_bytes(ptr, count * 4, 256 * 256 * 4) {
                        let pixels: alloc::vec::Vec<u32> = bytes
                            .chunks_exact(4)
                            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                            .collect();
                        g.define_cursor(w, h, hotx, hoty, &pixels);
                        true
                    } else {
                        crate::serial_verbose_println!(
                            "GPU DEFINE_CURSOR: invalid pixel ptr {:#x} count={}",
                            ptr,
                            count
                        );
                        false
                    }
                }
                7 => {
                    // FLIP
                    g.flip();
                    true
                }
                8 => {
                    // SYNC
                    g.sync();
                    true
                }
                9 => {
                    // VRAM_INFO
                    true
                }
                11 => {
                    // CURSOR_MOVE_OUTPUT(output_id, x, y) — multi-monitor
                    // HW-cursor routing. Compositor sends this when
                    // the cursor crosses output boundaries; the kernel
                    // forwards to the driver's per-scanout routine.
                    if !crate::drivers::gpu::is_splash_cursor_active() {
                        g.move_cursor_for_output(cmd[1], cmd[2], cmd[3]);
                    }
                    true
                }
                12 => {
                    // CURSOR_SHOW_OUTPUT(output_id, visible) — show
                    // or hide the HW cursor on a specific scanout.
                    g.show_cursor_for_output(cmd[1], cmd[2] != 0);
                    true
                }
                _ => false,
            };
            if ok {
                executed += 1;
            }
        }

        flush(g, &mut updates);
        executed
    });

    let executed = result.unwrap_or(0);
    if executed == 0 && last_cmd_type != 0 {
        crate::serial_println!(
            "[gpu] SYS_GPU_COMMAND returned 0 after last_cmd={} count={}",
            last_cmd_type,
            count
        );
    }
    executed
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_command(cmd_buf_ptr: u64, cmd_count: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if cmd_count == 0 || cmd_buf_ptr == 0 {
        return 0;
    }

    let count = cmd_count.min(256) as usize;
    let byte_size = count * 36;
    // Copy commands into kernel memory so every crossed page is validated.
    let raw = match copy_user_bytes(cmd_buf_ptr, byte_size, 256 * 36) {
        Some(v) => v,
        None => return 0,
    };
    let mut cmds: alloc::vec::Vec<[u32; 9]> = alloc::vec::Vec::with_capacity(count);
    for rec in raw.chunks_exact(36) {
        let mut words = [0u32; 9];
        for (i, w) in words.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                rec[i * 4],
                rec[i * 4 + 1],
                rec[i * 4 + 2],
                rec[i * 4 + 3],
            ]);
        }
        cmds.push(words);
    }
    let cmds = &cmds[..];
    let mut flush_x0 = u32::MAX;
    let mut flush_y0 = u32::MAX;
    let mut flush_x1 = 0u32;
    let mut flush_y1 = 0u32;
    let mut executed = 0u32;
    let mut update_count = 0u32;
    let mut sync_count = 0u32;
    let mut cursor_count = 0u32;

    for cmd in cmds {
        match cmd[0] {
            1 => {
                let (x, y, w, h) = (cmd[1], cmd[2], cmd[3], cmd[4]);
                if w > 0 && h > 0 {
                    flush_x0 = flush_x0.min(x);
                    flush_y0 = flush_y0.min(y);
                    flush_x1 = flush_x1.max(x.saturating_add(w));
                    flush_y1 = flush_y1.max(y.saturating_add(h));
                }
                update_count += 1;
                executed += 1;
            }
            4 => {
                crate::drivers::arm::gpu::move_cursor(cmd[1], cmd[2]);
                cursor_count += 1;
                executed += 1;
            }
            5 => {
                crate::drivers::arm::gpu::show_cursor(cmd[1] != 0);
                cursor_count += 1;
                executed += 1;
            }
            6 => {
                let w = cmd[1];
                let h = cmd[2];
                let hotx = cmd[3];
                let hoty = cmd[4];
                let ptr = (cmd[5] as u64) | ((cmd[6] as u64) << 32);
                let count = cmd[7] as usize;
                if w > 0 && h > 0 && ptr != 0 && w.checked_mul(h) == Some(count as u32) && count <= 256 * 256 {
                    if let Some(bytes) = copy_user_bytes(ptr, count * 4, 256 * 256 * 4) {
                        let pixels: alloc::vec::Vec<u32> = bytes
                            .chunks_exact(4)
                            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                            .collect();
                        crate::drivers::arm::gpu::define_cursor(w, h, hotx, hoty, &pixels);
                        executed += 1;
                    }
                }
            }
            7 | 8 => {
                if let Some((_fb_virt, w, h)) = crate::drivers::arm::gpu::framebuffer_info() {
                    crate::drivers::arm::gpu::flush(0, 0, w, h);
                    sync_count += 1;
                    executed += 1;
                }
            }
            _ => {}
        }
    }

    if flush_x0 < flush_x1 && flush_y0 < flush_y1 {
        crate::drivers::arm::gpu::flush(
            flush_x0,
            flush_y0,
            flush_x1 - flush_x0,
            flush_y1 - flush_y0,
        );
    }

    executed
}

/// Poll raw input events for the compositor.
/// ebx=buf_ptr (array of RawInputEvent), ecx=max_events.
/// Returns number of events written.
///
/// RawInputEvent layout (20 bytes): { event_type: u32, arg0-arg3: u32 }
/// Event types:
///   1 = KEY_DOWN:     arg0=scancode, arg1=char_value, arg2=modifiers
///   2 = KEY_UP:       arg0=scancode, arg1=char_value, arg2=modifiers
///   3 = MOUSE_MOVE:   arg0=dx(i32), arg1=dy(i32)
///   4 = MOUSE_BUTTON: arg0=buttons, arg1=1(down)/0(up)
///   5 = MOUSE_SCROLL: arg0=dz(i32)
#[cfg(target_arch = "x86_64")]
pub fn sys_input_poll(buf_ptr: u64, max_events: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if buf_ptr == 0 || max_events == 0 {
        return 0;
    }
    crate::task::scheduler::desktop_watch::polled();

    let max = max_events.min(256) as usize;
    // Fill events into a kernel-side buffer, then flush once via the
    // mapping-validated copy helper.
    let mut events = [[0u32; 5]; 256];
    let mut count = 0usize;

    // Poll absolute mouse position from hypervisor (VMMDev or SVGA cursor bypass).
    // Do this before draining PS/2 events so absolute position is always fresh.
    //
    // Skip on multi-monitor: both sources report coordinates scoped to the
    // primary scanout's framebuffer dimensions — there's no per-output
    // tagging, so on a multi-head setup the cursor would get warped onto
    // primary-relative positions every poll, fighting against the PS/2
    // relative path that correctly traverses the virtual desktop. Same
    // rationale as vmmouse::force_disable() in sys_register_compositor.
    let multi_monitor = crate::drivers::gpu::with_gpu(|g| g.display_count()).unwrap_or(1) > 1;
    if !multi_monitor {
        if crate::drivers::vmmdev::is_available() {
            if let Some((x, y, _btns)) = crate::drivers::vmmdev::poll_mouse() {
                // Position-only: button state comes from IRQ-driven inject_absolute
                crate::drivers::input::mouse::inject_position(x, y);
            }
        }
        // VMware SVGA FIFO cursor bypass: host writes cursor pos to FIFO memory
        if let Some((x, y)) = crate::drivers::gpu::vmware_svga::poll_cursor() {
            // Position-only: button state comes from IRQ-driven inject_absolute
            crate::drivers::input::mouse::inject_position(x, y);
        }
    }

    // Snapshot once after polling absolute devices. Never hold the mouse
    // lock while draining the keyboard. Any unused keyboard slots are
    // available to the mouse in this same batch.
    let (delay, keyboard_budget, first) = {
        let mut mouse = crate::drivers::input::mouse::MOUSE_BUFFER.lock();
        let delay = mouse.poll();
        let budget = mouse.keyboard_budget(max);
        // Only dequeue early when the batch guarantees a slot. Retain the
        // single-lock idle path and preserve keyboard-first output order.
        let first = if max >= 2 { mouse.pop_front() } else { None };
        (delay, budget, first)
    };

    // Drain keyboard events
    while count < keyboard_budget {
        match crate::drivers::input::keyboard::read_event() {
            Some(key_evt) => {
                let event_type: u32 = if key_evt.pressed { 1 } else { 2 };
                let char_val = match key_evt.key {
                    crate::drivers::input::keyboard::Key::Char(c) => c as u32,
                    crate::drivers::input::keyboard::Key::Enter => 0x0D,
                    crate::drivers::input::keyboard::Key::Backspace => 0x08,
                    crate::drivers::input::keyboard::Key::Tab => 0x09,
                    crate::drivers::input::keyboard::Key::Escape => 0x1B,
                    crate::drivers::input::keyboard::Key::Space => 0x20,
                    crate::drivers::input::keyboard::Key::Delete => 0x7F,
                    _ => 0,
                };
                let mods = (key_evt.modifiers.shift as u32)
                    | ((key_evt.modifiers.ctrl as u32) << 1)
                    | ((key_evt.modifiers.alt as u32) << 2)
                    | ((key_evt.modifiers.caps_lock as u32) << 3)
                    | ((key_evt.modifiers.altgr as u32) << 4);
                let scancode_out = crate::drivers::input::keyboard::program_code(&key_evt);
                events[count] = [event_type, scancode_out, char_val, mods, 0];
                count += 1;
            }
            None => break,
        }
    }

    // 7 = power and special keys: arg0=kind of acpi_events.h, arg1=value
    while count < max {
        let Some((kind, value)) = crate::arch::x86::acpi_pm::events::take() else { break };
        events[count] = [7, kind, value, 0, 0];
        count += 1;
    }

    let mouse_start = count;
    while count < max {
        let next = if max >= 2 && count == mouse_start {
            first
        } else {
            crate::drivers::input::mouse::read_event()
        };
        match next {
            Some(mouse_evt) => {
                use crate::drivers::input::mouse::MouseEventType;
                // Multi-monitor: stash the producing output_id in arg3
                // for every mouse event. Legacy paths pass 0xFF
                // (OUTPUT_AGNOSTIC); per-output virtio-input devices
                // pass their bound scanout id. The compositor uses
                // this to translate absolute coords (event_type 6)
                // into the virtual desktop via output.virtual_x/y.
                let oid = mouse_evt.output_id as u32;
                let (event_type, arg0, arg1, arg2, arg3) = match mouse_evt.event_type {
                    MouseEventType::Move => {
                        (3u32, mouse_evt.dx as u32, mouse_evt.dy as u32, 0, oid)
                    }
                    MouseEventType::MoveAbsolute => {
                        // event_type 6 = absolute position (pixel coords)
                        (6u32, mouse_evt.dx as u32, mouse_evt.dy as u32, 0, oid)
                    }
                    MouseEventType::ButtonDown => {
                        let btns = (mouse_evt.buttons.left as u32)
                            | ((mouse_evt.buttons.right as u32) << 1)
                            | ((mouse_evt.buttons.middle as u32) << 2);
                        (4, btns, 1, mouse_evt.dx as u32, mouse_evt.dy as u32)
                    }
                    MouseEventType::ButtonUp => {
                        let btns = (mouse_evt.buttons.left as u32)
                            | ((mouse_evt.buttons.right as u32) << 1)
                            | ((mouse_evt.buttons.middle as u32) << 2);
                        (4, btns, 0, mouse_evt.dx as u32, mouse_evt.dy as u32)
                    }
                    MouseEventType::Scroll => (5, mouse_evt.dz as u32, 0, 0, 0),
                };
                events[count] = [event_type, arg0, arg1, arg2, arg3];
                count += 1;
            }
            None => break,
        }
    }

    // No serial output in IRQ context or while holding the input lock.
    if let Some(wait) = delay {
        crate::serial_println!(
            "[input] mouse wait={}ms poll_gap_ms={:?} pending={} drained={}",
            wait.oldest_ms, wait.poll_gap_ms, wait.pending, count - mouse_start
        );
    }

    if count > 0 {
        LAST_DESKTOP_INPUT.store(super::sys_uptime_ms(), Ordering::Relaxed);
        let mut out = [0u8; 256 * 20];
        let mut n = 0usize;
        for ev in &events[..count] {
            for w in ev.iter() {
                out[n..n + 4].copy_from_slice(&w.to_le_bytes());
                n += 4;
            }
        }
        if !copy_to_user_bytes(buf_ptr, &out[..n], 256 * 20) {
            return 0;
        }
    }

    count as u32
}

#[cfg(target_arch = "aarch64")]
pub fn sys_input_poll(buf_ptr: u64, max_events: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if buf_ptr == 0 || max_events == 0 {
        return 0;
    }

    let max = max_events.min(256) as usize;
    // Fill events into a kernel-side buffer, then flush once via the
    // mapping-validated copy helper.
    let mut events = [[0u32; 5]; 256];
    let mut count = 0usize;

    while count < max {
        match crate::drivers::input::keyboard::read_event() {
            Some(key_evt) => {
                let event_type: u32 = if key_evt.pressed { 1 } else { 2 };
                let char_val = match key_evt.key {
                    crate::drivers::input::keyboard::Key::Char(c) => c as u32,
                    crate::drivers::input::keyboard::Key::Enter => 0x0D,
                    crate::drivers::input::keyboard::Key::Backspace => 0x08,
                    crate::drivers::input::keyboard::Key::Tab => 0x09,
                    crate::drivers::input::keyboard::Key::Escape => 0x1B,
                    crate::drivers::input::keyboard::Key::Space => 0x20,
                    crate::drivers::input::keyboard::Key::Delete => 0x7F,
                    _ => 0,
                };
                let mods = (key_evt.modifiers.shift as u32)
                    | ((key_evt.modifiers.ctrl as u32) << 1)
                    | ((key_evt.modifiers.alt as u32) << 2)
                    | ((key_evt.modifiers.caps_lock as u32) << 3)
                    | ((key_evt.modifiers.altgr as u32) << 4);
                let scancode_out = crate::drivers::input::keyboard::program_code(&key_evt);
                events[count] = [event_type, scancode_out, char_val, mods, 0];
                count += 1;
            }
            None => break,
        }
    }

    while count < max {
        match crate::drivers::arm::input::pop_mouse_event() {
            Some(mouse_evt) => {
                use crate::drivers::arm::input::MouseEventType;
                events[count] = match mouse_evt.event_type {
                    MouseEventType::Move => [3, mouse_evt.dx as u32, mouse_evt.dy as u32, 0, 0],
                    MouseEventType::MoveAbsolute => {
                        [6, mouse_evt.dx as u32, mouse_evt.dy as u32, 0, 0]
                    }
                    MouseEventType::ButtonDown => [
                        4,
                        mouse_evt.buttons as u32,
                        1,
                        mouse_evt.dx as u32,
                        mouse_evt.dy as u32,
                    ],
                    MouseEventType::ButtonUp => [
                        4,
                        mouse_evt.buttons as u32,
                        0,
                        mouse_evt.dx as u32,
                        mouse_evt.dy as u32,
                    ],
                    MouseEventType::Scroll => [5, mouse_evt.dz as u32, 0, 0, 0],
                };
                count += 1;
            }
            None => break,
        }
    }

    if count > 0 {
        LAST_DESKTOP_INPUT.store(super::sys_uptime_ms(), Ordering::Relaxed);
        let mut out = [0u8; 256 * 20];
        let mut n = 0usize;
        for ev in &events[..count] {
            for w in ev.iter() {
                out[n..n + 4].copy_from_slice(&w.to_le_bytes());
                n += 4;
            }
        }
        if !copy_to_user_bytes(buf_ptr, &out[..n], 256 * 20) {
            return 0;
        }
    }

    count as u32
}

// =========================================================================
// Boot readiness / Screen capture
// =========================================================================

/// SYS_BOOT_READY: Signal from the compositor that the desktop is fully up.
pub fn sys_boot_ready() -> u32 {
    crate::serial_verbose_println!("[OK] Boot ready signal received from compositor");
    0
}

/// SYS_CAPTURE_SCREEN returns tightly packed 32-bit pixels on both
/// architectures. Probing with a short buffer still returns the mode.
/// The third info field describes the hardware pitch, not the output.
/// Pictures are for the programs of the system that show them to the user or
/// to somebody who signed in. All others ask first, with SYS_SCREEN_RECORD,
/// and only get the mode here.
pub fn sys_capture_screen(buf_ptr: u64, buf_size: u32, info_ptr: u64) -> u32 {
    use crate::fs::vfs::{RDPD, SCREENSHOT, VNCD};
    if ![SCREENSHOT, VNCD, RDPD].contains(&crate::task::scheduler::current_system_image()) {
        return match capture_screen(0, 0, info_ptr) {
            Err(1) => 1,
            _ => 3,
        };
    }
    capture_screen(buf_ptr, buf_size, info_ptr).err().unwrap_or(0)
}

/// The number of bytes written to the buffer, or the status for the caller
pub(super) fn capture_screen(buf_ptr: u64, buf_size: u32, info_ptr: u64) -> Result<u64, u32> {
    #[cfg(target_arch = "x86_64")]
    let mode = crate::drivers::gpu::with_gpu(|g| g.get_mode());

    #[cfg(target_arch = "aarch64")]
    let mode = crate::drivers::framebuffer::info().filter(|fb| fb.bpp == 32)
        .map(|fb| (fb.width, fb.height, fb.pitch, 0u32));

    let Some((width, height, pitch, _)) = mode else { return Err(1) };
    if info_ptr != 0 {
        let mut out = [0u8; 12];
        out[0..4].copy_from_slice(&width.to_le_bytes());
        out[4..8].copy_from_slice(&height.to_le_bytes());
        out[8..12].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(info_ptr, &out, 12) { return Err(1); }
    }
    let row = width as u64 * 4;
    if row == 0 || row > pitch as u64 || height == 0 { return Err(1); }
    let needed = row * height as u64;
    if needed > buf_size as u64 || !super::helpers::is_user_range_writable(buf_ptr, needed) {
        return Err(2);
    }
    let copy = |base: *const u8| {
        let dst = buf_ptr as *mut u8;
        // The driver provides a linear source for this mode, the caller
        // supplies a validated, writable destination with no row padding.
        unsafe {
            if pitch as u64 == row {
                core::ptr::copy_nonoverlapping(base, dst, needed as usize);
            } else {
                for y in 0..height as usize {
                    core::ptr::copy_nonoverlapping(base.add(y * pitch as usize),
                        dst.add(y * row as usize), row as usize);
                }
            }
        }
        0
    };

    #[cfg(target_arch = "x86_64")]
    let status = {
        use crate::memory::{address::{PhysAddr, VirtAddr}, virtual_mem};
        crate::drivers::gpu::with_gpu(|g| {
            // Pin the active mode across the copy. A modeset could have
            // replaced its backing since the user buffer was checked.
            if Some(g.get_mode()) != mode { return 1; }
            if let Some(base) = g.capture_mapping() {
                return copy(base);
            }
            // Legacy VRAM can be outside the kernel RAM map. Keep the
            // temporary mapping supervisor-only and remove it on every exit.
            let pages = g.framebuffer_pages();
            let count = (height as usize * pitch as usize).div_ceil(4096);
            if pages.len() < count { return 1; }
            let address = |i: usize| VirtAddr::new(0x3000_0000 + (i * 4096) as u64);
            let mut mapped = 0;
            for &page in &pages[..count] {
                let v = address(mapped);
                if virtual_mem::virt_to_phys(v).is_some()
                    || !virtual_mem::map_page(v, PhysAddr::new(page), 1) {
                    break;
                }
                mapped += 1;
            }
            if mapped == count && g.has_dma_back_buffer() {
                // The card writes past the processor's cache, which may still
                // hold the picture of the last recording.
                // SAFETY: these pages have just been mapped.
                unsafe { crate::arch::x86::cache::flush(address(0).as_u64() as *const u8, count * 4096) };
            }
            let result = if mapped == count {
                copy(address(0).as_u64() as *const u8)
            } else { 1 };
            for i in 0..mapped { virtual_mem::unmap_page(address(i)); }
            result
        }).unwrap_or(1)
    };
    #[cfg(target_arch = "aarch64")]
    let status = {
        match crate::drivers::framebuffer::info() {
            Some(fb) if fb.addr != 0 && fb.bpp == 32 &&
                (fb.width, fb.height, fb.pitch) == (width, height, pitch) => copy(fb.addr as *const u8),
            _ => 1,
        }
    };
    if status == 0 { Ok(needed) } else { Err(status) }
}

// =========================================================================
// VRAM direct surface syscalls
// =========================================================================

/// SYS_GPU_VRAM_SIZE (256): Return total GPU VRAM size in bytes.
/// Compositor-only. Returns 0 if no GPU driver.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_vram_size() -> u32 {
    if !is_compositor() {
        return 0;
    }
    crate::drivers::gpu::with_gpu(|g| g.vram_size()).unwrap_or(0)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_vram_size() -> u32 {
    crate::drivers::framebuffer::info()
        .map(|fb| fb.pitch.saturating_mul(fb.height))
        .unwrap_or(0)
}

/// SYS_VRAM_MAP (257): Map VRAM pages into a target app's address space.
/// Compositor-only. Used for VRAM-direct surfaces (zero-copy GPU rendering).
///
/// arg1 = target_tid
/// arg2 = vram_byte_offset (must be page-aligned)
/// arg3 = num_bytes (rounded up to pages)
///
/// Maps VRAM at user VA 0x18000000 in the target process with Write-Through + PTE_VRAM.
/// Returns 0x18000000 on success, 0 on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_vram_map(target_tid: u32, vram_offset: u32, num_bytes: u32) -> u32 {
    if !is_compositor() {
        return 0;
    }
    if num_bytes == 0 || (vram_offset & 0xFFF) != 0 {
        return 0;
    }

    let (_, height, pitch, fb_phys) = match crate::drivers::gpu::with_gpu(|g| g.get_mode()) {
        Some(mode) => mode,
        None => return 0,
    };
    let pages_vec: alloc::vec::Vec<u64> =
        match crate::drivers::gpu::with_gpu(|g| g.framebuffer_pages()) {
            Some(v) => v,
            None => return 0,
        };
    let fb_total_bytes = (height as usize).saturating_mul(pitch as usize);
    let map_offset = vram_offset as usize;
    let map_bytes = ((num_bytes as usize) + 4095) & !4095usize;
    if map_offset >= fb_total_bytes || map_offset.saturating_add(map_bytes) > fb_total_bytes {
        return 0;
    }

    let user_va_base: u64 = 0x1800_0000;
    let start_page = map_offset / 4096;
    let pages = map_bytes / 4096;
    let Some(frames) = pages_vec.get(start_page..start_page.saturating_add(pages)) else {
        return 0;
    };
    if !super::screen_grants::map(target_tid, user_va_base, frames) {
        return 0;
    }

    crate::serial_verbose_println!(
        "VRAM_MAP: mapped {} pages at VA {:#x} for T{} (fb_phys={:#x}, offset={:#x})",
        pages,
        user_va_base,
        target_tid,
        fb_phys,
        vram_offset
    );

    user_va_base as u32
}

#[cfg(target_arch = "aarch64")]
pub fn sys_vram_map(target_tid: u32, vram_offset: u32, num_bytes: u32) -> u32 {
    if !is_compositor() {
        return 0;
    }
    if num_bytes == 0 || (vram_offset & 0xFFF) != 0 {
        return 0;
    }

    let (fb_phys, _fb_virt, _width, height, pitch) =
        match crate::drivers::arm::gpu::framebuffer_mapping_info() {
            Some(info) => info,
            None => return 0,
        };
    let fb_total_bytes = (height as usize).saturating_mul(pitch as usize);
    let map_offset = vram_offset as usize;
    let map_bytes = ((num_bytes as usize) + 4095) & !4095usize;
    if map_offset >= fb_total_bytes || map_offset.saturating_add(map_bytes) > fb_total_bytes {
        return 0;
    }

    let pd_phys = match crate::task::scheduler::thread_page_directory(target_tid) {
        Some(pd) => pd,
        None => return 0,
    };

    let user_va_base: u64 = 0x1800_0000;
    let pages = map_bytes / 4096;
    for i in 0..pages {
        let phys =
            crate::memory::address::PhysAddr::new(fb_phys + map_offset as u64 + (i * 4096) as u64);
        let virt = crate::memory::address::VirtAddr::new(user_va_base + (i * 4096) as u64);
        if !crate::memory::virtual_mem::map_page_in_pd(pd_phys, virt, phys, 0x0F) {
            return 0;
        }
    }

    user_va_base as u32
}

/// SYS_GPU_REGISTER_BACKBUFFER (258): Register a userspace back buffer for GPU DMA.
///
/// The compositor calls this with a pointer to its `back_buffer` and size.
/// The kernel walks the page tables to collect physical pages, then registers
/// them as a GMR with the GPU driver. After this, `transfer_rect` uses GPU
/// DMA from the back buffer instead of requiring a CPU memcpy to VRAM.
///
/// (0, 0) releases the previous registration before its pages can be freed.
/// (0, size) returns 1 for matching off-screen RAM, 2 for a matching live
/// firmware aperture requiring no update commands, 0 otherwise.
/// (ptr, size) registers an actual DMA buffer. Register and release return
/// 0 on success and u32::MAX on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_register_backbuffer(buf_ptr: u64, buf_size: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if buf_ptr == 0 && buf_size == 0 {
        return match crate::drivers::gpu::with_gpu(|g| g.unregister_back_buffer()) {
            Some(true) => 0,
            _ => u32::MAX,
        };
    }
    let Some((packed_size, direct, live)) = crate::drivers::gpu::with_gpu(|g| {
        let (w, h, pitch, _) = g.get_mode();
        let size = w.checked_mul(4).and_then(|row| row.checked_mul(h));
        let direct = g.supports_direct_scanout() && w.checked_mul(4) == Some(pitch);
        let live = g.live_scanout() && pitch.checked_mul(h) == Some(buf_size);
        (size, direct, live)
    }) else {
        return u32::MAX;
    };
    if buf_ptr == 0 {
        if live {
            return 2;
        }
        return (direct && packed_size == Some(buf_size)) as u32;
    }
    if buf_size == 0 || packed_size != Some(buf_size) || !is_valid_user_ptr(buf_ptr, buf_size as u64) {
        return u32::MAX;
    }

    // Account for sub-page offset: data starts at buf_ptr & 0xFFF within the
    // first page, so we need extra page(s) to cover the tail of the buffer.
    let sub_page_offset = (buf_ptr as usize) & 0xFFF;
    let pages = (buf_size as usize + sub_page_offset + 4095) / 4096;
    let page_base = buf_ptr & !0xFFF; // align down to page boundary
    let mut phys_pages: alloc::vec::Vec<u64> = alloc::vec::Vec::with_capacity(pages);

    // Walk page tables to collect physical addresses for each page
    for i in 0..pages {
        let va = page_base + (i as u64) * 4096;
        // A raw PTE can be a large-page entry. Translate every address
        // so the 4 KiB subpage offset inside a huge mapping is preserved.
        let Some(phys) = crate::memory::virtual_mem::virt_to_phys(
            crate::memory::address::VirtAddr::new(va),
        ) else {
            crate::serial_verbose_println!(
                "GPU_REGISTER_BACKBUFFER: page {} not present (va={:#x})", i, va
            );
            return u32::MAX;
        };
        phys_pages.push(phys);
    }

    // Register with GPU driver (pass sub-page offset so GMR blit aligns correctly)
    let ok = crate::drivers::gpu::with_gpu(|g| {
        let (w, h, _, _) = g.get_mode();
        w.checked_mul(h).and_then(|pixels| pixels.checked_mul(4)) == Some(buf_size)
            && g.register_back_buffer(&phys_pages, sub_page_offset as u32)
    });

    match ok {
        Some(true) => {
            crate::serial_verbose_println!(
                "GPU_REGISTER_BACKBUFFER: registered {} pages (buf={:#x}, size={})",
                pages,
                buf_ptr,
                buf_size
            );
            0
        }
        _ => {
            crate::serial_verbose_println!(
                "GPU_REGISTER_BACKBUFFER: GPU driver rejected registration"
            );
            u32::MAX
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_register_backbuffer(_buf_ptr: u64, _buf_size: u32) -> u32 {
    u32::MAX
}

// =========================================================================
// Fullscreen direct framebuffer access
// =========================================================================

/// SYS_GRANT_FRAMEBUFFER (259): Map the GPU framebuffer into a target app's address space.
/// Compositor-only. Used for fullscreen direct framebuffer access.
///
/// arg1 = target_tid
/// arg2 = out_info_ptr (in compositor's address space): writes [fb_va: u32, width: u32, height: u32, pitch: u32]
///
/// Maps the framebuffer at VA 0x19000000 in the target process (different from VRAM surfaces at 0x18000000).
/// Returns 0 on success, u32::MAX on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_grant_framebuffer(target_tid: u32, out_info_ptr: u64) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    // Get framebuffer info from GPU driver
    let (width, height, pitch, fb_phys) = match crate::drivers::gpu::with_gpu(|g| g.get_mode()) {
        Some(m) => m,
        None => return u32::MAX,
    };
    // Per-page list — driver may have allocated the framebuffer as
    // scatter-gather rather than one contiguous block.
    let pages_vec: alloc::vec::Vec<u64> =
        match crate::drivers::gpu::with_gpu(|g| g.framebuffer_pages()) {
            Some(v) => v,
            None => return u32::MAX,
        };

    let fb_user_base: u64 = 0x1900_0000;
    let fb_total_bytes = height as usize * pitch as usize;
    let pages = (fb_total_bytes + 4095) / 4096;
    let Some(frames) = pages_vec.get(..pages) else {
        return u32::MAX;
    };
    if !super::screen_grants::map(target_tid, fb_user_base, frames) {
        return u32::MAX;
    }

    // Write info struct to compositor's user memory
    if out_info_ptr != 0 {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&(fb_user_base as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..16].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(out_info_ptr, &out, 16) {
            return u32::MAX;
        }
    }

    crate::serial_verbose_println!(
        "GRANT_FRAMEBUFFER: mapped {} pages at VA {:#x} for T{} (fb_phys={:#x})",
        pages,
        fb_user_base,
        target_tid,
        fb_phys
    );
    0
}

#[cfg(target_arch = "aarch64")]
pub fn sys_grant_framebuffer(target_tid: u32, out_info_ptr: u64) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    let (fb_phys, _fb_virt, width, height, pitch) =
        match crate::drivers::arm::gpu::framebuffer_mapping_info() {
            Some(info) => info,
            None => return u32::MAX,
        };

    let pd_phys = match crate::task::scheduler::thread_page_directory(target_tid) {
        Some(pd) => pd,
        None => return u32::MAX,
    };

    let fb_user_base: u64 = 0x1900_0000;
    let fb_total_bytes = (height as usize).saturating_mul(pitch as usize);
    let pages = (fb_total_bytes + 4095) / 4096;

    for i in 0..pages {
        let phys = crate::memory::address::PhysAddr::new(fb_phys + (i * 4096) as u64);
        let virt = crate::memory::address::VirtAddr::new(fb_user_base + (i * 4096) as u64);
        if !crate::memory::virtual_mem::map_page_in_pd(pd_phys, virt, phys, 0x0F) {
            return u32::MAX;
        }
    }

    if out_info_ptr != 0 {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&(fb_user_base as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..16].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(out_info_ptr, &out, 16) {
            return u32::MAX;
        }
    }

    0
}

/// SYS_REVOKE_FRAMEBUFFER (261): Unmap the framebuffer from a target app's address space.
/// Compositor-only. Removes the mapping created by sys_grant_framebuffer.
///
/// arg1 = target_tid
/// Returns 0 on success, u32::MAX on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_revoke_framebuffer(target_tid: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    if super::screen_grants::revoke(target_tid, 0x1900_0000) { 0 } else { u32::MAX }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_revoke_framebuffer(target_tid: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }

    let (_fb_phys, _fb_virt, _width, height, pitch) =
        match crate::drivers::arm::gpu::framebuffer_mapping_info() {
            Some(info) => info,
            None => return u32::MAX,
        };

    let pd_phys = match crate::task::scheduler::thread_page_directory(target_tid) {
        Some(pd) => pd,
        None => return u32::MAX,
    };

    let fb_user_base: u64 = 0x1900_0000;
    let fb_total_bytes = (height as usize).saturating_mul(pitch as usize);
    let pages = (fb_total_bytes + 4095) / 4096;

    for i in 0..pages {
        let virt = crate::memory::address::VirtAddr::new(fb_user_base + (i * 4096) as u64);
        crate::memory::virtual_mem::unmap_page_in_pd(pd_phys, virt);
    }

    0
}

// =========================================================================
// GPU 3D Acceleration (SVGA3D)
// =========================================================================

/// SYS_GPU_VENUS (523): no caller-controlled device IDs or command data.
pub fn sys_gpu_venus(operation: u64, index: u64) -> u32 {
    if operation == 1 {
        return crate::drivers::gpu::probe_renderer(|g| g.venus_version()).unwrap_or(0);
    }
    crate::drivers::gpu::with_renderer(|g| match operation {
        0 => g.open_venus() as u32,
        2 if index < 16 => g.test_venus_queue(index as usize) as u32,
        _ => 0,
    }).unwrap_or(0)
}

/// SYS_GPU_3D_QUERY (513): Query 3D GPU capabilities.
/// query_type: 0 = has_3d, 1 = hw_version, 2 = isolated per-process contexts,
/// 3 = VIRGL (308 bytes), 4 = VIRGL2 (up to 2048 bytes, returns actual size),
/// 5 = maximum VirGL submit payload in u32 words (zero if unavailable),
/// 6 = Venus protocol capset, 7 = physical device records (both accept
/// a 256 byte buffer and return bytes written or zero).
/// 8 | (index << 16) = PCI adapter inventory, 9 = select a renderer for
/// this process before creating any contexts (dst = BDF or AUTO, len = 0),
/// 12 = the user's card for all programs (dst = packed card or 0, len = 0).
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_query(query_type: u32, dst: u64, len: u64) -> u32 {
    use crate::drivers::gpu::adapters;
    use libgpu_abi::adapter::{AdapterInfo, Stats, QUERY, SELECT, STATS};
    #[cfg(not(test))]
    if query_type == libgpu_abi::adapter::INTEL_FALLBACK {
        let Some(reason) = crate::drivers::gpu::intel_fb::fallback_reason() else { return 0 };
        let n = reason.len();
        if len < n as u64 || !super::helpers::is_user_range_writable(dst, n as u64) {
            return 0;
        }
        return if copy_to_user_bytes(dst, reason.as_bytes(), n) { n as u32 } else { 0 };
    }
    if query_type == SELECT {
        return (len == 0 && adapters::select(dst)) as u32;
    }
    if query_type == libgpu_abi::adapter::PREFER {
        let allowed = len == 0 && is_compositor();
        if allowed {
            adapters::prefer(dst);
        }
        return allowed as u32;
    }
    if query_type & 0xffff == STATS {
        let size = core::mem::size_of::<Stats>();
        if len != size as u64 || !super::helpers::is_user_range_writable(dst, len) { return 0; }
        let Some(info) = adapters::stats((query_type >> 16) as u16) else { return 0; };
        // Stats has no padding or pointer fields.
        let bytes = unsafe { core::slice::from_raw_parts((&info as *const Stats).cast(), size) };
        return if copy_to_user_bytes(dst, bytes, size) { size as u32 } else { 0 };
    }
    if query_type & 0xffff == QUERY {
        let size = core::mem::size_of::<AdapterInfo>();
        if len != size as u64 || !super::helpers::is_user_range_writable(dst, len) { return 0; }
        let Some(info) = adapters::info((query_type >> 16) as u16) else { return 0; };
        // AdapterInfo is repr(C), without padding or pointer fields.
        let bytes = unsafe { core::slice::from_raw_parts((&info as *const AdapterInfo).cast(), size) };
        return if copy_to_user_bytes(dst, bytes, size) { size as u32 } else { 0 };
    }
    if matches!(query_type, 6 | 7) {
        let mut caps = [0u8; 256];
        if len != caps.len() as u64 || !is_user_range_accessible(dst, len) {
            return 0;
        }
        let n = crate::drivers::gpu::probe_renderer(|g| {
            let src = if query_type == 6 { g.venus_caps() } else { g.venus_device_data() };
            if src.len() > caps.len() {
                return 0;
            }
            caps[..src.len()].copy_from_slice(src);
            src.len()
        }).unwrap_or(0);
        return if n > 0 && copy_to_user_bytes(dst, &caps[..n], n) { n as u32 } else { 0 };
    }
    if query_type == 4 {
        let mut caps = [0u8; 2048];
        if len != caps.len() as u64 || !is_user_range_accessible(dst, len) {
            return 0;
        }
        let bytes = crate::drivers::gpu::probe_renderer(|g| g.virgl_caps_v2(&mut caps)).unwrap_or(0);
        return if bytes > 0 && bytes <= caps.len() && copy_to_user_bytes(dst, &caps[..bytes], bytes) {
            bytes as u32
        } else { 0 };
    }
    // Query 3 copies capset 1 into an exactly sized caller buffer. No user
    // memory access while holding the GPU lock.
    if query_type == 3 {
        let mut caps = [0u8; 308];
        if len != caps.len() as u64 || !is_user_range_accessible(dst, len) {
            return 0;
        }
        if crate::drivers::gpu::probe_renderer(|g| g.virgl_caps_v1(&mut caps)) == Some(true)
            && copy_to_user_bytes(dst, &caps, caps.len())
        {
            return caps.len() as u32;
        }
        return 0;
    }
    crate::drivers::gpu::probe_renderer(|g| match query_type {
        0 => g.has_3d() as u32,
        1 => g.hw_version_3d(),
        2 => g.isolated_3d() as u32,
        5 => g.virgl_submit_words(),
        _ => 0,
    })
    .unwrap_or(0)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_query(_query_type: u32, _dst: u64, _len: u64) -> u32 {
    0
}

/// SYS_GPU_3D_SUBMIT (512): Submit raw 3D command words to the GPU.
/// buf_ptr: pointer to u32 word array in user memory
/// word_count: number of u32 words
///
/// Validate and copy the complete stream before taking the device lock.
/// Backend-specific command checks belong to the selected driver.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_submit(buf_ptr: u64, word_count: u32) -> u32 {
    submit_stream(buf_ptr, word_count, false)
}

/// 520: query caps, submit an isolated graphics compute pass, or dispatch
/// a named operation on resident weights. Never copy user data under GPU.lock.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_compute(op: u32, handle: u64, x: u64, out: u64, shape: u64) -> u32 {
    use libgpu_abi::*;
    use crate::drivers::gpu::{probe_renderer, with_renderer};
    if op == GPU_COMPUTE_INFO {
        if handle == 0 || x < COMPUTE_INFO_SIZE as u64 || out != COMPUTE_INFO_VERSION as u64 || shape != 0 {
            return u32::MAX;
        }
        let Some(info) = probe_renderer(|g| g.compute_info()) else { return u32::MAX; };
        return if copy_to_user_bytes(handle, &info.encode(), COMPUTE_INFO_SIZE) {
            COMPUTE_INFO_SIZE as u32
        } else { u32::MAX };
    }
    let caps = probe_renderer(|g| g.compute_caps()).unwrap_or(0);
    if op == GPU_COMPUTE_QUERY { return caps; }
    if op & caps == 0 { return u32::MAX; }
    if op == GPU_COMPUTE_GLASS {
        if !is_compositor() { return u32::MAX; }
        let Some(header) = copy_user_bytes(handle, glass::WORDS * 4, glass::WORDS * 4)
        else { return u32::MAX; };
        let mut words = [0; glass::WORDS];
        for (dst, src) in words.iter_mut().zip(header.chunks_exact(4)) {
            *dst = u32::from_le_bytes(src.try_into().unwrap());
        }
        let Some(job) = glass::Job::parse(&words, shape as usize) else { return u32::MAX };
        let pixels = shape as usize;
        let bytes = pixels * 4;
        if !is_user_range_accessible(x, bytes as u64)
            || !super::helpers::is_user_range_writable(out, bytes as u64) {
            return u32::MAX;
        }
        // Aligned private snapshots. No client pointers or executable code
        // enter a driver, and no user mapping is touched with GPU.lock held.
        let mut planes = alloc::vec::Vec::<u32>::new();
        if planes.try_reserve_exact(2 * pixels).is_err() { return u32::MAX; }
        unsafe {
            let dst = planes.as_mut_ptr();
            core::ptr::copy_nonoverlapping(x as *const u8, dst.cast::<u8>(), bytes);
            core::ptr::copy_nonoverlapping(out as *const u8, dst.add(pixels).cast::<u8>(), bytes);
            planes.set_len(2 * pixels);
        }
        let (scene, frost) = planes.split_at_mut(pixels);
        if with_renderer(|g| g.render_glass(&job, scene, frost)) != Some(true) {
            return u32::MAX;
        }
        let result = unsafe { core::slice::from_raw_parts(frost.as_ptr().cast::<u8>(), bytes) };
        return if copy_to_user_bytes(out, result, glass::MAX_PIXELS * 4) { 0 } else { u32::MAX };
    }
    if op == GPU_COMPUTE_GRID {
        if x > grid::MAX_WORDS as u64 { return u32::MAX; }
        let Some(bytes) = copy_user_bytes(handle, x as usize * 4, grid::MAX_WORDS * 4)
        else { return u32::MAX; };
        let mut code = [0u32; grid::MAX_WORDS];
        for (word, src) in code.iter_mut().zip(bytes.chunks_exact(4)) {
            *word = u32::from_le_bytes(src.try_into().unwrap());
        }
        let Some(job) = Grid::parse(&code[..x as usize], (shape >> 32) as u32, shape as u32 as usize)
        else { return u32::MAX; };
        let mut data = alloc::vec::Vec::new();
        if !super::helpers::is_user_range_writable(out, job.bytes() as u64)
            || data.try_reserve_exact(job.bytes()).is_err() { return u32::MAX; }
        // Snapshot only the active prefix. No userspace pointer reaches the driver.
        unsafe {
            core::ptr::copy_nonoverlapping(out as *const u8, data.as_mut_ptr(), job.bytes());
            data.set_len(job.bytes());
        }
        return if with_renderer(|g| g.compute_grid(job, &mut data)) == Some(true)
            && copy_to_user_bytes(out, &data, grid::MAX_BYTES) { 0 } else { u32::MAX };
    }
    if op == GPU_COMPUTE_FRAGMENT {
        if x > u32::MAX as u64 { return u32::MAX; }
        return submit_stream(handle, x as u32, true);
    }
    let Some(job) = u32::try_from(handle).ok().and_then(|id| Gemv::from_shape(op, id, shape))
    else { return u32::MAX; };
    let len = job.rows * 4;
    if !is_user_range_accessible(out, len as u64) { return u32::MAX; }
    let Some(input) = copy_user_bytes(x, job.cols * 4, 131072 * 4) else { return u32::MAX; };
    let mut result = alloc::vec::Vec::new();
    if result.try_reserve_exact(len).is_err() { return u32::MAX; }
    result.resize(len, 0u8);
    if with_renderer(|g| g.compute_gemv(job, &input, &mut result)) == Some(true)
        && copy_to_user_bytes(out, &result, len) { 0 } else { u32::MAX }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_compute(op: u32, _: u64, _: u64, _: u64, _: u64) -> u32 {
    if op == 0 { 0 } else { u32::MAX }
}

#[cfg(target_arch = "x86_64")]
fn submit_stream(buf_ptr: u64, word_count: u32, compute: bool) -> u32 {
    // A clipped stream can end halfway through a draw. Require complete
    // submissions and leave splitting to the producer at packet boundaries.
    if buf_ptr == 0 || !(1..=65_536).contains(&word_count) {
        return u32::MAX;
    }
    // Only VirGL may exceed the original 64 KiB ABI limit. Keep the
    // compute path and other backends bounded before allocating a snapshot.
    if word_count > 16_384 {
        if compute || word_count > crate::drivers::gpu::with_renderer(|g| g.virgl_submit_words()).unwrap_or(0) {
            return u32::MAX;
        }
    }
    let count = word_count as usize;
    let bytes = count * core::mem::size_of::<u32>();
    if !is_user_range_accessible(buf_ptr, bytes as u64) {
        return u32::MAX;
    }

    // Most draws and state updates (including a 1 KiB uniform block)
    // fit here. Use one aligned, fallibly allocated buffer for uploads.
    let mut local = [core::mem::MaybeUninit::<u32>::uninit(); 320];
    let mut upload = alloc::vec::Vec::<u32>::new();
    let dst = if count <= local.len() {
        &mut local[..count]
    } else {
        if upload.try_reserve_exact(count).is_err() {
            return u32::MAX;
        }
        &mut upload.spare_capacity_mut()[..count]
    };
    // SAFETY: the source range was checked above and may be unaligned.
    // The destination is aligned and all bit patterns are valid u32s on
    // little-endian x86. The device consumes this snapshot synchronously.
    let words = unsafe {
        core::ptr::copy_nonoverlapping(buf_ptr as *const u8, dst.as_mut_ptr().cast::<u8>(), bytes);
        core::slice::from_raw_parts(dst.as_ptr().cast::<u32>(), count)
    };
    match crate::drivers::gpu::with_renderer(|g| {
        if compute { g.compute_fragment(words) } else { g.submit_3d_commands(words) }
    }) {
        Some(true) => 0,
        _ => u32::MAX,
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_submit(_buf_ptr: u64, _word_count: u32) -> u32 {
    u32::MAX
}

/// SYS_GPU_3D_SYNC (514): Wait for all pending 3D commands to complete.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_sync() -> u32 {
    crate::drivers::gpu::with_renderer(|g| {
        g.sync();
        0u32
    })
    .unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_sync() -> u32 {
    u32::MAX
}

/// SYS_GPU_3D_SURFACE_DMA (515): Upload data to a GPU surface via DMA.
/// arg1: surface ID
/// arg2: user pointer to data buffer
/// arg3: data length in bytes
/// arg4: surface width (pixels)
/// arg5: surface height (pixels)
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_surface_dma(
    sid: u32,
    buf_ptr: u64,
    buf_len: u32,
    width: u32,
    height: u32,
) -> u32 {
    if buf_ptr == 0 || buf_len == 0 || width == 0 || height == 0 {
        return u32::MAX;
    }
    // SVGA also uploads byte-wide vertex buffers, so the driver checks
    // the row layout. Never send a truncated payload to the device.
    let len = buf_len as usize;
    let limit = crate::drivers::gpu::surface::MAX_SURFACE_BYTES;
    let data = match copy_user_bytes(buf_ptr, len, limit) {
        Some(v) => v,
        None => return u32::MAX,
    };
    crate::drivers::gpu::with_renderer(|g| {
        if g.dma_surface_upload(sid, &data, width, height) {
            0u32
        } else {
            u32::MAX
        }
    })
    .unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_surface_dma(
    _sid: u32,
    _buf_ptr: u64,
    _buf_len: u32,
    _width: u32,
    _height: u32,
) -> u32 {
    u32::MAX
}

/// SYS_GPU_3D_SURFACE_WRITE (524): write a rectangle of one texture level.
/// arg1/arg2: `SurfaceWrite` and its size, arg3/arg4: rows and their bytes.
/// Unlike the DMA call there is no limit per texture.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_surface_write(ptr: u64, size: u64, data: u64, len: u64) -> u32 {
    surface_write(ptr, size, data, len).map_or(u32::MAX, |()| 0)
}

#[cfg(target_arch = "x86_64")]
fn surface_write(ptr: u64, size: u64, data: u64, len: u64) -> Option<()> {
    use crate::drivers::gpu::with_renderer;
    if size != 32 || data == 0 {
        return None;
    }
    let bytes = copy_user_bytes(ptr, 32, 32)?;
    let write = libgpu_abi::SurfaceWrite::from_words(core::array::from_fn(|i| {
        u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
    }));
    let (shape, limit) = with_renderer(|g| {
        Some((g.surface_shape(write.resource)?, g.surface_piece_bytes()))
    }).flatten()?;
    if write.bytes(&shape)? as u64 > len {
        return None;
    }
    let (row, rows) = write.rows(shape.block);
    let stride = write.stride as usize;
    let count = limit / row;
    if count == 0 {
        return None;
    }
    let mut packed = alloc::vec::Vec::new();
    packed.try_reserve_exact(count.min(rows) * row).ok()?;
    for first in (0..rows).step_by(count) {
        let part = count.min(rows - first);
        let start = data.checked_add((first * stride) as u64)?;
        if !is_user_range_accessible(start, ((part - 1) * stride + row) as u64) {
            return None;
        }
        packed.clear();
        for i in 0..part {
            // SAFETY: the range from the first to the last row is mapped.
            packed.extend_from_slice(unsafe {
                core::slice::from_raw_parts((start as usize + i * stride) as *const u8, row)
            });
        }
        let piece = write.piece(shape.block, first, part);
        with_renderer(|g| g.write_surface(&piece, &packed)).filter(|&ok| ok)?;
    }
    Some(())
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_surface_write(_ptr: u64, _size: u64, _data: u64, _len: u64) -> u32 { u32::MAX }

#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_surface_dma_read(
    sid: u32,
    buf_ptr: u64,
    buf_len: u32,
    width: u32,
    height: u32,
) -> u32 {
    if buf_ptr == 0 || buf_len == 0 || width == 0 || height == 0 {
        return u32::MAX;
    }
    let Some(texel) = crate::drivers::gpu::with_renderer(|g| g.dma_texel_bytes(sid)).flatten()
    else { return u32::MAX; };
    let Some(len) = crate::drivers::gpu::surface::image_bytes(width, height, texel, buf_len as usize)
    else {
        return u32::MAX;
    };
    // Lend a private buffer across the device operation. Never hold the
    // pool lock while allocating, copying user pages or waiting for the GPU.
    let owner = crate::memory::virtual_mem::current_cr3() & !0xfff;
    let mut tmp = crate::drivers::gpu::READBACKS.lock().take(owner).unwrap_or_default();
    if tmp.try_reserve_exact(len.saturating_sub(tmp.len())).is_err() {
        return u32::MAX;
    }
    if tmp.len() < len {
        tmp.resize(len, 0u8);
    }
    let Some((true, isolated)) = crate::drivers::gpu::with_renderer(|g| {
        (g.dma_surface_download(sid, &mut tmp[..len], width, height), g.isolated_3d())
    }) else {
        return u32::MAX;
    };
    if !copy_to_user_bytes(buf_ptr, &tmp[..len], len) {
        return u32::MAX;
    }
    if isolated {
        let evicted = crate::drivers::gpu::READBACKS.lock().put(owner, tmp);
        drop(evicted);
    }
    0
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_surface_dma_read(
    _sid: u32,
    _buf_ptr: u64,
    _buf_len: u32,
    _width: u32,
    _height: u32,
) -> u32 {
    u32::MAX
}

/// SYS_GPU_QUERY_TYPE (517): Query the GPU driver type name for userspace .drv loading.
/// Writes driver type name (e.g. "svga3d", "virgl", "none") as null-terminated string to buf.
/// Returns the string length (excluding null terminator).
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_query_type(buf_ptr: u64, buf_len: u32) -> u32 {
    let type_name = crate::drivers::gpu::probe_renderer(|g| {
        let mut s = alloc::string::String::new();
        s.push_str(g.driver_type_name());
        s
    });

    let name = match type_name {
        Some(n) => n,
        None => alloc::string::String::from("none"),
    };

    if buf_ptr != 0 && buf_len > 0 {
        let bytes = name.as_bytes();
        let copy_len = bytes.len().min(buf_len as usize - 1);
        let mut out = alloc::vec::Vec::with_capacity(copy_len + 1);
        out.extend_from_slice(&bytes[..copy_len]);
        out.push(0);
        let _ = copy_to_user_bytes(buf_ptr, &out, copy_len + 1);
    }
    name.len() as u32
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_query_type(buf_ptr: u64, buf_len: u32) -> u32 {
    let name = "none";

    if buf_ptr != 0 && buf_len > 0 {
        let bytes = name.as_bytes();
        let copy_len = bytes.len().min(buf_len as usize - 1);
        let mut out = alloc::vec::Vec::with_capacity(copy_len + 1);
        out.extend_from_slice(&bytes[..copy_len]);
        out.push(0);
        let _ = copy_to_user_bytes(buf_ptr, &out, copy_len + 1);
    }
    name.len() as u32
}

// =========================================================================
// GPU 3D Resource Management (virgl control plane)
// =========================================================================

/// Extended resource allocation with a complete snapshot before locking.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_resource_create_ext(ptr: u64, size: u64) -> u32 {
    if size != 36 { return u32::MAX; }
    let Some(bytes) = copy_user_bytes(ptr, 36, 36) else { return u32::MAX; };
    let desc = core::array::from_fn(|i| u32::from_le_bytes(bytes[i*4..i*4+4].try_into().unwrap()));
    if !libgpu_abi::valid_resource_shape(&desc) { return u32::MAX; }
    let [target, format, bind, w, h, depth, layers, last, samples] = desc;
    crate::drivers::gpu::with_renderer(|g| {
        g.create_3d_resource(target, format, bind, w, h, depth, layers, last, samples, 0)
    }).flatten().unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_resource_create_ext(_ptr: u64, _size: u64) -> u32 { u32::MAX }

/// SYS_GPU_3D_RESOURCE_CREATE (518): Create a virgl 3D resource via the control plane.
/// arg1=target, arg2=format, arg3=bind, arg4=width, arg5=height
/// Uses defaults: depth=1, array_size=1, last_level=0, nr_samples=0, flags=0.
/// Returns the allocated resource ID, or u32::MAX on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_resource_create(
    target: u32,
    format: u32,
    bind: u32,
    width: u32,
    height: u32,
) -> u32 {
    if width == 0 || height == 0 {
        return u32::MAX;
    }
    crate::drivers::gpu::with_renderer(|g| {
        g.create_3d_resource(target, format, bind, width, height, 1, 1, 0, 0, 0)
            .unwrap_or(u32::MAX)
    })
    .unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_resource_create(
    _target: u32,
    _format: u32,
    _bind: u32,
    _width: u32,
    _height: u32,
) -> u32 {
    u32::MAX
}

/// SYS_GPU_3D_RESOURCE_DESTROY (519): Destroy a virgl 3D resource.
/// arg1=resource_id. Returns 0 on success, u32::MAX on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_3d_resource_destroy(resource_id: u32) -> u32 {
    if resource_id == 0 {
        return u32::MAX;
    }
    crate::drivers::gpu::with_renderer(|g| {
        if g.destroy_3d_resource(resource_id) {
            0u32
        } else {
            u32::MAX
        }
    })
    .unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_3d_resource_destroy(_resource_id: u32) -> u32 {
    u32::MAX
}

// ───────────────────────────────────────────────────────────────────────
// Multi-monitor display syscalls (700–704). See
// docs/multimonitor-architecture.md for the design.
// ───────────────────────────────────────────────────────────────────────

/// Wire format for SYS_DISPLAY_LIST entries.
///
/// 64 bytes per output, fixed layout — keeps userspace marshalling
/// trivial and the syscall ABI versionable. Mirrors the kernel
/// `OutputInfo` struct minus the variable-length mode list (which is
/// queried separately in a future SYS_DISPLAY_MODES syscall to keep the
/// per-call buffer bounded).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct DisplayInfoFfi {
    pub id: u32,             //  0
    pub connected: u32,      //  4  (boolean as u32 for alignment)
    pub current_w: u32,      //  8
    pub current_h: u32,      // 12
    pub preferred_w: u32,    // 16
    pub preferred_h: u32,    // 20
    pub refresh_mhz: u32,    // 24
    pub bpp: u32,            // 28
    pub physical_mm: u32,    // 32  (low u16 = width mm, high u16 = height mm)
    pub edid_hash: u64,      // 36
    pub manufacturer: u32,   // 44  (4 ASCII bytes, null-terminated)
    pub flags: u32,          // 48  (bit 0 = primary, bit 1 = mirror)
    pub mirror_of: u32,      // 52  (0xFFFFFFFF = none)
    pub _reserved: [u32; 2], // 56..64
}

/// Wire format for SYS_DISPLAY_SET_LAYOUT entries (36 bytes each).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct LayoutEntryFfi {
    pub id: u32,               //  0
    pub virtual_x: i32,        //  4
    pub virtual_y: i32,        //  8
    pub mode_w: u32,           // 12
    pub mode_h: u32,           // 16
    pub mode_refresh_mhz: u32, // 20
    pub scale: u32,            // 24  (percent, 100 = 1.0x)
    pub flags: u32,            // 28  (bit 0 = primary)
    pub mirror_of: u32,        // 32  (0xFFFFFFFF = none)
}

/// Copy up to 64 (width, height) pairs for one output. Query the driver
/// under its lock, then perform the user copy after releasing it.
#[cfg(target_arch = "x86_64")]
pub fn sys_display_modes(output_id: u32, ptr: u64, capacity: u32) -> u32 {
    if ptr == 0 || capacity == 0 || capacity > 64 {
        return u32::MAX;
    }
    let Some(Some(info)) = crate::drivers::gpu::with_gpu(|g| g.output_info(output_id)) else {
        return 0;
    };
    if !info.connected {
        return 0;
    }
    let mut buf = [0u8; 64 * 8];
    let mut bytes = 0;
    for m in info.modes.iter().take(capacity as usize) {
        buf[bytes..bytes + 4].copy_from_slice(&m.width.to_le_bytes());
        buf[bytes + 4..bytes + 8].copy_from_slice(&m.height.to_le_bytes());
        bytes += 8;
    }
    if bytes != 0 && !copy_to_user_bytes(ptr, &buf[..bytes], buf.len()) {
        return u32::MAX;
    }
    (bytes / 8) as u32
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_modes(_output_id: u32, _ptr: u64, _capacity: u32) -> u32 {
    0
}

/// SYS_DISPLAY_LIST (700): enumerate all advertised display outputs.
/// `buf_ptr` points to a `[DisplayInfoFfi; N]`; `buf_count` is N.
/// Returns the number of entries written (≤ N), or `u32::MAX` on error.
#[cfg(target_arch = "x86_64")]
pub fn sys_display_list(buf_ptr: u64, buf_count: u32) -> u32 {
    if buf_ptr == 0 || buf_count == 0 {
        return u32::MAX;
    }
    let entry_size = core::mem::size_of::<DisplayInfoFfi>();
    // Build entries in a kernel-side Vec, then copy out via the
    // mapping-validated helper.
    let result = crate::drivers::gpu::with_gpu(|g| {
        // A short user buffer must not make other outputs look disconnected.
        use crate::drivers::gpu::MAX_OUTPUTS;
        let total = g.display_count().min(MAX_OUTPUTS as u32);
        let mut connected = [(0, 0); MAX_OUTPUTS];
        let mut count = 0;
        let mut entries: alloc::vec::Vec<DisplayInfoFfi> =
            alloc::vec![DisplayInfoFfi::default(); total as usize];
        for i in 0..total {
            let info = match g.output_info(i) {
                Some(v) => v,
                None => continue,
            };
            let mut e = DisplayInfoFfi::default();
            e.id = info.id;
            if i == crate::drivers::gpu::PRIMARY_OUTPUT.load(Ordering::Relaxed) {
                e.flags |= 1;
            }
            e.connected = if info.connected { 1 } else { 0 };
            if let Some(m) = info.current_mode {
                e.current_w = m.width;
                e.current_h = m.height;
                e.refresh_mhz = m.refresh_mhz;
                e.bpp = m.bpp as u32;
            }
            if let Some(m) = info.preferred_mode {
                e.preferred_w = m.width;
                e.preferred_h = m.height;
                if e.refresh_mhz == 0 {
                    e.refresh_mhz = m.refresh_mhz;
                }
            }
            e.physical_mm = (info.physical_mm.0 as u32) | ((info.physical_mm.1 as u32) << 16);
            // A virtual connector can lack EDID entirely. Give it a stable
            // key across mode changes so displayd can persist its settings.
            // Leave disconnected entries at zero so rollback cannot address a live twin.
            if info.connected {
                let hash = if info.edid_hash == 0 {
                    let key = crate::drivers::gpu::output::edid_hash(g.name().as_bytes());
                    (key & !0xff) | 0x80 | i as u64
                } else {
                    info.edid_hash
                };
                connected[count] = (info.id, hash);
                count += 1;
            }
            e.manufacturer = u32::from_le_bytes(info.manufacturer);
            if let Some(target) = info.mirror_of {
                e.flags |= 2;
                e.mirror_of = target;
            } else {
                e.mirror_of = u32::MAX;
            }
            entries[i as usize] = e;
        }
        let keys = crate::drivers::gpu::settings_keys(&connected[..count]);
        for (entry, key) in entries.iter_mut().filter(|e| e.connected != 0).zip(keys) {
            entry.edid_hash = key;
        }
        entries.truncate(buf_count as usize);
        entries
    });
    let entries = match result {
        Some(v) => v,
        None => return u32::MAX,
    };
    let total = entries.len() as u32;
    if total > 0 {
        let byte_len = entries.len() * entry_size;
        let bytes =
            unsafe { core::slice::from_raw_parts(entries.as_ptr() as *const u8, byte_len) };
        if !copy_to_user_bytes(buf_ptr, bytes, buf_count as usize * entry_size) {
            return u32::MAX;
        }
    }
    total
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_list(_buf_ptr: u64, _buf_count: u32) -> u32 {
    0
}

/// SYS_DISPLAY_SET_LAYOUT (701): atomically apply a complete layout.
/// `entries_ptr` points to a `[LayoutEntryFfi; entry_count]`. Returns 0
/// on success, or a non-zero `LayoutError::code()` on validation failure
/// (current layout is preserved). `u32::MAX` indicates a hard error
/// (invalid arguments, no GPU).
#[cfg(target_arch = "x86_64")]
pub fn sys_display_set_layout(entries_ptr: u64, entry_count: u32) -> u32 {
    // Allowed for the registered compositor *or* the registered
    // display-layout owner (typically `displayd`). Two callers because
    // both need to write — compositor for boot-time bring-up,
    // displayd for hot-plug + user-driven layout changes.
    if !is_compositor() && !is_display_owner() {
        return u32::MAX;
    }
    if entries_ptr == 0 || entry_count == 0 || entry_count > 32 {
        return u32::MAX;
    }
    let entry_size = core::mem::size_of::<LayoutEntryFfi>();
    let span = entry_count as usize * entry_size;
    // Copy the layout entries into kernel memory: validates every crossed page
    // and prevents a TOCTOU on the entries that are validated then applied.
    let buf = match copy_user_bytes(entries_ptr, span, 32 * entry_size) {
        Some(v) => v,
        None => return u32::MAX,
    };
    let rd_u32 = |o: usize| -> u32 {
        u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]])
    };
    let mut raw: alloc::vec::Vec<LayoutEntryFfi> =
        alloc::vec::Vec::with_capacity(entry_count as usize);
    for i in 0..entry_count as usize {
        let b = i * entry_size;
        raw.push(LayoutEntryFfi {
            id: rd_u32(b),
            virtual_x: rd_u32(b + 4) as i32,
            virtual_y: rd_u32(b + 8) as i32,
            mode_w: rd_u32(b + 12),
            mode_h: rd_u32(b + 16),
            mode_refresh_mhz: rd_u32(b + 20),
            scale: rd_u32(b + 24),
            flags: rd_u32(b + 28),
            mirror_of: rd_u32(b + 32),
        });
    }
    let raw = &raw[..];
    use crate::drivers::gpu::output::{OutputLayout, OutputLayoutEntry, OutputMode};
    let mut layout = OutputLayout::empty();
    for e in raw {
        let refresh = if e.mode_refresh_mhz == 0 {
            60_000
        } else {
            e.mode_refresh_mhz
        };
        let scale = if e.scale == 0 {
            100
        } else {
            e.scale.min(400) as u16
        };
        // Rotation lives in flags bits 4..6 (00=0°, 01=90°, 10=180°,
        // 11=270°). When rotation swaps the logical orientation we
        // expose virtual_w/virtual_h with the post-rotation dimensions
        // so the compositor lays out windows in portrait coordinates,
        // even though the underlying mode (panel native scanout) is
        // always landscape.
        let rotation = ((e.flags >> 4) & 0b11) as u8;
        let scaled_w = ((e.mode_w as u32) * 100u32) / (scale as u32);
        let scaled_h = ((e.mode_h as u32) * 100u32) / (scale as u32);
        let (vw, vh) = if rotation == 1 || rotation == 3 {
            (scaled_h, scaled_w)
        } else {
            (scaled_w, scaled_h)
        };
        layout.entries.push(OutputLayoutEntry {
            id: e.id,
            virtual_x: e.virtual_x,
            virtual_y: e.virtual_y,
            virtual_w: vw,
            virtual_h: vh,
            mode: OutputMode {
                width: e.mode_w,
                height: e.mode_h,
                refresh_mhz: refresh,
                bpp: 32,
            },
            scale,
            mirror_of: if e.mirror_of == u32::MAX {
                None
            } else {
                Some(e.mirror_of)
            },
            primary: (e.flags & 1) != 0,
            rotation,
        });
    }
    let Some((result, before, after)) = crate::drivers::gpu::with_gpu(|g| {
        let before = g.get_mode();
        let result = g.apply_layout(&layout);
        (result, before, g.get_mode())
    }) else {
        return u32::MAX;
    };
    if (before.0, before.1) != (after.0, after.1) {
        notify_resolution_changed(after.0, after.1, result.is_ok());
    }
    result.map_or_else(|err| err.code(), |_| 0)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_set_layout(_entries_ptr: u64, _entry_count: u32) -> u32 {
    u32::MAX
}

/// SYS_DISPLAY_GET_ROTATION (706): read the current rotation (0..=3,
/// 90° steps) for `output_id`. Returns `u32::MAX` for unknown ids or
/// when no GPU is registered. The compositor uses this to decide
/// whether to apply software rotation when blitting.
#[cfg(target_arch = "x86_64")]
pub fn sys_display_get_rotation(output_id: u32) -> u32 {
    crate::drivers::gpu::output_rotation(output_id)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_get_rotation(_output_id: u32) -> u32 {
    0
}

/// SYS_DISPLAY_MAP_FB (702): map output `output_id`'s framebuffer into
/// the compositor's address space. `out_info_ptr` points to a
/// `[u32; 4]` filled with `[user_base, width, height, pitch]`.
/// Returns 0 on success, `u32::MAX` on failure.
///
/// The mapping is placed at `0x2000_0000 + output_id * 0x0400_0000`
/// (64 MiB stride) so the compositor can hold mappings for up to 16
/// outputs simultaneously without manual address management.
#[cfg(target_arch = "x86_64")]
pub fn sys_display_map_fb(output_id: u32, out_info_ptr: u64) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if output_id >= crate::drivers::gpu::output::MAX_OUTPUTS as u32 {
        return u32::MAX;
    }
    if output_id == 0 {
        return sys_map_framebuffer(out_info_ptr);
    }
    // Secondary outputs are activated at GPU driver init (boot time, kernel CR3
    // with full identity map). If there is no mode here, the driver either
    // hasn't been initialized yet or this scanout was disabled in the cold-boot
    // layout — either way map_fb must fail rather than try to allocate phys
    // pages now under user CR3 (which only identity-maps the first 64 MiB).
    // A mirror shows the image of its source, which is mapped already.
    let mode = crate::drivers::gpu::with_gpu(|g| {
        if g.output_info(output_id)?.mirror_of.is_some() {
            return None;
        }
        g.mode_for_output(output_id)
    }).flatten();
    let (width, height, pitch, fb_phys) = match mode {
        Some(m) => m,
        None => {
            crate::serial_println!(
                "[!] sys_display_map_fb: output {} has no image of its own",
                output_id
            );
            return u32::MAX;
        }
    };
    let fb_user_base: u64 = 0x2000_0000u64 + (output_id as u64) * 0x0400_0000u64;
    let fb_total_bytes = (height as usize).saturating_mul(pitch as usize);
    if fb_total_bytes == 0 {
        return u32::MAX;
    }
    let pages = (fb_total_bytes + crate::memory::FRAME_SIZE - 1) / crate::memory::FRAME_SIZE;
    for i in 0..pages {
        let phys = fb_phys as u64 + (i * crate::memory::FRAME_SIZE) as u64;
        let phys_addr = crate::memory::address::PhysAddr::new(phys);
        let virt_addr = crate::memory::address::VirtAddr::new(
            fb_user_base + (i * crate::memory::FRAME_SIZE) as u64,
        );
        let flags = 0x0F | crate::memory::virtual_mem::PTE_VRAM;
        if !crate::memory::virtual_mem::map_page(virt_addr, phys_addr, flags) {
            return u32::MAX;
        }
    }
    // Other compositor threads may retain translations of an earlier image.
    crate::memory::virtual_mem::flush_user_translations();
    if out_info_ptr != 0 {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&(fb_user_base as u32).to_le_bytes());
        out[4..8].copy_from_slice(&width.to_le_bytes());
        out[8..12].copy_from_slice(&height.to_le_bytes());
        out[12..16].copy_from_slice(&pitch.to_le_bytes());
        if !copy_to_user_bytes(out_info_ptr, &out, 16) {
            return u32::MAX;
        }
    }
    crate::serial_verbose_println!(
        "[OK] Output {} fb mapped at {:#010x} ({}x{}, pitch={}, phys={:#x})",
        output_id,
        fb_user_base,
        width,
        height,
        pitch,
        fb_phys
    );
    0
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_map_fb(_output_id: u32, _out_info_ptr: u64) -> u32 {
    u32::MAX
}

/// SYS_DISPLAY_FLUSH (703): transfer + flush a rect on `output_id`.
/// `xy` packs `(x << 16) | y`, `wh` packs `(w << 16) | h`.
/// Returns 0 on success, `u32::MAX` on failure.
#[cfg(target_arch = "x86_64")]
pub fn sys_display_flush(output_id: u32, xy: u32, wh: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    if output_id >= crate::drivers::gpu::output::MAX_OUTPUTS as u32 {
        return u32::MAX;
    }
    let x = (xy >> 16) & 0xFFFF;
    let y = xy & 0xFFFF;
    let w = (wh >> 16) & 0xFFFF;
    let h = wh & 0xFFFF;
    // First-call diagnostic only — log once per output so the boot test
    // can confirm the secondary render pass reaches the kernel without
    // spamming every frame.
    static FLUSH_SEEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let mask = 1u32 << (output_id & 31);
    let prev = FLUSH_SEEN.fetch_or(mask, core::sync::atomic::Ordering::Relaxed);
    if prev & mask == 0 {
        crate::serial_println!(
            "[OK] sys_display_flush: first call for output {} ({}x{} at {},{})",
            output_id,
            w,
            h,
            x,
            y
        );
    }
    crate::drivers::gpu::with_gpu(|g| g.update_rect_for_output(output_id, x, y, w, h));
    0
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_flush(_output_id: u32, _xy: u32, _wh: u32) -> u32 {
    0
}

/// SYS_REGISTER_DISPLAY_OWNER (705): mark the calling process as the
/// authoritative display-layout owner (typically `displayd`). After
/// this call the process can issue SYS_DISPLAY_SET_LAYOUT even though
/// it isn't the registered compositor. First caller wins; subsequent
/// callers receive `u32::MAX`.
///
/// Only root, and free again when that process has ended, like
/// SYS_REGISTER_COMPOSITOR.
#[cfg(target_arch = "x86_64")]
pub fn sys_register_display_owner() -> u32 {
    if !crate::task::scheduler::current_thread_is_root() {
        return u32::MAX;
    }
    if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
        if DISPLAY_OWNER_PD
            .compare_exchange(0, pd.as_u64(), Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            crate::serial_verbose_println!(
                "[OK] Display layout owner registered (PD={:#x})",
                pd.as_u64()
            );
            return 0;
        }
    }
    u32::MAX
}

#[cfg(target_arch = "aarch64")]
pub fn sys_register_display_owner() -> u32 {
    u32::MAX
}

/// SYS_DISPLAY_POLL_EVENT (704): drain one DisplayEvent.
/// Returns:
///  - `0` if no event pending
///  - `1 | (output_id << 8)` for HotplugChanged (output_id ignored, =0)
///  - `2 | (output_id << 8)` for PreferredModeChanged
///  - `3 | (primary_scale_percent << 8)` for LayoutApplied.
///    Callers passing the little-endian tag "DPI1" in arg1 can also
///    receive bit 24, indicating the compositor may reuse its mapping.
///  - `u32::MAX` on error
#[cfg(target_arch = "x86_64")]
pub fn sys_display_poll_event(format: u32) -> u32 {
    if !is_compositor() {
        return u32::MAX;
    }
    use crate::drivers::gpu::output::DisplayEvent;
    crate::drivers::gpu::with_gpu(|g| match g.poll_display_event() {
        None => 0u32,
        Some(DisplayEvent::HotplugChanged) => 1,
        Some(DisplayEvent::PreferredModeChanged { output }) => 2 | (output << 8),
        Some(DisplayEvent::LayoutApplied { scale, remap }) => {
            let reuse = !remap && format == u32::from_le_bytes(*b"DPI1");
            3 | ((scale as u32) << 8) | ((reuse as u32) << 24)
        }
    })
    .unwrap_or(u32::MAX)
}

#[cfg(target_arch = "aarch64")]
pub fn sys_display_poll_event(_format: u32) -> u32 {
    0
}

/// 522: enumerate video engines and own a fixed-size H.264 stream.
/// A user process submits only a complete padded XRGB frame. Native
/// addresses, firmware descriptors and fence memory stay in the driver.
#[cfg(target_arch = "x86_64")]
pub fn sys_gpu_video(op: u32, arg: u64, x: u64, y: u64, flags: u64) -> u32 {
    use crate::drivers::gpu::video;
    use libgpu_abi::{encode::*, video::VERSION};
    let owner = crate::memory::virtual_mem::current_cr3() & !0xfff;
    if owner == 0 || arg > u32::MAX as u64 { return u32::MAX; }
    let id = arg as u32;
    match op {
        #[cfg(not(test))]
        QUERY if id == STAGE_REPORT && flags == VERSION as u64 && y == STAGE_BYTES as u64 => {
            let Some([amd, nv]) = video::probe::staged() else { return u32::MAX };
            let mut buf = [0; STAGE_BYTES];
            buf[..4].copy_from_slice(&amd.to_le_bytes());
            buf[4..].copy_from_slice(&nv.to_le_bytes());
            if copy_to_user_bytes(x, &buf, buf.len()) { STAGE_BYTES as u32 } else { u32::MAX }
        }
        QUERY if flags == VERSION as u64 && y == INFO_BYTES as u64 => {
            let Some(info) = video::adapter(id) else { return u32::MAX };
            if super::helpers::is_user_range_writable(x, y)
                && copy_to_user_bytes(x, &info.bytes(), INFO_BYTES) {
                INFO_BYTES as u32
            } else { u32::MAX }
        }
        OPEN if flags == VERSION as u64 && x <= 4096 && y <= 4096 => {
            Shape::new(x as u32, y as u32)
                .and_then(|shape| video::open(owner, id, shape)).unwrap_or(u32::MAX)
        }
        SUBMIT if flags as u32 <= 1 => {
            let capacity = (flags >> 32) as usize;
            video::submit(owner, id, capacity, flags as u32 == 1, |pixels| {
                let bytes = core::mem::size_of_val(pixels);
                if !is_user_range_accessible(x, bytes as u64)
                    || !super::helpers::is_user_range_writable(y, capacity as u64) { return false; }
                unsafe {
                    core::ptr::copy_nonoverlapping(x as *const u8, pixels.as_mut_ptr().cast(), bytes);
                }
                true
            }, |packet| copy_to_user_bytes(y, packet, capacity)).unwrap_or(u32::MAX)
        }
        CLOSE if x == 0 && y == 0 && flags == 0 && video::close(owner, id) => 0,
        _ => u32::MAX,
    }
}

#[cfg(target_arch = "aarch64")]
pub fn sys_gpu_video(_: u32, _: u64, _: u64, _: u64, _: u64) -> u32 {
    u32::MAX
}
