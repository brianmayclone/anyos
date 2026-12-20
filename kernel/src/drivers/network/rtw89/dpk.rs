// SPDX-License-Identifier: BSD-3-Clause
// Copyright(c) 2019-2022 Realtek Corporation
//
// DPK sequences from Linux v6.8, drivers/net/wireless/realtek/rtw89/rtw8852b_rfk.c.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
//    this list of conditions and the following disclaimer.
// 2. Redistributions in binary form must reproduce the above copyright notice,
//    this list of conditions and the following disclaimer in the documentation
//    and/or other materials provided with the distribution.
// 3. Neither the name of the copyright holder nor the names of its
//    contributors may be used to endorse or promote products derived from
//    this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//! RTL8852B DPK on PHY0, 2.4 GHz, 20 MHz, two paths.
use super::{bb_write, calibration_table, delay_us, read, write, Board, Transport, RF_MASK};

const AFE: &[(u32, u32, u32)] = &[
    (0x20fc, 0xffff0000, 0x0303),
    (0x12b8, 1 << 30, 0x1),
    (0x32b8, 1 << 30, 0x1),
    (0x030c, 0xff000000, 0x13),
    (0x032c, 0xffff0000, 0x0041),
    (0x12b8, 1 << 28, 0x1),
    (0x58c8, 1 << 24, 0x1),
    (0x78c8, 1 << 24, 0x1),
    (0x5864, 0xc0000000, 0x3),
    (0x7864, 0xc0000000, 0x3),
    (0x2008, 0x01FFFFFF, 0x1ffffff),
    (0x0c1c, 1 << 2, 0x1),
    (0x0700, 1 << 27, 0x1),
    (0x0c70, 0x000003FF, 0x3ff),
    (0x0c60, 0x00000003, 0x3),
    (0x0c6c, 1 << 0, 0x1),
    (0x58ac, 1 << 27, 0x1),
    (0x78ac, 1 << 27, 0x1),
    (0x0c3c, 1 << 9, 0x1),
    (0x2344, 1 << 31, 0x1),
    (0x4490, 1 << 31, 0x1),
    (0x12a0, 0x000ff000, 0xbf),
    (0x32a0, 0x000f0000, 0xb),
    (0x0700, 0x07000000, 0x5),
    (0x20fc, 0xffff0000, 0x3333),
    (0x580c, 1 << 15, 0x1),
    (0x5800, 0x0000ffff, 0x0000),
    (0x780c, 1 << 15, 0x1),
    (0x7800, 0x0000ffff, 0x0000),
];

const AFE_RESTORE: &[(u32, u32, u32)] = &[
    (0x20fc, 0xffff0000, 0x0303),
    (0x12b8, 1 << 30, 0x0),
    (0x32b8, 1 << 30, 0x0),
    (0x5864, 0xc0000000, 0x0),
    (0x7864, 0xc0000000, 0x0),
    (0x2008, 0x01FFFFFF, 0x0),
    (0x0c1c, 1 << 2, 0x0),
    (0x0700, 1 << 27, 0x0),
    (0x0c70, 0x000003FF, 0x63),
    (0x12a0, 0x000FF000, 0x00),
    (0x32a0, 0x000FF000, 0x00),
    (0x0700, 0x07000000, 0x0),
    (0x5864, 1 << 29, 0x0),
    (0x7864, 1 << 29, 0x0),
    (0x20fc, 0xffff0000, 0x0000),
    (0x58c8, 1 << 24, 0x0),
    (0x78c8, 1 << 24, 0x0),
    (0x0c3c, 1 << 9, 0x0),
    (0x580c, 1 << 15, 0x0),
    (0x58e4, 0x18000000, 0x1),
    (0x58e4, 0x18000000, 0x2),
    (0x780c, 1 << 15, 0x0),
    (0x78e4, 0x18000000, 0x1),
    (0x78e4, 0x18000000, 0x2),
];

const KIP: &[(u32, u32, u32)] = &[
    (0x8008, 0xffffffff, 0x00000000),
    (0x8088, 0xffffffff, 0x80000000),
];

fn field(t: &mut Transport, register: u32, mask: u32, value: u32) {
    bb_write(t, register, mask, value << mask.trailing_zeros());
}

fn get(t: &Transport, register: u32, mask: u32) -> Option<u32> {
    let value = t.read32(0x10000 + register);
    (value != u32::MAX).then_some((value & mask) >> mask.trailing_zeros())
}

// DAV direct alias: RF register 0x100xx rather than SWSI register 0xxx.
fn direct(t: &Transport, path: u8, address: u8) -> u32 {
    t.read32(0x1e000 + (u32::from(path) << 12) + (u32::from(address) << 2))
}
fn direct_write(t: &mut Transport, path: u8, address: u8, value: u32) {
    t.write32(
        0x1e000 + (u32::from(path) << 12) + (u32::from(address) << 2),
        value,
    );
    delay_us(1);
}

fn wait(t: &Transport, register: u32, mask: u32, expected: u32, us: u64) -> Option<()> {
    for _ in 0..us {
        if get(t, register, mask)? == expected {
            return Some(());
        }
        delay_us(1);
    }
    None
}

fn one_shot(t: &mut Transport, path: u8, id: u32) -> Option<()> {
    field(t, 0x8010, 0xff, 0);
    t.write32(0x18000, (id << 8) | (0x19 + (u32::from(path) << 4)));
    let result = (|| {
        wait(t, 0xbff8, 0xff, 0x55, 20_000)?;
        delay_us(1);
        t.write32(0x180d4, 0x00030000);
        wait(t, 0x80fc, 0xffff, 0x8000, 2000)
    })();
    field(t, 0x8010, 0xff, 0);
    result
}

fn tx_gain(t: &mut Transport, path: u8, gain: u8) -> Option<()> {
    direct_write(t, path, 1, u32::from(gain));
    field(t, 0x5864, 1 << 29, 1);
    let result = one_shot(t, path, 0x19);
    field(t, 0x5864, 1 << 29, 0);
    result
}

fn sync(t: &mut Transport, path: u8) -> Option<u32> {
    one_shot(t, path, 0x10)?;
    field(t, 0x80d4, 0x3f0000, 0);
    let corr = get(t, 0x80fc, 0xff00)?;
    field(t, 0x80d4, 0x3f0000, 9);
    let dc_i = signed12(get(t, 0x80fc, 0x0fff0000)?).unsigned_abs();
    let dc_q = signed12(get(t, 0x80fc, 0xfff)?).unsigned_abs();
    if corr < 170 || dc_i > 200 || dc_q > 200 {
        return None;
    }
    field(t, 0x80d4, 0x3f0000, 0);
    get(t, 0x80fc, 0x0fff0000)
}

fn signed12(value: u32) -> i32 {
    ((value as i32) << 20) >> 20
}

fn dgain_offset(gain: u32) -> i32 {
    const BOUNDS: [u32; 15] = [
        0xbf1, 0xaa5, 0x97d, 0x875, 0x789, 0x6b7, 0x5fc, 0x556, 0x4c1, 0x43d, 0x3c7, 0x35e, 0x2ac,
        0x262, 0x220,
    ];
    for (i, &bound) in BOUNDS.iter().enumerate() {
        if gain >= bound {
            return (7 - i as i32).min(6);
        }
    }
    -8
}

fn pas_high(t: &mut Transport) -> Option<bool> {
    field(t, 0x80d4, 0xff0000, 6);
    field(t, 0x80bc, 1 << 14, 0);
    field(t, 0x80c0, 0xff0000, 8);
    let mut power = [0; 2];
    for (index, sample) in [0, 31].into_iter().enumerate() {
        field(t, 0x80c0, 0xff000000, sample);
        let i = signed12(get(t, 0x80fc, 0xffff0000)? & 0xfff);
        let q = signed12(get(t, 0x80fc, 0xffff)? & 0xfff);
        power[index] = i * i + q * q;
    }
    if power[1] == 0 {
        return None;
    }
    Some(power[0] >= power[1] * 8 / 5)
}

fn agc(t: &mut Transport, path: u8, mut gain: u8) -> Option<u8> {
    let delta = u32::from(path) << 8;
    let mut remaining = 6;
    let mut limited_rxbb = false;
    loop {
        let dgain = sync(t, path)?;
        if limited_rxbb {
            break;
        }
        let offset = dgain_offset(dgain);
        let rxbb = ((read(t, path, 0)? >> 5) & 31) as i32 + offset;
        limited_rxbb = !(0..=31).contains(&rxbb);
        write(t, path, 0, 0x3e0, rxbb.clamp(0, 31) as u32)?;
        field(t, 0x813c + delta, 5, 5);
        remaining -= 1;
        if (342..=1922).contains(&dgain) {
            break;
        }
        if remaining == 0 {
            return None;
        }
    }
    // KIP table index 0, gain slot 1. Adjust gain until loss is in range.
    while remaining > 0 {
        field(t, 0x81ac + delta, 0xff000000, 0x90);
        one_shot(t, path, 0x13)?;
        field(t, 0x80d4, 0x3f0000, 6);
        field(t, 0x80bc, 1 << 14, 1);
        let loss = get(t, 0x80fc, 0xf0)? as u8;
        let target = if loss >= 7 || (loss == 0 && pas_high(t)?) {
            if gain == 0x2e {
                return None;
            }
            i32::from(gain) - 3
        } else if loss == 0 {
            if gain == 0x3f {
                return None;
            }
            i32::from(gain) + 2
        } else {
            let adjusted = (i32::from(gain) - i32::from(loss)).clamp(0x2e, 0x3f) as u8;
            tx_gain(t, path, adjusted)?;
            return Some(adjusted);
        };
        gain = target.clamp(0x2e, 0x3f) as u8;
        tx_gain(t, path, gain)?;
        remaining -= 1;
    }
    None
}

fn thermal(t: &mut Transport, path: u8) -> Option<u8> {
    write(t, path, 0x42, 1 << 19, 1)?;
    write(t, path, 0x42, 1 << 19, 0)?;
    write(t, path, 0x42, 1 << 19, 1)?;
    delay_us(200);
    let result = ((read(t, path, 0x42)? >> 1) & 0x3f) as u8;
    (result != 0).then_some(result)
}

fn calibrate_path(t: &mut Transport, path: u8, gs: u32) -> Option<u8> {
    let delta = u32::from(path) << 8;
    write(t, path, 5, 1, 0)?;
    let dav = direct(t, path, 5);
    if dav == u32::MAX {
        return None;
    }
    direct_write(t, path, 5, dav & !1);
    t.write32(0x18008, 0x80);
    t.write32(0x18088, 0x807f030a);
    t.write32(0x18120 + delta, 0xce000a08);
    tx_gain(t, path, 0x38)?;
    write(t, path, 0, RF_MASK, 0x50220)?;
    write(t, path, 0x83, 0xff, 0xf2)?;
    write(t, path, 0xdf, 1 << 12, 1)?;
    write(t, path, 0x9e, 1 << 8, 1)?;
    write(t, path, 0xde, 1 << 2, 1)?;
    write(t, path, 0x1a, 0x7000, 1)?;
    write(t, path, 0x1a, 0xc00, 0)?;
    write(t, path, 0x8f, 0xc00, 3)?;
    write(t, path, 0x93, 0xf, 0)?;
    write(t, path, 0x92, 1, 0)?;
    write(t, path, 0x92, 1, 1)?;
    delay_us(1000);
    field(t, 0x806c, 6, 1);
    one_shot(t, path, 0x16)?;
    let mode = read(t, path, 0)?;
    field(t, 0x8078, RF_MASK, mode);
    field(t, 0x5864, 1 << 29, 1);
    let result = one_shot(t, path, 0x15);
    field(t, 0x5864, 1 << 29, 0);
    result?;
    field(t, 0x80d4, 0xf0000, 8);
    field(t, 0x81ac + delta, 0xff000000, 0x90);
    let gain = agc(t, path, 0x38)?;
    let reference = thermal(t, path)?;
    field(t, 0x80a0, 3, 0);
    field(t, 0x80a0, 0x1f00, 3);
    field(t, 0x8070, 0xf0000000, 1);
    one_shot(t, path, 0x11)?;
    write(t, path, 0, 0xf0000, 3)?;
    field(t, 0x8104 + delta, 1 << 8, 0);
    field(t, 0x81c4 + delta, 0x3f00, u32::from(gain));
    field(t, 0x81b4 + delta, 0x1ff0, 0x78);
    field(t, 0x81dc + delta, 1 << 16, 1);
    field(t, 0x81dc + delta, 1 << 16, 0);
    t.write32(0x181bc + delta, gs * 0x010101);
    field(t, 0x81bc + delta, 0x06000000, 3);
    t.write32(0x181a0 + delta, 0);
    field(t, 0x8070, 1 << 31, 0);
    Some(reference)
}

pub(super) struct Tracking {
    channel: u8,
    reference: [u8; 2],
}

fn disable(t: &mut Transport) {
    for path in 0..2 {
        field(t, 0x81bc + (path << 8), 1 << 24, 0);
    }
}

/// The caller must own the RF coexistence grant, have selected the channel
/// and programmed its power limits, and must establish that the KIP's
/// internal calibration gain range is allowed on this board. The SAR limit
/// in half dBm is not equivalent to the KIP's raw gain register.
pub(super) fn calibrate(
    t: &mut Transport,
    board: &Board,
    channel: u8,
    max_sar_half_dbm: i8,
) -> Option<()> {
    calibrate_with_tracking(t, board, channel, max_sar_half_dbm).map(|_| ())
}

pub(super) fn calibrate_with_tracking(
    t: &mut Transport,
    board: &Board,
    channel: u8,
    max_sar_half_dbm: i8,
) -> Option<Tracking> {
    // External PA designs require different handling. Without a positive
    // internal-PA identification, even issuing an RF calibration command
    // can drive an uncharacterized amplifier with the wrong gain.
    if !board.fem_2g().allows_dpk()
        || !(1..=11).contains(&channel)
        || max_sar_half_dbm <= 0
        || t.read16(0xc348) != 0
    {
        return None;
    }
    // Linux's backup list plus RF registers changed by the 2G calibration.
    const RF_SAVE: [u8; 17] = [
        0xde, 0xdf, 0x8b, 0x90, 0x97, 0x85, 0x1e, 2, 5, 0x83, 0x9e, 0x1a, 0x8f, 0x92, 0x93, 0x42, 0,
    ];
    let mut rf = [[0; RF_SAVE.len()]; 2];
    let mut dav = [[0; 2]; 2];
    let mut kip = [[0; 3]; 2];
    let mut pause = [0; 2];
    const KIP_SAVE: [u32; 3] = [0x813c, 0x8124, 0x8120];
    let bb = [t.read32(0x12344), t.read32(0x15800), t.read32(0x17800)];
    if bb.contains(&u32::MAX) {
        return None;
    }
    let scale = get(t, 0x44a0, 0x7f)?;
    let backoff = get(t, 0x44a0, 0x1f000)?;
    let gs = if scale + backoff >= 44 { 0x7f } else { 0x5b };
    let cut = t.chip_cut()?;
    for path in 0..2u8 {
        let index = usize::from(path);
        if !matches!((read(t, path, 0)? >> 16) & 0xf, 1 | 3) {
            return None;
        }
        for (i, reg) in RF_SAVE.iter().enumerate() {
            rf[index][i] = read(t, path, *reg)?;
        }
        dav[index] = [direct(t, path, 5), direct(t, path, 1)];
        if dav[index].contains(&u32::MAX) {
            return None;
        }
        for (i, reg) in KIP_SAVE.iter().enumerate() {
            kip[index][i] = get(t, reg + (u32::from(path) << 8), u32::MAX)?;
        }
        pause[index] = get(t, 0x5818 + (u32::from(path) << 13), 1 << 30)?;
    }
    disable(t);
    for path in 0..2 {
        field(t, 0x5818 + (path << 13), 1 << 30, 1);
    }
    calibration_table(t, AFE);
    let result = (|| {
        let a = calibrate_path(t, 0, gs)?;
        let b = calibrate_path(t, 1, gs)?;
        Some([a, b])
    })();
    // Unconditionally stop the KIP before restoring path state.
    t.write32(0x18000, 0);
    field(t, 0x8010, 0xff, 0);
    calibration_table(t, AFE_RESTORE);
    for (reg, value) in [0x12344, 0x15800, 0x17800].into_iter().zip(bb) {
        t.write32(reg, value);
    }
    let mut restored = true;
    for path in 0..2u8 {
        let index = usize::from(path);
        let delta = u32::from(path) << 8;
        calibration_table(t, KIP);
        if cut > 0 {
            field(t, 0x81c8 + delta, 1 << 15, 1);
        }
        for (reg, value) in KIP_SAVE.into_iter().zip(kip[index]) {
            t.write32(0x10000 + reg + delta, value);
        }
        for (reg, value) in RF_SAVE.into_iter().zip(rf[index]) {
            restored &= write(t, path, reg, RF_MASK, value).is_some();
        }
        direct_write(t, path, 1, dav[index][1]);
        direct_write(t, path, 5, dav[index][0]);
        restored &= direct(t, path, 1) == dav[index][1];
        restored &= direct(t, path, 5) == dav[index][0];
        field(t, 0x5818 + (u32::from(path) << 13), 1 << 30, pause[index]);
    }
    if !restored || result.is_none() {
        disable(t);
        // A caller must power off the radio on failure. Keep thermal
        // tracking suspended if register restoration itself failed.
        if !restored {
            for path in 0..2 {
                field(t, 0x5818 + (path << 13), 1 << 30, 1);
            }
        }
        return None;
    }
    for path in 0..2 {
        field(t, 0x81bc + (path << 8), 0xff000000, 7);
    }
    Some(Tracking {
        channel,
        reference: result?,
    })
}

/// Thermal tracking follows the 2G DPK slope. The caller supplies the
/// averaged current temperatures and TSSI state from the PHY worker.
pub(super) fn track(
    t: &mut Transport,
    state: &Tracking,
    channel: u8,
    current: [u8; 2],
    tssi: [bool; 2],
) -> Option<()> {
    if state.channel != channel {
        return None;
    }
    if get(t, 0x80f0, 1 << 31)? != 0 {
        return Some(());
    }
    for path in 0..2 {
        let delta = (path as u32) << 8;
        let phy = (path as u32) << 13;
        if current[path] == 0 || get(t, 0x1c60 + phy, 0x3f)? == 0 {
            continue;
        }
        let mut adjustment = (i32::from(state.reference[path]) - i32::from(current[path])) * 3 / 2;
        if tssi[path] {
            if get(t, 0x81c8 + delta, 1 << 15)? == 0 {
                adjustment += get(t, 0x1c60 + phy, 0xff000000)? as u8 as i8 as i32;
            }
            if get(t, 0x58d4 + phy, 0xf0000000)? == 0 {
                adjustment += get(t, 0x1c04 + phy, 7)? as i32
                    - get(t, 0x1c60 + phy, 0xff0000)? as u8 as i8 as i32;
            }
        }
        let pwsf = (0x78 + adjustment) & 0x1ff;
        field(t, 0x81b4 + delta, 0x1ff, pwsf as u32);
        field(t, 0x81b4 + delta, 0x01ff0000, pwsf as u32);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_front_end_is_not_eligible_for_dpk() {
        let mut board = Board {
            mac: [2, 0, 0, 0, 0, 1],
            channel_plan: 0,
            xtal_cap: 0,
            rfe_type: 0,
            country: [0; 2],
            thermal: [0; 2],
            cck_tssi: [[0; 6]; 2],
            mcs_tssi: [[0; 19]; 2],
            gain: [[None; 5]; 2],
            phycap: [0; 128],
            dav: [0; 96],
        };
        for rfe_type in [0, 0x29, 0x2b, 50, 0xff] {
            board.rfe_type = rfe_type;
            assert!(!board.fem_2g().allows_dpk());
        }
    }
    #[test]
    fn mapping_and_signed_report() {
        assert_eq!(dgain_offset(0xbf1), 6);
        assert_eq!(dgain_offset(0x556), 0);
        assert_eq!(dgain_offset(0x220), -7);
        assert_eq!(dgain_offset(0x21f), -8);
        assert_eq!(signed12(0xfff), -1);
        assert_eq!(signed12(0x800), -2048);
    }
}
