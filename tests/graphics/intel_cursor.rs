// SPDX-License-Identifier: MIT
//! Host-only tests on a scripted display engine. It latches like Gen9: values
//! count from the next frame on, once the address register was written.
use super::*;
use crate::{CARD, SCREEN};
use super::super::legacy::Hardware;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const COMET: PciDevice = PciDevice { vendor_id: 0x8086, device_id: 0x9b41, ..CARD };
const PHYS: u64 = 0x4000_0000;

struct State {
    regs: BTreeMap<u32, u32>,
    mem: Vec<u32>,
    gtt: Vec<u64>,
    micros: u64,
    still: bool,
    deaf: bool,
    retained: bool,
    writes: usize,
    flushed: usize,
}

#[derive(Clone)]
struct Mock(Arc<Mutex<State>>);

impl Mock {
    fn new(plane_buffer: u32) -> Self {
        Self(Arc::new(Mutex::new(State {
            regs: BTreeMap::from([
                (PLANE, 0x8400_0000),
                (PLANE_BUFFER, plane_buffer),
                (PLANE_LEVELS, ON | 60),
                (SOURCE, (SCREEN.width - 1) << 16 | (SCREEN.height - 1)),
            ]),
            mem: vec![0xdead_beef; PAGES * 1024],
            gtt: vec![0; super::super::execlists::PTE_COUNT],
            micros: 0,
            still: false,
            deaf: false,
            retained: false,
            writes: 0,
            flushed: 0,
        })))
    }
    fn set(self, reg: u32, value: u32) -> Self {
        self.0.lock().unwrap().regs.insert(reg, value);
        self
    }
    fn get(&self, reg: u32) -> u32 {
        *self.0.lock().unwrap().regs.get(&reg).unwrap_or(&0)
    }
    fn start(&self) -> Result<Box<dyn Pointer>, &'static str> {
        probe(&COMET, &SCREEN, self.clone())
    }
    fn refused(&self) -> &'static str {
        self.start().err().expect("accepted")
    }
}

impl Hardware for Mock {
    fn read(&self, reg: u32) -> u32 {
        let m = self.0.lock().unwrap();
        if reg & !0x3000 == FRAMES {
            return if m.still { 7 } else { (m.micros / 16_000) as u32 };
        }
        *m.regs.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, value: u32) {
        let mut m = self.0.lock().unwrap();
        m.writes += 1;
        m.regs.insert(reg, value);
        if reg & !0x3000 == BASE && !m.deaf {
            // Neither the pointer nor the plane may use the same blocks.
            let pipe = reg - BASE;
            let get = |r: u32| *m.regs.get(&(r + pipe)).unwrap_or(&0);
            if get(CONTROL) != 0 {
                assert!(apart(&blocks(get(BUFFER)), &blocks(get(PLANE_BUFFER))));
                assert!(get(LEVELS) & ON != 0 && (get(LEVELS) & 0xfff) < blocks(get(BUFFER)).len() as u32);
                assert_eq!(m.gtt[value as usize / 4096] & 1, 1);
            }
            m.regs.insert(LIVE + pipe, value);
        }
    }
    fn micros(&self) -> u64 {
        let mut m = self.0.lock().unwrap();
        m.micros += 100;
        m.micros
    }
    fn physical(&self) -> u64 {
        PHYS
    }
    fn valid(&self) -> bool {
        true
    }
    fn command(&mut self, _: usize, _: u32) {
        panic!("no engine here")
    }
    fn scratch(&self, _: usize) -> u32 {
        panic!("no engine here")
    }
    fn retain_pages(&mut self) {
        self.0.lock().unwrap().retained = true;
    }
}

impl LogicalIo for Mock {
    fn extend_ggtt(&mut self) -> bool {
        let mut m = self.0.lock().unwrap();
        let count = m.gtt.len();
        m.gtt.resize(2 * count, 0);
        true
    }
    fn pte(&self, i: usize) -> u64 {
        self.0.lock().unwrap().gtt[i]
    }
    fn map(&mut self, i: usize, v: u64) {
        self.0.lock().unwrap().gtt[i] = v;
    }
    fn store(&mut self, page: usize, i: usize, v: u32) {
        self.0.lock().unwrap().mem[page * 1024 + i] = v;
    }
    fn load(&self, page: usize, i: usize) -> u32 {
        self.0.lock().unwrap().mem[page * 1024 + i]
    }
    fn flush(&self, _: usize) {
        self.0.lock().unwrap().flushed += 1;
    }
}

#[test]
fn shape_and_position_reach_the_display() {
    let io = Mock::new(859 << 16).set(PLANE, 0xc480_0000);
    let mut pointer = io.start().unwrap();
    // One empty page before the shapes, colours as in the picture
    assert_eq!(io.get(BASE), 257 * 4096);
    assert_eq!(io.get(CONTROL), MODE | 1 << 26 | 1 << 24);
    assert_eq!(io.get(BUFFER), 891 << 16 | 860);
    assert_eq!(io.get(PLANE_BUFFER), 859 << 16);

    pointer.define(2, 2, (1, 1), &[0xffff_8000, 0x80ff_ffff, 0x00ff_ffff, 0xff00_00ff]);
    assert_eq!(io.get(BASE), 261 * 4096);
    {
        let m = io.0.lock().unwrap();
        let shape = &m.mem[SLOT * 1024..];
        assert_eq!(&shape[..3], &[0xffff_8000, 0x8080_8080, 0]);
        assert_eq!(&shape[64..67], &[0, 0xff00_00ff, 0]);
        assert!(shape[128..].iter().all(|&p| p == 0));
        assert_eq!(m.flushed, PAGES + SLOT);
    }
    pointer.place(100, 50);
    assert_eq!(io.get(POSITION), 49 << 16 | 99);
    pointer.place(0, 0);
    assert_eq!(io.get(POSITION), 0x8001_8001);
    pointer.show(false);
    assert_eq!(io.get(CONTROL), 0);
    pointer.show(true);
    assert_eq!(io.get(CONTROL) & MODE, MODE);
    // A wrong size changes nothing.
    pointer.define(3, 2, (0, 0), &[0; 4]);
    assert_eq!(io.get(BASE), 261 * 4096);

    drop(pointer);
    assert_eq!((io.get(CONTROL), io.get(LIVE)), (0, 0));
    assert!(io.0.lock().unwrap().gtt.iter().all(|&e| e == 0));
}

#[test]
fn the_display_buffer_is_shared_without_overlap() {
    // Free at the end, at the start, given by the firmware, or all taken
    for (plane, given, ours, left) in [
        (859 << 16, 0, 891 << 16 | 860, 859 << 16),
        (891 << 16 | 32, 0, 31 << 16, 891 << 16 | 32),
        (883 << 16 | 32, 31 << 16 | 8, 31 << 16 | 8, 883 << 16 | 32),
        (883 << 16, 891 << 16 | 884, 891 << 16 | 860, 859 << 16),
        (891 << 16, 0, 891 << 16 | 860, 859 << 16),
    ] {
        let io = Mock::new(plane).set(BUFFER, given).set(PLANE_LIVE, 0x1000).set(PLANE_SURFACE, 0x1000);
        let pointer = io.start().unwrap();
        assert_eq!((io.get(BUFFER), io.get(PLANE_BUFFER)), (ours, left));
        drop(pointer);
        assert_eq!((io.get(PLANE_BUFFER), io.get(PLANE_SURFACE)), (plane, 0x1000));
    }
}

#[test]
fn only_the_address_of_the_live_surface_counts() {
    assert!(Mock::new(891 << 16).set(PLANE_LIVE, 0x20).start().is_ok());
    assert_eq!(Mock::new(891 << 16).set(PLANE_LIVE, 0x1020).refused(), "pending flip");
}

#[test]
fn doubtful_screens_stay_untouched() {
    for (reg, value, why) in [
        (PLANE, 0, "no screen"),
        (PLANE + 0x1000, ON, "more than one screen or plane"),
        (PLANE + 0x100, ON, "more than one screen or plane"),
        (PLANE, 0x8400_0002, "rotated picture"),
        (SOURCE, 0, "other screen size"),
        (SCALER, ON | 1 << 25, "scaled plane"),
        (SELF_REFRESH[2], ON, "self-refreshing panel"),
        (CONTROL, 7, "already in use"),
    ] {
        let io = Mock::new(859 << 16).set(reg, value);
        assert_eq!(io.refused(), why);
        // Only the empty address table is flushed.
        assert_eq!(io.0.lock().unwrap().writes, 1, "{why}");
    }
    for (reg, value, why) in [
        (PLANE_BUFFER, 0, "unknown use of the display buffer"),
        (PLANE_BUFFER, 900 << 16, "unknown use of the display buffer"),
        (PLANE_BUFFER_Y, 5, "divided display buffer"),
        (PLANE_LEVELS + 28, ON | 859, "no room in the display buffer"),
        (PLANE_SURFACE, 0x5000, "pending flip"),
    ] {
        let io = Mock::new(891 << 16).set(reg, value);
        assert_eq!(io.refused(), why);
        assert_eq!((io.get(CONTROL), io.get(BUFFER)), (0, 0));
        assert!(io.0.lock().unwrap().gtt.iter().all(|&e| e == 0));
    }
}

#[test]
fn a_display_without_answer_gets_everything_back() {
    let io = Mock::new(859 << 16);
    io.0.lock().unwrap().still = true;
    assert_eq!(io.refused(), "no frames");
    assert!(!io.0.lock().unwrap().retained);

    let io = Mock::new(891 << 16);
    io.0.lock().unwrap().deaf = true;
    assert_eq!(io.refused(), "the display ignores it");
    assert_eq!((io.get(CONTROL), io.get(PLANE_BUFFER)), (0, 891 << 16));
    assert!(io.0.lock().unwrap().gtt.iter().all(|&e| e == 0));

    // If the address may still be in use, the memory stays reserved.
    let io = Mock::new(859 << 16);
    let pointer = io.start().unwrap();
    io.0.lock().unwrap().still = true;
    drop(pointer);
    assert!(io.0.lock().unwrap().retained);
}

#[test]
fn addresses_come_from_a_free_run() {
    let io = Mock::new(859 << 16);
    for i in (256..super::super::execlists::PTE_COUNT).step_by(8) {
        io.0.lock().unwrap().gtt[i] = 0x9000_0001;
    }
    let count = super::super::execlists::PTE_COUNT;
    let pointer = io.start().unwrap();
    assert_eq!(io.get(BASE) as usize / 4096, count + 1);
    drop(pointer);
    io.0.lock().unwrap().gtt[300] = PHYS + 4096 | 1;
    assert_eq!(io.refused(), "unreadable address table");
    let other = PciDevice { device_id: 0x8a52, ..COMET };
    assert!(probe(&other, &SCREEN, Mock::new(859 << 16)).is_err());
}
