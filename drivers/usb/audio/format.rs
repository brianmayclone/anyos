// SPDX-License-Identifier: MIT
//! UAC1/UAC2 Type I stereo PCM with a one millisecond service interval.
//! Adaptive and synchronous sinks only. Asynchronous clocks need feedback.
#[path = "uac2.rs"]
pub(crate) mod uac2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct PcmMode {
    pub interface: u8,
    pub alternate: u8,
    pub endpoint: u8,
    pub max_packet: u16,
    pub set_rate: bool,
    pub clock: Option<uac2::Clock>,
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

pub(crate) fn select(raw: &[u8], high: bool) -> Option<PcmMode> {
    select_v1(raw, high).or_else(|| uac2::select(raw, high))
}

fn select_v1(raw: &[u8], high: bool) -> Option<PcmMode> {
    let mut raw = raw.get(..u16::from_le_bytes([*raw.get(2)?, *raw.get(3)?]) as usize)?;
    let config = next(&mut raw)?;
    if config.len() < 9 || config[1] != 2 {
        return None;
    }
    let mut idle = None;
    let mut stream = None;
    let mut pcm = false;
    let mut stereo = false;
    let mut candidate = None;
    let mut clock = false;
    let mut multiple = false;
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
                stream = None;
                pcm = false;
                stereo = false;
                if d[5..8] != [1, 2, 0] {
                    idle = None;
                    continue;
                }
                if d[3] == 0 {
                    idle = (d[4] == 0).then_some(d[2]);
                } else if idle == Some(d[2]) && d[4] == 1 {
                    stream = Some((d[2], d[3]));
                }
            }
            0x24 if stream.is_some() => {
                match *d.get(2)? {
                    1 => {
                        pcm = d.len() >= 7 && d[5..7] == [1, 0];
                        stereo = false;
                    }
                    2 if pcm => {
                        stereo = false;
                        if d.len() < 8 || d[3..7] != [1, 2, 2, 16] {
                            continue;
                        }
                        let n = d[7] as usize;
                        // Require a discrete rate. Multi-rate endpoints must
                        // support SET_CUR before publishing a sink.
                        multiple = n != 1;
                        stereo = d
                            .get(8..8 + 3 * n)?
                            .chunks_exact(3)
                            .any(|r| r == [0x80, 0xbb, 0]);
                    }
                    _ => {}
                }
            }
            5 if stream.is_some() => {
                if candidate.is_some() {
                    return None;
                }
                let (interface, alternate) = stream.take()?;
                if !stereo
                    || d.len() < 9
                    || !(1..=15).contains(&d[2])
                    || !matches!(d[3], 9 | 13)
                    || d[6] != if high { 4 } else { 1 }
                    || d[8] != 0
                {
                    continue;
                }
                let max_packet = u16::from_le_bytes([d[4], d[5]]);
                if !(192..=if high { 1024 } else { 1023 }).contains(&max_packet) {
                    continue;
                }
                candidate = Some((interface, alternate, d[2], max_packet));
            }
            5 if candidate.is_some() => return None,
            0x25 if candidate.is_some() && d.len() >= 7 && d[2] == 1 => {
                clock = d[3] & 1 != 0;
            }
            _ => {}
        }
    }
    let (interface, alternate, endpoint, max_packet) = candidate?;
    if multiple && !clock {
        return None;
    }
    Some(PcmMode {
        interface,
        alternate,
        endpoint,
        max_packet,
        set_rate: clock,
        clock: None,
    })
}

/// Only call after successful clock negotiation. UAC2 omits rates in the
/// streaming descriptors, so a descriptor alone is not proof of 48 kHz.
pub(crate) fn active_uac2(raw: &[u8], high: bool, out: &mut [u8]) -> usize {
    let Some(row) = out.get_mut(..24) else {
        return 0;
    };
    let Some(mode) = select(raw, high).filter(|m| m.clock.is_some()) else {
        return 0;
    };
    row.fill(0);
    row[..6].copy_from_slice(&[3, mode.interface, mode.alternate, mode.endpoint, 1, 3]);
    row[8..10].copy_from_slice(&2u16.to_le_bytes());
    row[10..12].copy_from_slice(&16u16.to_le_bytes());
    row[12..16].copy_from_slice(&48000u32.to_le_bytes());
    row[22..24].copy_from_slice(&mode.max_packet.to_le_bytes());
    row.len()
}
