//! VMware Backdoor (vmmouse) driver for absolute mouse in VMware/QEMU/VirtualBox.
//!
//! When VMware SVGA or VBoxVGA is active, the hypervisor intercepts PS/2 mouse data
//! and redirects it through the VMware backdoor port (0x5658). PS/2 IRQ12 still fires
//! but port 0x60 returns garbage — data must be read from the backdoor instead.
//!
//! Protocol:
//! - Backdoor port: 0x5658, magic: 0x564D5868
//! - Commands via EAX=magic, ECX=command, EDX=port, `in eax, dx`
//! - ABSPOINTER sub-commands: ENABLE, ABSOLUTE, RELATIVE, STATUS, DATA

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// VMware backdoor I/O port.
const VMWARE_PORT: u16 = 0x5658;
/// VMware backdoor magic value.
const VMWARE_MAGIC: u32 = 0x564D_5868;

// Backdoor commands
const CMD_GETVERSION: u32 = 10;
const CMD_ABSPOINTER_STATUS: u32 = 40;
const CMD_ABSPOINTER_DATA: u32 = 39;
const CMD_ABSPOINTER_COMMAND: u32 = 41;

// ABSPOINTER sub-commands (passed as arg to CMD_ABSPOINTER_COMMAND)
const ABSPOINTER_ENABLE: u32 = 0x4541_4552; // "EAER" — enable vmmouse
const ABSPOINTER_RELATIVE: u32 = 0xF5; // disable / back to relative PS/2
const ABSPOINTER_ABSOLUTE: u32 = 0x5342_4152; // "SBAR" — switch to absolute mode

/// Whether vmmouse backdoor is active and should intercept IRQ12.
static VMMOUSE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Forced-disable flag set by the multi-monitor path. When true, the
/// public `is_active()` returns false even if the backdoor is
/// otherwise active, so IRQ12 falls through to the PS/2 (relative)
/// path. Necessary because QEMU's SDL multi-window backend can't tell
/// the guest which window an absolute pointer event came from — the
/// coords are always scoped to scanout 0's framebuffer dimensions, so
/// the cursor cannot reach secondary outputs through vmmouse and any
/// click on a secondary SDL window mis-routes back to the primary.
static VMMOUSE_FORCED_OFF: AtomicBool = AtomicBool::new(false);

/// Force vmmouse off (multi-monitor path). Idempotent. Once set, only
/// a re-init / reboot would clear it.
pub fn force_disable() {
    VMMOUSE_FORCED_OFF.store(true, Ordering::Release);
    // Tell the host backdoor to switch back to relative mode so QEMU
    // stops streaming absolute deltas we'd otherwise have to discard.
    // No-op when the backdoor was never enabled in the first place.
    if VMMOUSE_ACTIVE.load(Ordering::Relaxed) {
        backdoor(CMD_ABSPOINTER_COMMAND, ABSPOINTER_RELATIVE);
        VMMOUSE_ACTIVE.store(false, Ordering::Release);
    }
}

/// Cached screen dimensions for coordinate scaling (updated from non-IRQ context).
static SCREEN_W: AtomicU32 = AtomicU32::new(1024);
static SCREEN_H: AtomicU32 = AtomicU32::new(768);

/// Result of a VMware backdoor call.
#[derive(Debug)]
struct BackdoorResult {
    eax: u32,
    ebx: u32,
    ecx: u32,
    edx: u32,
}

/// Execute a VMware backdoor call.
///
/// Sets EAX=magic, EBX=arg, ECX=command, EDX=port, then executes `in eax, dx`.
/// The hypervisor intercepts this I/O and fills all registers with the response.
///
/// Note: RBX is reserved by LLVM so we save/restore it manually.
#[inline(always)]
fn backdoor(cmd: u32, arg: u32) -> BackdoorResult {
    let eax: u32;
    let ebx: u64;
    let ecx: u32;
    let edx: u32;

    unsafe {
        core::arch::asm!(
            // A generic out(reg) may itself be EBX. Preserve the full RBX
            // in a fixed scratch register, then return the low response word.
            "xchg rbx, r8",
            "in eax, dx",
            "xchg rbx, r8",
            inout("r8") arg as u64 => ebx,
            inout("eax") VMWARE_MAGIC => eax,
            inout("ecx") cmd => ecx,
            inout("edx") VMWARE_PORT as u32 => edx,
            options(nostack),
        );
    }

    BackdoorResult { eax, ebx: ebx as u32, ecx, edx }
}

/// Detect if the VMware backdoor is present.
fn detect() -> bool {
    let r = backdoor(CMD_GETVERSION, 0);
    // If backdoor is present, EBX == VMWARE_MAGIC
    r.ebx == VMWARE_MAGIC
}

/// Enable the vmmouse in absolute mode.
///
/// Three-step sequence:
///   1. ENABLE   — activates the vmmouse channel
///   2. Drain    — read the VMMOUSE_VERSION word that QEMU pushes to the queue
///   3. ABSOLUTE — switches the pointer to absolute coordinate mode
///
/// Step 2 is critical: QEMU's vmmouse_read_id() pushes a VERSION word into
/// the data queue on ENABLE. If we don't drain it, the first DATA read gets
/// [VERSION, buttons, x, y] instead of [buttons, x, y, z], shifting all
/// register mappings by one word (EBX=buttons instead of X → cursor stuck at x=0).
fn enable() -> bool {
    backdoor(CMD_ABSPOINTER_COMMAND, ABSPOINTER_ENABLE);

    // Drain the VERSION word from the queue.
    // After ENABLE, queue has exactly 1 item (VMMOUSE_VERSION).
    // Read it with STATUS check to avoid blocking if queue is unexpectedly empty.
    let status = backdoor(CMD_ABSPOINTER_STATUS, 0);
    let pending = status.eax & 0xFFFF;
    if pending > 0 {
        let _ = backdoor(CMD_ABSPOINTER_DATA, pending);
    }

    backdoor(CMD_ABSPOINTER_COMMAND, ABSPOINTER_ABSOLUTE);
    true
}

/// Disable vmmouse, revert to standard PS/2 relative mode.
pub fn disable() {
    if VMMOUSE_ACTIVE.load(Ordering::Relaxed) {
        backdoor(CMD_ABSPOINTER_COMMAND, ABSPOINTER_RELATIVE);
        VMMOUSE_ACTIVE.store(false, Ordering::Release);
        crate::serial_verbose_println!("[vmmouse] disabled, reverting to PS/2");
    }
}

/// Initialize vmmouse driver. Call after PS/2 mouse init.
/// Returns true if the backdoor was detected and vmmouse is now active.
pub fn init() -> bool {
    if !detect() {
        crate::serial_verbose_println!("[vmmouse] VMware backdoor not detected, using PS/2");
        return false;
    }

    crate::serial_verbose_println!("[vmmouse] VMware backdoor detected");

    if !enable() {
        crate::serial_verbose_println!("[WARN] vmmouse: enable failed, using PS/2");
        return false;
    }

    // Cache current screen resolution for coordinate scaling
    if let Some((w, h)) = crate::drivers::gpu::with_gpu(|g| {
        let (w, h, _, _) = g.get_mode();
        (w, h)
    }) {
        update_screen_size(w, h);
    }

    VMMOUSE_ACTIVE.store(true, Ordering::Release);
    crate::serial_verbose_println!(
        "[OK] vmmouse: absolute mouse enabled via VMware backdoor ({}x{})",
        SCREEN_W.load(Ordering::Relaxed),
        SCREEN_H.load(Ordering::Relaxed)
    );
    true
}

/// Check if vmmouse is active (IRQ handler should use backdoor instead
/// of PS/2 data). Multi-monitor mode forces this to `false` regardless
/// of whether the backdoor itself is wired up — see `force_disable()`.
#[inline]
pub fn is_active() -> bool {
    if VMMOUSE_FORCED_OFF.load(Ordering::Relaxed) {
        return false;
    }
    VMMOUSE_ACTIVE.load(Ordering::Acquire)
}

/// Whether the PS/2 byte of this interrupt only announced data of the
/// backdoor. The hypervisor sends a whole PS/2 packet for each event. Several
/// events can be read with the first byte, so the rest arrives without data.
pub fn is_filler(delivered: bool) -> bool {
    static LAST: AtomicU32 = AtomicU32::new(0);
    static SEEN: AtomicBool = AtomicBool::new(false);
    let now = crate::arch::x86::pit::get_ticks();
    if delivered {
        LAST.store(now, Ordering::Relaxed);
        SEEN.store(true, Ordering::Relaxed);
    }
    let last = SEEN.load(Ordering::Relaxed).then(|| LAST.load(Ordering::Relaxed));
    super::pointer::is_filler(last, now, crate::arch::x86::pit::TICK_HZ)
}

/// Called from IRQ12 handler when vmmouse is active.
/// Returns `true` if backdoor data was available and processed, `false` if the
/// backdoor was empty (caller should fall through to normal PS/2 processing).
pub fn handle_irq() -> bool {
    // A broadcast or rerouted IRQ can reach two CPUs at once. STATUS and
    // DATA operate on one device queue. A second consumer seeing the same
    // pending word count can read past the queue and disable absolute input.
    static READING: AtomicBool = AtomicBool::new(false);
    if READING.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        return true;
    }
    let processed = drain_packets();
    READING.store(false, Ordering::Release);
    processed
}

fn drain_packets() -> bool {
    // The shared controller already consumed one verified AUX byte.
    // If the backdoor is empty the caller decodes that byte as PS/2.
    let status = backdoor(CMD_ABSPOINTER_STATUS, 0);
    if (status.eax & 0xFFFF) < 4 {
        return false; // No vmmouse data — let PS/2 handle this IRQ
    }

    // First packet is guaranteed (checked above). Drain all pending packets.
    let mut pkt_count = 0u32;
    loop {
        // Read the mouse data packet (4 words)
        let data = backdoor(CMD_ABSPOINTER_DATA, 4);

        // Debug: log first few packets
        static VMM_DBG: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        let dbg_cnt = VMM_DBG.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        if dbg_cnt < 3 {
            crate::serial_println!(
                "[vmmouse] pkt#{} flags={:#x} x={} y={} z={}",
                dbg_cnt,
                data.eax & 0xFFFF,
                data.ebx,
                data.ecx,
                data.edx
            );
        }

        // data.eax bits [15:0] = button flags:
        //   bit 5 (0x20) = left button
        //   bit 4 (0x10) = right button
        //   bit 3 (0x08) = middle button
        let btn_flags = data.eax & 0xFFFF;
        let buttons = super::mouse::MouseButtons {
            left: btn_flags & 0x20 != 0,
            right: btn_flags & 0x10 != 0,
            middle: btn_flags & 0x08 != 0,
        };

        let is_relative = (data.eax & 0x0001_0000) != 0;

        // data.ebx = X coordinate (0..0xFFFF), data.ecx = Y coordinate (0..0xFFFF)
        let raw_x = data.ebx;
        let raw_y = data.ecx;

        // VMMouse already uses the PS/2 convention (+1 scrolls down).
        // The compositor converts kernel deltas to application events.
        let dz = data.edx as i8 as i32;

        if is_relative {
            let dx = raw_x as i32;
            let dy = -(raw_y as i32); // PS/2 Y is inverted

            let event = super::mouse::MouseEvent {
                dx,
                dy,
                dz,
                buttons,
                event_type: if dz != 0 {
                    super::mouse::MouseEventType::Scroll
                } else {
                    super::mouse::MouseEventType::Move
                },
                output_id: super::mouse::OUTPUT_AGNOSTIC,
            };

            // Boot splash: update HW cursor directly from IRQ (lag-free)
            crate::drivers::gpu::splash_cursor_move(dx, dy);

            let mut buf = super::mouse::MOUSE_BUFFER.lock();
            if buf.len() < 256 {
                buf.push_back(event);
            }
        } else {
            // Scale from 0..0xFFFF to screen pixel coordinates
            let (screen_w, screen_h) = get_screen_size();

            let x = ((raw_x as u64 * screen_w as u64) / 0xFFFF) as i32;
            let y = ((raw_y as u64 * screen_h as u64) / 0xFFFF) as i32;

            // Inject as absolute event into the mouse buffer
            if dz != 0 {
                // Scroll event — inject with current position
                let scroll_event = super::mouse::MouseEvent {
                    dx: x,
                    dy: y,
                    dz,
                    buttons,
                    event_type: super::mouse::MouseEventType::Scroll,
                    output_id: super::mouse::OUTPUT_AGNOSTIC,
                };
                let mut buf = super::mouse::MOUSE_BUFFER.lock();
                if buf.len() < 256 {
                    buf.push_back(scroll_event);
                }
            }

            // Always inject position/button event
            super::mouse::inject_absolute(x, y, buttons);
        }

        // Check if more packets are pending
        let next = backdoor(CMD_ABSPOINTER_STATUS, 0);
        if (next.eax & 0xFFFF) < 4 {
            break;
        }
    }
    true
}

/// Get cached screen dimensions for coordinate scaling.
/// Safe to call from IRQ context — uses atomics, no locks.
#[inline]
fn get_screen_size() -> (u32, u32) {
    (
        SCREEN_W.load(Ordering::Relaxed),
        SCREEN_H.load(Ordering::Relaxed),
    )
}

/// Public version — used by USB tablet driver for coordinate scaling.
#[inline]
pub fn get_screen_size_pub() -> (u32, u32) {
    get_screen_size()
}

/// Update cached screen dimensions. Call from non-IRQ context when resolution changes.
pub fn update_screen_size(w: u32, h: u32) {
    if w > 0 && h > 0 {
        SCREEN_W.store(w, Ordering::Relaxed);
        SCREEN_H.store(h, Ordering::Relaxed);
    }
}
