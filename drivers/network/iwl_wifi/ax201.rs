// SPDX-License-Identifier: MIT
//! QuZ / HR2 integrated 22000 transport. Reference: Linux v6.8 iwlwifi
//! pcie/{trans,trans-gen2}.c, mvm/fw.c, fw/api/{alive,nvm-reg,txq}.h.
//! A one-shot diagnostic, without RF transmission, scans or NVM writes.
use super::{poll, set, Bus, Result, CLOCK, GP, OWN, RESET, RF_ON, SLEEP};

/// CSR_HW_REV of the integrated Qu B-step, Qu C-step and QuZ MACs.
pub(super) fn integrated(revision: u32) -> bool {
    matches!(revision, 0x331 | 0x332 | 0x351)
}
const DEBUG: u32 = 0xa03440;
const DEBUG_LOCK: u32 = 0xa04d00;
const PERSISTENT: u32 = 1 << 12;
const HIPM: u32 = 0xa03458;
const FORCE_ACTIVE: u32 = 1 << 10;
const LTR_ENABLE: u32 = 0xa0348c;
const LTR: u32 = 0xa03480;
const INTERRUPTS: u32 = 0xa05c00;
const PRPH_WRITE: u32 = 0x444;
const PRPH_READ: u32 = 0x448;
const PRPH_VALUE: u32 = 0x44c;
const PRPH_RESULT: u32 = 0x450;

fn selector(reg: u32) -> u32 {
    0x03000000 | (reg & 0xfffff)
}
/// `None` while the clock of the chip is off.
fn peek(bus: &mut impl Bus, reg: u32) -> Option<u32> {
    bus.write(PRPH_READ, selector(reg));
    let val = bus.read(PRPH_RESULT);
    (val != u32::MAX && !matches!(val & !15, 0xa5a5a5a0 | 0x5a5a5a50)).then_some(val)
}
fn read(bus: &mut impl Bus, reg: u32) -> Result<u32> {
    peek(bus, reg).ok_or("Intel WLAN inaccessible peripheral")
}
fn write(bus: &mut impl Bus, reg: u32, value: u32) {
    bus.write(PRPH_WRITE, selector(reg));
    bus.write(PRPH_VALUE, value);
}

/// Take the adapter over. The management engine of the computer may hold it
/// and gives it up on request. Times as in the reference driver.
pub(super) fn claim(bus: &mut impl Bus) -> Result<()> {
    let ask = |bus: &mut _| -> Result<bool> {
        set(bus, 0, OWN)?;
        Ok(poll(bus, 0, OWN, OWN, 5))
    };
    if !ask(bus)? {
        set(bus, 0x250, 1 << 31)?;
        bus.delay(1000);
        let mut tries = 0;
        loop {
            if tries % 300 == 0 {
                set(bus, 0, 1 << 27)?;
            }
            if ask(bus)? {
                break;
            }
            tries += 1;
            if tries == 3000 {
                return Err("Intel WLAN held by the management engine");
            }
            bus.delay(500);
        }
    }
    set(bus, 0x88, 1 << 5)
}

pub(super) fn reset(bus: &mut impl Bus) -> Result<()> {
    set(bus, RESET, 0x80)?;
    bus.delay(5500);
    claim(bus)
}

/// The firmware of the computer or an earlier system may have asked the chip
/// to keep its state over a reset. Without a clock there is nothing to keep:
/// it only runs after `power`, so this must not wait for it.
pub(super) fn forget(bus: &mut impl Bus) -> Result<()> {
    let Some(state) = peek(bus, DEBUG).filter(|state| state & PERSISTENT != 0) else {
        return Ok(());
    };
    if peek(bus, DEBUG_LOCK).is_some_and(|lock| lock & 1 << 12 != 0) {
        return Err("Intel WLAN firmware persistence active");
    }
    write(bus, DEBUG, state & !PERSISTENT);
    Ok(())
}

pub(super) fn power(bus: &mut impl Bus) -> Result<()> {
    reset(bus)?;
    set(bus, GP, 4 | 8)?;
    bus.delay(2);
    if !poll(bus, GP, RF_ON | CLOCK | SLEEP, RF_ON | CLOCK, 2500) {
        return Err("Intel WLAN HIPM clock timeout");
    }
    let idle = read(bus, HIPM)? & !FORCE_ACTIVE;
    write(bus, HIPM, idle | FORCE_ACTIVE);
    bus.delay(20);
    write(bus, HIPM, idle | FORCE_ACTIVE | 3);
    bus.delay(20);
    write(bus, HIPM, idle | 3);
    reset(bus)
}

/// Report causes in CSR_INT, whatever used MSI-X before. From AX210 on the
/// block sits higher and the aperture is wider.
pub(super) fn interrupts(bus: &mut impl Bus, gen3: bool) {
    let block = if gen3 { 0x03000000 | INTERRUPTS + 0x300000 } else { selector(INTERRUPTS) };
    bus.write(PRPH_WRITE, block);
    bus.write(PRPH_VALUE, 1 << 24);
}

pub(super) fn configure(bus: &mut impl Bus, revision: u32) -> Result<()> {
    let cfg = bus.read(0);
    if cfg == u32::MAX || cfg & OWN == 0 || bus.read(0x28) != revision {
        return Err("Intel WLAN identity changed after reset");
    }
    // The pinned API 77 images for AX200 and AX201 share TLV 23 =
    // 0x00330018. Radio type 0, dash 1, step 2, MAC step and dash from the
    // revision. Clear ADC sampling, serial and D3 debug fields.
    let sku = 0x9000 | (revision & 15);
    bus.write(0, (cfg & !0xff8f) | sku);
    // Request 250 us for snoop and no-snoop. The discrete adapter has a
    // CSR for it, the integrated one uses the HPM block.
    let timing = 0x88fa88fa;
    if !integrated(revision) {
        bus.write(0xd4, timing);
        return Ok(());
    }
    write(bus, LTR_ENABLE, 0xf);
    write(bus, LTR, timing);
    Ok(())
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) struct Info {
    pub version: u16,
    pub channels: u32,
    pub tx: u32,
    pub rx: u32,
}

// Three immutable, 64-byte-aligned first transfer buffers. Only a
// doorbell for the next command transfers ownership to DQA queue zero.
const COMMANDS: [(u8, u8, u8); 3] = [(3, 2, 2), (0, 12, 0), (2, 12, 0)];
pub(super) fn stage(queue: &mut [u8], payload: &mut [u8], base: u64) {
    for (i, (cmd, group, flags)) in COMMANDS.iter().copied().enumerate() {
        let offset = i * 64;
        payload[offset..offset + 12]
            .copy_from_slice(&[cmd, group, i as u8, 0, 4, 0, 0, 0, flags, 0, 0, 0]);
        let desc = &mut queue[i * 256..][..12];
        desc[..4].copy_from_slice(&[1, 0, 12, 0]);
        desc[4..].copy_from_slice(&(base + offset as u64).to_le_bytes());
    }
}

#[derive(Default)]
pub(super) struct Init {
    pub channels: super::scan::Channels,
    alive: bool,
    submitted: usize,
    completed: usize,
    notified: bool,
    pub info: Option<Info>,
}

impl Init {
    pub(super) fn timeout(&self) -> &'static str {
        match (self.submitted, self.completed) {
            (0, _) => "Intel WLAN ALIVE timeout",
            (1, _) => "Intel WLAN INIT_EXTENDED_CFG timeout",
            (2, 1) => "Intel WLAN NVM_ACCESS_COMPLETE timeout",
            (2, _) => "Intel WLAN INIT_COMPLETE timeout",
            _ => "Intel WLAN NVM_GET_INFO timeout",
        }
    }

    /// hdr includes len_n_flags and the four-byte device response header.
    /// Snapshot only the known prefix of the NVM reply. No device addresses
    /// in ALIVE (including v6 IMR) or pointers from NVM are dereferenced.
    pub(super) fn consume(
        &mut self,
        hdr: [u8; 12],
        size: usize,
        nvm: impl FnOnce() -> [u8; 28],
    ) -> Result<bool> {
        let id = (hdr[4], hdr[5]);
        let seq = u16::from_le_bytes([hdr[6], hdr[7]]);
        if seq & 0x8000 != 0 {
            match id {
                (1, 0 | 1) => {
                    if self.alive || size != 148 || hdr[8..10] != [0xfe, 0xca] || hdr[10] & 1 != 0 {
                        return Err("Intel WLAN invalid ALIVE v6");
                    }
                    self.alive = true;
                    return Ok(true);
                }
                (4, 0 | 1) => {
                    if size != 4 || self.submitted != 2 || self.notified {
                        return Err("Intel WLAN unexpected INIT_COMPLETE");
                    }
                    self.notified = true;
                }
                _ => return Ok(false),
            }
        } else {
            if self.completed >= self.submitted || seq as usize != self.completed {
                return Err("Intel WLAN unmatched command sequence");
            }
            let (opcode, group, _) = COMMANDS[self.completed];
            if id != (opcode, group) {
                return Err("Intel WLAN unexpected command response");
            }
            if self.completed == 2 {
                // NVM_GET_INFO v4: 28 bytes followed by 110 channel slots.
                if size != 4 + 28 + 110 * 4 {
                    return Err("Intel WLAN invalid NVM length");
                }
                let prefix = nvm();
                let word = |i: usize| u32::from_le_bytes(prefix[i..i + 4].try_into().unwrap());
                let info = Info {
                    version: u16::from_le_bytes([prefix[4], prefix[5]]),
                    tx: word(12),
                    rx: word(16),
                    channels: word(24),
                };
                if word(0) & 1 != 0
                    || matches!(info.version, 0 | 0xffff)
                    || word(8) & 3 == 0
                    || !(1..=110).contains(&info.channels)
                    || !(1..=3).contains(&info.tx)
                    || !(1..=3).contains(&info.rx)
                {
                    return Err("Intel WLAN invalid NVM capability data");
                }
                self.info = Some(info);
            } else if size != 4 && !(size == 8 && hdr[8..12] == [0; 4]) {
                return Err("Intel WLAN init command rejected");
            }
            self.completed += 1;
        }
        Ok(self.completed == self.submitted
            && (self.completed == 1 || (self.completed == 2 && self.notified)))
    }

    pub(super) fn advance(&mut self, bus: &mut impl Bus) -> Result<()> {
        let gp = bus.read(GP);
        if self.submitted != self.completed
            || self.submitted >= 3
            || gp == u32::MAX
            || gp & (RF_ON | CLOCK | SLEEP) != RF_ON | CLOCK
        {
            return Err("Intel WLAN cannot advance command queue");
        }
        if self.submitted == 0 {
            bus.phase(3)
        }
        self.submitted += 1;
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        bus.write(0x460, self.submitted as u32);
        Ok(())
    }
}
