// SPDX-License-Identifier: MIT
//! DisplayPort SST discovery for native GPU AUX channels. No mux writes,
//! link training or bandwidth requests during discovery. The port driver
//! owns HPD, power wells, the Type-C lane assignment and register access.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Disconnected,
    Timeout,
    Nack,
    Defer,
    Short,
    Invalid,
    Changed,
}

/// One AUX transaction, at most 16 payload bytes. Implementations must
/// bound the hardware wait, check HPD and invalidate stale port generations.
/// For I2C writes the payload is input. For both reads it is output.
pub trait Aux {
    fn transfer(&mut self, request: u8, address: u32, payload: &mut [u8]) -> Result<usize, Error>;
    fn generation(&self) -> Result<u64, Error>;
    fn delay_us(&mut self, us: u32);
}

const NATIVE_READ: u8 = 9;
const I2C_WRITE: u8 = 0;
const I2C_READ: u8 = 1;
const MOT: u8 = 4;
const DDC: u32 = 0x50;

fn transfer(aux: &mut dyn Aux, req: u8, addr: u32, data: &mut [u8]) -> Result<(), Error> {
    for attempt in 0..7 {
        match aux.transfer(req, addr, data) {
            Ok(n) if n == data.len() => return Ok(()),
            Ok(_) => return Err(Error::Short),
            Err(Error::Defer) if attempt < 6 => aux.delay_us(400),
            Err(e) => return Err(e),
        }
    }
    Err(Error::Timeout)
}

#[derive(Clone, Copy)]
pub struct Edid {
    pub data: [u8; 256],
    pub len: usize,
}

fn checksum(block: &[u8]) -> bool {
    block.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == 0
}

impl Edid {
    pub fn from_bytes(raw: &[u8]) -> Option<Self> {
        let base = raw.get(..128)?;
        if base[..8] != [0, 255, 255, 255, 255, 255, 255, 0] || !checksum(base) {
            return None;
        }
        let mut data = [0; 256];
        data[..128].copy_from_slice(base);
        let mut len = 128;
        if base[126] != 0 && raw.len() >= 256 && raw[128] != 0 && checksum(&raw[128..256]) {
            data[128..].copy_from_slice(&raw[128..256]);
            len = 256;
        }
        Some(Self { data, len })
    }
}

fn read_block(aux: &mut dyn Aux, offset: u8, block: &mut [u8]) -> Result<(), Error> {
    let result = (|| {
        transfer(aux, I2C_WRITE | MOT, DDC, &mut [offset])?;
        for chunk in block.chunks_mut(16) {
            transfer(aux, I2C_READ | MOT, DDC, chunk)?;
        }
        Ok(())
    })();
    // Address-only transaction without MOT releases the bus on errors too.
    let stop = transfer(aux, I2C_READ, DDC, &mut []);
    result.and(stop)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Budget {
    pub estimated_mbps: u32,
    pub allocated_mbps: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Tunnel {
    NoAdapter,
    Unknown,
    AllocationInactive,
    Managed(Budget),
}

// VESA DP tunneling DPCD registers 0xe000d, 0xe0020..24 and 0xe0030.
// Estimated bandwidth is not a grant. Only expose allocations in active mode.
fn tunnel(aux: &mut dyn Aux) -> Tunnel {
    let mut caps = [0];
    match transfer(aux, NATIVE_READ, 0xe000d, &mut caps) {
        Ok(()) if caps[0] & 1 == 0 => return Tunnel::NoAdapter,
        Ok(()) if caps[0] & 0x80 == 0 => return Tunnel::AllocationInactive,
        Ok(()) => (),
        Err(_) => return Tunnel::Unknown,
    }
    let mut bw = [0; 5];
    let mut mode = [0];
    if transfer(aux, NATIVE_READ, 0xe0020, &mut bw).is_err()
        || transfer(aux, NATIVE_READ, 0xe0030, &mut mode).is_err()
    {
        return Tunnel::Unknown;
    }
    if bw[0] & mode[0] & 0x80 == 0 {
        return Tunnel::AllocationInactive;
    }
    let scale = bw[2] & 3;
    if scale == 3 {
        return Tunnel::Unknown;
    }
    let unit = 250u32 << scale;
    Tunnel::Managed(Budget {
        estimated_mbps: unit * u32::from(bw[3]),
        allocated_mbps: unit * u32::from(bw[4]),
    })
}

pub struct Sink {
    pub edid: Edid,
    pub revision: u8,
    pub lanes: u8,
    pub rate_code: u8,
    pub tunnel: Tunnel,
}

pub fn discover(aux: &mut dyn Aux) -> Result<Sink, Error> {
    let generation = aux.generation()?;
    let mut caps = [0; 16];
    transfer(aux, NATIVE_READ, 0, &mut caps)?;
    if caps[14] & 0x80 != 0 {
        transfer(aux, NATIVE_READ, 0x2200, &mut caps)?;
    }
    let lanes = caps[2] & 31;
    if caps[0] < 0x10 || !matches!(lanes, 1 | 2 | 4) {
        return Err(Error::Invalid);
    }
    let tunnel = tunnel(aux);
    let mut bytes = [0; 256];
    read_block(aux, 0, &mut bytes[..128])?;
    let mut edid = Edid::from_bytes(&bytes[..128]).ok_or(Error::Invalid)?;
    if bytes[126] != 0 && read_block(aux, 128, &mut bytes[128..]).is_ok() {
        edid = Edid::from_bytes(&bytes).ok_or(Error::Invalid)?;
    }
    if aux.generation()? != generation {
        return Err(Error::Changed);
    }
    Ok(Sink {
        edid,
        revision: caps[0],
        lanes,
        rate_code: caps[1],
        tunnel,
    })
}

/// Live DP 1.x SST status. An EDID can be readable even when the main link
/// is down. Keep clock recovery, equalization and sink synchronization separate.
#[derive(Debug, PartialEq, Eq)]
pub struct Link {
    pub lanes: u8,
    pub rate_code: u8,
    pub clock_recovered: bool,
    pub equalized: bool,
    pub sink_in_sync: bool,
}

pub fn link_status(aux: &mut dyn Aux) -> Result<Link, Error> {
    let generation = aux.generation()?;
    let mut setup = [0; 9];
    transfer(aux, NATIVE_READ, 0x100, &mut setup)?;
    let lanes = setup[1] & 31;
    if !matches!(lanes, 1 | 2 | 4) || setup[8] & 3 != 1 || !matches!(setup[0], 6 | 10 | 20 | 30) {
        return Err(Error::Invalid);
    }
    let mut status = [0; 4];
    transfer(aux, NATIVE_READ, 0x202, &mut status)?;
    let mut after = [0; 9];
    transfer(aux, NATIVE_READ, 0x100, &mut after)?;
    if aux.generation()? != generation || setup != after {
        return Err(Error::Changed);
    }
    let mut good = 7;
    for lane in 0..usize::from(lanes) {
        good &= status[lane / 2] >> (4 * (lane % 2));
    }
    Ok(Link {
        lanes,
        rate_code: setup[0],
        clock_recovered: good & 1 != 0,
        equalized: good == 7 && status[2] & 1 != 0,
        sink_in_sync: status[3] & 1 != 0,
    })
}
