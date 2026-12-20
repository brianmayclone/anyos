// SPDX-License-Identifier: BSD-3-Clause
// Copyright(c) 2019-2020 Realtek Corporation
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
//! RTL8852B PHY0 2.4 GHz TSSI calibration.
//! Based on Linux v6.8 rtw89/rtw8852b_rfk.c, rtw8852b.c and reg.h.
//! The caller owns RF coexistence and the regulatory power budget.
use super::{bb_write, calibration_table, delay_us, read, tables, write, Board, Transport};
use alloc::vec::Vec;

// HT20 MCS7 PMAC PLCP template from rtw8852b.c.
const PLCP: &[(u32, u32, u32)] = &[
    (0x4580, 0x0000ffff, 0x0),
    (0x4580, 0xffff0000, 0x0),
    (0x4584, 0x0000ffff, 0x0),
    (0x4584, 0xffff0000, 0x0),
    (0x4580, 0x0000ffff, 0x1),
    (0x4578, 0x00ffffff, 0x2018b),
    (0x4570, 0x03ffffff, 0x7),
    (0x4574, 0x03ffffff, 0x32407),
    (0x45b8, 0x00000010, 0x0),
    (0x45b8, 0x00000100, 0x0),
    (0x45b8, 0x00000080, 0x0),
    (0x45b8, 0x00000008, 0x0),
    (0x45a0, 0x0000ff00, 0x0),
    (0x45a0, 0xff000000, 0x1),
    (0x45a4, 0x0000ff00, 0x2),
    (0x45a4, 0xff000000, 0x3),
    (0x45b8, 0x00000020, 0x0),
    (0x4568, 0xe0000000, 0x0),
    (0x45b8, 0x00000002, 0x1),
    (0x456c, 0xe0000000, 0x0),
    (0x45b4, 0x00006000, 0x0),
    (0x45b4, 0x00001800, 0x1),
    (0x45b8, 0x00000040, 0x0),
    (0x45b8, 0x00000004, 0x0),
    (0x45b8, 0x00000200, 0x0),
    (0x4598, 0xf8000000, 0x0),
    (0x45b8, 0x00100000, 0x0),
    (0x45a8, 0x00000fc0, 0x0),
    (0x45b8, 0x00200000, 0x0),
    (0x45b0, 0x00000038, 0x0),
    (0x45b0, 0x000001c0, 0x0),
    (0x45a0, 0x000000ff, 0x0),
    (0x45b8, 0x00400000, 0x0),
    (0x4590, 0x000007ff, 0x0),
    (0x45b0, 0x00000e00, 0x0),
    (0x45ac, 0x0000001f, 0x0),
    (0x45b8, 0x00800000, 0x0),
    (0x45a8, 0x0003f000, 0x0),
    (0x45b8, 0x01000000, 0x0),
    (0x45b0, 0x00007000, 0x0),
    (0x45b0, 0x00038000, 0x0),
    (0x45a0, 0x00ff0000, 0x0),
    (0x45b8, 0x02000000, 0x0),
    (0x4590, 0x003ff800, 0x0),
    (0x45b0, 0x001c0000, 0x0),
    (0x45ac, 0x000003e0, 0x0),
    (0x45b8, 0x04000000, 0x0),
    (0x45a8, 0x00fc0000, 0x0),
    (0x45b8, 0x08000000, 0x0),
    (0x45b0, 0x00e00000, 0x0),
    (0x45b0, 0x07000000, 0x0),
    (0x45a4, 0x000000ff, 0x0),
    (0x45b8, 0x10000000, 0x0),
    (0x4594, 0x000007ff, 0x0),
    (0x45b0, 0x38000000, 0x0),
    (0x45ac, 0x00007c00, 0x0),
    (0x45b8, 0x20000000, 0x0),
    (0x45a8, 0x3f000000, 0x0),
    (0x45b8, 0x40000000, 0x0),
    (0x45b4, 0x00000007, 0x0),
    (0x45b4, 0x00000038, 0x0),
    (0x45a4, 0x00ff0000, 0x0),
    (0x45b8, 0x80000000, 0x0),
    (0x4594, 0x003ff800, 0x0),
    (0x45b4, 0x000001c0, 0x0),
    (0x4598, 0xf8000000, 0x0),
    (0x45b8, 0x00100000, 0x0),
    (0x45a8, 0x00000fc0, 0x7),
    (0x45b8, 0x00200000, 0x0),
    (0x45b0, 0x00000038, 0x0),
    (0x45b0, 0x000001c0, 0x0),
    (0x45a0, 0x000000ff, 0x0),
    (0x45b4, 0x06000000, 0x0),
    (0x45b0, 0x00000007, 0x0),
    (0x45b8, 0x00080000, 0x0),
    (0x45a8, 0x0000003f, 0x0),
    (0x457c, 0xffe00000, 0x1),
    (0x4530, 0xffffffff, 0x0),
    (0x4588, 0x00003fff, 0x0),
    (0x4598, 0x000001ff, 0x0),
    (0x4534, 0xffffffff, 0x0),
    (0x4538, 0xffffffff, 0x0),
    (0x453c, 0xffffffff, 0x0),
    (0x4588, 0x0fffc000, 0x0),
    (0x4598, 0x0003fe00, 0x0),
    (0x4540, 0xffffffff, 0x0),
    (0x4544, 0xffffffff, 0x0),
    (0x4548, 0xffffffff, 0x0),
    (0x458c, 0x00003fff, 0x0),
    (0x4598, 0x07fc0000, 0x0),
    (0x454c, 0xffffffff, 0x0),
    (0x4550, 0xffffffff, 0x0),
    (0x4554, 0xffffffff, 0x0),
    (0x458c, 0x0fffc000, 0x0),
    (0x459c, 0x000001ff, 0x0),
    (0x4558, 0xffffffff, 0x0),
    (0x455c, 0xffffffff, 0x0),
    (0x4530, 0xffffffff, 0x4e790001),
    (0x4588, 0x00003fff, 0x0),
    (0x4598, 0x000001ff, 0x1),
    (0x4534, 0xffffffff, 0x0),
    (0x4538, 0xffffffff, 0x4b),
    (0x45ac, 0x38000000, 0x7),
    (0x4588, 0xf0000000, 0x0),
    (0x459c, 0x7e000000, 0x0),
    (0x45b8, 0x00040000, 0x0),
    (0x45b8, 0x00020000, 0x0),
    (0x4590, 0xffc00000, 0x0),
    (0x45b8, 0x00004000, 0x0),
    (0x4578, 0xff000000, 0x0),
    (0x45b8, 0x00000400, 0x0),
    (0x45b8, 0x00000800, 0x0),
    (0x45b8, 0x00001000, 0x0),
    (0x45b8, 0x00002000, 0x0),
    (0x45b4, 0x00018000, 0x0),
    (0x45ac, 0x07800000, 0x0),
    (0x45b4, 0x00000600, 0x2),
    (0x459c, 0x0001fe00, 0x80),
    (0x45ac, 0x00078000, 0x3),
    (0x459c, 0x01fe0000, 0x1),
];

const SWING_UP: [[i8; 30]; 2] = [
    [
        0, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5,
    ],
    [
        0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 5, 5, 5, 5, 5, 5, 6, 6,
    ],
];
const SWING_DOWN_B: [i8; 30] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
    -1, -2, -2,
];

fn field(t: &mut Transport, address: u32, mask: u32, value: u32) {
    bb_write(t, address, mask, value << mask.trailing_zeros());
}

fn get(t: &Transport, address: u32) -> u32 {
    t.read32(0x10000 + address)
}

fn disable(t: &mut Transport) {
    for base in [0, 0x2000] {
        field(t, 0x5820 + base, 1 << 31, 0);
        field(t, 0x5818 + base, 3 << 27, 1);
        field(t, 0x58e4 + base, 1 << 14, 1);
    }
}

fn thermal_table(t: &mut Transport, board: &Board, path: usize) {
    let base = (path as u32) << 13;
    let thermal = board.thermal[path];
    field(t, 0x5810 + base, 1 << 16, 0);
    field(t, 0x5810 + base, 1 << 24, 1);
    let reference = if thermal == 0xff { 32 } else { thermal as u32 };
    field(t, 0x5810 + base, 0xfc00, reference);
    field(t, 0x5864 + base, 0x03f00000, reference);
    let mut offsets = [0i8; 64];
    if thermal != 0xff {
        for i in 0..32 {
            offsets[i] = if path == 0 {
                0
            } else {
                -SWING_DOWN_B[i.min(29)]
            };
            offsets[63 - i] = SWING_UP[path][(i + 1).min(29)];
        }
    }
    for (i, word) in offsets.chunks_exact(4).enumerate() {
        let value =
            u32::from_le_bytes([word[0] as u8, word[1] as u8, word[2] as u8, word[3] as u8]);
        t.write32(0x15c00 + base + i as u32 * 4, value);
    }
    field(t, 0x5864 + base, 1 << 26, 1);
    field(t, 0x5864 + base, 1 << 26, 0);
}

fn factory_de(t: &mut Transport, board: &Board, channel: u8) {
    let group = match channel {
        1..=2 => 0,
        3..=5 => 1,
        6..=8 => 2,
        _ => 3,
    };
    let trim_group = usize::from(channel >= 9);
    let has_trim = [0x56usize, 0x2b]
        .iter()
        .any(|&start| (0..8).any(|i| board.phycap[start - i] != 0xff));
    for (path, start) in [0x56usize, 0x2b].into_iter().enumerate() {
        let trim = if has_trim {
            board.phycap[start - trim_group] as i8 as i32
        } else {
            0
        };
        let base = (path as u32) << 13;
        let cck = board.cck_tssi[path][group] as i32 + trim;
        let ofdm = board.mcs_tssi[path][group] as i32 + trim;
        for address in [0x5858, 0x5860] {
            field(t, address + base, 0x003ff000, cck as u32 & 0x3ff);
        }
        for address in [0x5828, 0x5830, 0x5838, 0x5840, 0x5848, 0x5850] {
            field(t, address + base, 0x003ff000, ofdm as u32 & 0x3ff);
        }
    }
}

// Save every register changed by the PMAC sequence, including the PLCP template.
const PMAC_STATE: &[u32] = &[
    0x0980, 0x0988, 0x09a4, 0x09c0, 0x09c4, 0x09c8, 0x0704, 0x0c3c, 0x2344, 0x458c, 0x45b4, 0x4594,
    0x49c4, 0x49c0, 0x0d18, 0x0d80, 0x4738, 0x476c, 0x4778, 0x4aa4, 0x4420, 0x0c6c, 0x58dc, 0x78dc,
    0x5820, 0x7820, 0x58e4, 0x78e4,
];

fn path_setup(t: &mut Transport, path: u8) {
    let antenna = u32::from(path) + 1;
    let bt = path == 1;
    field(t, 0x09a4, 0x1c, 7);
    field(t, 0x458c, 0xf0000000, antenna);
    field(t, 0x45b4, 0x001e0000, 0);
    field(t, 0x49c4, 0xf, antenna);
    field(t, 0x49c0, 0x003c0000, antenna);
    field(t, 0x49c0, 0x0003c000, antenna);
    field(t, 0x0d18, 0x300, 0);
    field(t, 0x0d18, 0x00600000, 0);
    field(t, 0x0d80, 0x3fc0, 4);
    field(t, 0x0d80, 0x1c000, 0);
    field(t, 0x0d80, 0x03800000, 0);
    field(t, 0x4738, 1 << 19, bt as u32);
    field(t, 0x4738, 1 << 22, 0);
    field(t, 0x476c, 0xff000000, if bt { 0x20 } else { 0x1a });
    field(t, 0x4778, 0xff, if bt { 0x30 } else { 0x2a });
    field(t, 0x4aa4, 1 << 19, bt as u32);
    field(t, 0x4aa4, 1 << 22, bt as u32);
    field(t, 0x0980, 0x001e0000, if bt { 0 } else { 0xc });
    field(t, 0x49c4, 1 << 14, bt as u32);
    field(t, 0x49c0, 0x03c00000, if bt { 2 } else { 0 });
    field(t, 0x4420, 1 << 31, 1);
    field(t, 0x0c6c, 1 << 21, bt as u32);
    let reset = 0x58dc + ((path as u32) << 13);
    field(t, reset, 3 << 30, 1);
    field(t, reset, 3 << 30, 3);
}

const PMAC_TX_MODES: u32 = 0x11;

fn pmac_stopped(value: u32) -> bool {
    value != u32::MAX && value & PMAC_TX_MODES == 0
}

fn confirm_stop(mut stop_and_read: impl FnMut() -> u32) -> bool {
    for _ in 0..8 {
        if pmac_stopped(stop_and_read()) {
            return true;
        }
    }
    false
}

/// Stop the packet generator before restoring its saved configuration.
/// If acknowledgement cannot be read, revoke the PMAC grant and override as
/// additional containment and let the caller discard/power down the device.
fn stop_pmac(t: &mut Transport) -> bool {
    let stopped = confirm_stop(|| {
        field(t, 0x09c4, PMAC_TX_MODES, 0);
        delay_us(2);
        get(t, 0x09c4)
    });
    if !stopped {
        field(t, 0x0980, 1, 0);
        field(t, 0x09a4, 1 << 16, 0);
        return false;
    }
    field(t, 0x0c3c, 1 << 9, 0);
    field(t, 0x2344, 1 << 31, 0);
    true
}

fn cw_report(t: &mut Transport, path: u8, power: u32) -> Option<i32> {
    let base = (path as u32) << 13;
    field(t, 0x5820 + base, 1 << 31, 0);
    field(t, 0x5820 + base, 1 << 31, 1);
    let counter = get(t, 0x1a40);
    if counter == u32::MAX || get(t, 0x1c18 + base) & (1 << 16) != 0 {
        return None;
    }
    let before = counter as u16;
    calibration_table(t, PLCP);
    path_setup(t, path);
    field(t, 0x09a4, 1 << 16, 1);
    field(t, 0x4594, 0x7fc00000, power);
    if get(t, 0x4594) & 0x7fc00000 != power << 22
        || get(t, 0x09a4) & (1 << 16) == 0
        || t.read16(0xc348) != 0
    {
        return None;
    }
    field(t, 0x0980, 1, 1);
    field(t, 0x0980, 1 << 16, 1);
    field(t, 0x0988, 0xfff, 0x3f);
    field(t, 0x0704, 2, 0);
    field(t, 0x0c3c, 1 << 9, 1);
    field(t, 0x2344, 1 << 31, 1);
    field(t, 0x0704, 2, 1);
    field(t, 0x09c4, 1 << 4, 1);
    field(t, 0x09c4, 0xffffff00, 5000);
    field(t, 0x09c8, u32::MAX, 100);
    field(t, 0x09c0, 1, 1);
    field(t, 0x09c0, 1, 0);
    let mut result = None;
    for _ in 0..100 {
        let report = get(t, 0x1c18 + base);
        let count = get(t, 0x1a40);
        if report == u32::MAX || count == u32::MAX {
            break;
        }
        if report & (1 << 16) != 0 && count as u16 != before {
            result = Some((report & 0x1ff) as i32);
            break;
        }
        delay_us(30);
    }
    if !stop_pmac(t) {
        return None;
    }
    result
}

fn signed9(value: u32) -> i32 {
    ((value << 23) as i32) >> 23
}

fn alignment(t: &mut Transport, path: u8) -> Option<()> {
    let mut backup = Vec::<(u32, u32)>::new();
    for address in PMAC_STATE.iter().copied().chain(PLCP.iter().map(|r| r.0)) {
        if !backup.iter().any(|&(r, _)| r == address) {
            let value = get(t, address);
            if value == u32::MAX {
                return None;
            }
            backup.push((address, value));
        }
    }
    for base in [0, 0x2000] {
        field(t, 0x5820 + base, 0xf000, 8);
        field(t, 0x58e4 + base, 0x3800, 2);
    }
    let reports = (|| Some((cw_report(t, path, 48)?, cw_report(t, path, 20)?)))();
    if !stop_pmac(t) {
        return None;
    }
    for (address, value) in backup {
        // The entry precondition guarantees neither PMAC TX mode was enabled.
        t.write32(0x10000 + address, value);
    }
    // Check restoration even when the report was missing.
    if !pmac_stopped(get(t, 0x09c4)) {
        return None;
    }
    let (high, low) = reports?;
    let delta = high - low - 56;
    let base = (path as u32) << 13;
    let old = get(t, 0x5630 + base);
    if old == u32::MAX || !pmac_stopped(get(t, 0x09c4)) {
        return None;
    }
    let mut encoded = 0;
    for shift in [20, 10, 0] {
        let offset = signed9((old >> shift) & 0x3ff) + delta;
        if !(-256..=255).contains(&offset) {
            return None;
        }
        encoded |= (offset as u32 & 0x3ff) << shift;
    }
    field(t, 0x5630 + base, 0x3fffffff, encoded);
    field(t, 0x563c + base, 0x3fffffff, encoded);
    Some(())
}

/// Calibrate only on an already configured 2.4 GHz HT20 channel with stopped
/// MAC scheduler, exclusive RF grant and effective conducted power budget
/// including regulatory and board/SAR limits. PMAC bypasses MAC rate limits.
pub(super) fn calibrate(
    t: &mut Transport,
    board: &Board,
    channel: u8,
    max_sar_half_dbm: i8,
) -> Option<()> {
    if !(1..=11).contains(&channel)
        || max_sar_half_dbm < 24
        || t.read16(0xc348) != 0
        || !pmac_stopped(get(t, 0x09c4))
    {
        return None;
    }
    disable(t);
    let result = (|| {
        for path in 0..2u8 {
            let a = path == 0;
            write(t, path, 0x7f, 2, 1)?;
            for table in [
                tables::TSSI_SYS_DEFS,
                if a {
                    tables::TSSI_SYS_A_DEFS_2G
                } else {
                    tables::TSSI_SYS_B_DEFS_2G
                },
                if a {
                    tables::TSSI_INIT_TXPWR_DEFS_A
                } else {
                    tables::TSSI_INIT_TXPWR_DEFS_B
                },
                if a {
                    tables::TSSI_INIT_TXPWR_HE_TB_DEFS_A
                } else {
                    tables::TSSI_INIT_TXPWR_HE_TB_DEFS_B
                },
                if a {
                    tables::TSSI_DCK_DEFS_A
                } else {
                    tables::TSSI_DCK_DEFS_B
                },
            ] {
                calibration_table(t, table);
            }
            thermal_table(t, board, path as usize);
            for table in [
                if a {
                    tables::TSSI_DAC_GAIN_DEFS_A
                } else {
                    tables::TSSI_DAC_GAIN_DEFS_B
                },
                if a {
                    tables::TSSI_SLOPE_A_DEFS_2G
                } else {
                    tables::TSSI_SLOPE_B_DEFS_2G
                },
                if a {
                    tables::TSSI_ALIGN_A_2G_ALL_DEFS
                } else {
                    tables::TSSI_ALIGN_B_2G_ALL_DEFS
                },
                if a {
                    tables::TSSI_SLOPE_DEFS_A
                } else {
                    tables::TSSI_SLOPE_DEFS_B
                },
            ] {
                calibration_table(t, table);
            }
            // Wait for the radio to leave TX before running PMAC.
            let mut idle = false;
            for _ in 0..500 {
                if (read(t, 0, 0)? >> 16) != 2 && (read(t, 1, 0)? >> 16) != 2 {
                    idle = true;
                    break;
                }
                delay_us(2);
            }
            if !idle {
                return None;
            }
            alignment(t, path)?;
        }
        for path in 0..2u32 {
            let base = path << 13;
            field(t, 0x5814 + base, 1 << 11, 0);
            field(t, 0x58e4 + base, 0xff800, 0x10);
            field(t, 0x58e4 + base, 1 << 14, 0);
            field(t, 0x5820 + base, 1 << 31, 0);
            field(t, 0x5820 + base, 1 << 31, 1);
            // RR_TXGA_V1 (0x10055) is the direct RF alias.
            let reg = 0x1e000 + (path << 12) + 0x55 * 4;
            let value = t.read32(reg);
            if value == u32::MAX {
                return None;
            }
            t.write32(reg, value | (1 << 7));
            field(t, 0x5818 + base, 3 << 27, 3);
            field(t, 0x5818 + base, 0xff, 0xc0);
            field(t, 0x5818 + base, 1 << 28, 0);
            field(t, 0x5818 + base, 1 << 28, 1);
        }
        factory_de(t, board, channel);
        Some(())
    })();
    if result.is_none() {
        // Retry containment if the measurement returned with an unconfirmed
        // stop. A confirmed idle generator needs no further register changes.
        if !pmac_stopped(get(t, 0x09c4)) {
            let _confirmed = stop_pmac(t);
        }
        disable(t);
        for path in 0..2 {
            let reg = 0x1e000 + (path << 12) + 0x55 * 4;
            let value = t.read32(reg);
            if value != u32::MAX {
                t.write32(reg, value & !(1 << 7));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pmac_stop_requires_readback_and_is_bounded() {
        let mut reads = 0;
        assert!(!confirm_stop(|| {
            reads += 1;
            if reads % 2 == 0 {
                u32::MAX
            } else {
                PMAC_TX_MODES
            }
        }));
        assert_eq!(reads, 8);
        let mut reads = 0;
        assert!(confirm_stop(|| {
            reads += 1;
            if reads < 3 {
                PMAC_TX_MODES
            } else {
                0x700
            }
        }));
        assert_eq!(reads, 3);
    }
}
