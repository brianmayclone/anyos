// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/i2c_sleep.rs
//! What a sleep without power erases in an I2C controller, and what comes back.
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/input/i2c_hid/designware.rs"]
mod designware;
use designware::*;
use std::collections::BTreeMap;

struct Chip {
    regs: BTreeMap<u32, u32>,
    lpss: bool,
    writes: usize,
}
impl Chip {
    fn new(lpss: bool) -> Self {
        let mut regs: BTreeMap<_, _> =
            [(0x14, 552), (0x18, 652), (0x1c, 160), (0x20, 320), (0x7c, 40)].into();
        if lpss {
            regs.extend([(0x200, 0x8000_0001), (0x204, 7), (0x210, 0x883)]);
        }
        Self { regs, lpss, writes: 0 }
    }
}
impl Registers for Chip {
    fn read(&mut self, reg: u32) -> u32 {
        // In reset the core does not answer.
        let reset = self.lpss && self.regs.get(&0x204).copied().unwrap_or(0) & 3 != 3;
        if reg < 0x200 && reset {
            return 0;
        }
        if reg == 0xfc {
            return 0x44570140;
        }
        self.regs.get(&reg).copied().unwrap_or(0)
    }
    fn write(&mut self, reg: u32, value: u32) {
        self.writes += 1;
        let reset = self.lpss && self.regs.get(&0x204).copied().unwrap_or(0) & 3 != 3;
        assert!(reg >= 0x200 || !reset, "core written in reset");
        self.regs.insert(reg, value);
    }
    fn millis(&self) -> u64 {
        0
    }
}

#[test]
fn settings_come_back_after_a_power_loss() {
    for lpss in [true, false] {
        let mut chip = Chip::new(lpss);
        let before = chip.regs.clone();
        let snapshot = remember(&mut chip, lpss).unwrap();
        assert!(revive(&mut chip, &snapshot));
        assert_eq!(chip.writes, 0, "nothing was lost");
        chip.regs.clear();
        assert!(revive(&mut chip, &snapshot));
        for (reg, value) in before {
            assert_eq!(chip.regs.get(&reg), Some(&value), "{reg:x}");
        }
    }
}
#[test]
fn unusable_controllers_are_not_remembered_or_touched() {
    let mut chip = Chip::new(true);
    let snapshot = remember(&mut chip, true).unwrap();
    chip.regs.insert(0x6c, 1);
    assert!(remember(&mut chip, true).is_none());
    assert!(!revive(&mut chip, &snapshot));
    assert_eq!(chip.writes, 0);
    chip.regs.insert(0x204, 0);
    assert!(remember(&mut chip, true).is_none());
}

#[allow(dead_code)]
#[path = "../../drivers/input/amd_pad.rs"]
mod amd;
#[path = "../../kernel/src/drivers/input/i2c_hid/bus/native.rs"]
mod native;

struct Port {
    deny: bool,
    requested: bool,
}

impl amd::Doorbell for Port {
    fn status(&mut self) -> u32 {
        (1 << 31) | if self.requested && self.deny { 3 } else { 0 }
    }
    fn issue(&mut self, release: bool) {
        self.requested = !release;
    }
    fn pause(&mut self) {}
}

#[test]
fn two_clients_restore_once_inside_a_grant_after_resume() {
    let mut chip = Chip::new(false);
    let snapshot = remember(&mut chip, false).unwrap();
    chip.regs.clear();
    let mut bus = native::Native::new(chip, true);
    let mut restores = 0;
    let mut accesses = 0;
    for deny in [true, false] {
        let mut arbiter = amd::Arbiter::new(Port { deny, requested: false });
        for client in [0x15, 0x2c] {
            let ok = arbiter.transfer(|| {
                accesses += 1;
                let controller = bus.access(|c| {
                    restores += 1;
                    assert!(revive(c, &snapshot));
                });
                assert_eq!(controller.read(0x14), 552);
                client == 0x2c // the first client does not respond
            });
            assert_eq!(ok, !deny && client == 0x2c);
        }
        assert_eq!((restores, accesses), if deny { (0, 0) } else { (1, 2) });
    }
}
