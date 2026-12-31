// SPDX-License-Identifier: MIT
//! Embedded controller model with its own clock. No host ports are touched.
#[path = "../../drivers/platform/acpi_ec.rs"]
mod acpi_ec;
use acpi_ec::{query, read, write, Answer, Ports};
use std::cell::Cell;

struct Model {
    time: Cell<u64>,
    memory: [u8; 256],
    input: Option<(bool, u8, u64)>,
    output: Option<(u8, u64)>,
    pending: Vec<u8>,
    latency: u64,
    dead: bool,
    absent: bool,
    /// Number of the event that waits
    event: u8,
    longest_spin: u64,
}
impl Model {
    fn new(latency: u64) -> Self {
        Self {
            time: Cell::new(0),
            memory: core::array::from_fn(|i| i as u8 ^ 0x5a),
            input: None,
            output: None,
            pending: vec![],
            latency,
            dead: false,
            absent: false,
            event: 0x26,
            longest_spin: 0,
        }
    }
    fn step(&mut self) {
        let now = self.time.get();
        let Some((command, value, ready)) = self.input else { return };
        if self.dead || now < ready {
            return;
        }
        self.input = None;
        if command {
            self.pending.clear();
        }
        self.pending.push(value);
        match self.pending[..] {
            [0x80, a] => {
                self.output = Some((self.memory[a as usize], now + self.latency));
                self.pending.clear();
            }
            [0x84] => {
                self.output = Some((self.event, now + self.latency));
                self.pending.clear();
            }
            [0x81, a, v] => {
                self.memory[a as usize] = v;
                self.pending.clear();
            }
            _ => {}
        }
    }
    fn accept(&mut self, command: bool, value: u8) {
        assert!(self.input.is_none(), "wrote into a full input buffer");
        self.input = Some((command, value, self.time.get() + self.latency));
    }
}
impl Ports for Model {
    fn status(&mut self) -> u8 {
        self.time.set(self.time.get() + 1);
        if self.absent {
            return 0xff;
        }
        self.step();
        let full = self.output.is_some_and(|(_, at)| self.time.get() >= at);
        u8::from(full) | u8::from(self.input.is_some()) << 1 | 0x20 // event pending
    }
    fn command(&mut self, value: u8) {
        self.accept(true, value)
    }
    fn write(&mut self, value: u8) {
        self.accept(false, value)
    }
    fn data(&mut self) -> u8 {
        self.output.take().expect("read an empty output buffer").0
    }
    fn now_us(&self) -> u64 {
        self.time.get()
    }
    fn relax(&mut self, waited: u64) {
        if waited < 100 {
            self.longest_spin = self.longest_spin.max(waited);
        } else {
            self.time.set(self.time.get() + 1000);
        }
    }
}

#[test]
fn slow_controller_completes_reads_and_page_writes() {
    // The previous limit of about one millisecond failed the later cases.
    for latency in [0, 5, 900, 2_000, 20_000, 200_000] {
        let mut ec = Model::new(latency);
        for address in [0, 0x81, 0xff] {
            assert_eq!(read(&mut ec, address), Some(address ^ 0x5a));
        }
        assert_eq!(write(&mut ec, 0x81, 0x11), Some(()));
        assert_eq!(read(&mut ec, 0x81), Some(0x11));
        assert!(ec.longest_spin < 100);
    }
}

#[test]
fn late_byte_never_answers_the_next_address() {
    let mut ec = Model::new(5);
    ec.dead = true;
    assert_eq!(read(&mut ec, 0x20), None);
    // The controller recovers and still answers the abandoned request.
    ec.dead = false;
    ec.input = None;
    ec.output = Some((0xee, 0));
    assert_eq!(read(&mut ec, 0x21), Some(0x21 ^ 0x5a));
}

#[test]
fn dead_or_absent_controller_is_bounded() {
    let mut ec = Model::new(5);
    ec.absent = true;
    assert_eq!(read(&mut ec, 0), None);
    assert_eq!(write(&mut ec, 0, 1), None);
    assert!(ec.time.get() < 10 && ec.input.is_none());
    let mut ec = Model::new(5);
    ec.dead = true;
    assert_eq!(write(&mut ec, 0, 1), None);
    assert!((500_000..510_000).contains(&ec.time.get()));
    assert_eq!(ec.memory[0], 0x5a);
}

#[test]
fn an_event_without_a_number_is_told_apart() {
    let mut ec = Model::new(5);
    assert_eq!(query(&mut ec), Answer::Event(0x26));
    ec.event = 0;
    assert_eq!(query(&mut ec), Answer::Empty);
    ec.dead = true;
    assert_eq!(query(&mut ec), Answer::Silent);
    ec.absent = true;
    assert_eq!(query(&mut ec), Answer::Nothing);
}
