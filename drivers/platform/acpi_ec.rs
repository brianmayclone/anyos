// SPDX-License-Identifier: MIT
//! Embedded controller transactions, ACPI 6.6 sections 12.2 and 12.3.
//! Every started transaction runs to completion or to a generous deadline.
//! On many notebooks the same controller serves the keyboard and pointer,
//! so an abandoned byte must not leak into a later exchange.

const OUTPUT_FULL: u8 = 1;
const INPUT_FULL: u8 = 2;
const READ: u8 = 0x80;
const WRITE: u8 = 0x81;
const QUERY: u8 = 0x84;
/// Per handshake. Firmware may keep the controller busy for a long time.
const DEADLINE_US: u64 = 500_000;

/// The unshared port pair 62h/66h and a clock in thread context.
pub trait Ports {
    fn status(&mut self) -> u8;
    fn command(&mut self, value: u8);
    fn data(&mut self) -> u8;
    fn write(&mut self, value: u8);
    fn now_us(&self) -> u64;
    /// Give up the processor once a short busy wait did not succeed.
    fn relax(&mut self, waited_us: u64);
}

fn wait(ports: &mut impl Ports, mask: u8, value: u8) -> Option<()> {
    let start = ports.now_us();
    loop {
        // Sample the time first: a late wakeup still gets a final look.
        let waited = ports.now_us().wrapping_sub(start);
        let status = ports.status();
        if status == 0xff {
            return None; // no controller decodes the port
        }
        if status & mask == value {
            return Some(());
        }
        if waited >= DEADLINE_US {
            return None;
        }
        ports.relax(waited);
    }
}

/// Wait until the controller accepts a command and discard an unread byte
/// left by a transaction that missed its deadline.
fn begin(ports: &mut impl Ports, command: u8, address: u8) -> Option<()> {
    wait(ports, INPUT_FULL, 0)?;
    for _ in 0..4 {
        if ports.status() & OUTPUT_FULL == 0 {
            ports.command(command);
            wait(ports, INPUT_FULL, 0)?;
            ports.write(address);
            return Some(());
        }
        ports.data();
    }
    None
}

pub fn read(ports: &mut impl Ports, address: u8) -> Option<u8> {
    begin(ports, READ, address)?;
    wait(ports, OUTPUT_FULL, OUTPUT_FULL)?;
    Some(ports.data())
}

/// What the controller says when asked for the event that waits
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It does not announce one.
    Nothing,
    /// It announced one, but its number is zero.
    Empty,
    /// It announced one and did not answer in time.
    Silent,
    Event(u8),
}

/// Ask for the number of the event that waits, if the controller announces one.
pub fn query(ports: &mut impl Ports) -> Answer {
    const EVENT: u8 = 0x20;
    if ports.status() == 0xff || ports.status() & EVENT == 0 {
        return Answer::Nothing;
    }
    match ask(ports) {
        Some(0) => Answer::Empty,
        Some(number) => Answer::Event(number),
        None => Answer::Silent,
    }
}

fn ask(ports: &mut impl Ports) -> Option<u8> {
    wait(ports, INPUT_FULL, 0)?;
    for _ in 0..4 {
        if ports.status() & OUTPUT_FULL == 0 {
            ports.command(QUERY);
            wait(ports, OUTPUT_FULL, OUTPUT_FULL)?;
            return Some(ports.data());
        }
        ports.data();
    }
    None
}

pub fn write(ports: &mut impl Ports, address: u8, value: u8) -> Option<()> {
    begin(ports, WRITE, address)?;
    wait(ports, INPUT_FULL, 0)?;
    ports.write(value);
    wait(ports, INPUT_FULL, 0)
}
