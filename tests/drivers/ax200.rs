// SPDX-License-Identifier: MIT
use super::*;
use crate::{verify, Family, Run};
use std::{cell::Cell, collections::BTreeMap};

fn image(live: &Cell<usize>) -> Context<Run<'_>> {
    let file = Family::Ax200.file().0;
    let data = std::fs::read(format!("sysroot/System/Drivers/wifi/{file}")).unwrap();
    let sections = verify(Family::Ax200, &data).unwrap().sections.unwrap();
    Context::build(0x340, &sections, |n| {
        let base = 0x100000000 + live.get() as u64 * 32768;
        live.set(live.get() + 1);
        Some(Run {
            base,
            live,
            data: vec![0xaa; n * 4096],
        })
    })
    .unwrap()
}
fn complete(c: &mut Context<Run<'_>>) {
    c.pins[STATUS].data[0] = 1;
    c.pins[USED].data[0] = 1;
    c.pins[DATA].data[..12].copy_from_slice(&[72, 0, 0, 0, 1, 1, 0, 128, 0xfe, 0xca, 0, 0]);
}

#[test]
fn context_matches_intel_layout_and_dma_boundaries() {
    assert!(interval(0xfffff000, 2).is_err());
    assert!(interval(0xfffff000, 1).is_ok());
    assert!(interval(1 << 46, 1).is_err());
    let live = Cell::new(0);
    let c = image(&live);
    assert_eq!(live.get(), c.blocks());
    let bytes = &c.pins[0].data;
    assert_eq!(&bytes[..12], &[0x40, 3, 0, 0, 0xc0, 1, 0, 0, 0x80, 9, 0, 0]);
    for i in 1..=4 {
        assert_eq!(
            bytes[16 + i * 8..24 + i * 8],
            c.pins[i].address().to_le_bytes()
        );
    }
    assert_eq!(bytes[56], 2);
    assert_eq!(bytes[192..1728], c.image.map);
    assert!(bytes[1728..].iter().all(|&b| b == 0));
    for i in 0..POSTED {
        assert_eq!(
            c.pins[FREE].data[8 * i..8 * i + 8],
            (c.pins[DATA + i].base | ((i + 1) as u64)).to_le_bytes()
        );
    }
    drop(c);
    assert_eq!(live.get(), 0);
}

#[derive(Default)]
struct Mock {
    regs: BTreeMap<u32, u32>,
    master: bool,
    published: bool,
    error: bool,
    timeout: bool,
    stuck: bool,
    no_clock: bool,
}
impl Bus for Mock {
    fn read(&self, reg: u32) -> u32 {
        *self.regs.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, value: u32) {
        let mut v = value;
        match reg {
            GP if !self.no_clock => v |= CLOCK,
            INTA => v = self.read(INTA) & !value,
            0x44c => {
                assert!(self.master);
                assert_eq!(self.read(0x444), 0x03005c44);
                self.regs.insert(
                    INTA,
                    if self.error {
                        1 << 29
                    } else if self.timeout {
                        0
                    } else {
                        1
                    },
                );
            }
            0x1c80 => {
                assert_eq!(v, POSTED as u32);
                self.published = true;
            }
            RESET if !self.stuck && v & 0x200 != 0 => v |= 0x100,
            _ => {}
        }
        self.regs.insert(reg, v);
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, on: bool) -> bool {
        self.master = on;
        true
    }
}

#[test]
fn init_and_shutdown_paths() {
    for scenario in 0..9 {
        let live = Cell::new(0);
        let mut c = image(&live);
        let addr = c.address();
        complete(&mut c);
        let mut bus = Mock::default();
        bus.regs.insert(GP, RF_ON);
        match scenario {
            1 => bus.error = true,
            2 => bus.timeout = true,
            3 => c.pins[USED].data[0] = 0,
            4 => c.pins[DATA].data[8] = 0,
            5 => c.pins[STATUS].data[0] = 255,
            6 => {
                bus.regs.insert(GP, 0);
            }
            7 => c.pins[DATA].data[0] = 4,
            8 => c.pins[DATA].data[10] = 1,
            _ => {}
        }
        let result = diagnose(&mut bus, c);
        assert_eq!(result.is_ok(), scenario == 0);
        assert!(!bus.master);
        assert_eq!(live.get(), 0);
        assert_eq!(bus.published, !matches!(scenario, 1 | 2 | 6));
        if scenario == 6 {
            assert_eq!(bus.regs.len(), 1);
        } else {
            assert_eq!(bus.read(0x40), addr as u32);
            assert_eq!(bus.read(0x44), (addr >> 32) as u32);
            assert_eq!(bus.read(MASK), 0);
        }
    }
}

#[test]
fn unconfirmed_stop_never_recycles_dma() {
    let live = Cell::new(0);
    let mut c = image(&live);
    let n = c.blocks();
    complete(&mut c);
    let mut bus = Mock {
        stuck: true,
        ..Default::default()
    };
    bus.regs.insert(GP, RF_ON);
    assert_eq!(
        diagnose(&mut bus, c),
        Err("AX200 DMA stop unconfirmed, pages quarantined")
    );
    assert!(!bus.master);
    assert_eq!(live.get(), n);
}

#[test]
fn no_dma_when_clock_never_starts() {
    let live = Cell::new(0);
    let mut bus = Mock {
        no_clock: true,
        ..Default::default()
    };
    bus.regs.insert(GP, RF_ON);
    assert_eq!(diagnose(&mut bus, image(&live)), Err("AX200 clock timeout"));
    assert!(!bus.master);
    assert_eq!(live.get(), 0);
    assert!(!bus.regs.contains_key(&0x40));
}
