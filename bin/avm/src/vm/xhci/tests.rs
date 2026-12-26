//! A small driver that uses the controller as systems do.
use super::{device::*, ring::tests::put, ring::*, *};
use alloc::vec;

const COMMANDS: u64 = 0x1000;
const EVENTS: u64 = 0x2000;
const TABLE: u64 = 0x3000;
const CONTEXTS: u64 = 0x3100;
const OUTPUT: u64 = 0x4000;
const INPUT: u64 = 0x5000;
const CONTROL: u64 = 0x6000;
const BULK_IN: u64 = 0x7000;
const BULK_OUT: u64 = 0x8000;
const DATA_AT: u64 = 0x9000;

const ENDED: u32 = REPORT | 1;

struct Driver {
    c: Controller,
    ram: Vec<u8>,
    commands: u64,
    events: u64,
}

impl Driver {
    fn new() -> Self {
        let mut ram = vec![0; 0x20000];
        put(&mut ram, TABLE, EVENTS, 64, 0);
        write32(&mut ram, CONTEXTS + 8, OUTPUT as u32).unwrap();
        let mut c = Controller::default();
        for (at, value) in [(0x58, COMMANDS | 1), (0x70, CONTEXTS), (0x1028, 1), (0x1038, EVENTS), (0x1030, TABLE), (0x1020, 2), (0x40, 5)] {
            c.write(at, 8 - 4 * (at == 0x1028 || at == 0x1020 || at == 0x40) as u8, value);
        }
        Self { c, ram, commands: 0, events: 0 }
    }
    fn tick(&mut self) {
        self.c.tick(0, &mut self.ram);
    }
    /// Kind, code, number of the endpoint, first word and length of the next report
    fn event(&mut self) -> Option<(u32, u32, u32, u64, u32)> {
        let at = EVENTS + self.events % 64 * 16;
        let word = |i| read32(&self.ram, at + i).unwrap();
        if (word(12) & 1 == 1) != (self.events / 64 % 2 == 0) {
            return None;
        }
        self.events += 1;
        self.c.write(0x1038, 8, EVENTS + self.events % 64 * 16 | 8);
        Some((word(12) >> 10 & 63, word(8) >> 24, word(12) >> 16 & 31, read64(&self.ram, at).unwrap(), word(8) & 0xff_ffff))
    }
    fn command(&mut self, kind: u32, parameter: u64, more: u32) -> u32 {
        put(&mut self.ram, COMMANDS + 16 * self.commands, parameter, 0, kind << 10 | more | 1);
        self.commands += 1;
        self.c.write(0x2000, 4, 0);
        self.tick();
        let (kind, code, ..) = self.event().unwrap();
        assert_eq!(kind, 33);
        code
    }
    fn context(&mut self, number: u64, kind: u32, ring: u64) {
        let at = INPUT + 32 * (number + 1);
        write32(&mut self.ram, at + 4, kind << 3 | 512 << 16).unwrap();
        write32(&mut self.ram, at + 8, ring as u32 | 1).unwrap();
    }
    /// A device in slot 1 with an address and two bulk endpoints
    fn ready() -> Self {
        let mut d = Self::new();
        assert_eq!(d.c.plug(Speed::High), Some(0));
        d.tick();
        assert_eq!(d.event().unwrap(), (34, 1, 0, 1 << 24, 0));
        assert_eq!(d.c.read(0x440, 4), POWER | CONNECTED | POLLING | CONNECT_CHANGE | 3 << 10);
        assert_eq!(d.command(9, 0, 0), 1);
        write32(&mut d.ram, INPUT + 4, 3).unwrap();
        write32(&mut d.ram, INPUT + 32, 1 << 27).unwrap();
        write32(&mut d.ram, INPUT + 36, 1 << 16).unwrap();
        d.context(1, 4, CONTROL);
        // Without a reset the port does not work yet.
        assert_eq!(d.command(11, INPUT, 1 << 24), 4);
        d.c.write(0x440, 4, (POWER | PORT_RESET | CONNECT_CHANGE) as u64);
        assert_eq!(d.c.read(0x440, 4) & (ENABLED | PORT_RESET | CHANGES | LINK), ENABLED | RESET_CHANGE);
        assert_eq!(d.c.take_asks(0), [(0, Ask::Reset)]);
        d.tick();
        d.event().unwrap();
        assert_eq!(d.command(11, INPUT, 1 << 24), 1);
        assert_eq!(read32(&d.ram, OUTPUT + 12), Some(2 << 27 | 1));
        d.context(3, 6, BULK_IN);
        d.context(4, 2, BULK_OUT);
        write32(&mut d.ram, INPUT + 4, 1 << 3 | 1 << 4 | 1).unwrap();
        assert_eq!(d.command(12, INPUT, 1 << 24), 1);
        assert_eq!((read32(&d.ram, OUTPUT), read32(&d.ram, OUTPUT + 12)), (Some(4 << 27), Some(3 << 27 | 1)));
        d
    }
    fn ring(&mut self, number: u64) {
        self.c.write(0x2004, 4, number);
        self.tick();
    }
    fn answer(&mut self, id: u64, answer: Answer) {
        self.c.answer(id, answer, &mut self.ram);
        self.tick();
    }
}

const fn kind(kind: u8) -> u32 {
    (kind as u32) << 10
}

#[test]
fn a_control_transfer_brings_a_description() {
    let mut d = Driver::ready();
    let setup = [0x80, 6, 0, 1, 0, 0, 18, 0];
    put(&mut d.ram, CONTROL, u64::from_le_bytes(setup), 8, kind(SETUP) | IMMEDIATE | 3 << 16 | 1);
    put(&mut d.ram, CONTROL + 16, DATA_AT, 18, kind(DATA) | 1 << 16 | SHORT | 1);
    d.ring(1);
    // The status is still missing.
    assert_eq!(d.c.take_asks(0), []);
    put(&mut d.ram, CONTROL + 32, 0, 0, kind(STATUS) | ENDED);
    d.ring(1);
    let asks = d.c.take_asks(0);
    assert_eq!(asks, [(1, Ask::Control { setup, data: vec![] })]);
    d.answer(1, Answer::Received(vec![7; 8]));
    assert_eq!(d.event().unwrap(), (32, 13, 1, CONTROL + 16, 10));
    assert_eq!(d.event().unwrap(), (32, 1, 1, CONTROL + 32, 0));
    assert_eq!(d.ram[DATA_AT as usize..][..9], [7, 7, 7, 7, 7, 7, 7, 7, 0]);
    // Refused: the endpoint stands still until the guest helps.
    for i in 0..3 {
        let from = (CONTROL + 16 * i) as usize;
        d.ram.copy_within(from..from + 16, from + 48);
    }
    d.ring(1);
    d.answer(2, Answer::Refused);
    assert_eq!(d.event().unwrap(), (32, 6, 1, CONTROL + 64, 18));
    assert_eq!((d.event(), read32(&d.ram, OUTPUT + 32).unwrap() & 7), (None, 2));
    d.ring(1);
    assert_eq!(d.c.take_asks(0).len(), 1);
    assert_eq!(d.command(14, 0, 1 << 24 | 1 << 16), 1);
    assert_eq!(d.command(16, CONTROL + 96 | 1, 1 << 24 | 1 << 16), 1);
    assert_eq!(read32(&d.ram, OUTPUT + 40), Some(CONTROL as u32 + 96 | 1));
}

#[test]
fn data_goes_to_and_from_several_places() {
    let mut d = Driver::ready();
    d.ram[DATA_AT as usize..][..6].copy_from_slice(b"abcdef");
    put(&mut d.ram, BULK_OUT, DATA_AT, 2, kind(NORMAL) | CHAIN | 1);
    put(&mut d.ram, BULK_OUT + 16, DATA_AT + 4, 2, kind(NORMAL) | CHAIN | 1);
    put(&mut d.ram, BULK_OUT + 32, 0x55, 0, kind(EVENT_DATA) | ENDED);
    d.ring(4);
    assert_eq!(d.c.take_asks(0), [(1, Ask::Send { endpoint: 2, data: b"abef".to_vec() })]);
    d.answer(1, Answer::Sent(4));
    assert_eq!(d.event().unwrap(), (32, 1, 4, 0x55, 4));

    put(&mut d.ram, BULK_IN, DATA_AT, 3, kind(NORMAL) | CHAIN | SHORT | 1);
    put(&mut d.ram, BULK_IN + 16, DATA_AT + 8, 5, kind(NORMAL) | CHAIN | SHORT | 1);
    put(&mut d.ram, BULK_IN + 32, DATA_AT + 16, 5, kind(NORMAL) | ENDED);
    d.ring(3);
    assert_eq!(d.c.take_asks(0), [(2, Ask::Receive { endpoint: 0x81, length: 13 })]);
    d.answer(2, Answer::Received(b"12345".to_vec()));
    // Only one report, at the place where the data ends.
    assert_eq!((d.event().unwrap(), d.event()), ((32, 13, 3, BULK_IN + 16, 3), None));
    assert_eq!((&d.ram[DATA_AT as usize..][..3], &d.ram[DATA_AT as usize + 8..][..2]), (&b"123"[..], &b"45"[..]));
}

#[test]
fn a_stopped_transfer_goes_on_or_is_given_up() {
    let mut d = Driver::ready();
    put(&mut d.ram, BULK_IN, DATA_AT, 8, kind(NORMAL) | ENDED);
    d.ring(3);
    d.c.take_asks(0);
    let stop = 1 << 24 | 3 << 16;
    let stopped = |d: &mut Driver| {
        put(&mut d.ram, COMMANDS + 16 * d.commands, 0, 0, 15 << 10 | stop | 1);
        d.commands += 1;
        d.c.write(0x2000, 4, 0);
        d.tick();
        assert_eq!(d.event().unwrap(), (32, 26, 3, BULK_IN, 8));
        assert_eq!(d.event().unwrap().1, 1);
    };
    stopped(&mut d);
    // The answer comes while the endpoint stands still, and is not lost.
    d.answer(1, Answer::Received(vec![5; 8]));
    assert_eq!(d.event(), None);
    d.ring(3);
    assert_eq!((d.event().unwrap(), d.c.take_asks(0)), ((32, 1, 3, BULK_IN, 0), vec![]));
    put(&mut d.ram, BULK_IN + 16, DATA_AT, 8, kind(NORMAL) | ENDED);
    d.ring(3);
    assert_eq!(d.c.take_asks(0).len(), 1);
    put(&mut d.ram, COMMANDS + 16 * d.commands, 0, 0, 15 << 10 | stop | 1);
    d.commands += 1;
    d.c.write(0x2000, 4, 0);
    d.tick();
    d.event().unwrap();
    d.event().unwrap();
    assert_eq!(d.command(16, BULK_IN + 32 | 1, stop), 1);
    assert_eq!(d.c.take_asks(0), [(0, Ask::Cancel(2))]);
    d.answer(2, Answer::Received(vec![6; 8]));
    assert_eq!((d.event(), d.ram[DATA_AT as usize]), (None, 5));
}

#[test]
fn a_device_that_is_pulled_out_fails_what_waits() {
    let mut d = Driver::ready();
    put(&mut d.ram, BULK_IN, DATA_AT, 8, kind(NORMAL) | ENDED);
    d.ring(3);
    d.c.unplug(0, &mut d.ram);
    d.tick();
    assert_eq!(d.event().unwrap().0, 34);
    assert_eq!(d.event().unwrap(), (32, 4, 3, BULK_IN, 8));
    assert_eq!(d.c.read(0x440, 4), POWER | ABSENT | CONNECT_CHANGE | RESET_CHANGE);
    // Its slot is still there and finds nobody.
    put(&mut d.ram, BULK_OUT, DATA_AT, 2, kind(NORMAL) | ENDED);
    d.ring(4);
    assert_eq!(d.event().unwrap(), (32, 4, 4, BULK_OUT, 2));
    assert_eq!(d.command(10, 0, 1 << 24), 1);
    assert_eq!(d.command(10, 0, 1 << 24), 11);
    // Fast devices have ports of their own.
    assert_eq!((d.c.plug(Speed::Super), d.c.plug(Speed::Low), d.c.plug(Speed::Super)), (Some(4), Some(0), Some(5)));
}

#[test]
fn nonsense_of_the_guest_does_no_harm() {
    // Data outside of the memory
    for (at, length) in [(0x1fff0, 17), (u64::MAX - 3, 8), (0x20000, 1)] {
        for (number, ring) in [(3, BULK_IN), (4, BULK_OUT)] {
            let mut d = Driver::ready();
            put(&mut d.ram, ring, at, length, kind(NORMAL) | ENDED);
            d.ring(number);
            if number == 3 {
                d.answer(1, Answer::Received(vec![1; length as usize]));
            }
            assert_eq!(d.event().unwrap().1, 5);
            assert_eq!(read32(&d.ram, OUTPUT + 32 * number).unwrap() & 7, 4);
        }
    }
    // Contexts, ports and endpoints that do not exist
    let mut d = Driver::ready();
    assert_eq!(d.command(9, 0, 0), 1);
    for (word, value, code) in [(36, 0, 17), (36, 9 << 16, 17), (36, 1 << 16, 17), (32, 1, 17), (36, 2 << 16, 5)] {
        let old = read32(&d.ram, INPUT + word).unwrap();
        write32(&mut d.ram, INPUT + 4, 3).unwrap();
        write32(&mut d.ram, INPUT + word, value).unwrap();
        assert_eq!(d.command(11, INPUT, 2 << 24), code);
        write32(&mut d.ram, INPUT + word, old).unwrap();
    }
    for command in 11..14 {
        assert_eq!(d.command(command, u64::MAX & !15, 1 << 24), 5);
        d.command(command, 0x1fff0, 1 << 24);
    }
    for command in [14, 15, 16] {
        assert_eq!(d.command(command, 0, 1 << 24 | 9 << 16), 12);
        assert_eq!(d.command(command, 0, 7 << 24 | 9 << 16), 11);
    }
    // Sound
    d.context(5, 5, BULK_IN);
    write32(&mut d.ram, INPUT + 4, 1 << 5 | 1).unwrap();
    assert_eq!(d.command(12, INPUT, 1 << 24), 8);
    // Every register with every value
    for value in [0, u64::MAX, 0x5555_5555_5555_5555] {
        for at in (0..super::BYTES as u32).step_by(4) {
            d.c.write(at, 8, value);
            d.c.read(at, 4);
            d.tick();
        }
    }
    // A ring of commands without memory stops the controller until a reset.
    let mut d = Driver::new();
    d.c.write(0x40, 4, 0);
    d.c.write(0x58, 8, 0x8000_0001);
    d.c.write(0x40, 4, 5);
    d.c.write(0x2000, 4, 0);
    d.tick();
    assert_eq!(d.c.read(0x44, 4) & (HALTED | BROKEN), HALTED | BROKEN);
    d.c.write(0x40, 4, 2);
    assert_eq!((d.c.read(0x40, 4), d.c.read(0x44, 4)), (0, HALTED));
}
