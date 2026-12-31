//! rustc --edition 2021 --test tests/drivers/vmmouse.rs
#![allow(dead_code)]
#[macro_export]
macro_rules! serial_println { ($($arg:tt)*) => {let _ = format_args!($($arg)*);}; }
pub use serial_println as serial_verbose_println;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod arch {
    pub mod x86 {
        pub mod pit {
            pub const TICK_HZ: u32 = 1000;
            pub fn elapsed_100ns() -> u64 {
                0
            }
            pub fn get_ticks() -> u32 {
                0
            }
        }
    }
}
mod drivers {
    pub mod gpu {
        pub struct Screen;
        impl Screen {
            pub fn get_mode(&self) -> (u32, u32, u32, u32) {
                (800, 600, 0, 0)
            }
        }
        pub fn with_gpu<T>(f: impl FnOnce(&Screen) -> T) -> Option<T> {
            Some(f(&Screen))
        }
        pub fn splash_cursor_move(_: i32, _: i32) {}
    }
}
mod syscall {
    pub mod handlers {
        pub fn wake_compositor_if_blocked() {}
    }
}
#[path = "../../kernel/src/drivers/input/vmmouse.rs"]
mod vmmouse;
mod legacy {
    pub fn service() {}
}
fn note_use() {}
#[path = "../../drivers/input/synaptics.rs"]
pub mod synaptics;
#[path = "../../drivers/input/touch.rs"]
pub mod touch;
mod ps2 {
    pub use crate::synaptics;
}
#[path = "../../kernel/src/drivers/input/mouse.rs"]
mod mouse;
#[path = "../../kernel/src/drivers/input/pointer.rs"]
mod pointer;
use mouse::{inject_absolute_with_wheel, read_event, MouseButtons, MouseEventType::*};

#[test]
fn absolute_packet_order() {
    let up = MouseButtons::default();
    mouse::inject_absolute(12, 34, up);
    assert_eq!(read_event().unwrap().event_type, MoveAbsolute);
    assert!(!mouse::has_event());
    let down = MouseButtons { left: true, ..up };
    for (x, y, buttons, dz, transition) in [
        (458, 420, up, 0, None),
        (235, 421, up, 1, None),
        (458, 420, down, -1, Some(ButtonDown)),
        (235, 421, down, 0, None),
        (235, 421, up, 1, Some(ButtonUp)),
    ] {
        inject_absolute_with_wheel(x, y, buttons, dz);
        let pos = read_event().unwrap();
        assert_eq!(
            (pos.event_type, pos.dx, pos.dy, pos.dz, pos.buttons),
            (MoveAbsolute, x, y, 0, buttons)
        );
        if let Some(kind) = transition {
            let b = read_event().unwrap();
            assert_eq!(
                (b.event_type, b.dx, b.dy, b.dz, b.buttons),
                (kind, 0, 0, 0, buttons)
            );
        }
        if dz != 0 {
            let w = read_event().unwrap();
            assert_eq!((w.event_type, w.dz, w.buttons), (Scroll, dz, buttons));
        }
        assert!(!mouse::has_event());
    }
    for _ in 0..255 {
        mouse::inject_position(0, 0);
    }
    inject_absolute_with_wheel(235, 421, up, 1);
    for _ in 0..255 {
        assert_eq!(read_event().unwrap().dx, 0);
    }
    let last = read_event().unwrap();
    assert_eq!((last.event_type, last.dx), (MoveAbsolute, 235));
    assert!(!mouse::has_event());
}
