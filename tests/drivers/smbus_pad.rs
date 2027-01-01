// SPDX-License-Identifier: MIT
//! The kernel's own files for touchpads on the SMBus, with threads of the host
//! and a model of the controller behind the ports. One touchpad changes between
//! the PS/2 port and the SMBus: at boot, after sleep and after failures.
//! rustc --edition 2021 --test --cfg 'feature="smbus-touchpad"' tests/drivers/smbus_pad.rs
#![allow(dead_code)]
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;

#[macro_export]
macro_rules! serial_println { ($($arg:tt)*) => { println!($($arg)*) }; }
#[macro_export]
macro_rules! serial_verbose_println { ($($arg:tt)*) => {}; }

#[path = "../../drivers/input/touch.rs"]
pub mod touch;

/// Accesses of one thread during a transfer of another one
static CLASHES: AtomicU32 = AtomicU32::new(0);

/// The controller with the touchpad behind it
struct Model {
    owner: Option<std::thread::ThreadId>,
    busy: bool,
    registers: [u8; 17],
    status: u8,
    buffer: [u8; 32],
    at: usize,
    windows: [(u16, u8); 8],
    memory: Vec<u8>,
    /// It answers on the SMBus.
    alive: bool,
    /// Version questions, which are what a start begins with
    starts: u32,
    polls: u32,
}
static MODEL: Mutex<Option<Model>> = Mutex::new(None);
// The processor has interrupts off, because it holds a spinlock.
thread_local!(static MASKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
/// Transfers of programs that were made without that
static LOOSE: AtomicU32 = AtomicU32::new(0);
static PROGRAM: AtomicBool = AtomicBool::new(false);
static EVENTS: AtomicU32 = AtomicU32::new(0);
/// How often the PS/2 port has got the touchpad back
static ON_PS2: AtomicU32 = AtomicU32::new(0);
static NO_THREAD: AtomicBool = AtomicBool::new(false);

const TOUCH: usize = 0x20;
impl Model {
    fn new() -> Self {
        let mut memory = vec![0; 0x500];
        let mut put = |at: usize, bytes: &[u8]| memory[at..at + bytes.len()].copy_from_slice(bytes);
        put(0xe9, &[0x90, 0, 0x48, 0x10, 1, 0x01]);
        put(0xe3, &[0xa0, 0, 0x50, 0x20, 1, 0x11]);
        put(0xa0, &[0x14]);
        put(0x56, &[0x20, 0x05, 0xc0, 0x02]);
        Self {
            owner: None, busy: false, registers: [0; 17], status: 0, buffer: [0; 32], at: 0, windows: [(0, 0); 8], memory, alive: true, starts: 0, polls: 0,
        }
    }
    fn start(&mut self, control: u8) {
        let (address, read, command) = (self.registers[4] >> 1, self.registers[4] & 1 != 0, self.registers[3]);
        self.busy = true;
        if address != 0x2c || !self.alive {
            self.status |= 4;
            return;
        }
        self.status |= 2;
        match (control >> 2 & 7, read) {
            (2, true) => {
                assert_eq!(command, 0xfd);
                self.registers[5] = 1;
                self.starts += 1;
            }
            (5, false) if command & 0x80 != 0 => {
                self.windows[usize::from(command & 7)] = (u16::from_le_bytes([self.buffer[0], self.buffer[1]]), self.buffer[2]);
            }
            (5, false) => {
                let (at, n) = (usize::from(self.windows[usize::from(command)].0), usize::from(self.registers[5]));
                self.memory[at..at + n].copy_from_slice(&self.buffer[..n]);
            }
            (5, true) => {
                let (at, n) = self.windows[usize::from(command)];
                let (at, n) = (usize::from(at), usize::from(n));
                self.buffer[..n].copy_from_slice(&self.memory[at..at + n]);
                self.registers[5] = n as u8;
                if at == 0x10 && n == 2 {
                    self.polls += 1;
                    self.memory[0x11] = 0;
                }
            }
            other => panic!("{other:?}"),
        }
    }
    /// Who has the controller, from the first look at its status until the
    /// release. The first look after a start finds it still at work.
    fn owned(&mut self, port: u16, written: u8) -> Option<u8> {
        let me = std::thread::current().id();
        // Only its status claims it. The notice of a device (16) is read without a claim, and
        // nobody would release one.
        let owner = if port == 0x1010 { self.owner.unwrap_or(me) } else { *self.owner.get_or_insert(me) };
        if owner != me {
            CLASHES.fetch_add(1, SeqCst);
        }
        if port == 0x1000 && written & 0x40 != 0 {
            self.owner = None;
        }
        (port == 0x1000 && written == 0 && std::mem::take(&mut self.busy)).then_some(0x41)
    }
    fn touch(&mut self) {
        self.memory[TOUCH] = 1;
        self.memory[TOUCH + 2..TOUCH + 7].copy_from_slice(&[40, 20, 0, 0x44, 60]);
        self.memory[0x11] = 2;
    }
}
fn model<R>(what: impl FnOnce(&mut Model) -> R) -> R {
    what(MODEL.lock().unwrap().as_mut().unwrap())
}

mod sync {
    pub mod spinlock {
        use crate::MASKED;
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        pub struct Guard<'a, T>(std::sync::MutexGuard<'a, T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self { Self(std::sync::Mutex::new(v)) }
            pub fn lock(&self) -> Guard<'_, T> {
                let guard = self.0.lock().unwrap();
                MASKED.set(MASKED.get() + 1);
                Guard(guard)
            }
        }
        impl<T> Drop for Guard<'_, T> { fn drop(&mut self) { MASKED.set(MASKED.get() - 1); } }
        impl<T> std::ops::Deref for Guard<'_, T> { type Target = T; fn deref(&self) -> &T { &self.0 } }
        impl<T> std::ops::DerefMut for Guard<'_, T> { fn deref_mut(&mut self) -> &mut T { &mut self.0 } }
    }
}
mod arch {
    pub mod x86 {
        pub mod port {
            use crate::{model, LOOSE, MASKED, PROGRAM};
            use std::sync::atomic::Ordering::SeqCst;
            pub unsafe fn inb(port: u16) -> u8 {
                model(|m| m.owned(port, 0)).unwrap_or_else(|| model(|m| match port - 0x1000 {
                    0 => m.status | 0x40,
                    2 => { m.at = 0; 0 }
                    7 => { m.at += 1; m.buffer[m.at - 1] }
                    other => m.registers[usize::from(other)],
                }))
            }
            pub unsafe fn outb(port: u16, value: u8) {
                model(|m| m.owned(port, value));
                model(|m| match port - 0x1000 {
                    0 => m.status &= !value,
                    2 if value & 0x40 != 0 => {
                        if PROGRAM.load(SeqCst) && std::thread::current().name() == Some("program") && MASKED.get() == 0 {
                            LOOSE.fetch_add(1, SeqCst);
                        }
                        m.start(value);
                    }
                    2 => {}
                    7 => { m.buffer[m.at] = value; m.at += 1; }
                    other => m.registers[usize::from(other)] = value,
                })
            }
        }
        pub mod pit {
            pub const TICK_HZ: u32 = 1000;
            pub fn get_ticks() -> u32 { real_ms_since_boot() as u32 }
            pub fn real_ms_since_boot() -> u64 { elapsed_100ns() / 10_000 }
            pub fn elapsed_100ns() -> u64 {
                static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
                START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64 / 100
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn spawn(entry: extern "C" fn(), _: u8, name: &str) -> u32 {
            if crate::NO_THREAD.load(std::sync::atomic::Ordering::SeqCst) { return 0; }
            std::thread::Builder::new().name(name.into()).spawn(move || entry()).unwrap();
            1
        }
        pub fn sleep_until(tick: u32) {
            assert_eq!(crate::MASKED.get(), 0, "sleeps with a lock");
            let left = tick.wrapping_sub(crate::arch::x86::pit::get_ticks());
            if left < 1 << 31 { std::thread::sleep(std::time::Duration::from_millis(left.into())); }
        }
        pub fn exit_current(_: u32) {}
    }
}
mod boot {
    pub mod x86 {
        pub mod platform {
            /// What the start of the PS/2 port does with such a touchpad
            pub fn wake_legacy_input() {
                if !crate::drivers::input::smbus_pad::start(true, true) {
                    crate::ON_PS2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    }
}
#[path = "../../kernel/src/drivers"]
mod drivers {
    pub mod smbus;
    pub mod pci {
        pub struct PciDevice {
            pub bus: u8, pub device: u8, pub function: u8, pub vendor_id: u16, pub device_id: u16,
            pub class_code: u8, pub subclass: u8, pub bars: [u32; 6],
        }
        pub fn pci_config_read32(_: u8, _: u8, _: u8, _: u16) -> u32 { u32::MAX }
    }
    pub mod input {
        pub mod smbus_pad;
        pub mod ps2 {
            pub mod pads {
                pub use crate::touch;
            }
        }
        pub mod mouse {
            pub fn note_smbus(_: bool) {}
            pub fn inject_relative(_: i32, _: i32, _: i32, _: u8, _: &mut u8) {
                crate::EVENTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        pub mod vmmouse { pub fn get_screen_size_pub() -> (u32, u32) { (1920, 1080) } }
    }
}
use boot::x86::platform::wake_legacy_input;
use drivers::{input::smbus_pad, pci::PciDevice, smbus};

fn until(what: &str, mut test: impl FnMut() -> bool) {
    for _ in 0..300 {
        if test() { return; }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{what}");
}
fn moves() -> bool {
    let before = EVENTS.load(SeqCst);
    model(|m| m.touch());
    std::thread::sleep(Duration::from_millis(60));
    EVENTS.load(SeqCst) > before
}

fn plug() {
    *MODEL.lock().unwrap() = Some(Model::new());
    smbus::init(&[PciDevice {
        bus: 0, device: 31, function: 4, vendor_id: 0x8086, device_id: 0x9d23, class_code: 12, subclass: 5, bars: [0, 0, 0, 0, 0x1001, 0],
    }]);
}

/// In a process of its own, because it ends the SMBus for good.
#[test]
fn without_a_thread() {
    let program = std::env::current_exe().unwrap();
    assert!(std::process::Command::new(program).args(["--ignored", "--exact", "alone"]).status().unwrap().success());
}
#[test]
#[ignore = "started by without_a_thread"]
fn alone() {
    plug();
    NO_THREAD.store(true, SeqCst);
    wake_legacy_input();
    assert_eq!(ON_PS2.load(SeqCst), 0);
    smbus_pad::attend();
    assert_eq!(ON_PS2.load(SeqCst), 1);
    wake_legacy_input();
    assert_eq!(ON_PS2.load(SeqCst), 2);
}

/// One story, because the kernel has one touchpad.
#[test]
fn between_both_ports() {
    plug();

    // It does not start at boot. The thread is there nevertheless, because
    // after sleep the touchpad does come to the SMBus.
    model(|m| m.alive = false);
    wake_legacy_input();
    assert_eq!(ON_PS2.load(SeqCst), 1);
    smbus_pad::attend();
    model(|m| m.alive = true);
    smbus_pad::rest();
    wake_legacy_input();
    smbus_pad::wake();
    assert_eq!(ON_PS2.load(SeqCst), 1);
    until("nobody serves it after sleep", moves);

    // Programs ask other chips meanwhile. They may be ended whenever interrupts
    // are on, so none of their transfers may run like that.
    PROGRAM.store(true, SeqCst);
    let program = std::thread::Builder::new().name("program".into()).spawn(|| {
        for _ in 0..200 {
            assert!(!smbus::quick_write(0x48));
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    until("it stops while others use the bus", moves);
    program.unwrap().join().unwrap();
    assert_eq!(LOOSE.load(SeqCst), 0);
    assert_eq!(CLASHES.load(SeqCst), 0);

    // While the computer sleeps nobody asks it.
    smbus_pad::rest();
    assert!(smbus_pad::rested());
    let polls = model(|m| m.polls);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(model(|m| m.polls), polls);
    // Afterwards it stays on the PS/2 port, and is left alone there.
    model(|m| m.alive = false);
    wake_legacy_input();
    assert_eq!(ON_PS2.load(SeqCst), 2);
    model(|m| m.alive = true);
    smbus_pad::wake();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(model(|m| m.polls), polls);

    // It comes back, resets itself, and is started again.
    wake_legacy_input();
    until("nobody serves it", moves);
    let starts = model(|m| { m.memory[0x10] = 0x80; m.starts });
    until("no new start", || model(|m| m.starts) > starts);
    model(|m| m.memory[0x10] = 0);
    until("nobody serves it after its reset", moves);

    // It falls silent for good. That ends on the PS/2 port.
    model(|m| m.alive = false);
    until("it does not go back", || ON_PS2.load(SeqCst) == 3);
    model(|m| m.alive = true);
    let polls = model(|m| m.polls);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(model(|m| m.polls), polls);
}
