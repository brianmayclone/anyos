//! Host register model for Intel notebook GPIO touchpad providers.
#[path = "../../kernel/src/drivers/input/i2c_hid/gpio/pins.rs"]
mod pins;

use pins::{locate, Registers};
use std::collections::BTreeMap;

struct Bank {
    data: BTreeMap<u32, u32>,
    writes: Vec<(u32, u32)>,
    stuck_low: Option<(u32, u32)>,
}

impl Registers for Bank {
    fn read(&mut self, reg: u32) -> u32 {
        assert!(reg < 0x1000, "register outside modeled community");
        self.data.get(&reg).copied().unwrap_or(0)
    }

    fn write(&mut self, reg: u32, value: u32) {
        assert!(reg < 0x1000, "register outside modeled community");
        self.writes.push((reg, value));
        // Intel interrupt status registers are write-one-to-clear.
        if (0x100..0x120).contains(&reg) {
            let remaining = self.read(reg) & !value;
            self.data.insert(reg, remaining);
        } else {
            let value = match self.stuck_low {
                Some((cfg, mask)) if reg == cfg => value & !mask,
                _ => value,
            };
            self.data.insert(reg, value);
        }
    }
}

fn bank(pin: pins::Pin) -> Bank {
    let mut data = BTreeMap::new();
    data.insert(0, 0x0094_0000);
    data.insert(0x0c, 0x700);
    data.insert(pin.host_ownership, pin.bit);
    data.insert(0x700 + pin.pad * 16, 1 << 8); // TX disabled
    Bank {
        data,
        writes: Vec::new(),
        stuck_low: None,
    }
}

#[test]
fn failed_configuration_restores_pad_and_preserves_tx_latch() {
    let pin = locate(32).unwrap();
    let cfg = 0x700 + pin.pad * 16;
    let mut regs = bank(pin);
    let old = (1 << 8) | 1;
    regs.data.insert(cfg, old);
    // Treat RXINV as stuck low so the first write only partly succeeds.
    regs.stuck_low = Some((cfg, 1 << 23));
    assert!(pin.claim(&mut regs, 0x1000).is_none());
    assert_eq!(regs.read(cfg), old);
    assert_eq!(regs.writes.len(), 2);
    assert!(regs
        .writes
        .iter()
        .all(|&(reg, value)| reg == cfg && value & 1 != 0));
}

#[test]
fn sparse_acpi_number_resolves_to_correct_pad() {
    let first = locate(0).unwrap();
    assert_eq!((first.community, first.pad, first.bit), (0, 0, 1));
    let second = locate(32).unwrap();
    assert_eq!((second.community, second.pad, second.bit), (0, 26, 1));
    assert_eq!((second.enable, second.status), (0x124, 0x104));
    let last = locate(359).unwrap();
    assert_eq!((last.community, last.pad, last.bit), (3, 7, 1 << 7));
    for hole in [26, 31, 48, 63, 89, 95, 360, 383, u16::MAX] {
        assert!(locate(hole).is_none(), "hole {hole}");
    }
}

#[test]
fn refuses_foreign_firmware_owned_and_out_of_range_pads() {
    let pin = locate(32).unwrap();
    let cfg = 0x700 + pin.pad * 16;
    for (register, value, len) in [
        (pin.ownership, pin.ownership_mask, 0x1000),
        (pin.host_ownership, 0, 0x1000),
        (pin.enable, 2, 0x1000),
        (cfg, (1 << 8) | (1 << 10), 0x1000), // native alternate function
        (cfg, (1 << 8) | (1 << 20), 0x1000), // direct IOAPIC route
        (cfg, 1, 0x1000),                    // active GPIO output, high
        (0x0c, 0xffff_fffc, 0x1000),         // bad PADBAR
        (0, 0xffff_ffff, 0x1000),            // unknown revision
        (0x0c, 0x700, u64::from(cfg)),       // truncated window
    ] {
        let mut regs = bank(pin);
        regs.data.insert(register, value);
        assert!(pin.claim(&mut regs, len).is_none(), "reg {register:#x}");
        assert!(regs.writes.is_empty());
    }
}

#[test]
fn claim_pending_mask_and_release_preserve_other_pins() {
    let pin = locate(32).unwrap();
    let cfg = 0x700 + pin.pad * 16;
    let mut regs = bank(pin);
    regs.data.insert(pin.status, pin.bit | 2);
    let old = (1 << 16) | (1 << 8) | 1;
    regs.data.insert(cfg, old);
    let claim = pin.claim(&mut regs, 0x1000).unwrap();
    assert_eq!(regs.read(pin.status), 2);
    assert_eq!(regs.read(cfg), old | (1 << 8) | (1 << 23));
    claim.arm(&mut regs);
    assert_eq!(regs.read(pin.enable), pin.bit);
    assert!(!claim.pending(&mut regs));
    regs.data.insert(pin.status, pin.bit | 2);
    assert!(claim.pending(&mut regs));

    // A sibling's subsequently enabled state must survive our mask/release.
    regs.data.insert(pin.enable, pin.bit | 2);
    claim.mask(&mut regs);
    assert!(!claim.pending(&mut regs));
    assert_eq!(regs.read(pin.enable), 2);
    assert_eq!(regs.read(pin.status), 2);

    regs.data.insert(cfg, regs.data[&cfg] | (1 << 30));
    claim.release(&mut regs);
    assert_eq!(regs.read(cfg), old | (1 << 30));
    assert!(regs
        .writes
        .iter()
        .all(|&(reg, value)| reg != cfg || value & 1 != 0)); // never clear the output latch
    assert_eq!(regs.read(pin.enable), 2);
    assert!(regs
        .writes
        .iter()
        .all(|&(reg, value)| reg != pin.status || value == pin.bit));
}

#[test]
fn shared_parent_samples_only_the_selected_input_without_writes() {
    let pin = locate(32).unwrap();
    let mut regs = bank(pin);
    regs.data.insert(pin.enable, 2);
    regs.data.insert(pin.status, 2);
    let cfg = 0x700 + pin.pad * 16;
    regs.data.insert(cfg, (1 << 8) | 2);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(false));
    regs.data.insert(cfg, 1 << 8);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(true));
    regs.data.insert(pin.ownership, pin.ownership_mask);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), None);
    assert!(regs.writes.is_empty());
}

#[test]
fn shared_parent_reads_any_input_and_refuses_other_pads() {
    let pin = locate(32).unwrap();
    let mut regs = bank(pin);
    assert_eq!(pin.sample_low(&mut regs, 0x700), None);
    // Neither an input: receiver off, other function, output, no device
    for value in [1 << 8 | 1 << 9, 1 << 8 | 1 << 10, 0, u32::MAX] {
        regs.data.insert(0x700 + pin.pad * 16, value);
        assert_eq!(pin.sample_low(&mut regs, 0x1000), None);
        assert_eq!(pin.state(&mut regs, 0x1000), Some([value, 0, 0]));
    }
    // Interrupt settings of the firmware do not change the level itself.
    regs.data.insert(pin.enable, pin.bit);
    regs.data.insert(pin.host_ownership, 0);
    for flag in [0, 1 << 17, 1 << 20, 1 << 23] {
        for level in [0, 2] {
            regs.data.insert(0x700 + pin.pad * 16, 1 << 8 | flag | level);
            assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(level == 0));
        }
    }
    assert!(regs.writes.is_empty());
}

#[test]
fn shared_parent_stuck_level_needs_explicit_rearm() {
    let pin = locate(32).unwrap();
    let mut line = pins::SampledLine::new(bank(pin), pin, 0x1000).unwrap();
    assert_eq!(line.take(), Some(false));
    for _ in 0..8 {
        line.armed = true;
        assert_eq!(line.take(), Some(true));
        assert_eq!(line.take(), Some(false));
    }
}

#[test]
fn cannon_lake_lp_uses_three_windows_and_samples_physical_pads_only() {
    for (number, community, pad) in [
        (0, 0, 0), (24, 0, 24), (32, 0, 25), (57, 0, 50), (64, 0, 51), (71, 0, 58),
        (96, 1, 0), (120, 1, 24), (128, 1, 25), (151, 1, 48), (160, 1, 49), (183, 1, 72),
        (256, 2, 0), (279, 2, 23), (288, 2, 24), (311, 2, 47),
    ] {
        let pin = pins::locate_cnl(number).unwrap();
        assert_eq!((pin.community, pin.pad), (community, pad));
    }
    for hole in [25, 31, 58, 72, 95, 121, 152, 184, 192, 224, 255, 280, 312, 352, u16::MAX] {
        assert!(pins::locate_cnl(hole).is_none());
    }
    let pin = pins::locate_cnl(288).unwrap();
    assert_eq!((pin.ownership, pin.host_ownership, pin.enable), (0x2c, 0xb4, 0x124));
    let mut regs = bank(pin);
    let cfg = 0x700 + 24 * 16;
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(true));
    regs.data.insert(cfg, 1 << 8 | 2);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(false));
    regs.data.insert(pin.ownership, 1);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), None);
    assert!(regs.writes.is_empty());
}

#[test]
fn alder_lake_n_uses_sparse_physical_groups_in_four_windows() {
    // Hardware group order and lengths from Intel's INTC1057 layout.
    // Unlike Tiger Lake, GPP_I precedes GPP_H and GPP_D in community 1.
    for (number, community, pad) in [
        (0, 0, 0), (25, 0, 25), (32, 0, 26), (47, 0, 41),
        (64, 0, 42), (88, 0, 66),
        (96, 1, 0), (103, 1, 7), (128, 1, 8), (147, 1, 27),
        (160, 1, 28), (183, 1, 51), (192, 1, 52), (212, 1, 72),
        (256, 2, 0), (279, 2, 23), (288, 2, 24), (312, 2, 48),
        (320, 2, 55), (344, 2, 79), (352, 3, 0), (359, 3, 7),
    ] {
        let pin = pins::locate_adln(number).unwrap();
        assert_eq!((pin.community, pin.pad), (community, pad), "pin {number}");
    }
    for hole in [
        26, 31, 48, 63, 89, 95, 104, 127, 148, 159, 184, 191, 213, 223,
        224, 236, 252, 255, 280, 287, 313, 319, 345, 351, 360, u16::MAX,
    ] {
        assert!(pins::locate_adln(hole).is_none(), "hole {hole}");
    }
    let pin = pins::locate_adln(320).unwrap();
    // HVCMOS is not a public pin range, but its six pads still occupy
    // physical pad slots and a pad-ownership DWORD before GPP_E.
    assert_eq!(pin.ownership, 0x40);
    assert_eq!(pin.ownership_mask, 0xf);
    assert_eq!(pin.host_ownership, 0xbc);
    assert_eq!((pin.enable, pin.status, pin.bit), (0x12c, 0x10c, 1));
}

#[test]
fn alder_lake_n_sampling_preserves_gpio_registers() {
    let pin = pins::locate_adln(192).unwrap();
    let mut regs = bank(pin);
    let cfg = 0x700 + pin.pad * 16;
    regs.data.insert(pin.enable, 2);
    regs.data.insert(pin.status, 2);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(true));
    regs.data.insert(cfg, (1 << 8) | 2);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), Some(false));
    regs.data.insert(pin.ownership, pin.ownership_mask);
    assert_eq!(pin.sample_low(&mut regs, 0x1000), None);
    assert_eq!(regs.read(pin.status), 2);
    assert!(regs.writes.is_empty());
}
