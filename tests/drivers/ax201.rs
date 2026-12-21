// SPDX-License-Identifier: MIT
//! Host-only QuZ model. The real microcode is verified and staged but never
//! run by the host. Simulated hardware releases each reply on its doorbell.
use super::*;
use crate::{verify, Family, Run};
use std::{cell::Cell, collections::BTreeMap};

struct Device {
    csr: BTreeMap<u32, u32>,
    prph: BTreeMap<u32, u32>,
    status: *mut u8,
    master: bool,
    started: bool,
    reset: usize,
    hipm: Vec<u32>,
    commands: Vec<u32>,
    scenario: usize,
}
impl Bus for Device {
    fn read(&self, reg: u32) -> u32 {
        if reg == 0x450 {
            let address = self.csr[&0x448];
            return *self.prph.get(&address).unwrap_or(&0);
        }
        *self.csr.get(&reg).unwrap_or(&0)
    }
    fn write(&mut self, reg: u32, mut val: u32) {
        match reg {
            0x44c => {
                let address = self.csr[&0x444];
                if address == 0x03005c44 {
                    assert!(self.master);
                    assert_eq!(self.prph[&0x0300348c], 15);
                    assert_eq!(self.prph[&0x03003480], 0x88fa88fa);
                    assert_eq!(self.csr[&0] & 0xff8f, 0x9001);
                    assert_eq!(self.reset, 2);
                    self.started = true;
                    self.csr.insert(INTA, 1);
                } else {
                    assert!(!self.master);
                    if address == 0x03003458 {
                        self.hipm.push(val)
                    }
                    if self.scenario == 1 && address == 0x03003480 {
                        return;
                    }
                    self.prph.insert(address, val);
                }
            }
            GP => val |= CLOCK,
            INTA => val = self.read(INTA) & !val,
            RESET if val & 0x200 != 0 => val |= 0x100,
            RESET if val & 0x80 != 0 => {
                self.reset += 1;
                self.csr.insert(0, 0);
                self.csr.insert(GP, RF_ON);
                val = 0;
            }
            0x1c80 => {
                assert!(self.master && self.started);
                assert_eq!(val, POSTED as u32);
                unsafe {
                    self.status
                        .write_volatile(if self.scenario == 4 { 2 } else { 1 })
                }
            }
            0x460 => {
                assert!(self.master && self.started);
                self.commands.push(val);
                assert_eq!(val, self.commands.len() as u32);
                let closed = match val {
                    1 => 2,
                    2 if self.scenario == 8 => 3,
                    2 => 4,
                    3 => 5,
                    _ => unreachable!(),
                };
                unsafe { self.status.write_volatile(closed) }
            }
            _ => {}
        }
        self.csr.insert(reg, val);
    }
    fn delay(&self, _: u64) {}
    fn master(&mut self, on: bool) -> bool {
        self.master = on;
        true
    }
}

fn init<'a>(sections: &Sections<'_>, live: &'a Cell<usize>) -> Context<Run<'a>> {
    Context::build(0x351, sections, |n| {
        let base = 0x140000000 + live.get() as u64 * 32768;
        live.set(live.get() + 1);
        Some(Run {
            base,
            live,
            data: vec![0xaa; n * 4096],
        })
    })
    .unwrap()
}

fn run(sections: &Sections<'_>, scenario: usize) -> (Result<Option<Info>>, Vec<u32>) {
    let live = Cell::new(0);
    let mut c = init(sections, &live);
    let payload = &c.pins[DATA + POSTED];
    for (i, (cmd, group, flags)) in [(3, 2, 2), (0, 12, 0), (2, 12, 0)].into_iter().enumerate() {
        let tfd = &c.pins[CMD].data[i * 256..][..256];
        assert_eq!(&tfd[..4], &[1, 0, 12, 0]);
        assert_eq!(&tfd[4..12], &(payload.base + (i * 64) as u64).to_le_bytes());
        assert!(tfd[12..].iter().all(|&b| b == 0));
        assert_eq!(
            &payload.data[i * 64..][..12],
            &[cmd, group, i as u8, 0, 4, 0, 0, 0, flags, 0, 0, 0]
        );
    }
    for (i, hdr) in [
        [148, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0],
        [4, 0, 0, 0, 3, 2, 0, 0, 0, 0, 0, 0],
        [4, 0, 0, 0, 0, 12, 1, 0, 0, 0, 0, 0],
        [4, 0, 0, 0, 4, 0, 0, 128, 0, 0, 0, 0],
        [216, 1, 0, 0, 2, 12, 2, 0, 0, 0, 0, 0],
    ]
    .into_iter()
    .enumerate()
    {
        c.pins[USED].data[i * 4] = (i + 1) as u8;
        c.pins[DATA + i].data[..12].copy_from_slice(&hdr);
    }
    let nvm = &mut c.pins[DATA + 4].data;
    for (i, val) in [(12, 1), (16, 3), (20, 3), (24, 3), (32, 51)] {
        nvm[i] = val
    }
    let mut prph = BTreeMap::new();
    match scenario {
        2 => {
            prph.insert(0x03003440, 1 << 12);
        }
        3 => c.pins[DATA].data[0] = 132,
        5 => c.pins[DATA + 1].data[6] = 1,
        6 => nvm[32] = 111,
        7 => nvm[8] = 1,
        9 => c.pins.swap(DATA + 2, DATA + 3),
        10 => nvm[0] = 4,
        11 => c.pins[DATA].data[10] = 1,
        12 => c.pins[DATA + 1].data[4] = 0,
        _ => {}
    }
    let mut dev = Device {
        csr: BTreeMap::from([(GP, RF_ON), (0x28, 0x351)]),
        prph,
        status: c.pins[STATUS].data.as_mut_ptr(),
        master: false,
        started: false,
        reset: 0,
        hipm: Vec::new(),
        commands: Vec::new(),
        scenario,
    };
    let result = diagnose(&mut dev, c);
    assert!(!dev.master);
    assert_eq!(live.get(), 0);
    assert_eq!(dev.read(0) & OWN, 0);
    if scenario == 2 {
        assert_eq!(dev.reset, 0)
    } else {
        assert_eq!(dev.hipm, [1024, 1027, 3]);
        assert_eq!(dev.reset, 3);
    }
    assert_eq!(dev.started, !matches!(scenario, 1 | 2));
    (result, dev.commands)
}

#[test]
fn reject_repeated_alive_and_rf_kill_before_command() {
    let mut state = ax201::Init::default();
    let mut device = Device {
        csr: BTreeMap::from([(GP, RF_ON | CLOCK)]),
        prph: BTreeMap::new(),
        status: std::ptr::null_mut(),
        master: false,
        started: false,
        reset: 0,
        hipm: Vec::new(),
        commands: Vec::new(),
        scenario: 0,
    };
    assert_eq!(state.timeout(), "AX201 ALIVE timeout");
    let alive = [148, 0, 0, 0, 1, 0, 0, 128, 0xfe, 0xca, 0, 0];
    assert!(state.consume(alive, 148, || panic!()).unwrap());
    assert!(state.consume(alive, 148, || panic!()).is_err());
    device.csr.insert(GP, 0);
    assert!(state.advance(&mut device).is_err());
    assert!(device.commands.is_empty());
}

#[test]
#[ignore = "uses the pinned QuZ-HR API 77 image in ANYOS_WIFI_DIR"]
fn quz_hr_dqa_boot_and_failure_paths() {
    let dir = std::path::PathBuf::from(std::env::var_os("ANYOS_WIFI_DIR").unwrap());
    let bytes = std::fs::read(dir.join(Family::Ax201.file().0)).unwrap();
    let parts = verify(Family::Ax201, &bytes).unwrap().sections.unwrap();
    for scenario in 0..=12 {
        let (result, sent) = run(&parts, scenario);
        if matches!(scenario, 0 | 9) {
            assert_eq!(
                result,
                Ok(Some(Info {
                    version: 1,
                    tx: 3,
                    rx: 3,
                    channels: 51
                }))
            );
            assert_eq!(sent, [1, 2, 3])
        } else {
            assert!(result.is_err(), "case {scenario}");
            if matches!(scenario, 1..=4 | 11) {
                assert!(sent.is_empty())
            }
            if scenario == 8 {
                assert_eq!(result, Err("AX201 INIT_COMPLETE timeout"));
                assert_eq!(sent, [1, 2]);
            }
        }
    }
}
