// SPDX-License-Identifier: MIT
//! Host-only Xe-LPD tests. The register file models one transaction per test.
#[path = "../../drivers/gpu/intel/aux.rs"]
mod aux;
#[allow(dead_code)]
#[path = "../../drivers/gpu/displayport.rs"]
mod displayport;
use aux::{Channel, Registers};
use displayport::{Aux, Error};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

const HPD: u32 = 0x44470;
const PIPE: u32 = 0x60400;
const POWER: u32 = 0x45444;
const BUFFER: u32 = 0x64300;
const CTL: u32 = BUFFER + 16;
const BUSY: u32 = 1 << 31;
const DONE: u32 = 1 << 30;

#[derive(Default)]
struct Mock {
    regs: RefCell<BTreeMap<u32, u32>>,
    writes: RefCell<Vec<(u32, u32)>>,
    clock: Cell<u64>,
    status: Cell<u32>,
    reply: Cell<[u32; 5]>,
    unplug: Cell<bool>,
}
impl Mock {
    fn new() -> Rc<Self> {
        let r = Rc::new(Self::default());
        r.set(PIPE, 0xa2000000);
        r.set(HPD, 1 << 16);
        r.set(POWER, 1 << 6);
        r.set(BUFFER, BUSY);
        r
    }
    fn set(&self, a: u32, v: u32) {
        self.regs.borrow_mut().insert(a, v);
    }
}
impl Registers for Rc<Mock> {
    fn read(&self, a: u32) -> u32 {
        *self.regs.borrow().get(&a).unwrap_or(&0)
    }
    fn write(&mut self, a: u32, v: u32) {
        self.writes.borrow_mut().push((a, v));
        if a & 255 == 16 && v & BUSY != 0 {
            self.set(a, self.status.get());
            for (i, w) in self.reply.get().into_iter().enumerate() {
                self.set(a + 4 + 4 * i as u32, w);
            }
            if self.unplug.get() {
                self.set(HPD, 0);
            }
        }
    }
    fn micros(&self) -> u64 {
        self.clock.set(self.clock.get() + 100);
        self.clock.get()
    }
}
#[test]
fn native_read_alt_tc1_and_usb4_tc4() {
    assert!(aux::supported(0x46a6));
    assert!(!aux::supported(0xffff));
    for tunneled in [false, true] {
        let r = Mock::new();
        let ctl = if tunneled {
            r.set(PIPE, 0);
            r.set(PIPE + 0x2000, 0xba000000);
            r.set(HPD, 8);
            r.set(POWER, 1 << 24);
            r.set(BUFFER + 0x300, BUSY);
            CTL + 0x300
        } else {
            CTL
        };
        r.status.set(DONE | 5 << 20);
        r.reply.set([0x00112233, 0x44000000, 0, 0, 0]);
        let mut ch = Channel::active(r.clone()).unwrap();
        let mut buf = [0; 4];
        assert_eq!(ch.transfer(9, 0xabcde, &mut buf), Ok(4));
        assert_eq!(buf, [17, 34, 51, 68]);
        let w = r.writes.borrow();
        assert_eq!(w.len(), 3);
        assert_eq!(w[0], (ctl + 4, 0x9abcde03));
        assert_eq!(w[1].0, ctl);
        assert_eq!(w[1].1 & BUSY, BUSY);
        assert_eq!((w[1].1 >> 20) & 31, 4);
        assert_eq!(w[1].1 & 0x800 != 0, tunneled);
        assert_eq!(w[2], (ctl, DONE));
    }
}
#[test]
fn edid_offset_and_stop() {
    for (req, tx, len) in [(4, 0x40005000u32, 5), (1, 0x10005000, 3)] {
        let r = Mock::new();
        r.status.set(DONE | 1 << 20);
        let mut ch = Channel::active(r.clone()).unwrap();
        let mut data = [128u8];
        let n = usize::from(req == 4);
        assert_eq!(ch.transfer(req, 0x50, &mut data[..n]), Ok(n));
        let w = r.writes.borrow();
        assert_eq!(w[0], (CTL + 4, tx));
        if n > 0 {
            assert_eq!(w[1], (CTL + 8, 0x80000000));
        }
        assert_eq!((w[1 + n].1 >> 20) & 31, len);
    }
}
#[test]
fn invalid_routes_never_write() {
    for (reg, value) in [
        (PIPE, 0),
        (PIPE, 0x92000000),
        (PIPE, 0xa3000000),
        (PIPE, 0xa0000000),
        (PIPE + 4096, 0xa2000000),
        (HPD, 0x10001),
        (HPD, 0),
        (HPD + 8, 1),
        (POWER, u32::MAX),
        (POWER, 1 << 18),
        (BUFFER, BUSY | 128),
        (BUFFER, 0),
        (CTL, BUSY),
    ] {
        let r = Mock::new();
        r.set(reg, value);
        assert!(Channel::active(r.clone()).is_none(), "{reg:x}={value:x}");
        assert!(r.writes.borrow().is_empty());
    }
}
#[test]
fn changed_route_or_bad_request_does_not_transmit() {
    let r = Mock::new();
    let mut ch = Channel::active(r.clone()).unwrap();
    for (req, addr, n) in [
        (8, 0, 1),
        (9, 0x100000, 1),
        (9, 0, 17),
        (4, 0x51, 1),
        (5, 0x50, 0),
    ] {
        assert_eq!(
            ch.transfer(req, addr, &mut [0; 17][..n]),
            Err(Error::Invalid)
        );
    }
    r.set(HPD, 1);
    assert_eq!(ch.generation(), Err(Error::Changed));
    assert_eq!(ch.transfer(9, 0, &mut [0]), Err(Error::Changed));
    assert!(r.writes.borrow().is_empty());
}
#[test]
fn unplug_during_reply_keeps_payload() {
    let r = Mock::new();
    r.status.set(DONE | 2 << 20);
    r.unplug.set(true);
    let mut ch = Channel::active(r.clone()).unwrap();
    let mut data = [42];
    assert_eq!(ch.transfer(9, 0, &mut data), Err(Error::Disconnected));
    assert_eq!(data, [42]);
    assert_eq!(r.writes.borrow().len(), 2);
}
#[test]
fn failures_and_busy_deadline() {
    for (status, byte, err) in [
        (BUSY, 0, Error::Timeout),
        (1 << 28, 0, Error::Timeout),
        (DONE | 1 << 25, 0, Error::Invalid),
        (DONE, 0, Error::Short),
        (DONE | 2 << 20, 0x20, Error::Defer),
        (DONE | 2 << 20, 0x10, Error::Nack),
    ] {
        let r = Mock::new();
        r.status.set(status);
        r.reply.set([byte << 24, 0, 0, 0, 0]);
        let mut ch = Channel::active(r.clone()).unwrap();
        let mut b = [23];
        assert_eq!(ch.transfer(9, 0, &mut b), Err(err));
        assert_eq!(b, [23]);
        if status == BUSY {
            assert_eq!(r.clock.get(), 6100);
        }
    }
}
