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

// Disable packet/continuous test transmission and software TX grants in
// PHY0. The 8852B station driver is non-DBCC: both RF paths share PHY0;
// the PHY1 PMAC bank is inactive and may not support register readback.
fn pmac_gate(address: u32) -> Option<(u32, u32)> {
    match address {
        0x0980 => Some((1, 0)),    // software TX grant
        0x09c0 => Some((1, 1)),    // PMAC TXEN disable
        0x09c4 => Some((0x11, 0)), // continuous / packet TX start
        _ => None,
    }
}

fn gate_pmac(t: &mut Transport) -> Option<()> {
    // CMAC1 must be disabled. Do not assume an inherited DBCC setup is
    // safe merely because the first PHY's transmitter is stopped.
    let iso = t.read32(0x0080);
    if iso == u32::MAX || iso & (1 << 30) != 0 {
        return None;
    }
    for address in [0x09c4, 0x09c0, 0x0980] {
        let (mask, value) = pmac_gate(address)?;
        let old = t.read32(0x10000 + address);
        if old == u32::MAX {
            return None;
        }
        t.write32(0x10000 + address, (old & !mask) | value);
        let readback = t.read32(0x10000 + address);
        if readback == u32::MAX || readback & mask != value {
            return None;
        }
    }
    Some(())
}

fn rfc_off(t: &mut Transport) -> Option<()> {
    for address in [0x80, 0x81] {
        super::efuse::xtal(t, address, 0, 7, false)?;
        if super::efuse::xtal(t, address, 0, 0, true)? & 7 != 0 {
            return None;
        }
    }
    Some(())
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
            // A non-DBCC init never accesses the inactive PHY1 PMAC bank.
            0x2980 | 0x29c0 | 0x29c4 => return None,
            _ if address < 0x10000 && address & 3 == 0 => {
                if let Some((mask, safe)) = pmac_gate(address) {
                    t.write32(0x10000 + address, (value & !mask) | safe);
                    let readback = t.read32(0x10000 + address);
                    if readback == u32::MAX || readback & mask != safe {
                        return None;
                    }
                } else {
                    t.write32(0x10000 + address, value);
                }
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
    rfc_off(t)?;
    gate_pmac(t)?;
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

    // BB reset and table programming are completed with both radio clocks
    // disconnected. Only now enable the RF serial register windows.
    gate_pmac(t)?;
    super::efuse::xtal(t, 0x80, 0xc7, 0xff, false)?;
    super::efuse::xtal(t, 0x81, 0xc7, 0xff, false)?;
    gate_pmac(t)?;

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
    bb_table(t, nctl)?;
    gate_pmac(t)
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
            let mut readable = true;
            for (component, selector, output) in [(0, 0xc000, 0xc05c), (1, 0xc020, 0xc080)] {
                for sample in 0..16 {
                    bb_write(t, selector + delta, 30, (sample as u32) << 1);
                    let value = t.read32(0x10000 + output + delta);
                    readable &= value != u32::MAX;
                    result.msbk[path][component][sample] = (value >> 24) as u8;
                }
            }
            for (component, bias, dac) in [(0, 0xc048, 0xc060), (1, 0xc06c, 0xc084)] {
                let bias_value = t.read32(0x10000 + bias + delta);
                let dac_value = t.read32(0x10000 + dac + delta);
                readable &= bias_value != u32::MAX && dac_value != u32::MAX;
                result.bias[path][component] = ((bias_value >> 2) & 0x3ff) as u16;
                result.dac[path][component] = (dac_value >> 24) as u8;
            }
            bb_write(t, dbg, 1 << 30, 0);
            if !readable {
                return None;
            }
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

/// Start the baseband and perform the receive-side initial calibrations.
/// Caller keeps the MAC scheduler disabled. TX still requires IQK, TSSI,
/// DPK, per-rate and regulatory power configuration.
pub fn initialize(t: &mut Transport, board: &Board, cut: u8, sequence: &mut u8) -> Option<()> {
    let rcr = t.read16(0xce00);
    if t.read16(0xc348) != 0 || rcr == u16::MAX || rcr & (1 << 11) == 0 {
        return None;
    }
    // Disconnect RF first, before releasing resets on an inherited BB.
    rfc_off(t)?;
    let sys = t.read8(2);
    if sys == u8::MAX {
        return None;
    }
    t.write8(2, sys | 3);
    t.update32(0x200, 3 << 17, 1 << 17);
    for bit in [1 << 17, 0, 1 << 17] {
        t.update32(0x2f0, 1 << 17, bit);
    }
    t.write8(0x8040, 0xe);
    load_tables(t, board, cut, sequence)?;
    // Keep the continuous TSSI tracking path gated while the transmitter
    // has no calibrated power configuration.
    for reg in [0x58dc, 0x5818, 0x78dc, 0x7818] {
        bb_write(t, reg, 1 << 30, 1 << 30);
    }
    for reg in [0x0d7c, 0x2d7c] {
        bb_write(t, reg, 2, 0);
    }
    apply_factory_trim(t, board)?;
    configure_2g_gain(t, board)?;
    let backoff = t.read32(0x144a0);
    if backoff == u32::MAX {
        return None;
    }
    if ((backoff >> 12) & 31) + (backoff & 127) >= 44 {
        for reg in [0x81bc, 0x82bc] {
            bb_write(t, reg, 0x7fffff, 0x7f7f7f);
        }
    }
    calibrate_rck(t)?;
    calibrate_dack(t)?;
    calibrate_rx_dc(t)?;
    gate_pmac(t)
}

fn gain_word(address: u32) -> Option<[u8; 4]> {
    tables::BB_GAIN
        .iter()
        .find(|entry| entry.0 == address)
        .map(|entry| entry.1.to_le_bytes())
}

// Load 2.4 GHz gain error correction once after BB table loading.
fn configure_2g_gain(t: &mut Transport, board: &Board) -> Option<()> {
    let base = t.read32(0x149b0);
    let rssi = t.read32(0x14a00);
    if base == u32::MAX || rssi == u32::MAX {
        return None;
    }
    let base = base as i8 as i32;
    let rssi = rssi as i8 as i32;
    for path in 0..2usize {
        let key = (path as u32) << 8;
        let a = gain_word(key)?;
        let b = gain_word(key + 1)?;
        let c = gain_word(key + 2)?;
        let gain = [a[0], a[1], a[2], a[3], b[0], b[1], b[2], c[0], c[1]];
        let regs = if path == 0 {
            [0x4678, 0x467c, 0x4680]
        } else {
            [0x475c, 0x4760, 0x4764]
        };
        for (i, (reg, shift)) in [
            (regs[0], 16),
            (regs[0], 24),
            (regs[1], 0),
            (regs[1], 8),
            (regs[1], 16),
            (regs[1], 24),
            (regs[2], 0),
            (regs[2], 16),
            (regs[2], 24),
        ]
        .into_iter()
        .enumerate()
        {
            bb_write(t, reg, 0xff << shift, u32::from(gain[i]) << shift);
        }
        let raw = board.phycap[if path == 0 {
            0x5bb - 0x580
        } else {
            0x590 - 0x580
        }];
        if raw != 0xff {
            let signed = ((raw << 4) as i8) >> 4;
            bb_write(
                t,
                if path == 0 { 0x4acc } else { 0x4ad8 },
                0xff,
                u32::from((signed * 4) as u8),
            );
        }
        if let Some(offset) = board.gain[path][1] {
            let value = ((i32::from(offset) << 2) - (base >> 2)).clamp(-128, 127) as i8 as u8;
            bb_write(
                t,
                if path == 0 { 0x4694 } else { 0x4778 },
                0xff0000,
                u32::from(value) << 16,
            );
        }
    }
    if let Some(offset) = board.gain[0][1] {
        let offset = i32::from(offset) << 4;
        bb_write(
            t,
            0x49b0,
            0xff,
            u32::from((base - offset).clamp(-128, 127) as i8 as u8),
        );
        bb_write(
            t,
            0x4a00,
            0xff,
            u32::from((rssi - offset).clamp(-128, 127) as i8 as u8),
        );
    }
    if let Some(offset) = board.gain[0][0] {
        bb_write(
            t,
            0x23ac,
            0x7f,
            u32::from(((base >> 1) - (i32::from(offset) << 3)).clamp(-64, 63) as i8 as u8),
        );
    }
    let a = gain_word(0x1000000)?[0] as i8 as i16;
    let b = gain_word(0x1000100)?[0] as i8 as i16;
    for reg in [0x49b0, 0x4a00] {
        bb_write(t, reg, 0xff00, u32::from(((a + b) / 2) as i8 as u8) << 8);
    }
    Some(())
}

fn serial_channel(t: &mut Transport, channel: u8) -> Option<()> {
    let value = |old: u32| (old & !0x3ffff) | 0x1c00 | u32::from(channel);
    let old = read(t, 0, 0x18)?;
    let ldo = read(t, 0, 0xb1)?;
    write(t, 0, 0xb1, 0x1c0, 1)?;
    let result = (|| {
        write(t, 0, 0x18, RF_MASK, value(old))?;
        for _ in 0..1000 {
            if read(t, 0, 0xb7)? & 0x100 == 0 {
                return Some(());
            }
            delay_us(1);
        }
        None
    })();
    write(t, 0, 0xb1, RF_MASK, ldo)?;
    result?;
    if read(t, 0, 0xc5)? & 0x8000 == 0 {
        write(t, 0, 0xd5, 0x100, 1)?;
        write(t, 0, 0xd5, 0x40, 0)?;
        write(t, 0, 0xd5, 0x40, 1)?;
        write(t, 0, 0xd5, 0x100, 0)?;
        delay_us(10);
        if read(t, 0, 0xc5)? & 0x8000 == 0 {
            return None;
        }
    }
    let old = read(t, 1, 0x18)?;
    write(t, 1, 0x18, RF_MASK, value(old))?;
    for path in 0..2u8 {
        let direct = 0x1e060 + 0x1000 * u32::from(path);
        let old = t.read32(direct);
        if old == u32::MAX {
            return None;
        }
        t.write32(direct, value(old));
        delay_us(1);
        if t.read32(direct) & 0x3ffff != value(old) & 0x3ffff {
            return None;
        }
        write(t, path, 0xcf, 1, 0)?;
        write(t, path, 0xcf, 1, 1)?;
        write(t, path, 0xee, 4, 1)?;
        let result = (|| {
            write(t, path, 0x33, 31, 0x12)?;
            write(t, path, 0x3f, 63, 0x1b)
        })();
        write(t, path, 0xee, 4, 0)?;
        result?;
    }
    Some(())
}

/// Tune the 2.4 GHz 20 MHz receive path. The MAC scheduler must remain
/// disabled. Failures require shutdown, since RX can be left in reset.
pub fn set_passive_channel(t: &mut Transport, channel: u8) -> Option<()> {
    let rcr = t.read16(0xce00);
    if !(1..=11).contains(&channel)
        || t.read16(0xc348) != 0
        || rcr == u16::MAX
        || rcr & (1 << 11) == 0
    {
        return None;
    }
    gate_pmac(t)?;
    for path in 0..2u8 {
        // Never retune while the radio may still be driving a TX burst.
        if !matches!((read(t, path, 0)? >> 16) & 15, 0 | 1 | 3) {
            return None;
        }
    }
    // Stop continuous TSSI tracking while resetting BB and tuning.
    for reg in [0x58dc, 0x5818, 0x78dc, 0x7818] {
        bb_write(t, reg, 1 << 30, 1 << 30);
    }
    rfc_off(t)?;
    let i = usize::from(channel - 1);
    let barker = [
        0x1cfea, 0x1d0e1, 0x1d1d7, 0x1d2cd, 0x1d3c3, 0x1d4b9, 0x1d5b0, 0x1d6a6, 0x1d79c, 0x1d892,
        0x1d988,
    ];
    let cck = [
        0x27de3, 0x27f35, 0x28088, 0x281da, 0x2832d, 0x2847f, 0x285d2, 0x28724, 0x28877, 0x289c9,
        0x28b1c,
    ];
    let sco = match channel {
        1 => 109,
        2..=6 => 108,
        7..=10 => 107,
        _ => 106,
    };
    bb_write(t, 0x20fc, 0xff000000, 0x0f000000);
    bb_write(t, 0x2344, 1 << 31, 1 << 31);
    bb_write(t, 0xc3c, 1 << 9, 1 << 9);
    delay_us(40);
    for reg in [0x1200, 0x3200] {
        bb_write(t, reg, 7 << 28, 7 << 28);
    }
    delay_us(1);
    bb_write(t, 0x704, 2, 0);
    let mode = t.read8(0xc010);
    let rates = t.read8(0xc628);
    if mode == u8::MAX || rates == u8::MAX {
        return None;
    }
    t.write8(0xc010, mode & !3);
    t.write32(0xc088, 0);
    t.write8(0xc628, (rates & !3) | 16);
    bb_write(t, 0x23b0, 0x7ffff, barker[i]);
    bb_write(t, 0x23b4, 0x7ffff, cck[i]);
    for reg in [0x4738, 0x4aa4] {
        bb_write(t, reg, 1 << 17, 1 << 17);
    }
    bb_write(t, 0x49c0, 0xc000007f, sco);
    bb_write(t, 0x49c4, 0x3f00, 0);
    for (i, value) in [
        0x3d23ff, 0x29b354, 0xfc1c8, 0xfdb053, 0xf86f9a, 0xfaef92, 0xfe5fcc, 0xffdff5,
    ]
    .into_iter()
    .enumerate()
    {
        bb_write(t, 0x2300 + i as u32 * 4, 0xffffff, value);
    }
    let paths = t.read32(0x149c4) & 15;
    bb_write(
        t,
        0x12ac,
        0xfff000,
        if paths == 2 { 0x111000 } else { 0x333000 },
    );
    bb_write(
        t,
        0x32ac,
        0xfff000,
        if paths == 1 { 0x111000 } else { 0x333000 },
    );
    for reg in [0xc0ec, 0xc1ec] {
        bb_write(t, reg, 0x6000, 0);
    }
    for reg in [0xc0e4, 0xc1e4] {
        bb_write(t, reg, 0x30, 0x20);
    }
    bb_write(t, 0x700, 1 << 5, 1 << 5);
    bb_write(t, 0x734, 0xff0000, u32::from(channel) << 16);
    for reg in [0x46f8, 0x47b8] {
        bb_write(t, reg, 1 << 12, 0);
    }
    bb_write(t, 0x4440, 1 << 31, 0);
    for reg in [0x1200, 0x3200] {
        bb_write(t, reg, 7 << 28, 0);
    }
    bb_write(t, 0x704, 2, 2);
    gate_pmac(t)?;
    super::efuse::xtal(t, 0x80, 0xc7, 0xff, false)?;
    super::efuse::xtal(t, 0x81, 0xc7, 0xff, false)?;
    serial_channel(t, channel)?;
    bb_write(t, 0x20fc, 0xff000000, 0);
    bb_write(t, 0x2344, 1 << 31, 0);
    bb_write(t, 0xc3c, 1 << 9, 0);
    calibrate_rx_dc(t)?;
    gate_pmac(t)
}

/// Program the 8852B PHY0 reference and TX power hardware units. Keep
/// scheduler and automatic frame responses disabled during calibration.
fn initialize_tx_power(t: &mut Transport) {
    t.write32(0xd248, 0x07763333);
    t.write32(0xd220, 0x01ebf000);
    t.write32(0xd240, 0x0002f8ff);
    t.update32(0xd288, 0, 1 << 31);
    t.update32(0xd28c, 0x1f, 0);
    t.update32(0xd290, 0x1f, 0x1d);
    t.update32(0xd200, 0x0ffffc00, 0);
    // ref = 0, tssi offset = 300 - 128, power CW = 39 * 8.
    let reference = (172 << 18) | (312 << 9);
    for reg in [0x5804, 0x5808, 0x7804, 0x7808] {
        bb_write(t, reg, 0x07ffffff, reference);
    }
}

fn tx_power_pages(
    channel: u8,
    domain: usize,
    max_sar_half_dbm: i8,
) -> Option<([[u8; 40]; 2], [[u8; 24]; 2])> {
    if !(1..=11).contains(&channel) || domain >= tables::POWER_2G.len() {
        return None;
    }
    let unused = 0i8.min(max_sar_half_dbm) as u8;
    let mut rate = [[unused; 40]; 2];
    let mut ru = [[unused; 24]; 2];
    for spatial in 0..2 {
        let row = tables::POWER_2G[domain][spatial][usize::from(channel - 1)];
        // RF units are quarter dBm, MAC units half dBm. Arithmetic shift
        // rounds towards lower power. The platform's SAR cap is applied
        // to every rate individually, including unused fields.
        for (i, value) in row[..8].iter().enumerate() {
            rate[spatial][i] = ((*value >> 1).min(max_sar_half_dbm)) as u8;
        }
        for (i, value) in row[8..].iter().enumerate() {
            ru[spatial][i * 8] = ((*value >> 1).min(max_sar_half_dbm)) as u8;
        }
    }
    Some((rate, ru))
}

/// Set 20 MHz 2.4 GHz power for the given Realtek regulatory domain and
/// platform SAR cap (half dBm). The caller must match the domain to the
/// actual operating region and confirm that channel use is permitted.
/// This stage is independent of IQK/TSSI/DPK calibration and does not
/// enable the transmitter.
pub fn program_tx_power(
    t: &mut Transport,
    channel: u8,
    domain: usize,
    max_sar_half_dbm: i8,
) -> Option<()> {
    let (rates, ru) = tx_power_pages(channel, domain, max_sar_half_dbm)?;
    if t.read16(0xc348) != 0 {
        return None;
    }
    initialize_tx_power(t);
    // Linux v6.8 by-rate array, converted from quarter to half dBm:
    // CCK4, OFDM8, MCS12, HEDCM4, then MCS12 and HEDCM4 for NSS2.
    let by_rate = [
        0x28282828, 0x28282828, 0x24262828, 0x28282828, 0x22242628, 0x1a1c1e20, 0x28282828,
        0x28282828, 0x22242628, 0x1a1c1e20, 0x28282828,
    ];
    for (i, word) in by_rate.into_iter().enumerate() {
        t.write32(0xd2c0 + i as u32 * 4, word);
    }
    t.update32(0xd204, 0xfffff, 0);
    // FCC, IC and Mexico use sharp CCK filters plus OFDM triangular shape 3.
    let sharp = matches!(domain, 2 | 5 | 9);
    let filter = if sharp {
        [
            0x023d83ff, 0x002c636a, 0x0013f204, 0x00008090, 0x00f87fb0, 0x06f99f83, 0x00fdbfba,
            0x00003ff5,
        ]
    } else {
        [
            0x023d23ff, 0x0029b354, 0x000fc1c8, 0x00fdb053, 0x00f86f9a, 0x06faef92, 0x00fe5fcc,
            0x00ffdff5,
        ]
    };
    for (i, word) in filter.into_iter().enumerate() {
        t.write32(0x12300 + i as u32 * 4, word);
    }
    bb_write(t, 0x4494, 3 << 24, if sharp { 3 << 24 } else { 0 });
    for (start, pages) in [(0xd2ec, rates.concat()), (0xd33c, ru.concat())] {
        for (i, word) in pages.chunks_exact(4).enumerate() {
            let value = u32::from_le_bytes(word.try_into().ok()?);
            let register = start + i as u32 * 4;
            t.write32(register, value);
            if t.read32(register) != value {
                return None;
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod power_tests {
    use super::*;

    #[test]
    fn world_limits_and_sar_cap_match_register_layout() {
        let (rate, ru) = tx_power_pages(1, 0, 127).unwrap();
        assert_eq!(rate[0][..8], [28, 0, 0, 0, 29, 0, 29, 0]);
        assert_eq!([ru[0][0], ru[0][8], ru[0][16]], [16, 21, 28]);
        assert_eq!(rate[0][8..], [0; 32]);
        let (rate, ru) = tx_power_pages(1, 0, -2).unwrap();
        assert!(rate.iter().flatten().all(|v| *v as i8 <= -2));
        assert!(ru.iter().flatten().all(|v| *v as i8 <= -2));
        assert!(tx_power_pages(0, 0, 127).is_none());
        assert!(tx_power_pages(12, 0, 127).is_none());
        assert!(tx_power_pages(1, 16, 127).is_none());
    }
}

#[path = "iqk.rs"]
mod iqk;

/// Requires the caller to acquire coexistence calibration access, stop the
/// MAC transmitter and configure the selected channel and power limits first.
pub fn calibrate_iqk(t: &mut Transport, channel: u8) -> Option<()> {
    iqk::calibrate(t, channel)
}

#[path = "dpk.rs"]
mod dpk;
#[path = "tssi.rs"]
mod tssi;

/// Per-channel successful calibration state. Drop this state after channel
/// changes, suspend/reset, or unexpected RF errors.
pub struct TxCalibration {
    channel: u8,
    dpk: dpk::Tracking,
    thermal: [u16; 2],
}

fn alignment_limit(channel: u8, domain: usize, conducted_cap_half_dbm: i8) -> Option<i8> {
    let (limits, _) = tx_power_pages(channel, domain, conducted_cap_half_dbm)?;
    Some(conducted_cap_half_dbm.min(limits[0][6] as i8))
}

/// Pure eligibility check for a channel, before stopping the MAC or tuning.
pub fn can_calibrate_tx(
    board: &Board,
    channel: u8,
    domain: usize,
    conducted_cap_half_dbm: i8,
    kip_envelope_validated: bool,
) -> bool {
    board.fem_2g().allows_dpk()
        && kip_envelope_validated
        && alignment_limit(channel, domain, conducted_cap_half_dbm).is_some_and(|cap| cap >= 24)
}

/// An interrupted KIP/PMAC operation must never outlive the exclusive RFK
/// grant. Disconnect the RF clocks and put both BB reset lines in reset.
/// A false result means the caller must keep the grant until power-off.
pub fn abort_calibration(t: &mut Transport) -> bool {
    t.write16(0xc348, 0);
    let rcr = t.read16(0xce00);
    if rcr != u16::MAX {
        t.write16(0xce00, rcr | (1 << 11));
    }
    let sys = t.read8(2);
    if sys == u8::MAX {
        return false;
    }
    if sys & 3 != 0 {
        bb_write(t, 0x09c4, 0x11, 0); // PMAC continuous and packet TX
        bb_write(t, 0x09c0, 1, 1); // PMAC TX disable
        bb_write(t, 0x0980, 1, 0); // PMAC TX grant
        bb_write(t, 0x0c3c, 1 << 9, 1 << 9);
        bb_write(t, 0x2344, 1 << 31, 1 << 31);
        for offset in [0, 0x2000] {
            bb_write(t, 0x5820 + offset, 1 << 31, 0);
            bb_write(t, 0x5818 + offset, 1 << 30, 1 << 30);
        }
    }
    t.write8(2, sys & !3);
    // Same RF enables as Linux rtw8852b_mac_disable_bb_rf.
    let a = super::efuse::xtal(t, 0x80, 0, 7, false).is_some();
    let b = super::efuse::xtal(t, 0x81, 0, 7, false).is_some();
    let a_off = super::efuse::xtal(t, 0x80, 0, 0, true).is_some_and(|v| v & 7 == 0);
    let b_off = super::efuse::xtal(t, 0x81, 0, 0, true).is_some_and(|v| v & 7 == 0);
    let rcr = t.read16(0xce00);
    a && b
        && a_off
        && b_off
        && t.read8(2) & 3 == 0
        && t.read16(0xc348) == 0
        && rcr != u16::MAX
        && rcr & (1 << 11) != 0
}

/// Tune and calibrate a 20 MHz channel after acquiring exclusive WLAN RFK
/// coexistence access. The caller must enforce the actual conducted cap
/// (including regulatory limits, board antenna constraints and SAR), and
/// separately establish the calibration emission envelope for KIP gain
/// codes before entering this function. On any error, shut the radio down
/// before retrying. This sequence does not enable ordinary transmission.
pub fn calibrate_tx(
    t: &mut Transport,
    board: &Board,
    channel: u8,
    domain: usize,
    conducted_cap_half_dbm: i8,
    kip_envelope_validated: bool,
) -> Option<TxCalibration> {
    // PMAC alignment uses 12 dBm on one RF path. Its highest requested
    // power must fit both the explicit conducted cap and the rate limits.
    if !can_calibrate_tx(
        board,
        channel,
        domain,
        conducted_cap_half_dbm,
        kip_envelope_validated,
    ) || t.read16(0xc348) != 0
    {
        return None;
    }
    let result = (|| {
        set_passive_channel(t, channel)?;
        program_tx_power(t, channel, domain, conducted_cap_half_dbm)?;
        calibrate_iqk(t, channel)?;
        tssi::calibrate(
            t,
            board,
            channel,
            alignment_limit(channel, domain, conducted_cap_half_dbm)?,
        )?;
        let dpk = dpk::calibrate_with_tracking(t, board, channel, conducted_cap_half_dbm)?;
        Some(TxCalibration {
            channel,
            dpk,
            thermal: [0; 2],
        })
    })();
    if result.is_none() {
        // The grant owner repeats/verifies this containment before release.
        abort_calibration(t);
    }
    result
}

impl TxCalibration {
    /// Periodic power tracking while TSSI is enabled. Return failure if an
    /// inaccessible register or another channel invalidates calibration.
    pub fn track(&mut self, t: &mut Transport, channel: u8) -> Option<()> {
        if channel != self.channel {
            return None;
        }
        let mut current = [0; 2];
        for path in 0..2usize {
            let value = t.read32(0x11c10 + ((path as u32) << 13));
            if value == u32::MAX {
                return None;
            }
            let sample = (value >> 24) & 63;
            if sample != 0 {
                let scaled = (sample as u16) << 3;
                self.thermal[path] = if self.thermal[path] == 0 {
                    scaled
                } else {
                    (self.thermal[path] * 7 + scaled) / 8
                };
                current[path] = (self.thermal[path] >> 3) as u8;
            }
        }
        dpk::track(t, &self.dpk, channel, current, [true; 2])
    }
}
