// SPDX-License-Identifier: MIT
//! Reaching the registers of an audio controller that the firmware left alone.
//!
//! Firmware needs no sound to start a computer. Many notebooks hand the
//! controller over asleep, with its memory window switched off or without any
//! address. Everything done here is undone unless the driver keeps it.

const COMMAND: u8 = 4;
const MEMORY: u32 = 2;
/// Registers of the standard, and those of the signal processor. The second
/// window must not stay at address zero while the function decodes memory.
const WINDOWS: [u8; 2] = [0x10, 0x20];
/// Distance of the places for both windows, and the largest size they take
pub(crate) const WINDOW: u64 = 1 << 20;

pub(crate) trait Config {
    fn read(&self, offset: u8, width: u8) -> u32;
    fn write(&self, offset: u8, width: u8, value: u32);
    fn wait(&self, microseconds: u64);
}

/// Full power. `power` is the position of the power management capability.
pub(crate) fn wake(cfg: &impl Config, power: Option<u8>) -> Result<(), &'static str> {
    let Some(at) = power.map(|at| at + 4) else { return Ok(()) };
    let state = cfg.read(at, 2);
    if state == 0xffff {
        return Err("does not answer");
    }
    if state & 3 == 0 {
        return Ok(());
    }
    let command = cfg.read(COMMAND, 2);
    let bars = [0x10, 0x14, 0x18, 0x1c, 0x20, 0x24].map(|at| (at, cfg.read(at, 4)));
    // Bit 15 would clear a wake-up that is still wanted.
    cfg.write(at, 2, state & !0x8003);
    cfg.wait(10_000);
    if cfg.read(at, 2) & 3 != 0 {
        return Err("does not wake up");
    }
    // Some functions forget their addresses on the way.
    if bars.iter().any(|&(at, value)| cfg.read(at, 4) != value) {
        cfg.write(COMMAND, 2, command & !7);
        for (at, value) in bars {
            cfg.write(at, 4, value);
        }
        cfg.write(COMMAND, 2, command);
    }
    Ok(())
}

/// Which of the two windows have no address yet
fn missing(cfg: &impl Config) -> [bool; 2] {
    WINDOWS.map(|at| cfg.read(at, 4) == 4 && cfg.read(at + 4, 4) == 0)
}

/// True if the registers cannot be reached before they get an address.
pub(crate) fn unassigned(cfg: &impl Config) -> bool {
    cfg.read(COMMAND, 2) & MEMORY == 0 && missing(cfg).contains(&true)
}

/// Where the registers are now
pub(crate) fn address(cfg: &impl Config) -> Option<u64> {
    let low = cfg.read(0x10, 4);
    let high = match low & 7 {
        0 => 0,
        4 => u64::from(cfg.read(0x14, 4)) << 32,
        _ => return None,
    };
    let base = high | u64::from(low & !15);
    (base >= 0x100000 && base & 0xfff == 0 && base < 1 << 52).then_some(base)
}

pub(crate) struct Access<C: Config> {
    cfg: C,
    command: u32,
    placed: [bool; 2],
    kept: bool,
}

/// Switch the memory window on. Windows without an address go to `place` and
/// the megabyte behind it, which the caller has checked to be free.
pub(crate) fn open<C: Config>(cfg: C, place: Option<u64>) -> Result<Access<C>, &'static str> {
    let command = cfg.read(COMMAND, 2);
    if command == 0xffff {
        return Err("does not answer");
    }
    let mut access = Access { cfg, command, placed: [false; 2], kept: false };
    if command & MEMORY != 0 {
        return Ok(access);
    }
    for (i, _) in missing(&access.cfg).into_iter().enumerate().filter(|(_, missing)| *missing) {
        let place = place.ok_or("has no address")? + WINDOW * i as u64;
        let at = WINDOWS[i];
        access.placed[i] = true;
        access.cfg.write(at, 4, u32::MAX);
        let size = !(access.cfg.read(at, 4) & !15);
        if place % WINDOW != 0 || u64::from(size) >= WINDOW {
            return Err("needs a larger window");
        }
        access.cfg.write(at + 4, 4, (place >> 32) as u32);
        access.cfg.write(at, 4, place as u32 | 4);
        if access.cfg.read(at, 4) != place as u32 | 4 || access.cfg.read(at + 4, 4) != (place >> 32) as u32 {
            return Err("refuses its address");
        }
    }
    access.cfg.write(COMMAND, 2, command | MEMORY);
    if access.cfg.read(COMMAND, 2) & MEMORY == 0 {
        return Err("does not open its memory window");
    }
    Ok(access)
}

impl<C: Config> Access<C> {
    /// The driver works, leave everything as it is.
    pub(crate) fn keep(mut self) {
        self.kept = true;
    }
}

impl<C: Config> Drop for Access<C> {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        // Decoding goes off before an address goes away.
        self.cfg.write(COMMAND, 2, self.command);
        for (i, _) in self.placed.into_iter().enumerate().filter(|(_, placed)| *placed) {
            self.cfg.write(WINDOWS[i], 4, 4);
            self.cfg.write(WINDOWS[i] + 4, 4, 0);
        }
    }
}
