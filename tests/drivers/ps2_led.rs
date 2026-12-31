//! rustc --edition 2021 --test tests/drivers/ps2_led.rs
#![allow(dead_code)]
extern crate alloc;

#[path = "../../kernel/src/drivers/input/ps2_led.rs"]
mod ps2_led;
use ps2_led::State;

#[test]
fn ack_requires_a_clean_keyboard_byte_and_preserves_input() {
    let mut led = State::new();
    led.request(true);
    assert_eq!(led.poll(0, 0), Some(0xed));
    for status in [0x21, 0x41, 0x81, 0xff, 0] {
        assert!(!led.reply(status, 0xfa, 1));
        assert!(!led.reply(status, 0xfe, 1));
    }
    for scan in [0x1e, 0x9e, 0xe0, 0x3a, 0xba] {
        assert!(!led.reply(1, scan, 2));
    }
    assert_eq!(led.poll(0, 3), None);
    assert!(led.reply(1, 0xfa, 4));
    assert_eq!(led.poll(2, 5), None);
    assert_eq!(led.poll(1, 6), None);
    assert_eq!(led.poll(0, 7), Some(4));
    assert!(led.reply(1, 0xfa, 8));
    assert_eq!(led.poll(0, 9), None);
}

#[test]
fn retries_only_current_byte_twice_then_stops() {
    let mut led = State::new();
    led.request(false);
    for (base, expected) in [(0, 0xed), (4, 0)] {
        assert_eq!(led.poll(0, base + 1), Some(expected));
        for n in base + 2..=base + 3 {
            assert!(led.reply(1, 0xfe, n));
            assert_eq!(led.poll(0, n), Some(expected));
        }
        let reply = if expected == 0xed { 0xfa } else { 0xfe };
        assert!(led.reply(1, reply, base + 4));
    }
    assert_eq!(led.poll(0, 9), None);
    assert_eq!(led.poll(0, 400), None);
}

#[test]
fn watchdog_abandons_busy_controller_or_missing_reply_across_wrap() {
    for status in [0, 1, 2, 0xff] {
        let mut led = State::new();
        led.request(true);
        assert_eq!(
            led.poll(status, u32::MAX - 49),
            (status == 0).then_some(0xed)
        );
        assert_eq!(led.poll(0, 50), None);
        assert!(led.reply(1, 0xfa, 52));
        assert_eq!(led.poll(0, 53), None);
        led.request(false);
        assert_eq!(led.poll(0, 54), Some(0xed));
        assert!(led.reply(1, 0xfa, 55));
        assert_eq!(led.poll(0, 56), Some(0));
        assert_eq!(led.poll(0, 156), None);
        led.request(true);
        assert_eq!(led.poll(0, 157), Some(0xed));
    }
}

#[test]
fn late_ack_or_device_error_ends_exchange_without_payload() {
    for (tick, reply) in [(100, 0xfa), (101, 0xfe), (1, 0xfc), (1, 0xfd)] {
        let mut led = State::new();
        led.request(true);
        assert_eq!(led.poll(0, 0), Some(0xed));
        assert!(led.reply(1, reply, tick));
        assert_eq!(led.poll(0, tick), None);
    }
}

#[test]
fn both_lights_are_sent_together() {
    let mut led = State::new();
    led.request_num(true);
    led.request(true);
    assert_eq!(led.poll(0, 0), Some(0xed));
    assert!(led.reply(1, 0xfa, 1));
    assert_eq!(led.poll(0, 1), Some(6));
}

#[test]
fn latest_request_wins_after_current_payload() {
    let mut led = State::new();
    led.request(true);
    assert_eq!(led.poll(0, 0), Some(0xed));
    led.request(false);
    assert!(led.reply(1, 0xfa, 1));
    assert_eq!(led.poll(0, 1), Some(4));
    assert!(led.reply(1, 0xfa, 2));
    assert_eq!(led.poll(0, 2), Some(0xed));
    assert!(led.reply(1, 0xfa, 3));
    assert_eq!(led.poll(0, 3), Some(0));
    assert!(led.reply(1, 0xfa, 4));
    assert_eq!(led.poll(0, 4), None);
}

// Run the actual key decoder with a host-side LED request sink.
#[path = "../../kernel/src/drivers/input/keyboard.rs"]
mod keyboard;
#[macro_export]
macro_rules! serial_println {
    ($($t:tt)*) => {};
}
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
/// The driver has one state for all tests.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod accent {
    use crate::keyboard::KeyEvent;
    pub fn forget() {}
    pub fn press(_: &mut KeyEvent) -> Option<KeyEvent> { None }
    pub fn release(_: &mut KeyEvent) {}
}
fn note_use() {}
mod legacy {
    pub static REQUESTS: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());
    pub fn caps_lock(enabled: bool) {
        REQUESTS.lock().unwrap().push(enabled);
    }
    pub fn num_lock(_: bool) {}
    pub fn watchdog() {}
    pub fn service() {}
}
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            0
        }
    }
    pub mod x86 {
        pub mod acpi_pm {
            pub mod sleep {
                pub fn wake() -> bool {
                    false
                }
            }
        }
    }
}
mod syscall {
    pub mod handlers {
        pub fn wake_compositor_if_blocked() {}
    }
}
mod layout {
    pub fn decimal_separator() -> char {
        '.'
    }
    pub fn translate(_: u8, _: bool, _: bool, _: bool) -> char {
        '\0'
    }
}

#[test]
#[cfg(target_arch = "x86_64")]
fn repeated_make_does_not_toggle_or_enqueue_more_caps_events() {
    let _turn = TURN.lock().unwrap();
    for scan in [0x3a, 0x3a, 0x3a] {
        keyboard::handle_scancode(scan);
    }
    assert!(keyboard::modifiers().caps_lock);
    assert!(keyboard::read_event().unwrap().pressed);
    assert!(!keyboard::has_event());
    keyboard::handle_scancode(0xba);
    assert!(!keyboard::read_event().unwrap().pressed);
    keyboard::handle_scancode(0x3a);
    assert!(!keyboard::modifiers().caps_lock);
    assert_eq!(&*legacy::REQUESTS.lock().unwrap(), &[true, false]);
}

#[test]
fn late_enable_serializes_leds_and_requires_clean_ack() {
    let mut led = State::new();
    led.request(true);
    led.start_recovery(false, 0);
    assert_eq!(led.recovery_status(), 1);
    assert_eq!(led.poll_recovery(1, 1), None);
    assert_eq!(led.poll(1, 1), None);
    assert_eq!(led.poll_recovery(0, 2), Some((0x64, 0xae)));
    assert_eq!(led.poll(0, 2), None);
    assert_eq!(led.poll_recovery(0, 3), Some((0x60, 0xf4)));
    assert!(!led.reply(1, 0x1e, 4));
    assert!(!led.reply(0x21, 0xfa, 4));
    assert!(led.reply(1, 0xfa, 5));
    assert_eq!(led.recovery_status(), 2);
    assert_eq!(led.poll(0, 6), Some(0xed));
    led.start_recovery(false, 7);
    assert_eq!(led.recovery_status(), 2);
}

#[test]
fn late_enable_skips_existing_input_or_prior_led_transaction() {
    let mut led = State::new();
    led.start_recovery(true, 0);
    assert_eq!(led.recovery_status(), 4);
    assert_eq!(led.poll_recovery(0, 1), None);
    let mut led = State::new();
    led.request(false);
    assert_eq!(led.poll(0, 0), Some(0xed));
    led.start_recovery(false, 1);
    assert_eq!(led.recovery_status(), 4);
}

#[test]
fn late_enable_times_out_or_rejects_without_sending_further_commands() {
    for reply in [None, Some(0xfe), Some(0xfc)] {
        let mut led = State::new();
        led.start_recovery(false, u32::MAX - 50);
        assert_eq!(led.poll_recovery(0, u32::MAX - 49), Some((0x64, 0xae)));
        assert_eq!(led.poll_recovery(0, u32::MAX - 48), Some((0x60, 0xf4)));
        if let Some(reply) = reply {
            assert!(led.reply(1, reply, u32::MAX - 47));
        }
        assert_eq!(led.poll_recovery(0, 50), None);
        assert_eq!(led.recovery_status(), 3);
        led.request(true);
        assert!(led.reply(1, 0xfa, 51));
        assert_eq!(led.poll(0, 52), None);
    }
}

#[test]
#[cfg(target_arch = "x86_64")]
fn pause_and_wrapped_cursor_keys_change_no_state() {
    let _turn = TURN.lock().unwrap();
    while keyboard::read_event().is_some() {}
    let before = keyboard::modifiers();
    for byte in [0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5] {
        keyboard::handle_scancode(byte);
    }
    assert!(!keyboard::has_event());
    assert_eq!(keyboard::modifiers().num_lock, before.num_lock);
    assert!(!keyboard::modifiers().ctrl);
    // Home as sent with the Num Lock light on
    for byte in [0xe0, 0x2a, 0xe0, 0x47, 0xe0, 0xc7, 0xe0, 0xaa] {
        keyboard::handle_scancode(byte);
    }
    for _ in 0..2 {
        assert_eq!(keyboard::read_event().unwrap().key, keyboard::Key::Home);
    }
    assert!(!keyboard::has_event());
    // A held Num Lock key switches once.
    for byte in [0x45, 0x45, 0xc5] {
        keyboard::handle_scancode(byte);
    }
    assert_eq!(keyboard::modifiers().num_lock, !before.num_lock);
    keyboard::handle_scancode(0x45);
    keyboard::handle_scancode(0xc5);
    while keyboard::read_event().is_some() {}
}
