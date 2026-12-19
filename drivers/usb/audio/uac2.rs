// SPDX-License-Identifier: MIT
//! UAC2 Type I PCM, direct terminal-to-clock routes only.
//! Entity IDs are local to the function named by the association descriptor.
use super::{next, PcmMode};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Clock {
    pub index: u16,
    pub writable: bool,
    pub validity: bool,
}

fn subranges(data: &[u8]) -> Option<bool> {
    let n = u16::from_le_bytes(data.get(..2)?.try_into().ok()?) as usize;
    if !(1..=32).contains(&n) || data.len() != 2 + n * 12 {
        return None;
    }
    let mut supported = false;
    for d in data[2..].chunks_exact(12) {
        let min = u32::from_le_bytes(d[0..4].try_into().ok()?);
        let max = u32::from_le_bytes(d[4..8].try_into().ok()?);
        let step = u32::from_le_bytes(d[8..12].try_into().ok()?);
        if min == 0 || max < min {
            return None;
        }
        if (min..=max).contains(&48000) && (step == 0 || (48000 - min) % step == 0) {
            supported = true;
        }
    }
    Some(supported)
}

impl Clock {
    /// All clock controls are addressed to the AC interface, never the
    /// endpoint. Never change a clock without confirming its advertised range.
    pub(crate) fn prepare(
        self,
        mut request: impl FnMut(u8, u8, bool, &mut [u8]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let mut current = [0; 4];
        request(1, 1, false, &mut current)?;
        if u32::from_le_bytes(current) != 48000 {
            if !self.writable {
                return Err("UAC2: fixed clock rate");
            }
            let mut range = [0u8; 2 + 32 * 12];
            request(2, 1, false, &mut range[..2])?;
            let n = u16::from_le_bytes([range[0], range[1]]) as usize;
            if !(1..=32).contains(&n) {
                return Err("UAC2: invalid frequency count");
            }
            let range = &mut range[..2 + n * 12];
            request(2, 1, false, range)?;
            if subranges(range) != Some(true) {
                return Err("UAC2: 48 kHz not advertised");
            }
            request(1, 1, true, &mut 48000u32.to_le_bytes())?;
            request(1, 1, false, &mut current)?;
            if u32::from_le_bytes(current) != 48000 {
                return Err("UAC2: clock did not switch");
            }
        }
        if self.validity {
            let mut valid = [0];
            request(1, 2, false, &mut valid)?;
            if valid[0] != 1 {
                return Err("UAC2: invalid clock");
            }
        }
        Ok(())
    }
}

pub(super) fn select(raw: &[u8], high: bool) -> Option<PcmMode> {
    let mut raw = raw.get(..u16::from_le_bytes([*raw.get(2)?, *raw.get(3)?]) as usize)?;
    let config = next(&mut raw)?;
    if config.len() < 9 || config[1] != 2 {
        return None;
    }
    let mut ac = 0;
    let mut limit = 0;
    let mut control = false;
    let mut header = false;
    let mut idle = None;
    let mut stream = None;
    let mut terminals = [0u8; 256];
    let mut clocks = [0u8; 256];
    let mut seen = [false; 256];
    let mut link = None;
    let mut pcm = false;
    while !raw.is_empty() {
        let d = next(&mut raw)?;
        match d[1] {
            11 => {
                limit = 0;
                control = false;
                header = false;
                idle = None;
                stream = None;
                if d.len() == 8 && d[4..7] == [1, 0, 0x20] && d[3] >= 2 {
                    ac = d[2];
                    limit = ac.checked_add(d[3])?;
                    terminals.fill(0);
                    clocks.fill(0);
                    seen.fill(false);
                }
            }
            4 => {
                if d.len() < 9 {
                    return None;
                }
                control = false;
                stream = None;
                link = None;
                pcm = false;
                if !(ac..limit).contains(&d[2]) {
                    idle = None;
                    continue;
                }
                if d[2] == ac && d[3] == 0 && d[5..8] == [1, 1, 0x20] {
                    control = true;
                } else if d[2] > ac && d[5..8] == [1, 2, 0x20] && header {
                    if d[3] == 0 {
                        idle = (d[4] == 0).then_some(d[2]);
                    } else if idle == Some(d[2]) && d[4] == 1 {
                        stream = Some((d[2], d[3]));
                    }
                }
            }
            0x24 if control => {
                if *d.get(2)? == 1 {
                    header = d.len() >= 9 && d[3..5] == [0, 2];
                    continue;
                }
                let id = *d.get(3)? as usize;
                if id == 0 || seen[id] {
                    return None;
                }
                seen[id] = true;
                match d[2] {
                    2 if d.len() >= 17 && d[4..6] == [1, 1] && d[8] == 2 => terminals[id] = d[7],
                    10 if d.len() >= 8 => clocks[id] = d[5],
                    _ => {}
                }
            }
            0x24 if stream.is_some() => match *d.get(2)? {
                1 => {
                    link = None;
                    pcm = false;
                    if d.len() >= 16 && d[5] == 1 && d[6..10] == [1, 0, 0, 0] && d[10] == 2 {
                        link = Some(d[3]);
                    }
                }
                2 => pcm = d.len() == 6 && d[3..6] == [1, 2, 16],
                _ => {}
            },
            5 if stream.is_some() => {
                let (interface, alternate) = stream.take()?;
                let Some(terminal) = link.filter(|_| pcm) else {
                    continue;
                };
                let id = terminals[terminal as usize];
                let caps = clocks[id as usize];
                if caps & 1 == 0
                    || caps & 12 == 8
                    || d.len() != 7
                    || !(1..=15).contains(&d[2])
                    || !matches!(d[3], 9 | 13)
                    || d[6] != if high { 4 } else { 1 }
                {
                    continue;
                }
                let max_packet = u16::from_le_bytes([d[4], d[5]]);
                if !(192..=if high { 1024 } else { 1023 }).contains(&max_packet) {
                    continue;
                }
                let clock = Clock {
                    index: ((id as u16) << 8) | ac as u16,
                    writable: caps & 3 == 3,
                    validity: caps & 4 != 0,
                };
                return Some(PcmMode {
                    interface,
                    alternate,
                    endpoint: d[2],
                    max_packet,
                    set_rate: false,
                    clock: Some(clock),
                });
            }
            _ => {}
        }
    }
    None
}
