//! GB202 FSP secure-boot completion and synchronous, single-packet NVDM.
//! Register offsets are byte offsets in BAR0. GB202 selects GH100's EMEM
//! transport and GB100's capability query in NVIDIA's 570.144 HAL.
//! Only the query is published here. No clock, reset or DMA command.
pub const BOOT: usize = 0xad00bc;
pub const EMEMC: usize = 0x8f2ac0;
pub const EMEMD: usize = 0x8f2ac4;
pub const CMD_HEAD: usize = 0x8f2c00;
pub const CMD_TAIL: usize = 0x8f2c04;
pub const MSG_HEAD: usize = 0x8f2c80;
pub const MSG_TAIL: usize = 0x8f2c84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Timeout,
    Busy,
    Inaccessible,
    Pointer,
    Protocol,
    Rejected(u32),
}

/// Access limited to the GB202 BAR0 pages above. The caller must own the
/// RM port for this whole operation, with no concurrent FSP users.
pub trait Registers {
    fn read(&mut self, offset: usize) -> u32;
    fn write(&mut self, offset: usize, value: u32);
    fn wait_ms(&mut self);
}

fn sample(io: &mut impl Registers, offset: usize) -> Result<u32, Error> {
    match io.read(offset) {
        u32::MAX => Err(Error::Inaccessible),
        value if value >> 16 == 0xbadf => Err(Error::Inaccessible),
        value => Ok(value),
    }
}

/// GB202 uses the entire scratch register, not its low byte. Firmware
/// training can take seconds. Never use a GPU timer while FSP is booting.
pub fn wait_secure_boot(io: &mut impl Registers) -> Result<(), Error> {
    for _ in 0..5000 {
        if sample(io, BOOT)? == 0xff {
            return Ok(());
        }
        io.wait_ms();
    }
    Err(Error::Timeout)
}

fn pointers(io: &mut impl Registers, head: usize, tail: usize) -> Result<(u32, u32), Error> {
    let h = sample(io, head)?;
    let t = sample(io, tail)?;
    // RM owns the first 1024 bytes of EMEM channel zero.
    if (h | t) & 3 != 0 || h >= 1024 || t >= 1024 {
        return Err(Error::Pointer);
    }
    Ok((h, t))
}

fn idle(io: &mut impl Registers) -> Result<(), Error> {
    for (h, t) in [(CMD_HEAD, CMD_TAIL), (MSG_HEAD, MSG_TAIL)] {
        let (head, tail) = pointers(io, h, t)?;
        if head != tail {
            return Err(Error::Busy);
        }
    }
    Ok(())
}

fn cursor(io: &mut impl Registers, expected: u32) -> Result<(), Error> {
    if sample(io, EMEMC)? & 0xfffc != expected {
        return Err(Error::Pointer);
    }
    Ok(())
}

/// Query NVDM_TYPE_CLOCK_BOOST (0x20) via NVDM_TYPE_CAPS_QUERY (0x16).
/// The response carries the status of the *query*. No boost RPC is issued.
pub fn query_clock_capability(io: &mut impl Registers) -> Result<bool, Error> {
    if sample(io, BOOT)? != 0xff {
        return Err(Error::Busy);
    }
    idle(io)?;
    // Validate the port before writing, including a second idle sample.
    let old = sample(io, EMEMC)?;
    if old & !0x0300fffc != 0 {
        return Err(Error::Inaccessible);
    }
    idle(io)?;
    io.write(EMEMC, 1 << 24); // auto-increment on write, offset zero
    cursor(io, 0)?;
    for v in [0xc0000000, 0x1610de7e, 0x20] {
        io.write(EMEMD, v);
    }
    cursor(io, 12)?;
    io.write(CMD_TAIL, 8); // last dword, not the next free byte
    io.write(CMD_HEAD, 0);
    for _ in 0..1000 {
        let (head, tail) = pointers(io, MSG_HEAD, MSG_TAIL)?;
        if head == tail {
            io.wait_ms();
            continue;
        }
        // MCTP, NVDM, task, original command, error and optional 4-byte result.
        if head != 0 || !matches!(tail, 16 | 20) {
            return Err(Error::Protocol);
        }
        io.write(EMEMC, 1 << 25);
        cursor(io, 0)?;
        let mut reply = [0; 6];
        for v in &mut reply[..(tail as usize / 4) + 1] {
            *v = io.read(EMEMD);
        }
        cursor(io, tail + 4)?;
        if reply[0] & 0xf0000000 != 0xc0000000 || reply[1] != 0x1510de7e || reply[3] != 0x16 {
            // Do not acknowledge an unrelated command.
            return Err(Error::Protocol);
        }
        io.write(MSG_TAIL, 0);
        io.write(MSG_HEAD, 0);
        io.write(EMEMC, old);
        // Flush posted writes before relinquishing the port.
        if sample(io, EMEMC)? != old {
            return Err(Error::Pointer);
        }
        return match reply[4] {
            0 => Ok(true),
            0xa0 => Ok(false), // FSP_ERR_IFS_ERR_NOT_SUPPORTED
            code => Err(Error::Rejected(code)),
        };
    }
    Err(Error::Timeout)
}

// GSP and PFB diagnostics. All accesses below are read only. Never read
// BCR_CTRL, which is protected on Hopper and newer GSP-FMC deployments.
pub const FB_MIB: usize = 0x1183a4;
pub const WPR2_LO: usize = 0x1fa824;
pub const WPR2_HI: usize = 0x1fa828;
pub const GSP_ENGINE: usize = 0x1103c0;
pub const GSP_HWCFG2: usize = 0x1100f4;
pub const GSP_CPUCTL: usize = 0x111388;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Wpr2 { lo: u32, hi: u32 },
    Locked,
    Reset,
    Scrubbing,
    Active,
    Inactive,
}

/// NVIDIA RM rejects a cold boot while WPR2 is installed. On an idle
/// device, check the target mask and Falcon lockdown before touching
/// second-aperture RISC-V registers. Inactive is never a grant of VRAM.
pub fn state(io: &mut impl Registers) -> Result<State, Error> {
    let hi = sample(io, WPR2_HI)? >> 4;
    if hi != 0 {
        return Ok(State::Wpr2 {
            lo: sample(io, WPR2_LO)? >> 4,
            hi,
        });
    }
    let hw = io.read(GSP_HWCFG2);
    if hw == 0 || hw & 0xffffff00 == 0xbadf4100 {
        return Ok(State::Locked);
    }
    if hw == u32::MAX || hw >> 16 == 0xbadf {
        return Err(Error::Inaccessible);
    }
    if hw & (1 << 13) != 0 {
        return Ok(State::Locked);
    }
    if hw & (1 << 12) != 0 {
        return Ok(State::Scrubbing);
    }
    let engine = sample(io, GSP_ENGINE)?;
    match (engine >> 8) & 7 {
        0 => return Ok(State::Reset),
        2 if engine & 1 == 0 => {}
        _ => return Err(Error::Busy),
    }
    let cpu = sample(io, GSP_CPUCTL)?;
    if cpu & (1 << 7) != 0 {
        Ok(State::Active)
    } else {
        Ok(State::Inactive)
    }
}

/// GB202 follows the GA102 memory-size register. An invalid scratch value
/// cannot be replaced with a BAR size or nominal memory from the PCI ID.
pub fn fb_mib(io: &mut impl Registers) -> Result<u32, Error> {
    let size = sample(io, FB_MIB)?;
    if !(256..=65536).contains(&size) {
        return Err(Error::Inaccessible);
    }
    Ok(size)
}
