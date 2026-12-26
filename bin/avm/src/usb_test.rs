//! Part of `avm test`: the USB devices of other machines are out of reach. It
//! says more while a machine has one, so `avm test usb` runs it alone.
use super::Result;
use anyos_std::println;
use libavm::usb::{self, Loan, Progress, State, Use};

/// More than any run of the system has given out before the test
const TOKENS: u32 = 256;

pub fn run() -> Result<()> {
    let before = usb::list();
    for device in &before {
        println!("usb {} {:04x}:{:04x} {:?} {}", device.number, device.vendor, device.product, device.state, device.name);
    }
    for number in [0, u32::MAX] {
        if Loan::ask(number).is_some() {
            return Err("asked for a USB device that does not exist");
        }
    }
    // Free ones would put a question on the desktop.
    let taken = |d: &&usb::Candidate| matches!(d.state, Use::Volume | Use::Lent);
    if before.iter().filter(taken).any(|d| Loan::ask(d.number).is_some()) {
        return Err("asked for a USB device that is in use");
    }
    for token in 0..TOKENS {
        // Each gives the device back at its end, which must not work either.
        let loan = Loan::foreign(token);
        if loan.state() != State::Gone {
            return Err("sees the USB device of another machine");
        }
        let status = [0x80, 0, 0, 0, 0, 0, 2, 0];
        if loan.control(status, &[]) != Err(Progress::Failed) {
            return Err("uses the USB device of another machine");
        }
    }
    let states = |list: &[usb::Candidate]| list.iter().map(|d| (d.number, d.state)).collect::<anyos_std::Vec<_>>();
    if states(&before) != states(&usb::list()) {
        return Err("changed the USB device of another machine");
    }
    println!("AVM USB PASS  {} devices, {} in use", before.len(), before.iter().filter(taken).count());
    Ok(())
}
