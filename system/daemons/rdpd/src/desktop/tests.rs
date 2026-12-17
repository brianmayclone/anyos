//! rustc --edition 2021 --test system/daemons/rdpd/src/desktop/tests.rs
//! Actual input and desktop code, with in-memory screenshot and IPC syscalls.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;

#[path = "../desktop.rs"]
mod desktop;
#[path = "../protocol.rs"]
mod wire;

use desktop::Desktop;
use protocol::{Input, Link, Session};
use std::cell::{Cell, RefCell};

const TOKEN: u32 = 0x0001_0007;
const W: usize = 131;
const H: usize = 67;

thread_local! {
    static SCREEN: RefCell<Vec<u32>> = RefCell::new(vec![0;W*H]);
    static SIZE: Cell<[u32;3]> = Cell::new([W as u32, H as u32, 800]);
    static LOGGED_IN: Cell<Option<u32>> = Cell::new(Some(TOKEN));
    static EXPIRE: Cell<bool> = Cell::new(false);
    static MESSAGES: RefCell<Vec<[u32;5]>> = RefCell::new(Vec::new());
    static LAYOUT: Cell<u32> = Cell::new(0);
}
mod process {
    pub fn desktop_session() -> Option<u32> {
        super::LOGGED_IN.get()
    }
}
mod sys {
    use super::*;
    pub fn capture_screen(buf: &mut [u32], info: &mut [u32; 3]) -> bool {
        *info = SIZE.get();
        if buf.is_empty() {
            return false;
        }
        SCREEN.with_borrow(|pixels| buf.copy_from_slice(pixels));
        if EXPIRE.get() {
            LOGGED_IN.set(None);
        }
        true
    }
}
mod ipc {
    pub fn evt_chan_create(_: &str) -> u32 {
        55
    }
    pub fn evt_chan_emit(channel: u32, msg: &[u32; 5]) {
        assert_eq!(channel, 55);
        super::MESSAGES.with_borrow_mut(|v| v.push(*msg));
    }
}
mod kbd {
    pub fn get_layout() -> u32 {
        super::LAYOUT.get()
    }
}
mod protocol {
    pub use super::wire::{Input, Link};
    #[derive(Default)]
    pub struct Session {
        pub damage: Vec<(u16, u16, u16, u16)>,
        pub expire: bool,
    }
    impl Session {
        pub fn send_bitmap(
            &mut self,
            _: &mut impl Link,
            frame: &[u32],
            stride: usize,
            x: u16,
            y: u16,
            w: u16,
            h: u16,
        ) -> Result<(), &'static str> {
            let [width, height, _] = super::SIZE.get();
            assert_eq!(stride, width as usize);
            assert_eq!(frame.len(), stride * height as usize);
            assert!(x as u32 + w as u32 <= width && y as u32 + h as u32 <= height);
            self.damage.push((x, y, w, h));
            if self.expire {
                super::LOGGED_IN.set(None);
            }
            Ok(())
        }
    }
}
struct Sink;
impl Link for Sink {
    fn read_exact(&mut self, _: &mut [u8]) -> bool {
        unreachable!()
    }
    fn write_all(&mut self, _: &[u8]) -> bool {
        unreachable!()
    }
    fn start_tls(&mut self) -> bool {
        unreachable!()
    }
}

#[test]
fn full_frame_merged_tiles_edges_idle_and_refresh() {
    let mut d = Desktop::new(TOKEN).unwrap();
    assert_eq!(d.size(), (131, 67));
    let mut s = Session::default();
    assert!(d.update(&mut s, &mut Sink).unwrap());
    assert_eq!(s.damage, [(0, 0, 131, 67)]);
    s.damage.clear();
    assert!(!d.update(&mut s, &mut Sink).unwrap());
    SCREEN.with_borrow_mut(|pixels| {
        for (x, y) in [(34, 15), (72, 20), (44, 33), (65, 36), (130, 66)] {
            pixels[y * W + x] = 42;
        }
    });
    assert!(d.update(&mut s, &mut Sink).unwrap());
    assert_eq!(s.damage, [(32, 0, 64, 64), (128, 64, 3, 3)]);
    s.damage.clear();
    assert!(!d.update(&mut s, &mut Sink).unwrap());
    d.input(Input::Refresh);
    assert!(d.update(&mut s, &mut Sink).unwrap());
    assert_eq!(s.damage, [(0, 0, 131, 67)]);
    SIZE.set([132, 67, 800]);
    assert!(d.update(&mut s, &mut Sink).is_err());
}

#[test]
fn session_change_during_capture_and_between_updates_stops_output() {
    let mut d = Desktop::new(TOKEN).unwrap();
    let mut s = Session::default();
    EXPIRE.set(true);
    assert!(d.update(&mut s, &mut Sink).is_err());
    assert!(s.damage.is_empty());
    assert!(Desktop::new(TOKEN).is_err());
    EXPIRE.set(false);
    LOGGED_IN.set(Some(TOKEN + 0x10000));
    d.input(Input::Unicode {
        unit: 65,
        down: true,
    });
    assert!(MESSAGES.take().is_empty());
    assert!(d.update(&mut s, &mut Sink).is_err());

    let mut d = Desktop::new(TOKEN + 0x10000).unwrap();
    d.update(&mut s, &mut Sink).unwrap();
    s.damage.clear();
    s.expire = true;
    SCREEN.with_borrow_mut(|frame| {
        frame[0] = 1;
        frame[100] = 2;
    });
    assert!(d.update(&mut s, &mut Sink).is_err());
    assert_eq!(s.damage, [(0, 0, 32, 32)]);
}

#[test]
fn key_layout_modifiers_and_interleaved_surrogates() {
    let mut d = Desktop::new(TOKEN).unwrap();
    let key = |scancode, extended, down| Input::Key {
        scancode,
        extended,
        down,
    };
    d.input(key(0x15, false, true));
    LAYOUT.set(1);
    d.input(key(0x2a, false, true));
    d.input(key(0x36, false, true));
    d.input(key(0x2a, false, false));
    d.input(key(0x15, false, true));
    d.input(key(0x36, false, false));
    d.input(key(0x38, true, true));
    d.input(key(0x10, false, true));
    d.input(key(0x38, true, false));
    d.input(key(0x4b, true, true));
    let keys = MESSAGES.take();
    assert_eq!(keys[0], [0x1022, 0x15, 'y' as u32, 1, 0]);
    assert_eq!(keys[4], [0x1022, 0x15, 'Z' as u32, 1, 1]);
    assert_eq!(keys[7], [0x1022, 0x10, '@' as u32, 1, 16]);
    assert_eq!(keys[9], [0x1022, 0x4b, 0, 1, 0]);
    for unit in [0xdc00, 0xd83d, 0xde03] {
        for down in [true, false] {
            d.input(Input::Unicode { unit, down });
        }
    }
    assert_eq!(
        MESSAGES.take(),
        [[0x1022, 0, 0x1f603, 1, 0], [0x1022, 0, 0x1f603, 0, 0]]
    );
}

#[test]
fn mouse_drag_wheel_and_disconnect() {
    let mut d = Desktop::new(TOKEN).unwrap();
    for (x, y, flags) in [
        (15, 11, 0x9000),
        (300, 70, 0x0800),
        (0, 0, 0x023c),
        (0, 0, 0x023c),
        (0, 0, 0x0388),
    ] {
        d.input(Input::Mouse { x, y, flags });
    }
    drop(d);
    let events = MESSAGES.take();
    assert_eq!(events[0], [0x1023, 15, 11, 1, 0]);
    assert_eq!(
        events[1..].iter().map(|e| e[3]).collect::<Vec<_>>(),
        [1, 9, 1, 17, 1, 0]
    );
    assert!(events[1..].iter().all(|e| e[1] == 130 && e[2] == 66));
}

#[test]
fn no_cleanup_input_after_logout() {
    let mut d = Desktop::new(TOKEN).unwrap();
    d.input(Input::Mouse {
        x: 1,
        y: 2,
        flags: 0xa000,
    });
    d.input(Input::Key {
        scancode: 0x1d,
        extended: false,
        down: true,
    });
    LOGGED_IN.set(None);
    assert_eq!(MESSAGES.take()[0][3], 2);
    drop(d);
    assert!(MESSAGES.take().is_empty());
}

#[test]
fn sparse_wide_screen_never_falls_back_to_full_frame() {
    // More than 2048 tiles, with both a partial row and column at the edge.
    let (width, height) = (2561, 865);
    SIZE.set([width as u32, height as u32, width as u32 * 4]);
    SCREEN.with_borrow_mut(|frame| frame.resize(width * height, 0));
    let mut d = Desktop::new(TOKEN).unwrap();
    let mut s = Session::default();
    d.update(&mut s, &mut Sink).unwrap();
    s.damage.clear();
    SCREEN.with_borrow_mut(|frame| {
        for y in [0, 64, 864] {
            frame[y * width + 2560] = 1;
        }
    });
    d.update(&mut s, &mut Sink).unwrap();
    assert_eq!(
        s.damage,
        [(2560, 0, 1, 32), (2560, 64, 1, 32), (2560, 864, 1, 1)]
    );
}

#[test]
fn avc_surface_starts_with_key_and_skips_identical_frames() {
    let mut desktop = Desktop::new(TOKEN).unwrap();
    let mut bitmap = Session::default();
    desktop.update(&mut bitmap, &mut Sink).unwrap();
    desktop.input(Input::Refresh);
    assert!(desktop
        .update_video(|frame, previous, stride, key| {
            assert!(key);
            assert_eq!((frame.len(), previous.len(), stride), (W * H, W * H, W));
            Ok(())
        })
        .unwrap());
    assert!(!desktop.update_video(|_, _, _, _| panic!()).unwrap());
    SCREEN.with_borrow_mut(|pixels| pixels[0] = 3);
    assert!(desktop
        .update_video(|_, _, _, key| {
            assert!(!key);
            Err("send failed")
        })
        .is_err());
    assert!(desktop.update_video(|_, _, _, _| Ok(())).unwrap());
    LOGGED_IN.set(None);
    assert!(desktop.update_video(|_, _, _, _| panic!()).is_err());
}
