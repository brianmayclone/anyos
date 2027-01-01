//! Keyboard driver with scancode set 1 to keycode translation.
//!
//! Processes raw scancodes (from PS/2 IRQ1 or USB-HID) into [`KeyEvent`]s with
//! modifier tracking (Shift, Ctrl, Alt, AltGr, CapsLock) and buffers up to 256
//! events for consumption by the compositor.
//!
//! Character translation is delegated to the [`super::layout`] module, making
//! this driver device-agnostic — both PS/2 and USB-HID feed scancodes here.

use crate::sync::spinlock::Spinlock;
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Keyboard event
#[derive(Debug, Clone, Copy)]
pub struct KeyEvent {
    pub scancode: u8,
    pub key: Key,
    pub pressed: bool,
    pub modifiers: Modifiers,
}

/// Logical key identifiers translated from scancodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Space,
    Up,
    Down,
    Left,
    Right,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    CapsLock,
    NumLock,
    ScrollLock,
    Break,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    LeftSuper,
    RightSuper,
    Unknown,
}

/// State of keyboard modifier keys.
#[derive(Debug, Clone, Copy, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub altgr: bool,
    pub caps_lock: bool,
    /// The number pad enters digits. On from the start.
    pub num_lock: bool,
    pub scroll_lock: bool,
}

/// Ring buffer of pending keyboard events.
static KEY_BUFFER: Spinlock<VecDeque<KeyEvent>> = Spinlock::new(VecDeque::new());
static MODIFIERS: Spinlock<Modifiers> = Spinlock::new(Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    altgr: false,
    caps_lock: false,
    num_lock: true,
    scroll_lock: false,
});

// Serialized by MODIFIERS. Caps Lock is edge-triggered even when the
// controller repeats its make code while the key is held.
static CAPS_DOWN: AtomicBool = AtomicBool::new(false);
static SCROLL_DOWN: AtomicBool = AtomicBool::new(false);
static NUM_DOWN: AtomicBool = AtomicBool::new(false);
/// Bytes left of the Pause key: E1 1D 45, then E1 9D C5. They look like Ctrl
/// and Num Lock.
static PAUSE_LEFT: AtomicU8 = AtomicU8::new(0);

/// E0 prefix state — persists across IRQ calls.
/// PS/2 sends 0xE0 as a separate byte on one IRQ, then the actual scancode next.
static E0_PENDING: Spinlock<bool> = Spinlock::new(false);

// ─── Key-repeat state ─────────────────────────────────────────────────────────
// Typematic repeat: 500 ms initial delay, then 30 ms repeat interval (1000 Hz ticks).
const REPEAT_DELAY_TICKS: u32 = 500;
const REPEAT_INTERVAL_TICKS: u32 = 30;

/// The currently held-down key (if any) and the tick it was pressed.
struct RepeatState {
    event: Option<KeyEvent>,
    scancode: u8, // of the key itself, `event` may tell another one
    pressed_at: u32,  // tick when key was first pressed
    next_repeat: u32, // tick when next repeat fires
}

static REPEAT: Spinlock<RepeatState> = Spinlock::new(RepeatState {
    event: None,
    scancode: 0,
    pressed_at: 0,
    next_repeat: 0,
});

/// The character a key of the number pad enters. With Num Lock off or Shift
/// held the digits are cursor keys.
fn keypad_char(scancode: u8, is_e0: bool, mods: &Modifiers) -> Option<char> {
    if is_e0 {
        return (scancode == 0x35).then_some('/');
    }
    match scancode {
        0x37 => return Some('*'),
        0x4A => return Some('-'),
        0x4E => return Some('+'),
        _ => {}
    }
    if !mods.num_lock || mods.shift {
        return None;
    }
    Some(match scancode {
        0x47..=0x49 => (b'7' + scancode - 0x47) as char,
        0x4B..=0x4D => (b'4' + scancode - 0x4B) as char,
        0x4F..=0x51 => (b'1' + scancode - 0x4F) as char,
        0x52 => '0',
        0x53 => super::layout::decimal_separator(),
        _ => return None,
    })
}

/// The code of a key for programs. Digits of the number pad share theirs with
/// the cursor keys and get their own above 0x200.
pub fn program_code(event: &KeyEvent) -> u32 {
    match event.key {
        Key::Break => 0x246, // E0 46 shares its low byte with Scroll Lock.
        Key::VolumeUp => 0x130,
        Key::VolumeDown => 0x12E,
        Key::VolumeMute => 0x120,
        Key::LeftSuper => 0x15B,
        Key::RightSuper => 0x15C,
        Key::Char(_) if matches!(event.scancode, 0x47..=0x49 | 0x4B..=0x4D | 0x4F..=0x53) => {
            0x200 | u32::from(event.scancode)
        }
        _ => u32::from(event.scancode),
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_keypad(ctx: &mut crate::kunit::TestContext) {
    use super::layout::{get_layout, set_layout, LayoutId};
    let on = Modifiers { num_lock: true, ..Default::default() };
    let off = Modifiers::default();
    let shift = Modifiers { shift: true, ..on };
    let layout = get_layout();
    set_layout(LayoutId::DeDe);
    for (code, c) in [(0x47, '7'), (0x49, '9'), (0x4C, '5'), (0x4F, '1'), (0x51, '3'), (0x52, '0'), (0x53, ',')] {
        ctx.expect_true(scancode_to_key(code, false, &on) == Key::Char(c), "digit");
    }
    set_layout(LayoutId::UsQwerty);
    ctx.expect_true(scancode_to_key(0x53, false, &on) == Key::Char('.'), "decimal point");
    set_layout(layout);
    for mods in [&off, &shift] {
        ctx.expect_true(scancode_to_key(0x47, false, mods) == Key::Home, "cursor key");
        ctx.expect_true(scancode_to_key(0x53, false, mods) == Key::Delete, "delete");
        ctx.expect_true(scancode_to_key(0x4E, false, mods) == Key::Char('+'), "plus stays");
        ctx.expect_true(scancode_to_key(0x35, true, mods) == Key::Char('/'), "slash stays");
    }
    ctx.expect_true(scancode_to_key(0x47, true, &on) == Key::Home, "own key for Home");
    ctx.expect_true(scancode_to_key(0x1C, true, &on) == Key::Enter, "Enter");
    let event = |scancode, key| KeyEvent { scancode, key, pressed: true, modifiers: on };
    ctx.expect_eq(program_code(&event(0x47, Key::Char('7'))), 0x247, "digit code");
    ctx.expect_eq(program_code(&event(0x46, scancode_to_key(0x46, false, &on))), 0x46, "Scroll Lock code");
    ctx.expect_eq(program_code(&event(0x46, scancode_to_key(0x46, true, &on))), 0x246, "Break code");
    ctx.expect_eq(program_code(&event(0x47, Key::Home)), 0x47, "Home code");
    ctx.expect_eq(program_code(&event(0x4E, Key::Char('+'))), 0x4E, "plus code");
}

/// Translate a scancode to a Key, considering E0 prefix and modifiers.
fn scancode_to_key(scancode: u8, is_e0: bool, mods: &Modifiers) -> Key {
    if let Some(c) = keypad_char(scancode, is_e0, mods) {
        return Key::Char(c);
    }
    // E0-prefixed keys: navigation cluster, right modifiers
    if is_e0 {
        return match scancode {
            0x46 => Key::Break,
            0x48 => Key::Up,
            0x50 => Key::Down,
            0x4B => Key::Left,
            0x4D => Key::Right,
            0x47 => Key::Home,
            0x4F => Key::End,
            0x49 => Key::PageUp,
            0x51 => Key::PageDown,
            0x53 => Key::Delete,
            0x1C => Key::Enter,
            0x1D => Key::RightCtrl,
            0x38 => Key::RightAlt,
            0x30 => Key::VolumeUp,
            0x2E => Key::VolumeDown,
            0x20 => Key::VolumeMute,
            0x5B => Key::LeftSuper,
            0x5C => Key::RightSuper,
            _ => Key::Unknown,
        };
    }

    // Non-E0: special keys first
    match scancode {
        0x01 => Key::Escape,
        0x0E => Key::Backspace,
        0x0F => Key::Tab,
        0x1C => Key::Enter,
        0x1D => Key::LeftCtrl,
        0x2A => Key::LeftShift,
        0x36 => Key::RightShift,
        0x38 => Key::LeftAlt,
        0x39 => Key::Space,
        0x3A => Key::CapsLock,
        0x45 => Key::NumLock,
        0x46 => Key::ScrollLock,
        0x3B => Key::F1,
        0x3C => Key::F2,
        0x3D => Key::F3,
        0x3E => Key::F4,
        0x3F => Key::F5,
        0x40 => Key::F6,
        0x41 => Key::F7,
        0x42 => Key::F8,
        0x43 => Key::F9,
        0x44 => Key::F10,
        0x57 => Key::F11,
        0x58 => Key::F12,
        // Non-E0 nav keys (numpad when NumLock is off)
        0x47 => Key::Home,
        0x48 => Key::Up,
        0x49 => Key::PageUp,
        0x4B => Key::Left,
        0x4D => Key::Right,
        0x4F => Key::End,
        0x50 => Key::Down,
        0x51 => Key::PageDown,
        0x53 => Key::Delete,
        // Character keys: delegate to layout module
        code if code < 128 => {
            let ch = super::layout::translate(code, mods.shift, mods.altgr, mods.caps_lock);
            if ch != '\0' {
                Key::Char(ch)
            } else {
                Key::Unknown
            }
        }
        _ => Key::Unknown,
    }
}

/// Called from IRQ1 handler (or USB-HID driver) to process a keyboard scancode.
///
/// For extended keys, the PS/2 controller sends 0xE0 first (on a separate IRQ),
/// then the actual scancode. USB-HID also sends 0xE0 for Right Alt / Right Ctrl.
pub fn handle_scancode(scancode: u8) {
    if scancode == 0xE1 {
        PAUSE_LEFT.store(2, Ordering::Relaxed);
        return;
    }
    if PAUSE_LEFT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
        return;
    }
    // Check and consume E0 prefix
    let mut e0_lock = E0_PENDING.lock();
    if scancode == 0xE0 {
        *e0_lock = true;
        return;
    }
    let is_e0 = *e0_lock;
    *e0_lock = false;
    drop(e0_lock);
    handle_key(scancode, is_e0);
}

/// A whole key: its scancode, with bit 7 for the release, and whether E0 came
/// before it. For sources that know both at once. They must not share the
/// prefix with a keyboard whose bytes may arrive in between.
pub fn handle_key(scancode: u8, is_e0: bool) {
    let pressed = scancode & 0x80 == 0;
    let code = scancode & 0x7F;
    if is_e0 && matches!(code, 0x2A | 0x36) {
        // With its Num Lock light on, a keyboard wraps the cursor keys in
        // these. They are no Shift.
        return;
    }

    // Update modifier state
    let mut mods = MODIFIERS.lock();
    if is_e0 {
        match code {
            0x38 => mods.altgr = pressed, // E0 0x38 = Right Alt = AltGr
            0x1D => mods.ctrl = pressed,  // E0 0x1D = Right Ctrl
            _ => {}
        }
    } else {
        match code {
            0x2A => mods.shift = pressed, // Left Shift
            0x36 => mods.shift = pressed, // Right Shift
            0x1D => mods.ctrl = pressed,  // Left Ctrl
            0x38 => mods.alt = pressed,   // Left Alt (not AltGr)
            0x3A => {
                if CAPS_DOWN.swap(pressed, Ordering::Relaxed) == pressed {
                    return;
                }
                if pressed {
                    mods.caps_lock = !mods.caps_lock;
                    #[cfg(target_arch = "x86_64")]
                    super::legacy::caps_lock(mods.caps_lock);
                }
            }
            0x46 => {
                if SCROLL_DOWN.swap(pressed, Ordering::Relaxed) == pressed {
                    return;
                }
                if pressed {
                    mods.scroll_lock = !mods.scroll_lock;
                }
            }
            0x45 => {
                if NUM_DOWN.swap(pressed, Ordering::Relaxed) == pressed {
                    return;
                }
                if pressed {
                    mods.num_lock = !mods.num_lock;
                    #[cfg(target_arch = "x86_64")]
                    super::legacy::num_lock(mods.num_lock);
                }
            }
            _ => {}
        }
    }

    let key = scancode_to_key(code, is_e0, &mods);
    let modifiers = *mods;
    drop(mods);

    let mut event = KeyEvent {
        scancode: code,
        key,
        pressed,
        modifiers,
    };
    if pressed {
        super::note_use();
    }

    let is_modifier = matches!(
        key,
        Key::LeftShift
            | Key::RightShift
            | Key::LeftCtrl
            | Key::RightCtrl
            | Key::LeftAlt
            | Key::RightAlt
            | Key::LeftSuper
            | Key::RightSuper
            | Key::CapsLock
            | Key::NumLock
            | Key::ScrollLock
            | Key::Break
    );

    // Update key-repeat state and DROP hardware/firmware auto-repeat makes.
    //
    // Both PS/2 typematic and virtio `EV_KEY value=2` re-send make-codes while
    // a key is held (virtio's value=2 reaches us as a make-code via
    // deliver_keyboard). If we forwarded every one of those, a single held key
    // would flood input far faster than REPEAT_INTERVAL_TICKS. Instead we treat
    // a make for an already-held physical key (same scancode) as auto-repeat,
    // ignore it, and let tick() be the single repeat source at a consistent
    // rate. This must run BEFORE the buffer push so dropped repeats never reach
    // the compositor.
    let mut accent = None;
    {
        let mut rep = REPEAT.lock();
        if pressed {
            if !is_modifier {
                let already_held = rep.event.is_some() && rep.scancode == code;
                if already_held {
                    return;
                }
                accent = super::accent::press(&mut event);
                let now = crate::arch::hal::timer_current_ticks();
                rep.event = Some(event);
                rep.scancode = code;
                rep.pressed_at = now;
                rep.next_repeat = now.wrapping_add(REPEAT_DELAY_TICKS);
            } else if matches!(key, Key::LeftSuper | Key::RightSuper) {
                super::accent::forget(); // a shortcut follows
            }
        } else if rep.event.is_some() {
            // Match on the physical scancode only: the resolved key may differ
            // from press time if modifiers changed while the key was held, but
            // the release still belongs to the same physical key.
            if rep.scancode == code {
                rep.event = None;
            }
        }
        if !pressed && !is_modifier {
            super::accent::release(&mut event);
        }
    }

    #[cfg(target_arch = "x86_64")]
    if event.pressed && crate::arch::x86::acpi_pm::sleep::wake() {
        return;
    }
    {
        let mut buf = KEY_BUFFER.lock();
        if let Some(accent) = accent.filter(|_| buf.len() < 254) {
            buf.push_back(accent);
            buf.push_back(KeyEvent { pressed: false, ..accent });
        }
        if buf.len() < 256 {
            buf.push_back(event);
        }
    }

    // Wake compositor outside KEY_BUFFER lock to avoid lock ordering issues.
    crate::syscall::handlers::wake_compositor_if_blocked();
}

/// Read a key event from the buffer (non-blocking)
pub fn read_event() -> Option<KeyEvent> {
    KEY_BUFFER.lock().pop_front()
}

/// Check if there are pending key events
pub fn has_event() -> bool {
    !KEY_BUFFER.lock().is_empty()
}

/// Get current modifier state
pub fn modifiers() -> Modifiers {
    *MODIFIERS.lock()
}

/// Called once per timer tick to generate key-repeat events.
/// Should be called from the timer IRQ handler at TICK_HZ (1000 Hz).
pub fn tick() {
    #[cfg(target_arch = "x86_64")]
    super::legacy::watchdog();
    let mut rep = REPEAT.lock();
    let event = match rep.event {
        Some(e) => e,
        None => return,
    };
    let now = crate::arch::hal::timer_current_ticks();
    // Wrapping comparison: handles tick counter wrap-around
    if now.wrapping_sub(rep.next_repeat) < 0x8000_0000 {
        // Time reached — fire a repeat event
        rep.next_repeat = now.wrapping_add(REPEAT_INTERVAL_TICKS);
        drop(rep);
        {
            let mut buf = KEY_BUFFER.lock();
            if buf.len() < 256 {
                buf.push_back(event);
            }
        }
        crate::syscall::handlers::wake_compositor_if_blocked();
    }
}

#[cfg(target_arch = "x86_64")]
static IRQ1_SEEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[cfg(target_arch = "x86_64")]
pub(super) fn irq_seen() -> bool {
    IRQ1_SEEN.load(Ordering::Relaxed)
}

/// PS/2 keyboard IRQ handler (IRQ 1). Reads scancode from port 0x60.
pub fn irq_handler(_irq: u8) {
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = _irq;
        return;
    }

    // Debug: log first IRQ1
    #[cfg(target_arch = "x86_64")]
    if !IRQ1_SEEN.swap(true, Ordering::Relaxed) {
        crate::serial_println!("[kbd] first IRQ1");
    }

    #[cfg(target_arch = "x86_64")]
    super::legacy::service();
}
