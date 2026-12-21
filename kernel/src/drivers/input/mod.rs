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
pub mod vmmouse;

#[cfg(target_arch = "x86_64")]
pub(crate) mod legacy {
    use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use crate::arch::x86::port::inb;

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
        for _ in 0..16 {
            let status = unsafe { inb(0x64) };
            if status == 0xff || status & 1 == 0 {
                break;
            }
            let aux = status & 0x20 != 0;
            let data = unsafe { inb(0x60) };
            if status & 0xc0 == 0 {
                if aux && ports & 2 != 0 {
                    if super::vmmouse::is_active() && super::vmmouse::handle_irq() {
                        crate::syscall::handlers::wake_compositor_if_blocked();
                    } else {
                        super::mouse::handle_byte(data);
                    }
                } else if !aux && ports & 1 != 0 {
                    super::keyboard::handle_scancode(data);
                }
            }
        }
        READING.store(false, Ordering::Release);
    }

    pub fn watchdog() {
        if PORTS.load(Ordering::Relaxed) != 0
            && crate::arch::x86::pit::TICK_COUNT.load(Ordering::Relaxed) & 15 == 0
        {
            service();
        }
    }
}
