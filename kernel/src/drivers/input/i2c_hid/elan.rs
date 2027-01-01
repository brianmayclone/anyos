//! Serves one touchpad that speaks the protocol of ELAN instead of HID.
use super::{bus, elan_i2c, event, line::InputLine, on, sleep, Pad, BAD, HOLD, MOVED, OFF};
use crate::arch::x86::pit;
use crate::drivers::input::{mouse, vmmouse};
use core::sync::atomic::Ordering;

struct Io<'a>(&'a Pad, &'a bus::Use);
impl elan_i2c::Io for Io<'_> {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<()> {
        self.1.transfer(self.0.device.address, self.0.device.hz, tx, rx)
    }
    fn wait(&mut self, ms: u32) {
        sleep(ms);
    }
}

pub(super) fn run(pad: &Pad, bus: &bus::Use) -> Option<()> {
    let mut io = Io(pad, bus);
    let mut line = InputLine::claim(&pad.device.interrupt).unwrap_or_else(|| {
        crate::serial_println!("I2C-ELAN: the interrupt cannot be used, polling the touchpad");
        InputLine::Poll(event::Interval::new())
    });
    let found = start(&mut io, &mut line);
    if let Some(found) = found {
        serve(pad, bus, &mut io, &mut line, found);
    }
    line.mask();
    if found.is_some() && on(&HOLD) {
        elan_i2c::sleep(&mut io);
    } else {
        elan_i2c::release(&mut io);
    }
    None
}

fn start(io: &mut Io, line: &mut InputLine) -> Option<elan_i2c::Pad> {
    // The first transfer may only wake it up.
    for _ in 0..3 {
        line.arm();
        if elan_i2c::reset(io).is_some() {
            sleep(100);
            let heard = matches!(line, InputLine::Poll(_)) || line.take()?;
            line.mask();
            if let Some(found) = elan_i2c::begin(io) {
                if !heard {
                    // It answers all the same, so asking regularly works.
                    crate::serial_println!("I2C-ELAN: the interrupt stays silent, polling the touchpad");
                    *line = InputLine::Poll(event::Interval::new());
                }
                return Some(found);
            }
        }
        line.mask();
        sleep(30);
    }
    crate::serial_println!("I2C-ELAN: the touchpad does not start");
    None
}

fn serve(pad: &Pad, bus: &bus::Use, io: &mut Io, line: &mut InputLine, found: elan_i2c::Pad) {
    pad.other.store(false, Ordering::Release);
    pad.online.store(true, Ordering::Release);
    pad.served.store(true, Ordering::Release);
    bus.works();
    crate::serial_println!(
        "[OK] I2C-ELAN touchpad initialized, product {:#x} chip {:#x} size {}x{}{}",
        found.product, found.chip, found.size.0, found.size.1, if found.clickpad { " clickpad" } else { "" }
    );
    let mut decoder = elan_i2c::Decoder::new(found);
    let mut raw = [0u8; elan_i2c::REPORT];
    let report = &mut raw[..found.length];
    let (mut buttons, mut errors, mut burst) = (0, 0, 0);
    let mut pace = event::Pace::new();
    line.arm();
    while !on(&HOLD) {
        let Some(ready) = line.take() else { break };
        if !ready {
            burst = 0;
            sleep(pace.rest(pit::real_ms_since_boot()));
            continue;
        }
        // A stuck line must not keep this processor busy.
        if burst == 4 {
            sleep(2);
            burst = 0;
        }
        burst += 1;
        let answer = elan_i2c::Io::transfer(io, &[], report);
        match line.polled(answer.map(|_| &report[..])) {
            Some(true) => {}
            Some(false) => {
                burst = 0;
                continue;
            }
            None => break,
        }
        pace.report(pit::real_ms_since_boot());
        let (now, screen) = (pit::real_ms_since_boot() as u32, vmmouse::get_screen_size_pub());
        decoder.silent = on(&OFF);
        let known = decoder.take(report, now, screen, |(dx, dy, dz, b)| {
            MOVED.store(true, Ordering::Relaxed);
            mouse::inject_relative(dx, dy, dz, b, &mut buttons);
        });
        if known {
            errors = 0;
        } else if report[..2] != [0xff, 0xff] {
            // Ones are an interrupt without data. This is something else.
            decoder.forget();
            mouse::inject_relative(0, 0, 0, 0, &mut buttons);
            errors += 1;
        }
        if errors >= BAD {
            if matches!(line, InputLine::Poll(_)) {
                break;
            }
            crate::serial_println!("I2C-ELAN: the interrupt is unreliable, polling the touchpad");
            line.mask();
            *line = InputLine::Poll(event::Interval::new());
            errors = 0;
            continue;
        }
        line.arm();
    }
    mouse::inject_relative(0, 0, 0, 0, &mut buttons);
}
