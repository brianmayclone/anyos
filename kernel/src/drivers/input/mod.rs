//! Input device drivers for keyboard and mouse.

pub mod accent;
#[cfg(target_arch = "x86_64")]
pub mod i2c_hid;
pub mod keyboard;
pub mod layout;
#[cfg(target_arch = "x86_64")]
pub mod mouse;
#[cfg(target_arch = "x86_64")]
pub(crate) mod pointer;
#[cfg(target_arch = "x86_64")]
pub(crate) mod ps2;
#[cfg(target_arch = "x86_64")]
mod ps2_led;
#[cfg(all(target_arch = "x86_64", feature = "smbus-touchpad"))]
pub(crate) mod smbus_pad;
#[cfg(target_arch = "x86_64")]
pub mod vmmouse;

/// Whether any device has sent a key or a movement. Setup needs to know if the
/// person in front of it can do anything at all.
static USED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
fn note_use() {
    use core::sync::atomic::Ordering::Relaxed;
    if !USED.load(Relaxed) {
        USED.store(true, Relaxed);
    }
}
#[cfg(target_arch = "x86_64")]
fn used(start_over: bool) -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    if start_over {
        USED.store(false, Relaxed);
    }
    USED.load(Relaxed)
}

#[cfg(target_arch = "x86_64")]
pub(crate) mod legacy {
    use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
    use crate::arch::x86::port::{inb, outb};
    use crate::sync::spinlock::Spinlock;
    use super::ps2_led::State;

    static LEDS: Spinlock<State> = Spinlock::new(State::new());

    pub(super) fn caps_lock(enabled: bool) {
        if PORTS.load(Ordering::Acquire) & 1 != 0 {
            LEDS.lock().request(enabled);
        }
    }

    /// The light stays as the firmware left it until the key is used. On some
    /// old notebooks it turns part of the letters into a number pad.
    pub(super) fn num_lock(enabled: bool) {
        if PORTS.load(Ordering::Acquire) & 1 != 0 {
            LEDS.lock().request_num(enabled);
        }
    }

    static LAST_POLL: AtomicU32 = AtomicU32::new(0);

    // Installer diagnostics. Never retain key values or timings.
    static LAST_STATUS: AtomicU8 = AtomicU8::new(0xff);
    static OBSERVED: AtomicU8 = AtomicU8::new(0);
    const POLLED: u8 = 1;
    const RECEIVED: u8 = 2;
    const BAD_STATUS: u8 = 4;
    const AUX_DISCARDED: u8 = 8;
    const SETUP_STARTED: u8 = 16;
    const SETUP_MAKE: u8 = 128;
    static LATE_ALLOWED: AtomicBool = AtomicBool::new(false);
    static LATE_REQUEST: AtomicBool = AtomicBool::new(false);

    pub fn request_late_enable(allowed: bool) {
        LATE_ALLOWED.store(allowed, Ordering::Release);
    }

    fn observe(flag: u8) {
        if OBSERVED.load(Ordering::Relaxed) & flag == 0 {
            OBSERVED.fetch_or(flag, Ordering::Relaxed);
        }
    }

    pub fn diagnostics() -> u32 {
        // The first installer query marks the start of the input test.
        // Ignore boot-menu key releases and controller replies.
        let seen = OBSERVED.fetch_or(SETUP_STARTED, Ordering::Relaxed);
        if seen & SETUP_STARTED == 0 && LATE_ALLOWED.load(Ordering::Acquire) {
            LATE_REQUEST.store(true, Ordering::Release);
            service();
        }
        (u32::from(LEDS.lock().recovery_status()) << 16)
            | (u32::from(LAST_STATUS.load(Ordering::Relaxed)) << 8)
            | u32::from(seen & (0x0f | SETUP_MAKE))
            | (u32::from(super::keyboard::irq_seen()) << 4)
            | (u32::from(PORTS.load(Ordering::Acquire)) << 5)
            | (u32::from(super::i2c_hid::found() || super::mouse::ps2_pad()) << 19)
            | (u32::from(super::i2c_hid::is_available() || super::mouse::ps2_pad()) << 20)
            | (u32::from(super::i2c_hid::moved() || super::mouse::ps2_in_use()) << 21)
            | (crate::drivers::usb::hid::connected() << 22)
            | (u32::from(super::used(seen & SETUP_STARTED == 0)) << 24)
    }

    static PORTS: AtomicU8 = AtomicU8::new(0);
    static READING: AtomicBool = AtomicBool::new(false);

    pub fn enable(keyboard: bool, mouse: bool) {
        PORTS.store(keyboard as u8 | ((mouse as u8) << 1), Ordering::Release);
    }

    /// Keep the ports to the caller, which talks to the devices itself.
    pub fn release() {
        enable(false, false);
        for _ in 0..1_000_000 {
            if !READING.load(Ordering::Acquire) { break; }
            core::hint::spin_loop();
        }
    }
    /// Has the keyboard or mouse sent anything but replies?
    pub fn received() -> bool {
        OBSERVED.load(Ordering::Relaxed) & RECEIVED != 0
    }

    // IRQ1 and IRQ12 share one output register. A delayed or missing edge
    // must not strand a byte from the other port at the front of the queue.
    pub fn service() {
        let ports = PORTS.load(Ordering::Acquire);
        if ports == 0 || READING.swap(true, Ordering::Acquire) {
            return;
        }
        let mut status = 0xff;
        for _ in 0..16 {
            status = unsafe { inb(0x64) };
            LAST_STATUS.store(status, Ordering::Relaxed);
            if status == 0xff || status & 1 == 0 {
                break;
            }
            let aux = status & 0x20 != 0;
            let data = unsafe { inb(0x60) };
            if ports & 1 != 0 && matches!(data, 0xfa | 0xfe | 0xfc | 0xfd)
                && LEDS.lock().reply(status, data, crate::arch::x86::pit::get_ticks())
            {
                continue;
            }
            if status & 0xc0 != 0 {
                observe(BAD_STATUS);
            } else if aux && ports & 2 == 0 {
                observe(AUX_DISCARDED);
            } else {
                if aux && ports & 2 != 0 {
                    let filler = super::vmmouse::is_active() && {
                        let delivered = super::vmmouse::handle_irq();
                        if delivered {
                            crate::syscall::handlers::wake_compositor_if_blocked();
                        }
                        super::vmmouse::is_filler(delivered)
                    };
                    if filler {
                        super::mouse::drop_partial_packet();
                    } else {
                        super::mouse::handle_byte(data);
                    }
                } else if !aux && ports & 1 != 0 {
                    if !matches!(data, 0 | 0xfa | 0xfe | 0xfc | 0xfd | 0xff) {
                        observe(RECEIVED);
                        if data < 0x80 && OBSERVED.load(Ordering::Relaxed) & SETUP_STARTED != 0 {
                            observe(SETUP_MAKE);
                        }
                    }
                    super::keyboard::handle_scancode(data);
                }
            }
        }
        if ports & 1 != 0 {
            let now = crate::arch::x86::pit::get_ticks();
            let action = {
                let mut leds = LEDS.lock();
                if LATE_REQUEST.swap(false, Ordering::AcqRel) {
                    leds.start_recovery(OBSERVED.load(Ordering::Relaxed) & RECEIVED != 0, now);
                }
                leds.poll_recovery(status, now)
                    .or_else(|| leds.poll(status, now).map(|byte| (0x60, byte)))
            };
            if let Some((port, byte)) = action {
                unsafe { outb(port, byte) };
            }
        }
        READING.store(false, Ordering::Release);
    }

    pub fn watchdog() {
        if PORTS.load(Ordering::Relaxed) == 0 { return; }
        // The legacy PIT may stop or never deliver an IRQ on a notebook.
        // Rate-limit both timer paths against the same monotonic clock.
        let now = crate::arch::x86::pit::get_ticks();
        let last = LAST_POLL.load(Ordering::Relaxed);
        if now.wrapping_sub(last) >= 8 && LAST_POLL.compare_exchange(
            last, now, Ordering::Relaxed, Ordering::Relaxed,
        ).is_ok() {
            observe(POLLED);
            service();
        }
    }
}
