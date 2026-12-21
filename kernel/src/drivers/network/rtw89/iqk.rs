// SPDX-License-Identifier: BSD-3-Clause
// Copyright(c) 2019-2022 Realtek Corporation
//
// IQK sequences from Linux v6.8, drivers/net/wireless/realtek/rtw89/rtw8852b_rfk.c.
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
//! RTL8852B PHY0 wideband IQK (2.4 GHz, 20 MHz, two RF paths).
//! Register sequences adapted from Linux v6.8 rtw8852b_rfk.c
//! (Copyright(c) 2019–2022 Realtek Corporation, BSD-3-Clause).
use super::{bb_write, calibration_table, delay_us, read, write, Transport, RF_MASK};

fn field(t: &mut Transport, address: u32, mask: u32, value: u32) {
    bb_write(t, address, mask, value << mask.trailing_zeros());
}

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

// Shared NCTL mailbox: completion 0x55 and report bit 26 clear. Never
// accept a failed read or a timed-out operation as a successful calibration.
fn wait_nctl(t: &mut Transport) -> Option<()> {
    let mut complete = false;
    for _ in 0..8200 {
        let status = t.read32(0x1bff8);
        if status == u32::MAX {
            break;
        }
        if status & 0xff == 0x55 {
            complete = true;
            break;
        }
        delay_us(1);
    }
    delay_us(200);
    let report = t.read32(0x18008);
    field(t, 0x8010, 0xff, 0);
    if complete && report != u32::MAX && report & (1 << 26) == 0 {
        Some(())
    } else {
        None
    }
}

#[derive(Clone, Copy)]
enum Step {
    LokCoarse,
    LokFine,
    LokBuffer,
    Tx,
    Rx,
}
fn one_shot(t: &mut Transport, path: u8, step: Step) -> Option<()> {
    let (command, serial) = match step {
        Step::LokCoarse => (0x108, 1),
        Step::LokFine => (0x208, 1),
        Step::LokBuffer => (0x308, 1),
        Step::Tx => (0x808, 0),
        Step::Rx => (0xb08, 1),
    };
    // Explicitly clear stale command completion before issuing a new step.
    field(t, 0x8010, 0xff, 0);
    field(t, 0x5864, 1 << 29, serial);
    t.write32(0x18000, command | (1 << (4 + path)) | 1);
    delay_us(1);
    let result = wait_nctl(t);
    field(t, 0x5864, 1 << 29, 0);
    result
}

fn clocks(t: &mut Transport, rx: bool) {
    for reg in [0x12b8, 0x32b8] {
        field(t, reg, 1 << 30, 1);
    }
    delay_us(1);
    field(t, 0x30c, 0xff000000, if rx { 0xf } else { 0x1f });
    delay_us(1);
    field(t, 0x30c, 0xff000000, if rx { 3 } else { 0x13 });
    field(t, 0x32c, 0xffff0000, if rx { 0xa001 } else { 1 });
    delay_us(1);
    field(t, 0x32c, 0xffff0000, if rx { 0xa041 } else { 0x41 });
    if rx {
        for reg in [0x12a0, 0x32a0] {
            field(t, reg, 0x70000, 1);
            field(t, reg, 1 << 19, 1);
        }
        field(t, 0x700, 1 << 24, 1);
        field(t, 0x700, 3 << 25, 0);
    }
}

fn lok_setup(t: &mut Transport, path: u8, bias: u32) -> Option<()> {
    write(t, path, 0xef, RF_MASK, 2)?;
    let result = (|| {
        write(t, path, 0x33, RF_MASK, 0)?;
        write(t, path, 0x3f, RF_MASK, bias)
    })();
    write(t, path, 0xef, RF_MASK, 0)?;
    result?;
    write(t, path, 0x7c, 1 << 5, 1)?;
    write(t, path, 0x90, 0x300, 0)?;
    write(t, path, 0x51, 1 << 19, 0)?;
    write(t, path, 0x51, 1 << 11, 0)?;
    write(t, path, 0x52, 1 << 11, 1)?;
    write(t, path, 0x55, 0x1f, 0)?;
    write(t, path, 0xef, 4, 1)?;
    write(t, path, 0x33, 0xff, 0)?;
    write(t, path, 0, 0xffff0, 0x403e)?;
    delay_us(1);
    Some(())
}

fn lok(t: &mut Transport, path: u8) -> Option<bool> {
    let delta = u32::from(path) << 8;
    field(t, 0x802c, 0xfff, 0x21);
    write(t, path, 0x11, 3, 0)?;
    write(t, path, 0x11, 0x70, 6)?;
    for (step, gain, iqp) in [
        (Step::LokCoarse, 0, 9),
        (Step::LokBuffer, 0x12, 0x24),
        (Step::LokFine, 0, 9),
        (Step::LokBuffer, 0x12, 0x24),
    ] {
        write(t, path, 0x11, 0x1f000, gain)?;
        t.write32(0x181cc + delta, iqp);
        if matches!(step, Step::LokFine) {
            field(t, 0x802c, 0xfff, 0x21);
        }
        one_shot(t, path, step)?;
    }
    let core = read(t, path, 0x58)?;
    let buffer = read(t, path, 0xa)?;
    Some(
        (2..=0x1d).contains(&((core >> 15) & 31))
            && (2..=0x1d).contains(&((core >> 10) & 31))
            && (2..=0x3d).contains(&((buffer >> 14) & 63))
            && (2..=0x3d).contains(&((buffer >> 4) & 63)),
    )
}

fn tx_groups(t: &mut Transport, path: u8) -> Option<()> {
    let delta = u32::from(path) << 8;
    for (group, (track, gain, iqp)) in [(4, 8, 9), (4, 0xe, 0x12), (6, 6, 0x1b), (6, 0xe, 0x24)]
        .into_iter()
        .enumerate()
    {
        write(t, path, 0x11, 3, 0)?;
        write(t, path, 0x11, 0x70, track)?;
        write(t, path, 0x11, 0x1f000, gain)?;
        t.write32(0x181cc + delta, iqp);
        field(t, 0x8154 + delta, 0x117, 0x110 | group as u32);
        field(t, 0x8010, 0xff, 0);
        let result = one_shot(t, path, Step::Tx);
        field(
            t,
            0x9fe0,
            1 << (8 + group + usize::from(path) * 4),
            u32::from(result.is_none()),
        );
        result?;
    }
    field(t, 0x8124 + delta, 0xf00, 5);
    Some(())
}

fn rx_groups(t: &mut Transport, path: u8) -> Option<()> {
    let delta = u32::from(path) << 8;
    clocks(t, true);
    write(t, path, 0, 0xf0000, 0xc)?;
    write(t, path, 0x20, 0x100, 1)?;
    let channel = read(t, path, 0x18)?;
    write(t, path, 0x1f, RF_MASK, channel)?;
    for (group, (gain, c2, c1)) in [
        (0x212, 0, 3),
        (0x21c, 0, 3),
        (0x350, 0x28, 2),
        (0x360, 0x5f, 1),
    ]
    .into_iter()
    .enumerate()
    {
        write(t, path, 0, 0x3ff0, gain)?;
        write(t, path, 0x83, 0x1fc00, c2)?;
        write(t, path, 0x83, 0x300, c1)?;
        field(t, 0x8154 + delta, 0x117, 0x100 | group as u32);
        let result = one_shot(t, path, Step::Rx);
        field(
            t,
            0x9fe0,
            1 << (16 + group + usize::from(path) * 4),
            u32::from(result.is_none()),
        );
        result?;
    }
    write(t, path, 0x20, 0x80, 0)?;
    field(t, 0x8124 + delta, 0xf, 5);
    Some(())
}

const SET_BB: &[(u32, u32, u32)] = &[
    (0x20fc, 0xffff0000, 0x0303),
    (0x5864, 0x18000000, 0x3),
    (0x7864, 0x18000000, 0x3),
    (0x12b8, 0x40000000, 0x1),
    (0x32b8, 0x40000000, 0x1),
    (0x030c, 0xff000000, 0x13),
    (0x032c, 0xffff0000, 0x0041),
    (0x12b8, 0x10000000, 0x1),
    (0x58c8, 0x01000000, 0x1),
    (0x78c8, 0x01000000, 0x1),
    (0x5864, 0xc0000000, 0x3),
    (0x7864, 0xc0000000, 0x3),
    (0x2008, 0x01ffffff, 0x1ffffff),
    (0x0c1c, 0x00000004, 0x1),
    (0x0700, 0x08000000, 0x1),
    (0x0c70, 0x000003ff, 0x3ff),
    (0x0c60, 0x00000003, 0x3),
    (0x0c6c, 0x00000001, 0x1),
    (0x58ac, 0x08000000, 0x1),
    (0x78ac, 0x08000000, 0x1),
    (0x0c3c, 0x00000200, 0x1),
    (0x2344, 0x80000000, 0x1),
    (0x4490, 0x80000000, 0x1),
    (0x12a0, 0x00007000, 0x7),
    (0x12a0, 0x00008000, 0x1),
    (0x12a0, 0x00070000, 0x3),
    (0x12a0, 0x00080000, 0x1),
    (0x32a0, 0x00070000, 0x3),
    (0x32a0, 0x00080000, 0x1),
    (0x0700, 0x01000000, 0x1),
    (0x0700, 0x06000000, 0x2),
    (0x20fc, 0xffff0000, 0x3333),
];

const RESTORE_BB: &[(u32, u32, u32)] = &[
    (0x20fc, 0xffff0000, 0x0303),
    (0x12b8, 0x40000000, 0x0),
    (0x32b8, 0x40000000, 0x0),
    (0x5864, 0xc0000000, 0x0),
    (0x7864, 0xc0000000, 0x0),
    (0x2008, 0x01ffffff, 0x0000000),
    (0x0c1c, 0x00000004, 0x0),
    (0x0700, 0x08000000, 0x0),
    (0x0c70, 0x0000001f, 0x03),
    (0x0c70, 0x000003e0, 0x03),
    (0x12a0, 0x000ff000, 0x00),
    (0x32a0, 0x000ff000, 0x00),
    (0x0700, 0x07000000, 0x0),
    (0x20fc, 0xffff0000, 0x0000),
    (0x58c8, 0x01000000, 0x0),
    (0x78c8, 0x01000000, 0x0),
    (0x0c3c, 0x00000200, 0x0),
    (0x2344, 0x80000000, 0x0),
];

fn restore_path(t: &mut Transport, path: u8, success: bool) -> Option<()> {
    let delta = u32::from(path) << 8;
    let result_word = if success { 0x40000000 } else { 0x40000002 };
    t.write32(0x18138 + delta, result_word);
    t.write32(0x1813c + delta, result_word);
    if !success {
        field(t, 0x8124 + delta, 0xf0f, 0);
    }
    t.write32(0x18000, 0xe19 + (u32::from(path) << 4));
    let result = wait_nctl(t);
    field(t, 0x8010, 0xff, 0);
    t.write32(0x18008, 0);
    t.write32(0x18088, 0x80000000);
    field(t, 0x8120, 1 << 28, 0);
    field(t, 0x8220, (1 << 28) | (1 << 16), 0);
    let mut restored = true;
    for (reg, mask, value) in [(0xef, 4, 0), (0, 0xf0000, 3), (5, 1, 1)] {
        restored &= write(t, path, reg, mask, value).is_some();
    }
    let old = direct(t, path, 5);
    if old == u32::MAX {
        restored = false;
    } else {
        direct_write(t, path, 5, old | 1);
    }
    if restored {
        result
    } else {
        None
    }
}

/// Wideband calibration uses table index zero. Recalibrate on every join
/// rather than reuse coefficients from a different channel. Do not call
/// until the MAC scheduler is stopped, power limits programmed, and the
/// Bluetooth/WLAN coexistence circuit has granted RF calibration access.
pub(super) fn calibrate(t: &mut Transport, channel: u8) -> Option<()> {
    if !(1..=11).contains(&channel) || t.read16(0xc348) != 0 {
        return None;
    }
    for path in 0..2 {
        let mut idle = false;
        for _ in 0..2500 {
            if read(t, path, 0)? & 0xf0000 != 0x20000 {
                idle = true;
                break;
            }
            delay_us(2);
        }
        if !idle {
            return None;
        }
    }
    t.write32(0x19fe0, 0x2a000000);
    const BACKUP_BB: [u32; 3] = [0x2344, 0x5800, 0x7800];
    const BACKUP_RF: [u8; 10] = [0xde, 0xdf, 0x8b, 0x90, 0x97, 0x85, 0x1e, 0, 2, 5];
    for path in 0..2 {
        let delta = u32::from(path) << 8;
        let mut bb = [0; 3];
        for (saved, reg) in bb.iter_mut().zip(BACKUP_BB) {
            *saved = t.read32(0x10000 + reg);
            if *saved == u32::MAX {
                return None;
            }
        }
        let mut rf = [0; 10];
        for (saved, reg) in rf.iter_mut().zip(BACKUP_RF) {
            *saved = read(t, path, reg)?;
        }
        let direct_backup = direct(t, path, 5);
        if direct_backup == u32::MAX {
            return None;
        }
        field(
            t,
            0x9fe4,
            0xffff << (u32::from(path) * 16),
            u32::from(channel) << 8,
        );
        calibration_table(t, SET_BB);
        let result = (|| {
            field(t, 0x8104 + delta, 1, 0);
            field(t, 0x8154 + delta, 8, 0);
            write(t, path, 5, 1, 0)?;
            direct_write(t, path, 5, direct_backup & !1);
            t.write32(0x18008, 0x80);
            t.write32(0x18088, 0x81ff010a);
            clocks(t, false);
            let mut lok_ok = false;
            for bias in 1..=3 {
                lok_setup(t, path, bias)?;
                if lok(t, path)? {
                    lok_ok = true;
                    break;
                }
            }
            if !lok_ok {
                return None;
            }
            tx_groups(t, path)?;
            rx_groups(t, path)
        })();
        let cleanup = restore_path(t, path, result.is_some());
        calibration_table(t, RESTORE_BB);
        for (saved, reg) in bb.into_iter().zip(BACKUP_BB) {
            t.write32(0x10000 + reg, saved);
        }
        let mut restored = true;
        for (saved, reg) in rf.into_iter().zip(BACKUP_RF) {
            restored &= write(t, path, reg, RF_MASK, saved).is_some();
        }
        direct_write(t, path, 5, direct_backup);
        if !restored {
            return None;
        }
        cleanup?;
        result?;
    }
    Some(())
}
