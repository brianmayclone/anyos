//! VirtIO Input driver over MMIO transport for ARM64.
//!
//! Handles VirtIO keyboard and mouse devices (DeviceID = 18).
//! Uses Linux evdev-compatible event format (EV_KEY, EV_REL, EV_ABS).
//! Stores events in ring buffers accessible by the compositor/shell.

use crate::arch::hal::device::{read_register, write_register};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::memory::physical;
use crate::memory::FRAME_SIZE;
use crate::sync::spinlock::Spinlock;

use super::virtqueue::{VirtQueue, VRING_DESC_F_WRITE};
use super::VirtioMmioDevice;

// ---------------------------------------------------------------------------
// VirtIO Input Config Select values (Spec 5.8.2)
// ---------------------------------------------------------------------------

const VIRTIO_INPUT_CFG_ID_NAME: u8 = 0x01;
const VIRTIO_INPUT_CFG_EV_BITS: u8 = 0x11;

// ---------------------------------------------------------------------------
// Linux evdev event types
// ---------------------------------------------------------------------------

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const EV_ABS: u16 = 0x03;

// Relative axes (mouse)
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_WHEEL: u16 = 0x08;

// Absolute axes (tablet/touchscreen)
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;

// ---------------------------------------------------------------------------
// VirtIO Input Event (8 bytes, matches spec 5.8.6)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VirtioInputEvent {
    pub type_: u16,
    pub code: u16,
    pub value: u32,
}

// ---------------------------------------------------------------------------
// Event Buffers (ring buffers for keyboard and mouse events)
// ---------------------------------------------------------------------------

const KEY_BUF_SIZE: usize = 256;
const MOUSE_BUF_SIZE: usize = 256;

/// Mouse event: relative movement, button change, scroll, or absolute move.
#[derive(Clone, Copy, Default)]
pub struct MouseEvent {
    pub dx: i32,
    pub dy: i32,
    pub dz: i32,
    pub buttons: u8,
    pub event_type: MouseEventType,
}

#[derive(Clone, Copy, Default)]
pub enum MouseEventType {
    #[default]
    Move,
    ButtonDown,
    ButtonUp,
    Scroll,
    MoveAbsolute,
}

static MOUSE_BUF: Spinlock<MouseRingBuf> = Spinlock::new(MouseRingBuf::new());

struct MouseRingBuf {
    buf: [MouseEvent; MOUSE_BUF_SIZE],
    head: usize,
    tail: usize,
}

impl MouseRingBuf {
    const fn new() -> Self {
        MouseRingBuf {
            buf: [MouseEvent {
                dx: 0,
                dy: 0,
                dz: 0,
                buttons: 0,
                event_type: MouseEventType::Move,
            }; MOUSE_BUF_SIZE],
            head: 0,
            tail: 0,
        }
    }
    fn push(&mut self, ev: MouseEvent) {
        let next = (self.head + 1) % MOUSE_BUF_SIZE;
        if next != self.tail {
            self.buf[self.head] = ev;
            self.head = next;
        }
    }
    fn pop(&mut self) -> Option<MouseEvent> {
        if self.head == self.tail {
            return None;
        }
        let ev = self.buf[self.tail];
        self.tail = (self.tail + 1) % MOUSE_BUF_SIZE;
        Some(ev)
    }
}

// ---------------------------------------------------------------------------
// Input device state
// ---------------------------------------------------------------------------

static MOUSE_BUTTONS: AtomicU32 = AtomicU32::new(0);
static ABS_POS_X: AtomicU32 = AtomicU32::new(0);
static ABS_POS_Y: AtomicU32 = AtomicU32::new(0);

static INPUT_COUNT: AtomicU32 = AtomicU32::new(0);
static INITIALIZED: AtomicBool = AtomicBool::new(false);

struct VirtioInput {
    base: usize,
    eventq: VirtQueue,
    /// Physical address of the event buffer page.
    event_buf_phys: u64,
    event_buf_virt: usize,
    /// Number of pre-posted event buffers.
    num_events: u16,
    /// Device name / classification for logging.
    is_keyboard: bool,
}

// We support up to 4 input devices (keyboard, mouse, touchpad, etc.)
static INPUT_DEVICES: Spinlock<[Option<VirtioInput>; 4]> = Spinlock::new([None, None, None, None]);

#[inline]
fn phys_to_virt(phys: u64) -> usize {
    (phys + 0xFFFF_0000_4000_0000) as usize
}

// ---------------------------------------------------------------------------
// Initialization
// ---------------------------------------------------------------------------

/// Initialize a VirtIO input device.
pub fn init(dev: &VirtioMmioDevice) {
    // Feature negotiation
    if dev.init_device(0).is_none() {
        crate::serial_verbose_println!("  virtio-input: feature negotiation failed");
        return;
    }

    // Read device name from config and classify keyboard vs pointer.
    dev.write_config_u8(0, VIRTIO_INPUT_CFG_ID_NAME); // select
    dev.write_config_u8(1, 0); // subsel
    let size = dev.read_config_u8(2) as u32;
    let is_keyboard = if size > 0 {
        let mut name = [0u8; 64];
        let name_len = (size as usize).min(name.len().saturating_sub(1));
        for (i, slot) in name.iter_mut().enumerate().take(name_len) {
            *slot = dev.read_config_u8(8 + i);
            if slot.is_ascii_uppercase() {
                *slot = slot.to_ascii_lowercase();
            }
        }
        let text = core::str::from_utf8(&name[..name_len]).unwrap_or("");
        text.contains("keyboard") || text.contains("kbd")
    } else {
        false
    };

    let kind = if is_keyboard {
        "keyboard"
    } else {
        "mouse/pointer"
    };

    // Set up eventq (queue 0)
    let eventq = match VirtQueue::new(0, 64) {
        Some(q) => q,
        None => {
            crate::serial_verbose_println!("  virtio-input({}): failed to allocate eventq", kind);
            return;
        }
    };

    let (desc_phys, avail_phys, used_phys) = eventq.phys_addrs();
    if !dev.setup_queue_raw(0, 64, desc_phys, avail_phys, used_phys) {
        crate::serial_verbose_println!("  virtio-input({}): failed to setup eventq", kind);
        return;
    }

    // Allocate event buffer (one page = many 8-byte events)
    let event_frame = match physical::alloc_frame() {
        Some(f) => f,
        None => return,
    };
    let event_buf_phys = event_frame.0;
    let event_buf_virt = phys_to_virt(event_buf_phys);
    unsafe {
        ptr::write_bytes(event_buf_virt as *mut u8, 0, FRAME_SIZE);
    }

    let mut input = VirtioInput {
        base: dev.base(),
        eventq,
        event_buf_phys,
        event_buf_virt,
        num_events: 0,
        is_keyboard,
    };

    // Pre-post event buffers to the eventq
    let event_size = core::mem::size_of::<VirtioInputEvent>() as u32;
    let max_events = (FRAME_SIZE / event_size as usize).min(64) as u16;
    for i in 0..max_events {
        let offset = i as u64 * event_size as u64;
        let phys = event_buf_phys + offset;
        if input
            .eventq
            .push_buf(phys, event_size, VRING_DESC_F_WRITE)
            .is_none()
        {
            break;
        }
        input.num_events += 1;
    }

    dev.driver_ok();

    // Register IRQ handler
    let irq = dev.irq();
    let idx = INPUT_COUNT.load(Ordering::Relaxed) as usize;
    crate::arch::arm64::gic::enable_irq(irq);
    crate::arch::arm64::exceptions::register_irq(irq, input_irq_handler);

    // Store device
    let mut devices = INPUT_DEVICES.lock();
    if idx < 4 {
        devices[idx] = Some(input);
        INPUT_COUNT.store((idx + 1) as u32, Ordering::Relaxed);
    }

    INITIALIZED.store(true, Ordering::Relaxed);
    crate::serial_verbose_println!(
        "  virtio-input({}): initialized, {} event buffers, IRQ {}",
        kind,
        max_events,
        irq
    );
}

// ---------------------------------------------------------------------------
// IRQ Handler
// ---------------------------------------------------------------------------

/// IRQ handler for all VirtIO input devices.
fn input_irq_handler() {
    let mut devices = INPUT_DEVICES.lock();
    let count = INPUT_COUNT.load(Ordering::Relaxed) as usize;

    for i in 0..count {
        if let Some(ref mut dev) = devices[i] {
            // Acknowledge interrupt
            let base = dev.base;
            let status = unsafe { read_register((base + 0x060) as *const u32) };
            if status == 0 {
                continue;
            }
            unsafe {
                write_register((base + 0x064) as *mut u32, status);
            }

            // Process completed events
            while let Some((desc_idx, _len)) = dev.eventq.pop_used() {
                let event_offset = desc_idx as usize * core::mem::size_of::<VirtioInputEvent>();
                if event_offset + 8 <= FRAME_SIZE {
                    let event = unsafe {
                        ptr::read_volatile(
                            (dev.event_buf_virt + event_offset) as *const VirtioInputEvent,
                        )
                    };
                    process_event(&event, dev.is_keyboard);
                }

                // Re-post the buffer
                let phys = dev.event_buf_phys + desc_idx as u64 * 8;
                dev.eventq.push_buf(phys, 8, VRING_DESC_F_WRITE);
            }

            // Notify device that we re-posted buffers
            unsafe {
                write_register((base + 0x050) as *mut u32, 0);
            }
        }
    }
}

/// Process a single evdev event.
fn process_event(event: &VirtioInputEvent, is_keyboard: bool) {
    match event.type_ {
        EV_KEY => {
            if is_keyboard {
                inject_keyboard_event(event.code, event.value);
            } else {
                // Mouse button (BTN_LEFT=0x110, BTN_RIGHT=0x111, BTN_MIDDLE=0x112)
                let btn = match event.code {
                    0x110 => 1u8, // Left
                    0x111 => 2u8, // Right
                    0x112 => 4u8, // Middle
                    _ => 0,
                };
                if btn != 0 {
                    let down = event.value != 0;
                    if down {
                        MOUSE_BUTTONS.fetch_or(btn as u32, Ordering::Relaxed);
                    } else {
                        MOUSE_BUTTONS.fetch_and(!(btn as u32), Ordering::Relaxed);
                    }
                    let buttons = MOUSE_BUTTONS.load(Ordering::Relaxed) as u8;
                    MOUSE_BUF.lock().push(MouseEvent {
                        dx: 0,
                        dy: 0,
                        dz: 0,
                        buttons,
                        event_type: if down {
                            MouseEventType::ButtonDown
                        } else {
                            MouseEventType::ButtonUp
                        },
                    });
                }
            }
        }
        EV_REL => match event.code {
            REL_X => {
                let dx = event.value as i32;
                MOUSE_BUF.lock().push(MouseEvent {
                    dx,
                    dy: 0,
                    dz: 0,
                    buttons: MOUSE_BUTTONS.load(Ordering::Relaxed) as u8,
                    event_type: MouseEventType::Move,
                });
            }
            REL_Y => {
                let dy = event.value as i32;
                MOUSE_BUF.lock().push(MouseEvent {
                    dx: 0,
                    dy,
                    dz: 0,
                    buttons: MOUSE_BUTTONS.load(Ordering::Relaxed) as u8,
                    event_type: MouseEventType::Move,
                });
            }
            REL_WHEEL => {
                let dz = -(event.value as i32);
                MOUSE_BUF.lock().push(MouseEvent {
                    dx: 0,
                    dy: 0,
                    dz,
                    buttons: MOUSE_BUTTONS.load(Ordering::Relaxed) as u8,
                    event_type: MouseEventType::Scroll,
                });
            }
            _ => {}
        },
        EV_ABS => match event.code {
            ABS_X => {
                ABS_POS_X.store(event.value, Ordering::Relaxed);
            }
            ABS_Y => {
                ABS_POS_Y.store(event.value, Ordering::Relaxed);
            }
            _ => {}
        },
        EV_SYN => {
            let x = ABS_POS_X.load(Ordering::Relaxed);
            let y = ABS_POS_Y.load(Ordering::Relaxed);
            if x != 0 || y != 0 {
                MOUSE_BUF.lock().push(MouseEvent {
                    dx: x as i32,
                    dy: y as i32,
                    dz: 0,
                    buttons: MOUSE_BUTTONS.load(Ordering::Relaxed) as u8,
                    event_type: MouseEventType::MoveAbsolute,
                });
            }
        }
        _ => {}
    }
}

fn evdev_key_to_scancode(code: u16) -> Option<(u8, bool)> {
    match code {
        1..=88 => Some((code as u8, false)),
        96 => Some((0x1C, true)),  // keypad enter
        97 => Some((0x1D, true)),  // right ctrl
        98 => Some((0x35, true)),  // keypad /
        100 => Some((0x38, true)), // right alt / AltGr
        102 => Some((0x47, true)), // home
        103 => Some((0x48, true)), // up
        104 => Some((0x49, true)), // page up
        105 => Some((0x4B, true)), // left
        106 => Some((0x4D, true)), // right
        107 => Some((0x4F, true)), // end
        108 => Some((0x50, true)), // down
        109 => Some((0x51, true)), // page down
        110 => Some((0x52, true)), // insert
        111 => Some((0x53, true)), // delete
        113 => Some((0x20, true)), // mute
        114 => Some((0x2E, true)), // volume down
        115 => Some((0x30, true)), // volume up
        125 => Some((0x5B, true)), // left super
        126 => Some((0x5C, true)), // right super
        127 => Some((0x5D, true)), // menu
        _ => None,
    }
}

fn inject_keyboard_event(code: u16, value: u32) {
    if value == 2 {
        return;
    }
    let Some((scancode, needs_e0)) = evdev_key_to_scancode(code) else {
        return;
    };
    if needs_e0 {
        crate::drivers::input::keyboard::handle_scancode(0xE0);
    }
    let encoded = if value != 0 {
        scancode
    } else {
        scancode | 0x80
    };
    crate::drivers::input::keyboard::handle_scancode(encoded);
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Pop the next mouse event, if any.
pub fn pop_mouse_event() -> Option<MouseEvent> {
    MOUSE_BUF.lock().pop()
}

/// Check if VirtIO input is initialized.
pub fn is_available() -> bool {
    INITIALIZED.load(Ordering::Relaxed)
}

/// Get the number of initialized input devices.
pub fn device_count() -> u32 {
    INPUT_COUNT.load(Ordering::Relaxed)
}

/// USB HID uses the same event queue as the VirtIO pointer.
pub(crate) fn inject_absolute(x: i32, y: i32, buttons: u8) {
    MOUSE_BUF.lock().push(MouseEvent {
        dx: x, dy: y, dz: 0, buttons, event_type: MouseEventType::MoveAbsolute,
    });
}

pub(crate) fn inject_relative(dx: i32, dy: i32, dz: i32, buttons: u8, previous: &mut u8) {
    let mut queue = MOUSE_BUF.lock();
    if dx != 0 || dy != 0 {
        queue.push(MouseEvent { dx, dy, dz: 0, buttons, event_type: MouseEventType::Move });
    }
    for bit in [1, 2, 4] {
        if (*previous ^ buttons) & bit != 0 {
            *previous ^= bit;
            let event_type = if buttons & bit != 0 {
                MouseEventType::ButtonDown
            } else {
                MouseEventType::ButtonUp
            };
            queue.push(MouseEvent { dx: 0, dy: 0, dz: 0, buttons: *previous, event_type });
        }
    }
    if dz != 0 {
        queue.push(MouseEvent { dx: 0, dy: 0, dz, buttons, event_type: MouseEventType::Scroll });
    }
}
