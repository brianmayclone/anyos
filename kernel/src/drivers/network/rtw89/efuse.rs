//! Read-only factory OTP access for RTL8852BE.
//! Reference: Linux v6.8 rtw89/efuse.c and rtw8852b.{c,h}
//! (Realtek, GPL-2.0 OR BSD-3-Clause).
use super::{firmware::delay_us, pci::Transport};

const PHYSICAL_SIZE: usize = 1216;
const LOGICAL_SIZE: usize = 2048;
const SECURITY_SIZE: usize = 4;
const PHY_CAP_START: u32 = 0x580;
const PHY_CAP_SIZE: usize = 128;

pub struct Board {
    pub mac: [u8; 6],
    pub channel_plan: u8,
    pub xtal_cap: u8,
    pub rfe_type: u8,
    pub country: [u8; 2],
    pub thermal: [u8; 2],
    pub cck_tssi: [[i8; 6]; 2],
    pub mcs_tssi: [[i8; 19]; 2],
    pub gain: [[Option<i8>; 5]; 2],
    pub phycap: [u8; PHY_CAP_SIZE],
    pub dav: [u8; 96],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fem2g {
    Internal,
    Unknown,
}

impl Fem2g {
    pub fn allows_dpk(self) -> bool {
        self == Self::Internal
    }
}

impl Board {
    /// Linux v6.8 has no FEM configuration callback for the RTL8852B.
    /// RFE values 1–8 appear in its standard RF tables. The generic PHY
    /// parser identifies RFE >= 50 as external FEM, but provides no per-band
    /// external PA mapping for this chip. Reject unfamiliar/custom RFE
    /// values for TX calibration until the module's topology is known.
    pub fn fem_2g(&self) -> Fem2g {
        match self.rfe_type {
            1..=8 => Fem2g::Internal,
            _ => Fem2g::Unknown,
        }
    }
}

/// Later programmed records override earlier words.
pub fn decode(physical: &[u8]) -> Option<[u8; LOGICAL_SIZE]> {
    let mut logical = [0xff; LOGICAL_SIZE];
    let end = physical.len().checked_sub(SECURITY_SIZE)?;
    let mut cursor = SECURITY_SIZE;
    while cursor < end {
        let first = physical[cursor];
        if first == 0xff {
            break;
        }
        let second = *physical.get(cursor + 1).filter(|_| cursor + 1 < end)?;
        if second == 0xff {
            break;
        }
        cursor += 2;
        let block = ((usize::from(first & 0xf) << 4) | usize::from(second >> 4)) * 8;
        for i in 0..4 {
            if second & (1 << i) != 0 {
                continue;
            }
            let word = physical
                .get(cursor..cursor + 2)
                .filter(|_| cursor + 2 <= end)?;
            let offset = block + i * 2;
            logical.get_mut(offset..offset + 2)?.copy_from_slice(word);
            cursor += 2;
        }
    }
    Some(logical)
}

pub fn parse_board(
    logical: &[u8; LOGICAL_SIZE],
    phycap: [u8; PHY_CAP_SIZE],
    dav: [u8; 96],
) -> Option<Board> {
    let mac: [u8; 6] = logical[0x400..0x406].try_into().ok()?;
    let rfe_type = logical[0x2ca];
    if mac[0] & 1 != 0 || mac == [0; 6] || rfe_type == 0xff {
        return None;
    }
    let mut cck_tssi = [[0; 6]; 2];
    let mut mcs_tssi = [[0; 19]; 2];
    for (path, base) in [0x210, 0x23a].into_iter().enumerate() {
        for j in 0..6 {
            cck_tssi[path][j] = logical[base + j] as i8;
        }
        for j in 0..5 {
            mcs_tssi[path][j] = logical[base + 6 + j] as i8;
        }
        for j in 0..14 {
            mcs_tssi[path][5 + j] = logical[base + 18 + j] as i8;
        }
    }
    let mut gain = [[None; 5]; 2];
    // CCK, 2 GHz OFDM, 5 GHz low/middle/high gain offsets per RF path.
    for (band, offset) in [0x2d6, 0x2d4, 0x2d8, 0x2da, 0x2dc].into_iter().enumerate() {
        let value = logical[offset];
        if value != 0xff {
            gain[0][band] = Some((value as i8) >> 4);
            gain[1][band] = Some(((value << 4) as i8) >> 4);
        }
    }
    Some(Board {
        mac,
        rfe_type,
        channel_plan: logical[0x2b8],
        xtal_cap: logical[0x2b9],
        country: [logical[0x2cb], logical[0x2cc]],
        thermal: [logical[0x2d0], logical[0x2d1]],
        cck_tssi,
        mcs_tssi,
        gain,
        phycap,
        dav,
    })
}

fn dump_ddv(t: &mut Transport, address: u32, bytes: &mut [u8], cut: u8) -> Option<()> {
    if address.checked_add(bytes.len() as u32)? > 0x800 {
        return None;
    }
    let debug = t.read8(0xcc);
    let isolation = t.read16(0);
    let ctrl1 = t.read32(0x38);
    if debug == u8::MAX || isolation == u16::MAX || ctrl1 == u32::MAX {
        return None;
    }
    t.write8(0xcc, debug | 4);
    t.write16(0, isolation | (1 << 14));
    delay_us(1000);
    t.write16(0, (isolation | (3 << 14)) & !(1 << 8));
    if cut == 0 {
        t.write32(0x38, ctrl1 | (1 << 19));
    }
    let result = (|| {
        for (index, byte) in bytes.iter_mut().enumerate() {
            t.write32(0x30, (address + index as u32) << 16);
            let mut response = None;
            for _ in 0..1000 {
                let control = t.read32(0x30);
                if control == u32::MAX {
                    return None;
                }
                if control & (1 << 29) != 0 {
                    response = Some(control as u8);
                    break;
                }
                delay_us(10);
            }
            *byte = response?;
        }
        Some(())
    })();
    if cut == 0 {
        t.write32(0x38, ctrl1);
    }
    t.write16(0, (isolation | (1 << 14) | (1 << 8)) & !(1 << 15));
    delay_us(1000);
    t.write16(0, isolation);
    t.write8(0xcc, debug);
    result
}

pub(super) fn xtal(t: &mut Transport, register: u8, value: u8, mask: u8, read: bool) -> Option<u8> {
    let command = (1 << 31)
        | (u32::from(read) << 24)
        | (u32::from(mask) << 16)
        | (u32::from(value) << 8)
        | u32::from(register);
    t.write32(0x270, command);
    for _ in 0..1000 {
        let status = t.read32(0x270);
        if status == u32::MAX {
            return None;
        }
        if status & (1 << 31) == 0 {
            return Some((status >> 8) as u8);
        }
        delay_us(50);
    }
    None
}

fn dump_dav(t: &mut Transport, bytes: &mut [u8; 96]) -> Option<()> {
    for (address, data) in bytes.iter_mut().enumerate() {
        xtal(t, 0x63, 0x40, 0xff, false)?;
        xtal(t, 0x62, address as u8, 0xff, false)?;
        xtal(t, 0x63, (address >> 8) as u8, 7, false)?;
        xtal(t, 0x63, 0, 0xc0, false)?;
        let mut ready = false;
        for _ in 0..100 {
            if xtal(t, 0x63, 0, 0, true)? & 0x20 != 0 {
                ready = true;
                break;
            }
            delay_us(10);
        }
        if !ready {
            return None;
        }
        *data = xtal(t, 0x7a, 0, 0, true)?;
    }
    Some(())
}

pub fn read_board(t: &mut Transport, cut: u8) -> Option<Board> {
    let autoload = t.read16(0xa);
    if autoload == u16::MAX || autoload & (1 << 5) == 0 {
        return None;
    }
    let mut physical = [0xff; PHYSICAL_SIZE];
    let mut phycap = [0xff; PHY_CAP_SIZE];
    let mut dav = [0xff; 96];
    dump_ddv(t, 0, &mut physical, cut)?;
    dump_ddv(t, PHY_CAP_START, &mut phycap, cut)?;
    dump_dav(t, &mut dav)?;
    parse_board(&decode(&physical)?, phycap, dav)
}
