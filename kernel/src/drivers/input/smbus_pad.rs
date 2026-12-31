// SPDX-License-Identifier: MIT
//! Synaptics touchpads that have left the PS/2 port for the SMBus. The start of
//! the PS/2 port brings them here, at boot and after sleep, and takes them back
//! when they do not answer. The protocol is in drivers/input/rmi4.rs.

use super::ps2::pads::touch;
use crate::arch::x86::pit;
use crate::drivers::smbus;
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[path = "../../../../drivers/input/rmi4.rs"]
mod rmi4;
use rmi4::{Bus, Decoder, Link, Pad, Report, Told, ADDRESS};

struct Wires {
    /// The start happens before there are threads.
    thread: bool,
}
impl Wires {
    fn with<R>(&self, transfer: impl FnOnce(&mut smbus::host::Host<smbus::Ports>) -> Option<R>) -> Option<R> {
        if self.thread { smbus::with_rest(nap, transfer) } else { smbus::with(transfer) }
    }
}
impl Bus for Wires {
    fn read_byte(&mut self, command: u8) -> Option<u8> {
        self.with(|bus| bus.read_byte(ADDRESS, command))
    }
    fn read_block(&mut self, command: u8, bytes: &mut [u8]) -> Option<usize> {
        self.with(|bus| bus.read_block(ADDRESS, command, bytes))
    }
    fn write_block(&mut self, command: u8, bytes: &[u8]) -> Option<()> {
        self.with(|bus| bus.write_block(ADDRESS, command, bytes))
    }
    fn wait(&mut self, ms: u32) {
        if self.thread {
            return sleep(ms);
        }
        let start = pit::elapsed_100ns();
        // Bounded, even if the clock has stopped
        for _ in 0..u64::from(ms) * 1_000_000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= u64::from(ms) * 10_000 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}
fn sleep(ms: u32) {
    let ticks = (pit::TICK_HZ * ms).div_ceil(1000).max(1);
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}
fn nap() {
    sleep(1);
}

/// Between two questions. The touchpad has a new report every 10 to 12 ms.
const PERIOD: u32 = 8;
/// So often it may fail in a row before it goes back to the PS/2 port.
const FAILURES: u8 = 3;

/// Started, and not yet taken by the thread
static NEXT: Spinlock<Option<Pad>> = Spinlock::new(None);
/// It is on the SMBus now, and not on the PS/2 port.
static HERE: AtomicBool = AtomicBool::new(false);
/// It belongs to the PS/2 port until the next boot.
static REFUSED: AtomicBool = AtomicBool::new(false);
/// Somebody talks to the touchpad.
static BUSY: AtomicBool = AtomicBool::new(false);
static HOLD: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicU8 = AtomicU8::new(0);

struct Turn;
impl Turn {
    fn take() -> Option<Self> {
        (!BUSY.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// The PS/2 side has reset it and made it silent there.
pub(crate) fn start(clickpad: bool, stick_buttons: bool) -> bool {
    if REFUSED.load(Ordering::Acquire) {
        HERE.store(false, Ordering::Release);
        return false;
    }
    let mut wires = Wires { thread: false };
    let Some(_turn) = (0..100).find_map(|_| {
        let turn = Turn::take();
        if turn.is_none() {
            wires.wait(2);
        }
        turn
    }) else { return false };
    HERE.store(false, Ordering::Release);
    *NEXT.lock() = None;
    let pad = rmi4::begin(&mut Link::new(wires), Told { clickpad, stick_buttons });
    let Some(pad) = pad else {
        crate::serial_println!("PS/2 port: the touchpad does not start on the SMBus, stays here");
        return false;
    };
    // The installer shows lines that begin like this on its input page.
    crate::serial_println!("PS/2 port: touchpad on the SMBus, size {:?}, stick {}", pad.size(), pad.has_stick());
    super::mouse::note_smbus(false);
    *NEXT.lock() = Some(pad);
    HERE.store(true, Ordering::Release);
    true
}
/// Always starts the thread, because the touchpad may come here later: after
/// sleep, or when the firmware names the PS/2 port after the start.
pub(crate) fn attend() {
    if scheduler::spawn(worker, 50, "smbus_touchpad") == 0 {
        REFUSED.store(true, Ordering::Release);
        if HERE.load(Ordering::Acquire) {
            crate::boot::x86::platform::wake_legacy_input();
        }
    }
}

pub(crate) fn rest() {
    HOLD.store(true, Ordering::Release);
    for _ in 0..100 {
        if rested() {
            break;
        }
        sleep(5);
    }
}
pub(crate) fn rested() -> bool {
    !BUSY.load(Ordering::Acquire)
}
pub(crate) fn wake() {
    HOLD.store(false, Ordering::Release);
}

extern "C" fn worker() {
    let mut link = Link::new(Wires { thread: true });
    let mut decoder: Option<Decoder> = None;
    let mut buttons = 0;
    while FAILED.load(Ordering::Relaxed) < FAILURES {
        sleep(if decoder.is_some() { PERIOD } else { 100 });
        // For the start after sleep, which has to come first.
        let Some(turn) = Turn::take() else { continue };
        if HOLD.load(Ordering::Acquire) {
            continue;
        }
        if !HERE.load(Ordering::Acquire) {
            // The PS/2 port has it.
            if decoder.take().is_some() {
                super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
            }
            continue;
        }
        if let Some(pad) = NEXT.lock().take() {
            link = Link::new(Wires { thread: true });
            decoder = Some(Decoder::new(pad));
        }
        let Some(hand) = &mut decoder else { continue };
        let _ = smbus::with_rest(nap, |bus| Some(bus.take_notice()));
        let screen = super::vmmouse::get_screen_size_pub();
        let event = |(right, down, wheel, b): touch::Event| {
            super::mouse::inject_relative(right, down, wheel, b, &mut buttons)
        };
        match hand.poll(&mut link, pit::real_ms_since_boot() as u32, screen, event) {
            Some(Report::Nothing) => continue,
            Some(Report::Events) => {
                super::mouse::note_smbus(true);
                FAILED.store(0, Ordering::Relaxed);
                continue;
            }
            Some(Report::Lost) | None => {}
        }
        decoder = None;
        super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
        // It may only be asleep with the computer.
        drop(turn);
        sleep(200);
        if HOLD.load(Ordering::Acquire) || NEXT.lock().is_some() {
            continue;
        }
        if FAILED.fetch_add(1, Ordering::Relaxed) + 1 == FAILURES {
            REFUSED.store(true, Ordering::Release);
        }
        crate::serial_println!("PS/2 port: the touchpad has stopped on the SMBus, starting it again");
        // This resets it, and brings it back here unless it is refused.
        crate::boot::x86::platform::wake_legacy_input();
    }
    crate::serial_println!("PS/2 port: the touchpad goes on without the SMBus");
    scheduler::exit_current(0);
}
