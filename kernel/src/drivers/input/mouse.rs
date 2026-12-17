//! PS/2 mouse driver with IntelliMouse scroll wheel support.
//!
//! Processes IRQ12 byte streams into [`MouseEvent`]s with button state tracking.
//! Supports 3-byte standard packets and 4-byte IntelliMouse packets (scroll wheel).

use crate::arch::x86::port::{inb, outb};
use crate::sync::spinlock::Spinlock;
use alloc::collections::VecDeque;

/// Mouse event
#[derive(Debug, Clone, Copy)]
pub struct MouseEvent {
    pub dx: i32,
    pub dy: i32,
    pub dz: i32, // scroll wheel: -1 = scroll up, +1 = scroll down
    pub buttons: MouseButtons,
    pub event_type: MouseEventType,
    /// Multi-monitor: which output produced this event. `0xFF` means
    /// "no output association" (PS/2 relative, vmmouse legacy) — the
    /// compositor's relative path handles those across all outputs.
    /// `0..MAX_OUTPUTS` ties the event to a specific scanout, in
    /// which case `dx`/`dy` (Move) or x/y (MoveAbsolute) are local
    /// to that output's framebuffer and the compositor translates
    /// them into the virtual desktop via output.virtual_x/y.
    pub output_id: u8,
}

/// Sentinel value for "no specific output" — used by every legacy
/// path (PS/2, vmmouse) so the compositor doesn't need to translate.
pub const OUTPUT_AGNOSTIC: u8 = 0xFF;

/// Type of mouse event that occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEventType {
    Move,
    ButtonDown,
    ButtonUp,
    Scroll,
    MoveAbsolute, // x/y are screen pixel coordinates (VMMDev absolute mouse)
}

/// State of the three mouse buttons.
#[derive(Debug, Clone, Copy, Default)]
pub struct MouseButtons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

/// Ring buffer of pending mouse events, capacity 64.
pub(crate) static MOUSE_BUFFER: Spinlock<VecDeque<MouseEvent>> = Spinlock::new(VecDeque::new());
static MOUSE_STATE: Spinlock<MouseState> = Spinlock::new(MouseState {
    cycle: 0,
    bytes: [0; 4],
    buttons: MouseButtons {
        left: false,
        right: false,
        middle: false,
    },
    device_id: 0,
    pending_release: None,
});

struct MouseState {
    cycle: u8,
    bytes: [u8; 4],
    buttons: MouseButtons,
    device_id: u8,
    /// Pending release de-bounce. When a packet reports a transition
    /// down -> up for a button, we record the previous (down) state
    /// here and delay applying the release by one packet. If the next
    /// packet shows the button still pressed, the release was a
    /// transient PS/2 stream-desync glitch (typically caused by the
    /// QEMU SDL backend losing a byte under fast drag) and we throw
    /// it away. If the next packet confirms the release, we then
    /// actually fire a ButtonUp event.
    ///
    /// Without this guard, dragging a window quickly produces
    /// spurious releases mid-drag — the compositor sees a fake
    /// ButtonUp, ends the drag, and the window stops following the
    /// cursor even though the physical button is still held.
    pending_release: Option<MouseButtons>,
}

fn mouse_wait_input() {
    for _ in 0..10_000 {
        if unsafe { inb(0x64) } & 0x02 == 0 {
            return;
        }
    }
}

fn mouse_wait_output() {
    for _ in 0..10_000 {
        if unsafe { inb(0x64) } & 0x01 != 0 {
            return;
        }
    }
}

fn mouse_write(data: u8) {
    mouse_wait_input();
    unsafe {
        outb(0x64, 0xD4);
    }
    mouse_wait_input();
    unsafe {
        outb(0x60, data);
    }
}

fn mouse_read() -> u8 {
    mouse_wait_output();
    unsafe { inb(0x60) }
}

/// Initialize PS/2 mouse with IntelliMouse scroll wheel support
pub fn init() {
    if unsafe { inb(0x64) } == 0xff {
        return;
    }
    // Enable auxiliary mouse device
    mouse_wait_input();
    unsafe {
        outb(0x64, 0xA8);
    }

    // Read controller config — but do NOT enable IRQ12 yet.
    // IRQ12 must stay disabled during init so ACK bytes from mouse commands
    // don't leak into the IRQ handler's packet state machine.
    mouse_wait_input();
    unsafe {
        outb(0x64, 0x20);
    }
    mouse_wait_output();
    let status = unsafe { inb(0x60) };

    // Set defaults
    mouse_write(0xF6);
    mouse_read(); // ACK

    // Enable IntelliMouse scroll wheel: magic sequence
    // Set sample rate to 200, then 100, then 80, then read device ID
    mouse_write(0xF3);
    mouse_read(); // Set sample rate
    mouse_write(200);
    mouse_read();
    mouse_write(0xF3);
    mouse_read();
    mouse_write(100);
    mouse_read();
    mouse_write(0xF3);
    mouse_read();
    mouse_write(80);
    mouse_read();

    // Read device ID — 0x03 means IntelliMouse (4-byte packets with scroll)
    mouse_write(0xF2);
    mouse_read(); // ACK
    let device_id = mouse_read();
    let has_scroll = matches!(device_id, 3 | 4);

    if has_scroll {
        MOUSE_STATE.lock().device_id = device_id;
    }

    // Enable data reporting
    mouse_write(0xF4);
    mouse_read(); // ACK

    // Flush any stale bytes from the controller buffer
    for _ in 0..16 {
        if unsafe { inb(0x64) } & 0x01 != 0 {
            unsafe {
                inb(0x60);
            } // discard
        } else {
            break;
        }
    }

    // NOW enable IRQ12 in the controller config — all init commands are done,
    // no more ACK bytes can leak into the IRQ handler.
    mouse_wait_input();
    unsafe {
        outb(0x64, 0x60);
    }
    mouse_wait_input();
    unsafe {
        outb(0x60, status | 0x02);
    } // Enable IRQ12

    if has_scroll {
        crate::serial_verbose_println!("[OK] PS/2 mouse initialized (IntelliMouse, scroll wheel)");
    } else {
        crate::serial_verbose_println!("[OK] PS/2 mouse initialized");
    }
}

/// Called from IRQ12 handler
pub fn handle_byte(byte: u8) {
    let mut state = MOUSE_STATE.lock();
    let packet_size: u8 = if matches!(state.device_id, 3 | 4) {
        4
    } else {
        3
    };

    match state.cycle {
        0 => {
            // First byte: buttons and sign bits
            // Bit 3 must always be set for valid first byte
            if byte & 0x08 != 0 {
                state.bytes[0] = byte;
                state.cycle = 1;
            }
        }
        1 => {
            state.bytes[1] = byte;
            state.cycle = 2;
        }
        2 => {
            state.bytes[2] = byte;
            if packet_size == 3 {
                state.cycle = 0;
                process_packet(&mut state, 0);
            } else {
                state.cycle = 3;
            }
        }
        3 => {
            state.bytes[3] = byte;
            state.cycle = 0;
            // Byte 3 is scroll wheel delta (signed)
            let dz = super::pointer::ps2_wheel(state.device_id, byte);
            process_packet(&mut state, dz);
        }
        _ => {
            state.cycle = 0;
        }
    }
}

fn process_packet(state: &mut MouseState, dz: i32) {
    let b = state.bytes;

    // Decode movement
    let mut dx = b[1] as i32;
    let mut dy = b[2] as i32;

    // Apply sign extension
    if b[0] & 0x10 != 0 {
        dx -= 256;
    }
    if b[0] & 0x20 != 0 {
        dy -= 256;
    }
    // PS/2 mouse Y is inverted
    dy = -dy;

    // Boot splash: update HW cursor directly from IRQ (lag-free)
    crate::drivers::gpu::splash_cursor_move(dx, dy);

    // Decode buttons
    let mut new_buttons = MouseButtons {
        left: b[0] & 0x01 != 0,
        right: b[0] & 0x02 != 0,
        middle: b[0] & 0x04 != 0,
    };

    // Release de-bounce: a single packet showing a button released
    // while we thought it was held is held back for one packet — most
    // window-drag stalls turned out to be the QEMU SDL backend
    // dropping a byte under fast motion, producing a fake ButtonUp
    // that ended the drag even though the physical button was still
    // pressed. Confirmed releases pass through on the second packet.
    if let Some(pending) = state.pending_release.take() {
        // Did the previously-pending release CLEAR (button still
        // pressed in this packet)? If so, ignore the transient.
        let confirmed_left = pending.left && !new_buttons.left;
        let confirmed_right = pending.right && !new_buttons.right;
        let confirmed_middle = pending.middle && !new_buttons.middle;
        if !confirmed_left && pending.left {
            new_buttons.left = true;
        }
        if !confirmed_right && pending.right {
            new_buttons.right = true;
        }
        if !confirmed_middle && pending.middle {
            new_buttons.middle = true;
        }
    } else {
        // Detect a fresh down -> up transition; defer it.
        let any_release = (state.buttons.left && !new_buttons.left)
            || (state.buttons.right && !new_buttons.right)
            || (state.buttons.middle && !new_buttons.middle);
        let any_motion = dx != 0 || dy != 0 || dz != 0;
        // Only defer when there's also motion in this packet — drags
        // are the failure mode we care about. A pure release packet
        // (no motion) is a deliberate user action and we apply it
        // immediately to keep clicks responsive.
        if any_release && any_motion {
            // Hold back the release: report the OLD (still-pressed)
            // state for this packet and stash the released buttons.
            state.pending_release = Some(state.buttons);
            new_buttons = state.buttons;
        }
    }

    // Determine event type
    let event_type = if dz != 0 {
        MouseEventType::Scroll
    } else if new_buttons.left != state.buttons.left
        || new_buttons.right != state.buttons.right
        || new_buttons.middle != state.buttons.middle
    {
        if new_buttons.left && !state.buttons.left
            || new_buttons.right && !state.buttons.right
            || new_buttons.middle && !state.buttons.middle
        {
            MouseEventType::ButtonDown
        } else {
            MouseEventType::ButtonUp
        }
    } else {
        MouseEventType::Move
    };

    state.buttons = new_buttons;

    let event = MouseEvent {
        dx,
        dy,
        dz,
        buttons: new_buttons,
        event_type,
        output_id: OUTPUT_AGNOSTIC,
    };

    // Must drop state lock before taking buffer lock
    // (caller holds state lock, so we need to use a different approach)
    // Actually we can just grab the buffer lock here since we don't hold any other lock
    // that MOUSE_BUFFER depends on — but we DO hold MOUSE_STATE. Since these are
    // independent locks and no code path holds both in reverse order, this is safe.
    {
        let mut buf = MOUSE_BUFFER.lock();
        if buf.len() < 256 {
            buf.push_back(event);
        }
    }
    // Wake compositor outside MOUSE_BUFFER lock to avoid lock ordering issues.
    crate::syscall::handlers::wake_compositor_if_blocked();
}

/// Read a mouse event from the buffer (non-blocking)
pub fn read_event() -> Option<MouseEvent> {
    MOUSE_BUFFER.lock().pop_front()
}

/// Check if there are pending mouse events
pub fn has_event() -> bool {
    !MOUSE_BUFFER.lock().is_empty()
}

/// Drain all pending mouse events (used during splash→compositor transition).
pub fn clear_buffer() {
    MOUSE_BUFFER.lock().clear();
}

/// Get the current state of the mouse buttons.
pub fn get_current_buttons() -> MouseButtons {
    MOUSE_STATE.lock().buttons
}

/// Inject an absolute mouse position event (from VMMDev or USB tablet).
///
/// When buttons change, emits a MoveAbsolute event FIRST (for the position),
/// then the ButtonDown/ButtonUp event with dx=0,dy=0. This is necessary because
/// the compositor treats dx/dy in button events as relative deltas — absolute
/// pixel coordinates would send the cursor flying off-screen.
pub fn inject_absolute(x: i32, y: i32, buttons: MouseButtons) {
    static LOGGED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !LOGGED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::serial_verbose_println!("[mouse] inject_absolute first event: x={} y={}", x, y);
    }

    {
        let mut state = MOUSE_STATE.lock();
        let old_buttons = state.buttons;

        let buttons_changed = buttons.left != old_buttons.left
            || buttons.right != old_buttons.right
            || buttons.middle != old_buttons.middle;

        state.buttons = buttons;

        let mut buf = MOUSE_BUFFER.lock();

        // Always emit the position update as MoveAbsolute.
        if buf.len() < 256 {
            buf.push_back(MouseEvent {
                dx: x,
                dy: y,
                dz: 0,
                buttons,
                event_type: MouseEventType::MoveAbsolute,
                output_id: OUTPUT_AGNOSTIC,
            });
        }

        // If buttons changed, emit a separate ButtonDown/ButtonUp event (no position).
        if buttons_changed && buf.len() < 256 {
            let btn_event_type = if (buttons.left && !old_buttons.left)
                || (buttons.right && !old_buttons.right)
                || (buttons.middle && !old_buttons.middle)
            {
                MouseEventType::ButtonDown
            } else {
                MouseEventType::ButtonUp
            };
            buf.push_back(MouseEvent {
                dx: 0,
                dy: 0,
                dz: 0,
                buttons,
                event_type: btn_event_type,
                output_id: OUTPUT_AGNOSTIC,
            });
        }
    }

    crate::syscall::handlers::wake_compositor_if_blocked();
}

/// Inject an absolute position-only event (no button state change).
///
/// Used by polling paths (VMMDev, SVGA cursor bypass) in sys_input_poll
/// where reading `get_current_buttons()` would race with IRQ-driven
/// `inject_absolute()` calls, causing spurious ButtonDown/ButtonUp events.
pub fn inject_position(x: i32, y: i32) {
    {
        // Keep the same lock order as inject_absolute/process_packet.
        let buttons = MOUSE_STATE.lock().buttons;
        let mut buf = MOUSE_BUFFER.lock();
        if buf.len() < 256 {
            // Read current buttons for the event struct but do NOT compare/change them.
            buf.push_back(MouseEvent {
                dx: x,
                dy: y,
                dz: 0,
                buttons,
                event_type: MouseEventType::MoveAbsolute,
                output_id: OUTPUT_AGNOSTIC,
            });
        }
    }
}

/// PS/2 mouse IRQ handler (IRQ 12). Reads byte from port 0x60.
/// When the VMware backdoor (vmmouse) is active, delegates to vmmouse instead.
/// If vmmouse has no data (e.g. QEMU in grab mode), falls through to PS/2.
pub fn irq_handler(_irq: u8) {
    // Debug: count IRQ12 invocations
    static IRQ12_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    let cnt = IRQ12_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    if cnt == 0 {
        crate::serial_println!(
            "[mouse] first IRQ12, vmmouse_active={}",
            super::vmmouse::is_active()
        );
    }

    // Try vmmouse first — if the backdoor has data, it handles the IRQ and
    // consumes the PS/2 byte. If the backdoor is empty (returns false),
    // fall through to standard PS/2 processing.
    if super::vmmouse::is_active() {
        if super::vmmouse::handle_irq() {
            crate::syscall::handlers::wake_compositor_if_blocked();
            return;
        }
        // Vmmouse backdoor empty — process as normal PS/2 mouse packet
    }

    let status = unsafe { crate::arch::x86::port::inb(0x64) };
    // Bit 0: Output Buffer Full — data is available
    // Bit 5: AUX data — byte is from mouse, not keyboard
    if status & 0x01 == 0 {
        return; // no data available (spurious IRQ)
    }
    if status & 0x20 == 0 {
        return; // Leave keyboard data in the shared controller for IRQ1.
    }
    let byte = unsafe { crate::arch::x86::port::inb(0x60) };
    handle_byte(byte);
}

/// Report-protocol devices keep independent button histories.
pub(crate) fn inject_relative(dx: i32, dy: i32, dz: i32, buttons_raw: u8, previous: &mut u8) {
    let new_buttons = MouseButtons {
        left: buttons_raw & 0x01 != 0,
        right: buttons_raw & 0x02 != 0,
        middle: buttons_raw & 0x04 != 0,
    };

    let old = core::mem::replace(previous, buttons_raw & 7);
    let buttons_changed = (buttons_raw & 0x07) != old;

    // Skip completely empty reports (no movement, no button change, no scroll)
    if dx == 0 && dy == 0 && dz == 0 && !buttons_changed {
        return;
    }

    // Boot splash: update HW cursor directly (lag-free)
    crate::drivers::gpu::splash_cursor_move(dx, dy);

    // Determine event type and push directly into the mouse buffer
    if dz != 0 {
        let mut buf = MOUSE_BUFFER.lock();
        if buf.len() < 256 {
            buf.push_back(MouseEvent {
                dx: 0,
                dy: 0,
                dz,
                buttons: new_buttons,
                event_type: MouseEventType::Scroll,
                output_id: OUTPUT_AGNOSTIC,
            });
        }
    }

    if buttons_changed {
        let is_down = (buttons_raw & 0x07) & !(old) != 0;
        let mut buf = MOUSE_BUFFER.lock();
        if buf.len() < 256 {
            buf.push_back(MouseEvent {
                dx,
                dy,
                dz: 0,
                buttons: new_buttons,
                event_type: if is_down {
                    MouseEventType::ButtonDown
                } else {
                    MouseEventType::ButtonUp
                },
                output_id: OUTPUT_AGNOSTIC,
            });
        }
    } else if dx != 0 || dy != 0 {
        let mut buf = MOUSE_BUFFER.lock();
        if buf.len() < 256 {
            buf.push_back(MouseEvent {
                dx,
                dy,
                dz: 0,
                buttons: new_buttons,
                event_type: MouseEventType::Move,
                output_id: OUTPUT_AGNOSTIC,
            });
        }
    }

    crate::syscall::handlers::wake_compositor_if_blocked();
}
