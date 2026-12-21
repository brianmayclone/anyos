//! Input device drivers for keyboard and mouse.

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
#[cfg(target_arch = "x86_64")]
pub mod vmmouse;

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

    static PROBE: AtomicU8 = AtomicU8::new(0);
    static SEEN: AtomicU8 = AtomicU8::new(0);
    static LAST_POLL: AtomicU32 = AtomicU32::new(0);

    pub fn set_probe_state(state: u8) {
        PROBE.store(state, Ordering::Release);
    }

    /// Installer diagnostics only. No key codes, counts or timestamps.
    pub fn diagnostics() -> u32 {
        u32::from(PROBE.load(Ordering::Acquire))
            | (u32::from(PORTS.load(Ordering::Acquire)) << 4)
            | (u32::from(SEEN.load(Ordering::Acquire)) << 6)
            | ((super::i2c_hid::is_available() as u32) << 8)
    }

    static PORTS: AtomicU8 = AtomicU8::new(0);
    static READING: AtomicBool = AtomicBool::new(false);

    pub fn enable(keyboard: bool, mouse: bool) {
        PORTS.store(keyboard as u8 | ((mouse as u8) << 1), Ordering::Release);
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
            if status & 0xc0 == 0 {
                if aux && ports & 2 != 0 {
                    SEEN.fetch_or(2, Ordering::Relaxed);
                    if super::vmmouse::is_active() && super::vmmouse::handle_irq() {
                        crate::syscall::handlers::wake_compositor_if_blocked();
                    } else {
                        super::mouse::handle_byte(data);
                    }
                } else if !aux && ports & 1 != 0 {
                    SEEN.fetch_or(1, Ordering::Relaxed);
                    super::keyboard::handle_scancode(data);
                }
            }
        }
        if ports & 1 != 0 {
            let byte = LEDS.lock().poll(status, crate::arch::x86::pit::get_ticks());
            if let Some(byte) = byte {
                unsafe { outb(0x60, byte) };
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
            service();
        }
    }
}
