//! Intel LP GPIO pad register layout.
//! ACPI GPIO numbers are sparse group offsets, not IOAPIC GSIs.

pub(super) trait Registers {
    fn read(&mut self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, value: u32);
}

// Community windows and group sizes, in _CRS memory-resource order.
// Reference: Intel Tiger Lake PCH GPIO register layout and Linux
// drivers/pinctrl/intel/pinctrl-tigerlake.c (INTC1055 / INT34C5).
const GROUPS: [&[(u16, u32)]; 4] = [
    &[(0, 26), (32, 16), (64, 25)],
    &[(96, 8), (128, 24), (160, 21), (192, 24), (224, 27)],
    &[
        (256, 24),
        (288, 25),
        (u16::MAX, 6),
        (320, 25),
        (u16::MAX, 9),
    ],
    &[(352, 8), (u16::MAX, 9)],
];
const PADBAR: u32 = 0x0c;
const PAD_MODE: u32 = 0xf << 10;
const RX_DISABLE: u32 = 1 << 9;
const TX_DISABLE: u32 = 1 << 8;
const RX_INVERT: u32 = 1 << 23;
const EVENT_MODE: u32 = 3 << 25;
const ROUTE: u32 = 0xf << 17;
const CONFIG_MASK: u32 = PAD_MODE | RX_DISABLE | TX_DISABLE | RX_INVERT | EVENT_MODE | ROUTE;
const INPUT_LOW: u32 = TX_DISABLE | RX_INVERT;
// RXSTATE is read-only. TXSTATE is a writable latch even when the output
// buffer is disabled, so preserve it on every configuration write.
const RX_STATE: u32 = 1 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pin {
    pub community: usize,
    pub pad: u32,
    pub bit: u32,
    pub ownership: u32,
    pub ownership_mask: u32,
    pub enable: u32,
    pub status: u32,
    pub host_ownership: u32,
    lock: u32,
}

#[path = "../../../../../../drivers/input/intel_cnl_gpio.rs"]
mod cnl;

pub(super) fn locate(pin: u16) -> Option<Pin> {
    locate_in(pin, &GROUPS)
}

pub(super) fn locate_cnl(pin: u16) -> Option<Pin> {
    locate_in(pin, &cnl::GROUPS)
}

fn locate_in(pin: u16, layout: &[&[(u16, u32)]]) -> Option<Pin> {
    for (community, groups) in layout.iter().enumerate() {
        let mut pad = 0;
        let mut ownership_words = 0;
        for (index, &(base, size)) in groups.iter().enumerate() {
            let group = index as u32;
            if base != u16::MAX && pin >= base && u32::from(pin - base) < size {
                let offset = u32::from(pin - base);
                return Some(Pin {
                    community,
                    pad: pad + offset,
                    bit: 1 << offset,
                    ownership: 0x20 + (ownership_words + offset / 8) * 4,
                    ownership_mask: 0xf << ((offset % 8) * 4),
                    enable: 0x120 + group * 4,
                    status: 0x100 + group * 4,
                    host_ownership: 0xb0 + group * 4,
                    lock: 0x80 + group * 8,
                });
            }
            pad += size;
            ownership_words += size.div_ceil(8);
        }
    }
    None
}

/// Check that the parent interrupt can be dedicated to this one input.
/// This driver does not own any other GPIO pins and cannot acknowledge them.
pub(super) fn idle_community(regs: &mut impl Registers, community: usize) -> bool {
    GROUPS.get(community).is_some_and(|groups| {
        groups
            .iter()
            .enumerate()
            .all(|(group, _)| regs.read(0x120 + group as u32 * 4) == 0)
    })
}

pub(super) struct Claim {
    pin: Pin,
    cfg: u32,
    old_config: u32,
}

impl Pin {
    /// Offset of the pad register, if this pad belongs to the system
    fn config(&self, regs: &mut impl Registers, len: u64) -> Option<u32> {
        if len < 0x134 || regs.read(self.ownership) & self.ownership_mask != 0 {
            return None;
        }

        // These LP controllers have a four-DWORD pad register stride. Reject old
        // and newer incompatible controller revisions and out-of-range PADBAR.
        let revision = regs.read(0) >> 16;
        if !(0x92..0x110).contains(&revision) {
            return None;
        }
        let bar = regs.read(PADBAR);
        let cfg = bar.checked_add(self.pad.checked_mul(16)?)?;
        if bar < 0x140 || bar & 3 != 0 || u64::from(cfg) + 4 > len {
            return None;
        }
        Some(cfg)
    }

    /// Read the raw level of an input on a shared parent and recheck ownership
    /// every time. Never write: Linux sets up the pad for itself, here it stays
    /// as the firmware left it. Inversion, routes and whether events go to ACPI
    /// only concern interrupts and do not change the level that is read.
    pub(super) fn sample_low(&self, regs: &mut impl Registers, len: u64) -> Option<bool> {
        let cfg = self.config(regs, len)?;
        let value = regs.read(cfg);
        if value == u32::MAX || value & (PAD_MODE | RX_DISABLE | TX_DISABLE) != TX_DISABLE {
            return None;
        }
        Some(value & RX_STATE == 0)
    }

    /// Pad register, owner and ACPI mode, for the log if the pin is refused
    pub(super) fn state(&self, regs: &mut impl Registers, len: u64) -> Option<[u32; 3]> {
        let owner = if len < 0x134 { return None } else { regs.read(self.ownership) & self.ownership_mask };
        let cfg = regs.read(PADBAR).checked_add(self.pad * 16)?;
        let pad = if cfg & 3 == 0 && u64::from(cfg) + 4 <= len { regs.read(cfg) } else { u32::MAX };
        Some([pad, owner, u32::from(regs.read(self.host_ownership) & self.bit == 0)])
    }

    pub(super) fn claim(&self, regs: &mut impl Registers, len: u64) -> Option<Claim> {
        let cfg = self.config(regs, len)?;
        if regs.read(self.host_ownership) & self.bit == 0 || !idle_community(regs, self.community) {
            return None;
        }
        let old = regs.read(cfg);
        // Never steal outputs, alternate-function or SCI/SMI/NMI/direct-IOAPIC pads.
        if old == u32::MAX || old & (PAD_MODE | ROUTE) != 0 || old & TX_DISABLE == 0 {
            return None;
        }
        let new = (old & !CONFIG_MASK) | INPUT_LOW;
        if old & CONFIG_MASK != INPUT_LOW {
            if regs.read(self.lock) & self.bit != 0 {
                return None;
            }
            regs.write(cfg, new & !RX_STATE);
            if regs.read(cfg) & CONFIG_MASK != INPUT_LOW {
                regs.write(cfg, old & !RX_STATE);
                return None;
            }
        }
        // W1C only our pin, never acknowledge a sibling.
        regs.write(self.status, self.bit);
        Some(Claim {
            pin: *self,
            cfg,
            old_config: old,
        })
    }
}

impl Claim {
    pub(super) fn arm(&self, regs: &mut impl Registers) {
        regs.write(self.pin.status, self.pin.bit);
        let enabled = regs.read(self.pin.enable);
        regs.write(self.pin.enable, enabled | self.pin.bit);
    }

    pub(super) fn mask(&self, regs: &mut impl Registers) {
        let enabled = regs.read(self.pin.enable);
        regs.write(self.pin.enable, enabled & !self.pin.bit);
        regs.write(self.pin.status, self.pin.bit);
    }

    pub(super) fn pending(&self, regs: &mut impl Registers) -> bool {
        regs.read(self.pin.enable) & regs.read(self.pin.status) & self.pin.bit != 0
    }

    pub(super) fn release(&self, regs: &mut impl Registers) {
        self.mask(regs);
        let current = regs.read(self.cfg);
        if current & CONFIG_MASK != self.old_config & CONFIG_MASK {
            regs.write(
                self.cfg,
                ((current & !CONFIG_MASK) | (self.old_config & CONFIG_MASK)) & !RX_STATE,
            );
        }
    }
}

/// Sample a level once per arm, just like the masked interrupt path.
pub(super) struct SampledLine<R> {
    regs: R,
    pin: Pin,
    len: u64,
    pub(super) armed: bool,
}

impl<R: Registers> SampledLine<R> {
    pub(super) fn new(mut regs: R, pin: Pin, len: u64) -> Option<Self> {
        pin.sample_low(&mut regs, len)?;
        Some(Self {
            regs,
            pin,
            len,
            armed: false,
        })
    }

    pub(super) fn take(&mut self) -> Option<bool> {
        if !self.armed || !self.pin.sample_low(&mut self.regs, self.len)? {
            return Some(false);
        }
        self.armed = false;
        Some(true)
    }
}

// INTC1057 (Alder Lake-N), in _CRS order. See Linux pinctrl-alderlake.c,
// adln_communities. Never sample vGPIO or the HVCMOS group.
pub(super) fn locate_adln(pin: u16) -> Option<Pin> {
    const ADLN: [&[(u16, u32)]; 4] = [
        &[(0, 26), (32, 16), (64, 25)],
        &[(96, 8), (128, 20), (160, 24), (192, 21), (u16::MAX, 29)],
        &[(256, 24), (288, 25), (u16::MAX, 6), (320, 25)],
        &[(352, 8)],
    ];
    locate_in(pin, &ADLN)
}
