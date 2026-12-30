// SPDX-License-Identifier: MIT
//! Host model for the set-1 decoder shared by PS/2 and USB HID.
//! rustc --edition=2021 --test tests/drivers/keyboard_locks.rs -o /tmp/keyboard_locks
#![allow(dead_code)]
extern crate alloc;

#[path = "../../kernel/src/drivers/input/keyboard.rs"]
mod keyboard;

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}

mod arch {
    pub mod hal {
        use std::sync::atomic::{AtomicU32, Ordering};
        pub static NOW: AtomicU32 = AtomicU32::new(0);
        pub fn timer_current_ticks() -> u32 { NOW.load(Ordering::Relaxed) }
    }
    pub mod x86 { pub mod acpi_pm { pub mod sleep { pub fn wake() -> bool { false } } } }
}

mod syscall { pub mod handlers { pub fn wake_compositor_if_blocked() {} } }
mod legacy {
    pub fn caps_lock(_: bool) {}
    pub fn num_lock(_: bool) {}
    pub fn watchdog() {}
    pub fn service() {}
}
mod layout {
    pub fn decimal_separator() -> char { '.' }
    pub fn translate(_: u8, _: bool, _: bool, _: bool) -> char { '\0' }
}
fn note_use() {}
#[macro_export]
macro_rules! serial_println { ($($arg:tt)*) => {} }

#[test]
fn scroll_lock_edges_and_break() {
    use keyboard::{handle_scancode as send, modifiers, program_code, read_event};
    assert!(!modifiers().scroll_lock);
    for (cycle, expected) in [(1, true), (2, false)] {
        send(0x46);
        send(0x46);
        arch::hal::NOW.store(cycle * 1000, std::sync::atomic::Ordering::Relaxed);
        keyboard::tick();
        send(0xc6);
        send(0xc6);
        for pressed in [true, false] {
            let event = read_event().unwrap();
            assert_eq!(program_code(&event), 0x46);
            assert_eq!(event.pressed, pressed);
            assert_eq!(event.modifiers.scroll_lock, expected);
        }
        assert!(!keyboard::has_event());
        for byte in [0xe0, 0x46, 0xe0, 0xc6] { send(byte); }
        for pressed in [true, false] {
            let event = read_event().unwrap();
            assert_eq!(program_code(&event), 0x246);
            assert_eq!(event.pressed, pressed);
            assert_eq!(event.modifiers.scroll_lock, expected);
        }
        assert!(!keyboard::has_event());
        assert_eq!(modifiers().scroll_lock, expected);
        assert!(modifiers().num_lock && !modifiers().caps_lock);
    }
}
