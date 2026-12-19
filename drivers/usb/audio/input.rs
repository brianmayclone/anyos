// SPDX-License-Identifier: MIT
//! UAC1 synchronous microphone, fixed 48 kHz S16, mono or stereo.
//! Follow the streaming output terminal back to a real microphone. Do
//! not treat loopback, line inputs or a feedback pipe as a microphone.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mode {
    pub interface: u8,
    pub alternate: u8,
    pub endpoint: u8,
    pub channels: u8,
    pub packet: u16,
    pub set_rate: bool,
}

fn next<'a>(raw: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = *raw.first()? as usize;
    if len < 2 {
        return None;
    }
    let (b, tail) = raw.split_at_checked(len)?;
    *raw = tail;
    Some(b)
}

fn microphone(ac: &[u8], link: u8, channels: u8) -> bool {
    let mut want = link;
    // A bounded traversal rejects cyclic or unresolved feature chains.
    for depth in 0..8 {
        if want == 0 {
            return false;
        }
        let mut raw = ac;
        let mut entity = None;
        while !raw.is_empty() {
            let Some(d) = next(&mut raw) else {
                return false;
            };
            if d[1] == 4 {
                break;
            }
            if d[1] == 0x24 && d.len() >= 4 && d[2] != 1 && d[3] == want {
                if entity.is_some() {
                    return false;
                }
                entity = Some(d);
            }
        }
        let Some(d) = entity else { return false };
        match d[2] {
            3 if depth == 0 && d.len() >= 9 && d[4..6] == [1, 1] => want = d[7],
            6 if depth > 0 && d.len() >= 7 => want = d[4],
            2 if depth > 0 && d.len() >= 12 => {
                return d[5] == 2 && (1..=6).contains(&d[4]) && d[7] == channels
            }
            _ => return false,
        }
    }
    false
}

pub(crate) fn select(raw: &[u8], high: bool) -> Option<Mode> {
    let mut raw = raw.get(..u16::from_le_bytes([*raw.get(2)?, *raw.get(3)?]) as usize)?;
    let config = next(&mut raw)?;
    if config.len() < 9 || config[1] != 2 {
        return None;
    }
    let mut control = false;
    let mut collection = &[][..];
    let mut entities = &[][..];
    let mut idle = None;
    let mut active = None;
    let mut terminal = 0;
    let mut channels = 0;
    let mut candidate: Option<Mode> = None;
    while !raw.is_empty() {
        let d = next(&mut raw)?;
        match d[1] {
            4 => {
                if d.len() < 9 {
                    return None;
                }
                if candidate.is_some() {
                    break;
                }
                control = d[5..8] == [1, 1, 0] && d[3] == 0;
                active = None;
                terminal = 0;
                channels = 0;
                if control {
                    collection = &[];
                    entities = &[];
                }
                if d[5..8] != [1, 2, 0] || !collection.contains(&d[2]) {
                    idle = None;
                    continue;
                }
                if d[3] == 0 {
                    idle = (d[4] == 0).then_some(d[2]);
                } else if idle == Some(d[2]) && d[4] == 1 {
                    active = Some((d[2], d[3]));
                }
            }
            0x24 if control && d.len() >= 8 && d[2..5] == [1, 0, 1] => {
                collection = d.get(8..8 + d[7] as usize)?;
                let len = u16::from_le_bytes([d[5], d[6]]) as usize;
                entities = raw.get(..len.checked_sub(d.len())?)?;
            }
            0x24 if active.is_some() => match *d.get(2)? {
                1 => {
                    channels = 0;
                    terminal = if d.len() >= 7 && d[5..7] == [1, 0] {
                        d[3]
                    } else {
                        0
                    };
                }
                2 => {
                    channels = if d.len() >= 11
                        && d[3] == 1
                        && matches!(d[4], 1 | 2)
                        && d[5..11] == [2, 16, 1, 0x80, 0xbb, 0]
                    {
                        d[4]
                    } else {
                        0
                    };
                }
                _ => {}
            },
            5 if candidate.is_some() => return None,
            5 if active.is_some() => {
                let (interface, alternate) = active.take()?;
                if channels == 0
                    || d.len() < 9
                    || !(0x81..=0x8f).contains(&d[2])
                    || d[3] != 13
                    || d[6] != if high { 4 } else { 1 }
                    || d[8] != 0
                {
                    continue;
                }
                let packet = u16::from_le_bytes([d[4], d[5]]);
                if packet != 96 * channels as u16 || !microphone(entities, terminal, channels) {
                    continue;
                }
                candidate = Some(Mode {
                    interface,
                    alternate,
                    endpoint: d[2],
                    channels,
                    packet,
                    set_rate: false,
                });
            }
            0x25 if d.len() >= 7 && d[2] == 1 => {
                if let Some(mode) = candidate.as_mut() {
                    mode.set_rate = d[3] & 1 != 0;
                }
            }
            _ => {}
        }
    }
    candidate
}

/// Report frames through the common 48 kHz stereo ABI, including mono mics.
pub(crate) fn convert(raw: &[u8], out: &mut [u8], channels: u8, gain: u8) -> usize {
    if !matches!(channels, 1 | 2) {
        return 0;
    }
    let mut written = 0;
    for (sample, frame) in raw
        .chunks_exact(2 * channels as usize)
        .zip(out.chunks_exact_mut(4))
    {
        for (i, pair) in frame.chunks_exact_mut(2).enumerate() {
            let offset = if channels == 1 { 0 } else { i * 2 };
            let v = i16::from_le_bytes([sample[offset], sample[offset + 1]]);
            pair.copy_from_slice(&((v as i32 * gain.min(100) as i32 / 100) as i16).to_le_bytes());
        }
        written += 4;
    }
    written
}
