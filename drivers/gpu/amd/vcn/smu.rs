//! Granite Ridge MP1 13.0.5. The three SMU v1 mailbox registers are
//! outside BAR5. NBIF 7.3.0 exposes their byte addresses through the
//! PCIE_INDEX2 / PCIE_DATA2 pair, distinct from the MM_INDEX VRAM port.
use Register::{Data, Index};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Register {
    Index = 0x38 / 4,
    Data = 0x3c / 4,
}

/// # Safety
/// Implement only for an exclusively owned, awake Granite Ridge function
/// after full IP and harvest validation. Serialize *all* use of the index
/// pair and the graphics SMU mailbox. Provide ordered UC accesses and a
/// calibrated monotonic clock. After an ambiguous transfer, quarantine
/// the port until device reset. Mailbox snapshots alone cannot grant ownership.
pub unsafe trait Port {
    fn read(&mut self, reg: Register) -> u32;
    fn write(&mut self, reg: Register, value: u32);
    fn ticks(&self) -> u64;
    fn ticks_per_second(&self) -> u64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Clock,
    Owner,
    Offline,
    Transfer,
    Timeout,
    Busy,
    Prerequisite,
    UnknownCommand,
    Failed,
    Response(u32),
    Interface(u32),
    DpmDisabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub firmware: u32,
    pub interface: u32,
    /// Feature 36 in the enabled-feature map. Does not report power state.
    pub vcn_dpm: bool,
}

// SOC15_REG_OFFSET(MP1, 0, mmMP1_C2PMSG_n), in bytes.
// The constants in smu_v13_0_5_ppt.c include a 0xb00000-byte displacement.
const BASE: u32 = 4 * 0x16000 + 0xb00000;
const MSG: u32 = BASE + 4 * 0xbee142; // 2
const RESP: u32 = BASE + 4 * 0xbee261; // 33
const ARG: u32 = BASE + 4 * 0xbee262; // 34
const OK: u32 = 1;

#[derive(Clone, Copy)]
#[repr(u32)]
enum Command {
    Version = 2,
    PowerUpVcn = 6,
    EnabledFeatures = 16,
    DriverInterface = 25,
}

struct Mailbox<'a, P> {
    port: &'a mut P,
    selected: u32,
    budget: u64,
}

impl<P: Port> Mailbox<'_, P> {
    fn select(&mut self, address: u32) -> Result<(), Error> {
        if self.port.read(Index) != self.selected {
            return Err(Error::Owner);
        }
        self.port.write(Index, address);
        if self.port.read(Index) != address {
            // Do not restore an index now owned by another user.
            return Err(Error::Transfer);
        }
        self.selected = address;
        Ok(())
    }

    fn read(&mut self, address: u32) -> Result<u32, Error> {
        self.select(address)?;
        Ok(self.port.read(Data))
    }

    fn write(&mut self, address: u32, value: u32) -> Result<(), Error> {
        self.select(address)?;
        self.port.write(Data, value);
        // Flush the posted write. The MCU may already have consumed MSG.
        let echo = self.port.read(Data);
        if address != MSG && echo != value {
            return Err(Error::Transfer);
        }
        Ok(())
    }

    fn idle(&mut self) -> Result<(u32, u32), Error> {
        match self.read(RESP)? {
            OK => (),
            u32::MAX => return Err(Error::Offline),
            _ => return Err(Error::Owner),
        }
        let last = (self.read(MSG)?, self.read(ARG)?);
        if last.0 > u16::MAX as u32 || self.read(RESP)? != OK {
            return Err(Error::Owner);
        }
        Ok(last)
    }

    fn send(&mut self, last: &mut (u32, u32), command: Command) -> Result<u32, Error> {
        if self.idle()? != *last {
            return Err(Error::Owner);
        }
        let param = match command {
            Command::EnabledFeatures => 1, // upper 32 feature bits
            _ => 0,
        };
        self.write(RESP, 0)?;
        self.write(ARG, param)?;
        if self.read(RESP)? != 0 || self.read(MSG)? != last.0 {
            return Err(Error::Owner);
        }
        self.write(MSG, command as u32)?;
        let start = self.port.ticks();
        for _ in 0..500_000 {
            match self.read(RESP)? {
                0 => {
                    if self.port.ticks().wrapping_sub(start) >= self.budget {
                        break;
                    }
                    core::hint::spin_loop();
                }
                OK => {
                    *last = self.idle()?;
                    if last.0 != command as u32 {
                        return Err(Error::Owner);
                    }
                    return Ok(last.1);
                }
                0xfc => return Err(Error::Busy),
                0xfd => return Err(Error::Prerequisite),
                0xfe => return Err(Error::UnknownCommand),
                0xff => return Err(Error::Failed),
                u32::MAX => return Err(Error::Offline),
                status => return Err(Error::Response(status)),
            }
        }
        Err(Error::Timeout)
    }

    fn exchange(&mut self, power: bool) -> Result<Info, Error> {
        let mut last = self.idle()?;
        let firmware = self.send(&mut last, Command::Version)?;
        if matches!(firmware, 0 | u32::MAX) {
            return Err(Error::Offline);
        }
        let interface = self.send(&mut last, Command::DriverInterface)?;
        if interface != 5 {
            return Err(Error::Interface(interface));
        }
        let high = self.send(&mut last, Command::EnabledFeatures)?;
        if high == u32::MAX {
            return Err(Error::Offline);
        }
        let vcn_dpm = high & (1 << (36 - 32)) != 0;
        if power {
            if !vcn_dpm {
                return Err(Error::DpmDisabled);
            }
            self.send(&mut last, Command::PowerUpVcn)?;
        }
        Ok(Info {
            firmware,
            interface,
            vcn_dpm,
        })
    }
}

fn run(port: &mut impl Port, power: bool) -> Result<Info, Error> {
    let hz = port.ticks_per_second();
    if !(1_000_000..=100_000_000_000).contains(&hz) {
        return Err(Error::Clock);
    }
    let saved = port.read(Index);
    if saved == u32::MAX {
        return Err(Error::Offline);
    }
    let mut mailbox = Mailbox {
        port,
        selected: saved,
        budget: hz / 2,
    };
    let reply = mailbox.exchange(power);
    mailbox.select(saved)?;
    reply
}

/// Query firmware, ABI and enabled VCN DPM without changing power state.
pub fn probe(port: &mut impl Port) -> Result<Info, Error> {
    run(port, false)
}

/// Refresh all prerequisites immediately before requesting PowerUpVcn(0).
/// A successful return only confirms the SMU response.
///
/// # Safety
/// The caller must own VCN0 with authenticated firmware, reserved memory,
/// valid GPUVM mappings, IRQ routing, a prepared DPG startup sequence
/// and a recovery path. Never call this from the discovery-only path.
pub unsafe fn power_up_vcn(port: &mut impl Port) -> Result<Info, Error> {
    run(port, true)
}
