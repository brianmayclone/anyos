// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/rts522a.rs -o /tmp/rts-tests
#[path = "../../drivers/storage/rts522a/mod.rs"]
mod rts;
use rts::{Bus, Chip, Error, Reader};

const PRESENT: u32 = 1 << 16;
const CHANGE: u32 = 1 << 25;
struct Fake {
    regs: Vec<u8>,
    status: u32,
    ack: u32,
    delay: u64,
    commands: Vec<(u8, u32)>,
    timeout: bool,
    bad_ack: bool,
    stuck: u8,
    damage: u8,
    remove: Option<u16>,
    power_fault_lba: Option<u32>,
    ready: bool,
    csd: u8,
}
impl Fake {
    fn new() -> Self {
        Self {
            regs: vec![0; 65536],
            status: PRESENT,
            ack: 0,
            delay: 0,
            commands: Vec::new(),
            timeout: false,
            bad_ack: false,
            stuck: 255,
            damage: 255,
            remove: None,
            power_fault_lba: None,
            ready: true,
            csd: 0x40,
        }
    }
    fn execute(&mut self, mode: u8) {
        let n = self.regs[0xfda9] & 63;
        assert_eq!(self.regs[0xfda9] & 0xc0, 0x40);
        let arg = u32::from_be_bytes(self.regs[0xfdaa..0xfdae].try_into().unwrap());
        self.commands.push((n, arg));
        if self.stuck == n {
            return;
        }
        self.regs[0xfdb3] = 0x60;
        self.regs[0xfda3] = if self.damage == n { 0xc0 } else { 0 };
        self.regs[0xfda9] = n;
        let r: u32 = match n {
            0 | 7 => 0,
            8 => 0x1aa,
            55 => 0x20,
            41 => {
                if self.ready {
                    0xc0ff8000
                } else {
                    0x40ff8000
                }
            }
            2 | 9 => {
                self.regs[0xfa00..0xfa10].fill(0);
                self.regs[0xfa00] = 63;
                self.regs[0xfa01] = self.csd;
                self.regs[0xfa06] = 9;
                self.regs[0xfa09] = 0x7f;
                self.regs[0xfa0a] = 0xff;
                0
            }
            3 => 0x01230000,
            13 => 0x900,
            17 => {
                assert_eq!(mode, 0x8c);
                assert_eq!(&self.regs[0xfdaf..0xfdb3], &[0, 2, 1, 0]);
                assert_eq!(self.regs[0xfd5b] & 1, 1);
                for i in 0..512 {
                    self.regs[0xfa00 + i] = (i as u8).wrapping_add(arg as u8)
                }
                0x900
            }
            _ => panic!("unsupported card command {n}"),
        };
        self.regs[0xfdaa..0xfdae].copy_from_slice(&r.to_be_bytes());
    }
}

impl Bus for &mut Fake {
    fn delay_us(&mut self, us: u32) {
        self.delay += u64::from(us)
    }
    fn read32(&mut self, offset: u32) -> u32 {
        match offset {
            0x14 => self.status,
            0x10 => {
                if self.timeout {
                    1 << 31
                } else {
                    self.ack
                }
            }
            _ => panic!(),
        }
    }
    fn write32(&mut self, offset: u32, value: u32) {
        match offset {
            0x14 => {
                assert_eq!(value & !0x2c00000, 0);
                self.status &= !value
            }
            0x18 => assert_eq!(value, 0),
            0x10 => {
                assert_ne!(value & (1 << 31), 0);
                let a = ((value >> 16) as u16) | 0xc000;
                let reg = &mut self.regs[a as usize];
                if value & (1 << 30) != 0 {
                    let mask = (value >> 8) as u8;
                    *reg = (*reg & !mask) | (value as u8 & mask);
                    self.ack = (value as u8 ^ self.bad_ack as u8) as u32;
                    if a == 0xfe3c {
                        *reg = 0
                    }
                    if a == 0xfdb3 {
                        self.execute(value as u8)
                    }
                } else {
                    self.ack = *reg as u32;
                    if a == 0xfbff
                        && self.commands.last().is_some_and(|&(cmd, lba)| {
                            cmd == 17 && self.power_fault_lba == Some(lba)
                        })
                    {
                        // Only the SD overcurrent latch is set, not BIPR.
                        self.regs[0xfd6e] |= 2;
                    }
                    if self.remove == Some(a) {
                        self.status |= CHANGE;
                    }
                }
            }
            _ => panic!(),
        }
    }
}

#[test]
fn detects_and_reads() {
    let mut device = Fake::new();
    device.status |= 1 << 19;
    let mut r = Reader::new(&mut device, Chip::Rts522a);
    r.initialize().unwrap();
    let m = r.poll().unwrap().unwrap();
    assert_eq!(m.sectors, 33554432);
    assert!(m.write_protected);
    assert_eq!(r.poll(), Ok(Some(m)));
    let mut buf = [0; 1024];
    r.read(7, &mut buf).unwrap();
    assert_eq!([buf[0], buf[511], buf[512], buf[1023]], [7, 6, 8, 7]);
    assert_eq!(
        &device.commands,
        &[
            (0, 0),
            (8, 0x1aa),
            (55, 0),
            (41, 0x40ff8000),
            (2, 0),
            (3, 0),
            (9, 0x01230000),
            (7, 0x01230000),
            (13, 0x01230000),
            (17, 7),
            (17, 8)
        ]
    );
}
#[test]
fn out_of_bounds_no_commands() {
    let mut d = Fake::new();
    let mut r = Reader::new(&mut d, Chip::Rts522a);
    let sectors = r.poll().unwrap().unwrap().sectors;
    assert_eq!(r.read(sectors - 1, &mut [0; 1024]), Err(Error::Range));
    assert_eq!(r.read(u64::MAX, &mut [0; 512]), Err(Error::Range));
    assert_eq!(r.read(1, &mut [0; 511]), Err(Error::Range));
    assert!(!d.commands.iter().any(|c| c.0 == 17));
}
#[test]
fn removal_during_buffer_copy() {
    let mut d = Fake::new();
    d.remove = Some(0xfb22);
    let mut r = Reader::new(&mut d, Chip::Rts522a);
    let old = r.poll().unwrap().unwrap();
    let mut buf = [7; 512];
    assert_eq!(r.read(9, &mut buf), Err(Error::Changed));
    assert_eq!(buf, [0; 512]);
    assert_eq!(r.poll(), Err(Error::Changed));
    assert_ne!(r.poll().unwrap().unwrap().generation, old.generation);
}
#[test]
fn no_phantom_cards() {
    let mut d = Fake::new();
    for (status, result) in [
        (0, Ok(None)),
        (u32::MAX, Err(Error::Gone)),
        (CHANGE, Ok(None)),
        (PRESENT | CHANGE, Err(Error::Changed)),
        (PRESENT | (1 << 22), Err(Error::Power)),
    ] {
        d.status = status;
        assert_eq!(Reader::new(&mut d, Chip::Rts522a).poll(), result);
    }
    assert!(d.commands.is_empty());
}
#[test]
fn read_crc_failure_powers_off() {
    let mut d = Fake::new();
    d.damage = 17;
    let mut r = Reader::new(&mut d, Chip::Rts522a);
    r.poll().unwrap();
    let mut buf = [1; 512];
    assert_eq!(r.read(0, &mut buf), Err(Error::Protocol));
    assert_eq!(buf, [0; 512]);
    assert_eq!(r.poll(), Err(Error::Protocol));
    assert_eq!(d.regs[0xfd50] & 3, 3);
    assert_eq!(d.regs[0xfe75] & 6, 0);
}
#[test]
fn wrong_csd_is_not_guessed() {
    let mut d = Fake::new();
    d.csd = 0;
    assert_eq!(Reader::new(&mut d, Chip::Rts522a).poll(), Err(Error::Unsupported));
    assert_eq!(d.regs[0xfd55] & 4, 0);
}
#[test]
fn bounded_timeouts() {
    let mut d = Fake::new();
    d.timeout = true;
    assert_eq!(Reader::new(&mut d, Chip::Rts522a).initialize(), Err(Error::Timeout));
    assert_eq!(d.delay, 256);
    let mut d = Fake::new();
    d.stuck = 8;
    assert_eq!(Reader::new(&mut d, Chip::Rts522a).poll(), Err(Error::Timeout));
    assert!(d.delay < 250000);
    let mut d = Fake::new();
    d.ready = false;
    assert_eq!(Reader::new(&mut d, Chip::Rts522a).poll(), Err(Error::Timeout));
    assert!(d.delay < 1_200_000);
    let mut d = Fake::new();
    d.bad_ack = true;
    assert_eq!(Reader::new(&mut d, Chip::Rts522a).initialize(), Err(Error::Register));
}

#[test]
fn rejects_bad_resources() {
    assert_eq!(rts::bar0(0, 0), None);
    assert_eq!(rts::bar0(0xffffffff, 0), None);
    assert_eq!(rts::bar0(0x1001, 0), None);
    assert_eq!(rts::bar0(0x1ff0, 0), None);
    assert_eq!(rts::bar0(0x1004, u32::MAX), None);
    assert_eq!(rts::bar0(0xfed00400, u32::MAX), Some(0xfed00400));
    assert_eq!(rts::bar0(0x1004, 2), Some(0x200001000));
}

#[test]
fn overcurrent_latches_until_slot_empty() {
    use std::cell::Cell;
    struct External<'a>(&'a mut Fake, &'a Cell<u32>);
    impl Bus for External<'_> {
        fn delay_us(&mut self, us: u32) {
            self.0.delay_us(us)
        }
        fn write32(&mut self, a: u32, v: u32) {
            self.0.write32(a, v)
        }
        fn read32(&mut self, a: u32) -> u32 {
            if a == 0x14 {
                self.1.get()
            } else {
                self.0.read32(a)
            }
        }
    }
    let mut d = Fake::new();
    let status = Cell::new(PRESENT);
    let mut r = Reader::new(External(&mut d, &status), Chip::Rts522a);
    r.poll().unwrap();
    status.set(PRESENT | 1 << 22);
    assert_eq!(r.poll(), Err(Error::Power));
    status.set(PRESENT);
    assert_eq!(r.poll(), Err(Error::Power));
    status.set(0);
    assert_eq!(r.poll(), Ok(None));
    status.set(PRESENT);
    assert!(r.poll().unwrap().is_some());
}

#[test]
fn overcurrent_at_end_of_second_sector_invalidates_the_whole_read() {
    let mut device = Fake::new();
    device.power_fault_lba = Some(8);
    let mut reader = Reader::new(&mut device, Chip::Rts522a);
    reader.poll().unwrap().unwrap();
    let mut bytes = [0xaa; 1024];
    assert_eq!(reader.read(7, &mut bytes), Err(Error::Power));
    assert_eq!(bytes, [0; 1024]);
    assert_eq!(reader.poll(), Err(Error::Power));
    assert_eq!(device.commands.last(), Some(&(17, 8)));
    assert_eq!(device.regs[0xfd50] & 3, 3);
    assert_eq!(device.regs[0xfe75] & 6, 0);
}

#[test]
fn the_related_chip_gets_its_own_voltage_and_resistors() {
    let mut device = Fake::new();
    let mut r = Reader::new(&mut device, Chip::Rts525a);
    r.initialize().unwrap();
    assert!(r.poll().unwrap().is_some());
    let mut buf = [0; 512];
    r.read(7, &mut buf).unwrap();
    assert_eq!([buf[0], buf[511]], [7, 6]);
    let at = |a: usize| device.regs[a];
    assert_eq!([at(0xff71), at(0xff73), at(0xfda6) & 0x80], [7, 7, 0]);
    assert_eq!([at(0xfd60), at(0xfd61), at(0xfd62), at(0xfd63)], [0x66, 0xaa, 0xe9, 0xaa]);
    // The analog registers of the RTS522A mean something else here.
    assert_eq!([at(0xfe3d), at(0xfe3e), at(0xfe3f)], [0; 3]);
    device.status = CHANGE;
    let mut r = Reader::new(&mut device, Chip::Rts525a);
    r.initialize().unwrap();
    let at = |a: usize| device.regs[a];
    assert_eq!([at(0xfd50) & 3, at(0xfe75) & 6], [3, 0]);
    assert_eq!([at(0xfd60), at(0xfd61), at(0xfd62), at(0xfd63)], [0x66, 0x55, 0xd5, 0x55]);
}

#[test]
fn registers_are_in_a_different_range() {
    let bars = [0xfed0_0000, 0xfed0_1000, 0, 0, 0, 0];
    assert_eq!(Chip::Rts522a.registers(&bars), Some(0xfed0_0000));
    assert_eq!(Chip::Rts525a.registers(&bars), Some(0xfed0_1000));
    assert_eq!(Chip::of(0x10ec, 0x525a), Some(Chip::Rts525a));
    assert_eq!(Chip::of(0x10ec, 0x5249), None);
}
