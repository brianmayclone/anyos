//! RTL8852B serial RF register access and RCK calibration.
//! Reference: Linux v6.8 rtw89/phy.c, rtw8852b_rfk.c and reg.h
//! (Realtek, GPL-2.0 OR BSD-3-Clause).
use super::{firmware::delay_us, pci::Transport};

// AX baseband register aperture starts at 0x10000.
const SWSI_DATA: u32 = 0x10370;
const SWSI_MASK: u32 = 0x10374;
const SWSI_READ: u32 = 0x10378;
const SWSI_STATUS: u32 = 0x1174c;
const RF_MASK: u32 = 0x000f_ffff;

fn wait_idle(t: &Transport) -> Option<()> {
    for _ in 0..30 {
        let status = t.read32(SWSI_STATUS);
        if status == u32::MAX {
            return None;
        }
        if status & (3 << 24) == 0 {
            return Some(());
        }
        delay_us(1);
    }
    None
}

pub fn read(t: &mut Transport, path: u8, address: u8) -> Option<u32> {
    if path >= 2 {
        return None;
    }
    wait_idle(t)?;
    let old = t.read32(SWSI_READ);
    t.write32(
        SWSI_READ,
        (old & !0x7ff) | (u32::from(path) << 8) | u32::from(address),
    );
    delay_us(2);
    for _ in 0..30 {
        let status = t.read32(SWSI_STATUS);
        if status == u32::MAX {
            return None;
        }
        if status & (1 << 26) != 0 {
            return Some(status & RF_MASK);
        }
        delay_us(1);
    }
    None
}

/// Value is unshifted to match the register field semantics.
pub fn write(t: &mut Transport, path: u8, address: u8, mask: u32, value: u32) -> Option<()> {
    if path >= 2 || mask == 0 || mask & !RF_MASK != 0 || value > (mask >> mask.trailing_zeros()) {
        return None;
    }
    wait_idle(t)?;
    let mut command = (u32::from(path) << 28) | (u32::from(address) << 20);
    if mask != RF_MASK {
        let old = t.read32(SWSI_MASK);
        t.write32(SWSI_MASK, (old & !RF_MASK) | mask);
        command |= 1 << 31;
    }
    command |= (value << mask.trailing_zeros()) & RF_MASK;
    t.write32(SWSI_DATA, command);
    wait_idle(t)
}

/// Requires baseband/RF initialization and quiesced radio transmission.
/// Returns the measured five-bit calibration code per RF path.
pub fn calibrate_rck(t: &mut Transport) -> Option<[u8; 2]> {
    let mut codes = [0; 2];
    for path in 0..2 {
        let reserve = read(t, path, 5)?;
        let old_mode = read(t, path, 0)?;
        let result = (|| {
            write(t, path, 5, 1, 0)?;
            write(t, path, 0, 0xf0000, 3)?;
            write(t, path, 0x1b, RF_MASK, 0x240)?;
            for _ in 0..15 {
                if read(t, path, 0x1c)? & 8 != 0 {
                    let value = ((read(t, path, 0x1b)? >> 10) & 31) as u8;
                    write(t, path, 0x1b, RF_MASK, u32::from(value))?;
                    if read(t, path, 0x1b)? != u32::from(value) {
                        return None;
                    }
                    return Some(value);
                }
                delay_us(2);
            }
            None
        })();
        let restored = write(t, path, 5, RF_MASK, reserve);
        let mode_restored = write(t, path, 0, RF_MASK, old_mode);
        restored?;
        mode_restored?;
        codes[usize::from(path)] = result?;
    }
    Some(codes)
}

#[path = "rf_tables.rs"]
mod tables;
use super::efuse::Board;
use alloc::vec::Vec;

/// Select the PHY register table branch for the factory RFE and silicon cut.
/// Linux v6.8 rtw89/phy.c describes the headline and conditional records.
fn selected(table: &[(u32, u32)], rfe: u8, cut: u8) -> Option<Vec<(u32, u32)>> {
    let headline_count = table
        .iter()
        .take_while(|(address, _)| address >> 28 == 15)
        .count();
    let headlines = &table[..headline_count];
    let target = if headlines.is_empty() {
        0
    } else {
        let exact = (u32::from(rfe) << 16) | u32::from(cut);
        let any_cut = (u32::from(rfe) << 16) | 0xff;
        let entry = headlines
            .iter()
            .find(|(a, _)| a & 0x0fff_ffff == exact)
            .or_else(|| headlines.iter().find(|(a, _)| a & 0x0fff_ffff == any_cut))
            .or_else(|| {
                headlines
                    .iter()
                    .filter(|(a, _)| ((a >> 16) & 0xff) == u32::from(rfe))
                    .max_by_key(|(a, _)| a & 0xff)
            })
            .or_else(|| {
                headlines
                    .iter()
                    .filter(|(a, _)| ((a >> 16) & 0xff) == 0xff)
                    .max_by_key(|(a, _)| a & 0xff)
            })?;
        entry.0 & 0x0fff_ffff
    };
    let mut records = Vec::new();
    let mut branch = None;
    let mut match_branch = true;
    let mut found = false;
    for &(address, value) in &table[headline_count..] {
        match address >> 28 {
            8 | 9 => branch = Some(address & 0x0fff_ffff),
            10 => {
                if !found {
                    return None;
                }
                match_branch = false;
            }
            11 => {
                match_branch = true;
                found = false;
                branch = None;
            }
            4 => {
                match_branch = !found && branch? == target;
                found |= match_branch;
            }
            0 if match_branch => records.push((address, value)),
            0 => {}
            _ => return None,
        }
    }
    Some(records)
}

fn bb_write(t: &mut Transport, address: u32, mask: u32, value: u32) {
    let reg = 0x10000 + address;
    let old = t.read32(reg);
    t.write32(reg, (old & !mask) | (value & mask));
}

fn bb_table(t: &mut Transport, registers: Vec<(u32, u32)>) -> Option<()> {
    for (address, value) in registers {
        match address {
            0xfe => delay_us(50_000),
            0xfd => delay_us(5000),
            0xfc => delay_us(1000),
            0xfb => delay_us(50),
            0xfa => delay_us(5),
            0xf9 => delay_us(1),
            _ if address < 0x10000 && address & 3 == 0 => {
                t.write32(0x10000 + address, value);
            }
            _ => return None,
        }
    }
    Some(())
}

/// Program baseband, RF tables and the NCTL microsequencer after MAC startup.
/// H2C sequence belongs to the device and is shared with other commands.
/// The returned state still requires DACK, IQK, DPK and channel power setup.
pub fn load_tables(t: &mut Transport, board: &Board, cut: u8, sequence: &mut u8) -> Option<()> {
    let bb = selected(tables::BB, board.rfe_type, cut)?;
    let nctl = selected(tables::NCTL, board.rfe_type, cut)?;
    let radioa = selected(tables::RF_A, board.rfe_type, cut)?;
    let radiob = selected(tables::RF_B, board.rfe_type, cut)?;
    bb_table(t, bb)?;

    // RTL8852B BB reset: halt serial triggers, toggle reset, then resume.
    for reg in [0x58dc, 0x5818, 0x78dc, 0x7818] {
        bb_write(t, reg, 1 << 30, 1 << 30);
    }
    for reg in [0x1200, 0x3200] {
        bb_write(t, reg, 7 << 28, 7 << 28);
    }
    delay_us(1);
    bb_write(t, 0x704, 2, 2);
    bb_write(t, 0x704, 2, 0);
    for reg in [0x1200, 0x3200] {
        bb_write(t, reg, 7 << 28, 0);
    }
    bb_write(t, 0x704, 2, 2);
    for reg in [0x58dc, 0x5818, 0x78dc, 0x7818] {
        bb_write(t, reg, 1 << 30, 0);
    }

    for (path, table) in [(0, radioa), (1, radiob)] {
        let mut firmware_data = Vec::new();
        for (address, value) in table {
            if value > RF_MASK {
                return None;
            }
            if address <= 0xff {
                write(t, path, address as u8, RF_MASK, value)?;
            } else if (0x10000..=0x100ff).contains(&address) {
                let reg = 0x1e000 + u32::from(path) * 0x1000 + (address & 0xff) * 4;
                let before = t.read32(reg);
                t.write32(reg, (before & !RF_MASK) | value);
                delay_us(1);
                firmware_data.push((address << 20) | value);
            } else {
                return None;
            }
        }
        // Firmware stores the direct RF register stream for later restoration.
        if firmware_data.len() > 1500 {
            return None;
        }
        for (page, words) in firmware_data.chunks(500).enumerate() {
            let len = 8 + words.len() * 4;
            let mut packet = Vec::with_capacity(len);
            let header = 2
                | ((8 + u32::from(path)) << 2)
                | ((page as u32) << 8)
                | (u32::from(*sequence) << 24);
            packet.extend_from_slice(&header.to_le_bytes());
            packet.extend_from_slice(&(len as u32).to_le_bytes());
            for word in words {
                packet.extend_from_slice(&word.to_le_bytes());
            }
            if !t.tx_firmware(&packet, false) {
                return None;
            }
            *sequence = sequence.wrapping_add(1);
        }
    }
    bb_write(t, 0xc60, 3, 3);
    bb_write(t, 0xc6c, 1, 1);
    bb_write(t, 0x58ac, 1 << 27, 1 << 27);
    bb_write(t, 0x78ac, 1 << 27, 1 << 27);
    t.write32(0x18000, 8);
    let mut ready = false;
    for _ in 0..100 {
        t.write32(0x18080, 4);
        delay_us(1);
        if t.read32(0x18080) == 4 {
            ready = true;
            break;
        }
        delay_us(10);
    }
    if !ready {
        return None;
    }
    bb_table(t, nctl)
}

/// Apply programmed thermal and PA-bias factory trims. Blank fuses leave
/// the corresponding path's default table value in place.
pub fn apply_factory_trim(t: &mut Transport, board: &Board) -> Option<()> {
    for (path, thermal, bias) in [
        (0, 0x5df - 0x580, 0x5de - 0x580),
        (1, 0x5dc - 0x580, 0x5db - 0x580),
    ] {
        let raw = board.phycap[thermal];
        if raw != 0xff {
            let value = u32::from(((raw & 1) << 3) | ((raw & 0x1f) >> 1));
            write(t, path, 0x43, 0xf0000, value)?;
            if read(t, path, 0x43)? & 0xf0000 != value << 16 {
                return None;
            }
        }
        let raw = board.phycap[bias];
        if raw != 0xff {
            write(t, path, 0x60, 0xff000, u32::from(raw))?;
            if read(t, path, 0x60)? & 0xff000 != u32::from(raw) << 12 {
                return None;
            }
        }
    }
    Some(())
}

/// Initial receive DC calibration, performed in RX mode with TSSI disabled.
pub fn calibrate_rx_dc(t: &mut Transport) -> Option<()> {
    for path in 0..2 {
        let reserve = read(t, path, 5)?;
        let mode = read(t, path, 0)?;
        let tune = read(t, path, 0x92)? & 2;
        let result = (|| {
            write(t, path, 5, 1, 0)?;
            write(t, path, 0x92, 2, 0)?;
            write(t, path, 0, 0xf0000, 3)?;
            write(t, path, 0x93, 15, 0)?;
            write(t, path, 0x92, 1, 0)?;
            write(t, path, 0x92, 1, 1)?;
            delay_us(1000);
            for _ in 0..100 {
                if read(t, path, 0x93)? & 32 != 0 {
                    return Some(());
                }
                delay_us(10);
            }
            None
        })();
        let tune_restore = write(t, path, 0x92, 2, tune >> 1);
        let reserve_restore = write(t, path, 5, RF_MASK, reserve);
        let mode_restore = write(t, path, 0, RF_MASK, mode);
        tune_restore?;
        reserve_restore?;
        mode_restore?;
        result?;
    }
    Some(())
}

/// The digital die resistor/capacitor calibration is the first DACK phase.
/// Run after the analog front-end reset. The remaining DAC/ADC offset and
/// matching steps still need to be performed before the transmit chain is usable.
pub fn calibrate_drck(t: &mut Transport) -> Option<u8> {
    bb_write(t, 0xc0cc, 1 << 6, 1 << 6);
    let mut done = false;
    for _ in 0..1000 {
        let status = t.read32(0x1c0d0);
        if status == u32::MAX {
            break;
        }
        if status & 8 != 0 {
            done = true;
            break;
        }
        delay_us(10);
    }
    bb_write(t, 0xc0cc, 1 << 6, 0);
    if !done {
        return None;
    }
    bb_write(t, 0xc094, 1 << 9, 1 << 9);
    delay_us(1);
    bb_write(t, 0xc094, 1 << 9, 0);
    let code = (t.read32(0x1c0d0) >> 15) & 31;
    bb_write(t, 0xc0cc, 1 << 9, 0);
    bb_write(t, 0xc0cc, 31, code);
    if t.read32(0x1c0cc) & 31 != code {
        return None;
    }
    Some(code as u8)
}

fn calibration_table(t: &mut Transport, table: &[(u32, u32, u32)]) {
    for &(address, mask, value) in table {
        if address == u32::MAX {
            delay_us(u64::from(value));
        } else {
            bb_write(t, address, mask, value << mask.trailing_zeros());
        }
    }
}

fn bb_done(t: &Transport, registers: &[(u32, u32)]) -> bool {
    for _ in 0..1000 {
        if registers.iter().all(|&(address, bit)| {
            let value = t.read32(0x10000 + address);
            value != u32::MAX && value & bit != 0
        }) {
            return true;
        }
        delay_us(10);
    }
    false
}

/// Initial ADC offsets, DAC matching and DAC offset results.
pub struct DackResult {
    pub adc: [[u16; 2]; 2],
    pub msbk: [[[u8; 16]; 2]; 2],
    pub bias: [[u16; 2]; 2],
    pub dac: [[u8; 2]; 2],
    pub drck: u8,
}

/// Requires completed BB/RF/NCTL load and quiesced PHY. On a timeout the
/// caller must reset the radio before attempting another initialization.
pub fn calibrate_dack(t: &mut Transport) -> Option<DackResult> {
    let old_mode = [read(t, 0, 0)?, read(t, 1, 0)?];
    let old_reserve = [read(t, 0, 5)?, read(t, 1, 5)?];
    t.write32(0x8040, 0xf);
    calibration_table(t, tables::AFE_INIT);
    let drck = calibrate_drck(t)?;
    let result = (|| {
        let mut result = DackResult {
            adc: [[0; 2]; 2],
            msbk: [[[0; 16]; 2]; 2],
            bias: [[0; 2]; 2],
            dac: [[0; 2]; 2],
            drck,
        };
        for path in 0..2 {
            write(t, path, 5, 1, 0)?;
            write(t, path, 0, RF_MASK, 0x337e1)?;
        }
        // ADC calibration on S0/S1. Both paths share the analog clocks.
        bb_write(t, 0xc0f4, 0x30, 0);
        bb_write(t, 0xc1d4, 0x30, 0);
        for path in 0..2usize {
            let delta = path as u32 * 0x100;
            let dbg = 0x12b8 + path as u32 * 0x2000;
            bb_write(t, dbg, 1 << 30, 1 << 30);
            bb_write(t, 0x032c, 1 << 30, 0);
            bb_write(t, 0x032c, 1 << 22, 0);
            bb_write(t, 0x032c, 1 << 22, 1 << 22);
            bb_write(t, 0x030c, 0x0f00_0000, 0x0f00_0000);
            bb_write(t, 0x032c, 1 << 16, 0);
            bb_write(t, 0xc0d4 + delta, 2, 2);
            bb_write(t, 0x030c, 0x0f00_0000, 0x0300_0000);
            bb_write(t, 0xc0f4 + delta, 1 << 11, 1 << 11);
            bb_write(t, 0xc0f4 + delta, 1 << 11, 0);
            delay_us(1);
            bb_write(t, 0xc0f4 + delta, 0x300, 0x100);
            let done = bb_done(t, &[(0xc0fc + delta, 1)]);
            bb_write(t, 0xc0d4 + delta, 2, 0);
            bb_write(t, 0x032c, 1 << 16, 1 << 16);
            bb_write(t, 0x030c, 0x0f00_0000, 0x0c00_0000);
            bb_write(t, 0x032c, 1 << 30, 1 << 30);
            bb_write(t, dbg, 1 << 30, 0);
            if !done {
                return None;
            }
            bb_write(t, 0xc0f4 + delta, 0x300, 0);
            let adc = t.read32(0x1c0fc + delta);
            if adc == u32::MAX {
                return None;
            }
            let i = (adc >> 10) & 0x3ff;
            let q = adc & 0x3ff;
            result.adc[path] = [i as u16, q as u16];
            bb_write(t, 0xc0f0 + delta, 0x03ff_0000, i << 16);
            bb_write(t, 0xc0f4 + delta, 15, q >> 6);
            bb_write(t, 0xc0f0 + delta, 0xfc00_0000, (q & 63) << 26);
            bb_write(t, 0xc0f4 + delta, 0x30, 0x30);
        }
        for path in 0..2 {
            write(t, path, 1, RF_MASK, 0)?;
        }
        for (path, first, second, last) in [
            (
                0usize,
                tables::DACK_S0_1,
                tables::DACK_S0_2,
                tables::DACK_S0_3,
            ),
            (
                1usize,
                tables::DACK_S1_1,
                tables::DACK_S1_2,
                tables::DACK_S1_3,
            ),
        ] {
            let delta = path as u32 * 0x100;
            calibration_table(t, first);
            let matching_done = bb_done(t, &[(0xc040 + delta, 1 << 31), (0xc064 + delta, 1 << 31)]);
            if !matching_done {
                calibration_table(t, last);
                return None;
            }
            calibration_table(t, second);
            let offset_done = bb_done(t, &[(0xc05c + delta, 4), (0xc080 + delta, 4)]);
            calibration_table(t, last);
            if !offset_done {
                return None;
            }
            let dbg = 0x12b8 + path as u32 * 0x2000;
            bb_write(t, dbg, 1 << 30, 1 << 30);
            for (component, selector, output) in [(0, 0xc000, 0xc05c), (1, 0xc020, 0xc080)] {
                for sample in 0..16 {
                    bb_write(t, selector + delta, 30, (sample as u32) << 1);
                    result.msbk[path][component][sample] =
                        (t.read32(0x10000 + output + delta) >> 24) as u8;
                }
            }
            for (component, bias, dac) in [(0, 0xc048, 0xc060), (1, 0xc06c, 0xc084)] {
                result.bias[path][component] =
                    ((t.read32(0x10000 + bias + delta) >> 2) & 0x3ff) as u16;
                result.dac[path][component] = (t.read32(0x10000 + dac + delta) >> 24) as u8;
            }
            bb_write(t, dbg, 1 << 30, 0);
        }
        Some(result)
    })();
    let mut restored = true;
    for path in 0..2 {
        let mode = write(t, path, 0, RF_MASK, old_mode[usize::from(path)]);
        let reserve = write(t, path, 5, RF_MASK, old_reserve[usize::from(path)]);
        restored &= mode.is_some() && reserve.is_some();
    }
    if restored {
        result
    } else {
        None
    }
}
