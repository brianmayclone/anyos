//! Scoped PCI memory decoding and D0 for the firmware-assigned LPSS BAR.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AccessError {
    Identity,
    Bar,
    Command,
    Capability,
    Power,
    ResetRequired,
    Decode,
}

pub(super) trait Config {
    fn read(&self, offset: u8) -> u32;
    fn write32(&self, offset: u8, value: u32) -> bool;
    fn write16(&self, offset: u8, value: u16) -> bool;
    fn wait_ms(&self, ms: u32);
}

pub(super) fn checked_bar(
    cfg: &impl Config,
    id: u32,
    assigned: &[u32; 6],
) -> Result<u64, AccessError> {
    if cfg.read(0) != id {
        return Err(AccessError::Identity);
    }
    let low = cfg.read(0x10);
    if low != assigned[0] {
        return Err(AccessError::Bar);
    }
    let high = match low & 15 {
        0 => 0,
        4 if cfg.read(0x14) == assigned[1] => u64::from(assigned[1]) << 32,
        _ => return Err(AccessError::Bar),
    };
    let address = high | u64::from(low & !15);
    if address < 0x100000 || address & 4095 != 0 || address >= 1 << 52 {
        return Err(AccessError::Bar);
    }
    Ok(address)
}

fn power_register(cfg: &impl Config) -> Result<Option<u8>, AccessError> {
    if cfg.read(4) >> 16 & 0x10 == 0 {
        return Ok(None);
    }
    let mut next = cfg.read(0x34) as u8 & !3;
    let mut visited = 0u64;
    while next != 0 {
        if next < 0x40 || visited & (1u64 << (next / 4)) != 0 {
            return Err(AccessError::Capability);
        }
        visited |= 1u64 << (next / 4);
        let cap = cfg.read(next);
        if cap == u32::MAX {
            return Err(AccessError::Capability);
        }
        if cap & 255 == 1 {
            return if next <= 0xf8 {
                Ok(Some(next + 4))
            } else {
                Err(AccessError::Capability)
            };
        }
        next = (cap >> 8) as u8 & !3;
    }
    Ok(None)
}

pub(super) struct Lease<C: Config> {
    cfg: C,
    command: u16,
    changed_command: bool,
    /// Identity of a function that got its address from us
    restored_bar: Option<u32>,
    power: Option<(u8, u16)>,
}

impl<C: Config> Lease<C> {
    /// Caller has validated and mapped the firmware-assigned BAR and checked
    /// exclusive ownership of the PCI function.
    pub(super) fn acquire(cfg: C, id: u32, bars: &[u32; 6]) -> Result<Self, AccessError> {
        let address = checked_bar(&cfg, id, bars)?;
        Self::enable(cfg, id, bars, address, false)
    }

    /// Give an unassigned function an address. The caller validates the
    /// address, memory map, BDF and ownership.
    pub(super) fn restore(cfg: C, id: u32, address: u64) -> Result<Self, AccessError> {
        if cfg.read(0) != id {
            return Err(AccessError::Identity);
        }
        if !(0x100000..1 << 52).contains(&address)
            || address & 4095 != 0
            || cfg.read(0x10) != 4
            || cfg.read(0x14) != 0
        {
            return Err(AccessError::Bar);
        }
        let bars = [address as u32 | 4, (address >> 32) as u32, 0, 0, 0, 0];
        Self::enable(cfg, id, &bars, address, true)
    }

    fn enable(
        cfg: C,
        id: u32,
        bars: &[u32; 6],
        address: u64,
        restore: bool,
    ) -> Result<Self, AccessError> {
        let command = cfg.read(4) as u16;
        if command == u16::MAX || (restore && command != 0) {
            return Err(AccessError::Command);
        }
        let pm = power_register(&cfg)?;
        let mut lease = Self {
            cfg,
            command,
            changed_command: false,
            restored_bar: None,
            power: None,
        };
        if let Some(offset) = pm {
            let value = lease.cfg.read(offset) as u16;
            if value == u16::MAX {
                return Err(AccessError::Power);
            }
            if value & 3 != 0 {
                // D3hot only. Never power up a bus mastering device.
                if command & 4 != 0 || value & 3 != 3 {
                    return Err(AccessError::Power);
                }
                // Do not risk losing firmware programming on a soft reset.
                // A function without an address has none to lose.
                if value & 0x0008 == 0 && !restore {
                    return Err(AccessError::ResetRequired);
                }
                lease.power = Some((offset, value));
                // PME Status is W1C, avoid acknowledging it.
                if !lease.cfg.write16(offset, value & !0x8003) {
                    return Err(AccessError::Power);
                }
                lease.cfg.wait_ms(10);
                if lease.cfg.read(offset) & 3 != 0 {
                    return Err(AccessError::Power);
                }
            }
        }
        if restore {
            // Recheck after wake. Write both halves with decode off.
            if lease.cfg.read(0) != id
                || lease.cfg.read(4) as u16 != 0
                || lease.cfg.read(0x10) != 4
                || lease.cfg.read(0x14) != 0
            {
                return Err(AccessError::Bar);
            }
            lease.restored_bar = Some(id);
            if !lease.cfg.write32(0x14, bars[1]) || !lease.cfg.write32(0x10, bars[0]) {
                return Err(AccessError::Bar);
            }
        }
        // Revalidate before enabling decode, even after a non-resetting transition.
        if checked_bar(&lease.cfg, id, bars) != Ok(address) {
            return Err(AccessError::Bar);
        }
        if lease.cfg.read(4) as u16 != command {
            return Err(AccessError::Command);
        }
        if command & 2 == 0 {
            if command & 4 != 0 {
                return Err(AccessError::Command);
            }
            lease.changed_command = true;
            if !lease.cfg.write16(4, command | 2) || lease.cfg.read(4) as u16 != (command | 2) {
                return Err(AccessError::Decode);
            }
        }
        Ok(lease)
    }
}

impl<C: Config> Drop for Lease<C> {
    fn drop(&mut self) {
        if self.restored_bar.is_some_and(|id| self.cfg.read(0) != id) {
            return;
        }
        if self.changed_command {
            self.cfg.write16(4, self.command);
        }
        if self.restored_bar.is_some() {
            // Never relocate live MMIO, including after a failed disable.
            if self.cfg.read(4) as u16 != 0 {
                return;
            }
            self.cfg.write32(0x10, 4);
            self.cfg.write32(0x14, 0);
        }
        if let Some((offset, original)) = self.power {
            self.cfg.write16(offset, original & !0x8000);
            self.cfg.wait_ms(10);
        }
    }
}
