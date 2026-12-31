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
    gen3_status: Option<*mut u8>,
    pnvm_requested: bool,
    resets: usize,
    routed: bool,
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
            0x44c if matches!(self.read(0x444), 0x03005c00 | 0x03d05c00) => {
                assert_eq!(self.read(0x444) == 0x03d05c00, self.gen3_status.is_some());
                assert_eq!(v, 1 << 24);
                self.routed = true;
            }
            0x44c => {
                assert!(self.master && self.routed);
                if let Some(ptr) = self.gen3_status {
                    if self.read(0x444) == 0x03d05c04 {
                        assert_eq!(v, 1 << 20);
                        assert!(self.published);
                        self.pnvm_requested = true;
                        // The test context owns this page until shutdown.
                        unsafe { ptr.write_volatile(2) };
                        return;
                    }
                    assert_eq!(self.read(0x444), 0x03d05c44);
                    assert_eq!(self.read(0x128), 13944);
                    assert_ne!(self.read(0x120), 0);
                } else {
                    assert_eq!(self.read(0x444), 0x03005c44);
                }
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
            RESET if v & 0x80 != 0 => {
                // The software reset ends whatever used the card before.
                self.resets += 1;
                self.regs.insert(0, 0);
                self.regs.insert(GP, RF_ON);
                self.regs.insert(MASK, 0);
                v = 0;
            }
            RESET if !self.stuck && v & 0x200 != 0 => v |= 0x100,
            _ => {}
        }
        self.regs.insert(reg, v);
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, on: bool) -> bool {
        assert!(!on || self.resets > 0, "memory access before the reset");
        self.master = on;
        true
    }
}

#[test]
fn init_and_shutdown_paths() {
    for scenario in 0..10 {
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
            // The firmware of the computer used the card before.
            9 => bus.regs.extend([(0, OWN), (GP, RF_ON | CLOCK | 4 | 8), (MASK, 0x80000001)]),
            _ => {}
        }
        let result = diagnose(&mut bus, c);
        assert_eq!(result.is_ok(), matches!(scenario, 0 | 9));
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
        Err("Intel WLAN DMA stop unconfirmed, pages quarantined")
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
    assert_eq!(
        diagnose(&mut bus, image(&live)),
        Err("Intel WLAN clock timeout")
    );
    assert!(!bus.master);
    assert_eq!(live.get(), 0);
    assert!(!bus.regs.contains_key(&0x40));
}

#[test]
#[ignore = "requires Intel PNVM staged by the image build"]
fn gen3_iml_and_platform_completion() {
    let dir =
        std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").expect("set ANYOS_WIFI_DIR"));
    for (family, revision) in [(Family::Ax210, 0x420), (Family::Ax211, 0x370)] {
        let path = dir.join(crate::gen3::filename(family).unwrap());
        let pnvm = std::fs::read(path).unwrap();
        let image = std::fs::read(dir.join(family.file().0)).unwrap();
        let sections = verify(family, &image).unwrap().sections.unwrap();
        let iml = crate::gen3::loader(&image).unwrap();
        assert_eq!(iml.len(), 13944);
        assert!(crate::gen3::loader(&image[..image.len() - 1]).is_err());
        for case in 0..9 {
            let live = Cell::new(0);
            let mut board = pnvm.clone();
            if case == 7 {
                board[10] ^= 1;
            }
            let result = Context::prepare(revision, &sections, Some((iml, &board)), |n| {
                let base = 0x100000000 + live.get() as u64 * 32768;
                live.set(live.get() + 1);
                Some(Run {
                    base,
                    live: &live,
                    data: vec![0xaa; n * 4096],
                })
            });
            if case == 7 {
                assert!(result.is_err());
                assert_eq!(live.get(), 0);
                continue;
            }
            let mut ctx = result.unwrap();
            assert_eq!(ctx.blocks(), live.get());
            assert_eq!(ctx.pins[USED].data.len(), 8192);
            assert_eq!(ctx.pins[CMD].data.len(), 32768);
            assert_eq!(ctx.pins[CTX].data[68..72], [4, 0, 8, 0]);
            assert_eq!(ctx.pins[CTX].data[96..100], 1660u32.to_le_bytes());
            assert_eq!(
                ctx.pins[FREE].data[8..16],
                ctx.pins[DATA].base.to_le_bytes()
            );
            ctx.pins[STATUS].data[0] = 1;
            ctx.pins[USED].data[4] = 1;
            ctx.pins[USED].data[36] = 2;
            ctx.pins[DATA].data[..12]
                .copy_from_slice(&[148, 0, 0, 0, 1, 1, 0, 128, 0xfe, 0xca, 0, 0]);
            ctx.pins[DATA].data[124..136].copy_from_slice(&board[8..20]);
            ctx.pins[DATA + 1].data[..12]
                .copy_from_slice(&[8, 0, 0, 0, 0xfe, 12, 0, 128, 0, 0, 0, 0]);
            match case {
                1 => ctx.pins[DATA].data[125] ^= 1,
                2 => ctx.pins[USED].data[6] = 1,
                3 => ctx.pins[USED].data[36] = 1,
                4 => ctx.pins[DATA + 1].data[8] = 1,
                5 => ctx.pins[STATUS].data[0] = 2,
                6 => ctx.pins[DATA].data[0] = 72,
                8 => ctx.pins[STATUS].data[1] = 0x10,
                _ => {}
            }
            let status = ctx.pins[STATUS].data.as_mut_ptr();
            let mut bus = Mock {
                gen3_status: Some(status),
                ..Default::default()
            };
            bus.regs.insert(GP, RF_ON);
            let result = diagnose(&mut bus, ctx);
            assert_eq!(result.is_ok(), case == 0, "{family:?} {case} {result:?}");
            assert_eq!(bus.pnvm_requested, matches!(case, 0 | 3 | 4));
            assert_eq!(live.get(), 0);
            assert!(!bus.master);
        }
    }
}
