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
mod accent {
    use crate::keyboard::KeyEvent;
    pub fn forget() {}
    pub fn press(_: &mut KeyEvent) -> Option<KeyEvent> { None }
    pub fn release(_: &mut KeyEvent) {}
}
fn note_use() {}
#[macro_export]
macro_rules! serial_println { ($($arg:tt)*) => {} }

#[test]
fn lock_key_edges_and_break() {
    whole_keys_leave_the_prefix_alone();
    use keyboard::{handle_scancode as send, modifiers, program_code, read_event};
    // Keep the cases in one test because they share the driver queue.
    for scan in [0x3a, 0x45] {
        for cycle in 1..=2 {
            send(scan);
            send(scan);
            arch::hal::NOW.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
            keyboard::tick();
            send(scan | 0x80);
            send(scan | 0x80);
            for pressed in [true, false] {
                let event = read_event().unwrap();
                assert_eq!(program_code(&event), scan as u32);
                assert_eq!(event.pressed, pressed);
                assert_eq!(event.modifiers.caps_lock, scan == 0x3a && cycle == 1);
                assert_eq!(event.modifiers.num_lock, scan != 0x45 || cycle == 2);
                assert!(!event.modifiers.scroll_lock);
            }
            assert!(!keyboard::has_event());
        }
    }
    assert!(!modifiers().scroll_lock);
    for expected in [true, false] {
        send(0x46);
        send(0x46);
        arch::hal::NOW.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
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

/// Keys of the firmware come from another CPU, between two bytes of the
/// keyboard. Part of the test above, for the same queue.
fn whole_keys_leave_the_prefix_alone() {
    use keyboard::{handle_key, handle_scancode as send, program_code, read_event};
    let took = |expected: &[(u32, bool)]| {
        for (code, pressed) in expected {
            let event = read_event().unwrap();
            assert_eq!((program_code(&event), event.pressed), (*code, *pressed));
        }
        assert!(!keyboard::has_event());
    };
    // E0 of the cursor key, then volume up of the firmware, then the rest
    send(0xe0);
    handle_key(0x30, true);
    handle_key(0xb0, true);
    send(0x48);
    send(0xe0);
    send(0xc8);
    took(&[(0x130, true), (0x130, false), (0x48, true), (0x48, false)]);
    // The firmware key without a prefix does not take one either.
    send(0xe0);
    handle_key(0x3b, false);
    handle_key(0xbb, false);
    send(0x48);
    send(0xe0);
    send(0xc8);
    took(&[(0x3b, true), (0x3b, false), (0x48, true), (0x48, false)]);
    // Nor do the two bytes after E1 of the Pause key swallow it.
    send(0xe1);
    handle_key(0x30, true);
    handle_key(0xb0, true);
    send(0x1d);
    send(0x45);
    send(0x1e);
    send(0x9e);
    took(&[(0x130, true), (0x130, false), (0x1e, true), (0x1e, false)]);
}
