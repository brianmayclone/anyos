// SPDX-License-Identifier: MIT
//! Passive UVC and USB Audio 1.0 mode discovery. Does not select alternate
//! settings, open endpoints, activate capture or replace the audio output.
//! Return one representative mode per streaming interface and direction.

#[path = "media/uvc.rs"]
pub mod uvc;

pub const RECORD: usize = 24;
const CAMERA: u8 = 1;
const INPUT: u8 = 2;
const OUTPUT: u8 = 3;

#[derive(Clone, Copy, Default)]
struct Mode {
    kind: u8,
    format: u8,
    index: u8,
    frame: u8,
    a: u16,
    b: u16,
    rate: u32,
}

fn word(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn rate(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], 0])
}

// USB Audio 1.0 Type I PCM, discrete rates or a continuous range.
// A feedback endpoint is never a separate microphone.
fn pcm(b: &[u8]) -> Option<Mode> {
    if b.len() < 8
        || b[3] != 1
        || !(1..=16).contains(&b[4])
        || !(1..=4).contains(&b[5])
        || b[6] == 0
        || b[6] > 8 * b[5]
    {
        return None;
    }
    let n = b[7] as usize;
    let hz = if n == 0 {
        if b.len() < 14 {
            return None;
        }
        let (low, high) = (rate(&b[8..]), rate(&b[11..]));
        if low > high {
            return None;
        }
        48000u32.clamp(low, high)
    } else {
        let rates = b.get(8..8 + 3 * n)?;
        rates
            .chunks_exact(3)
            .map(rate)
            .min_by_key(|r| r.abs_diff(48000))?
    };
    if !(1000..=768000).contains(&hz) {
        return None;
    }
    Some(Mode {
        format: 3,
        a: b[4] as u16,
        b: b[6] as u16,
        rate: hz,
        ..Mode::default()
    })
}

// UVC frame intervals are in 100 ns units. Avoid inferring a mode from
// non-streaming interfaces or combining formats from unrelated alternates.
fn video(b: &[u8], format: u8, index: u8) -> Option<Mode> {
    if b.len() < 26 || b[3] == 0 || index == 0 {
        return None;
    }
    let count = b[25] as usize;
    let cycles = u32::from_le_bytes(b[21..25].try_into().ok()?);
    let (a, c) = (word(b, 5), word(b, 7));
    if a == 0 || c == 0 || a > 8192 || c > 8192 || cycles == 0 {
        return None;
    }
    if b.len() < 26 + if count == 0 { 12 } else { 4 * count } {
        return None;
    }
    if format == 2 && a % 2 != 0 {
        return None;
    }
    let mut intervals = b[26..]
        .chunks_exact(4)
        .map(|v| u32::from_le_bytes(v.try_into().unwrap()));
    if count == 0 {
        let low = intervals.next()?;
        let high = intervals.next()?;
        let step = intervals.next()?;
        if low == 0
            || !(low..=high).contains(&cycles)
            || (low != high && (step == 0 || (cycles - low) % step != 0))
        {
            return None;
        }
    } else if !intervals.take(count).any(|v| v == cycles) {
        return None;
    }
    Some(Mode {
        kind: CAMERA,
        format,
        index,
        frame: b[3],
        a,
        b: c,
        rate: cycles,
    })
}

/// Setting of a streaming interface that reserves bandwidth on the bus
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alternate {
    pub number: u8,
    pub packet: u16,
    /// Packets in one service interval, one to three
    pub packets: u8,
    pub interval: u8,
}

impl Alternate {
    /// Bytes in one service interval
    pub fn bytes(&self) -> usize {
        self.packet as usize * self.packets as usize
    }
}

/// The smallest setting of a high-speed isochronous camera that carries
/// `payload` bytes per interval.
pub fn alternate(raw: &[u8], interface: u8, endpoint: u8, payload: usize) -> Option<Alternate> {
    let mut raw = raw.get(..word(raw.get(..4)?, 2) as usize)?;
    let mut setting = 0;
    let mut best: Option<Alternate> = None;
    while raw.len() >= 2 {
        let n = raw[0] as usize;
        if n < 2 || n > raw.len() {
            return None;
        }
        let (b, tail) = raw.split_at(n);
        raw = tail;
        if b[1] == 4 && n >= 9 {
            let video = b[2] == interface && b[5] == 14 && b[6] == 2;
            setting = if video { b[3] } else { 0 };
        } else if b[1] == 5 && n >= 7 && setting != 0 && b[2] == endpoint && b[3] & 3 == 1 {
            let size = word(b, 4);
            let found = Alternate {
                number: setting,
                packet: size & 0x7ff,
                packets: (size >> 11 & 3) as u8 + 1,
                interval: b[6],
            };
            if size & 0xe000 == 0
                && (1..=1024).contains(&found.packet)
                && found.packets <= 3
                && (1..=16).contains(&found.interval)
                && found.bytes() >= payload
                && best.map_or(true, |b| {
                    (found.bytes(), found.interval) < (b.bytes(), b.interval)
                })
            {
                best = Some(found);
            }
        }
    }
    best
}

/// 24 byte ABI: kind, interface, alternate, endpoint, transfer type, format,
/// format index, frame index, width/channels and height/bits (u16), interval
/// or Hz (u32), then vendor, product (u16), bus address, port and max packet.
pub fn discover(raw: &[u8], out: &mut [u8]) -> usize {
    if raw.len() < 9 || raw[0] < 9 || raw[1] != 2 {
        return 0;
    }
    let total = word(raw, 2) as usize;
    if total > raw.len() || total < raw[0] as usize {
        return 0;
    }
    let mut raw = &raw[raw[0] as usize..total];
    let mut number = 0;
    let mut alternate = 0;
    let mut video_stream = false;
    let mut audio_stream = false;
    let mut expected_ep = 0;
    let mut format = 0;
    let mut index = 0;
    let mut is_pcm = false;
    let mut mode = None;
    let mut count = 0;
    while !raw.is_empty() {
        let n = raw[0] as usize;
        if n < 2 || n > raw.len() {
            return 0;
        }
        let (b, tail) = raw.split_at(n);
        raw = tail;
        match b[1] {
            4 => {
                if n < 9 {
                    return 0;
                }
                let vs = b[5] == 14 && b[6] == 2;
                if !vs || !video_stream || number != b[2] || b[3] == 0 {
                    mode = None;
                    expected_ep = 0;
                    format = 0;
                    index = 0;
                }
                number = b[2];
                alternate = b[3];
                video_stream = vs;
                audio_stream = b[5] == 1 && b[6] == 2 && b[7] == 0;
                is_pcm = false;
            }
            0x24 if video_stream && n >= 3 => match b[2] {
                1 => {
                    expected_ep = if n >= 13 { b[6] } else { 0 };
                    format = 0;
                    mode = None;
                }
                4 | 6 if n >= 5 && b[4] != 0 => {
                    index = b[3];
                    format = if b[2] == 6 && n >= 11 {
                        1
                    } else if b[2] == 4
                        && n >= 27
                        && b[21] == 16
                        && &b[5..21] == b"YUY2\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71"
                    {
                        2
                    } else {
                        0
                    };
                }
                4 | 6 => format = 0,
                5 | 7 if mode.is_none() && matches!((format, b[2]), (1, 7) | (2, 5)) => {
                    mode = video(b, format, index);
                }
                _ => {}
            },
            0x24 if audio_stream && n >= 3 => {
                if b[2] == 1 {
                    mode = None;
                    is_pcm = n >= 7 && word(b, 5) == 1;
                }
                if b[2] == 2 && is_pcm {
                    mode = pcm(b);
                }
            }
            5 if n >= 7 => {
                let Some(mut m) = mode else { continue };
                let ep = b[2];
                let kind = b[3] & 3;
                let encoded = word(b, 4);
                // Bits 11..12 encode extra high-speed isochronous
                // transactions. Bulk endpoints may not set these bits.
                if encoded & 0xe000 != 0
                    || encoded & 0x1800 == 0x1800
                    || (kind == 2 && encoded & 0x1800 != 0)
                    || (kind == 1 && !(1..=16).contains(&b[6]))
                {
                    continue;
                }
                let packet = encoded & 0x7ff;
                if packet == 0 || packet > 1024 || ep & 15 == 0 || ep & 0x70 != 0 {
                    continue;
                }
                if video_stream {
                    if expected_ep != ep || ep & 0x80 == 0 || !matches!(kind, 1 | 2) {
                        continue;
                    }
                } else if audio_stream && kind == 1 && b[3] & 0x30 == 0 {
                    m.kind = if ep & 0x80 != 0 { INPUT } else { OUTPUT };
                } else {
                    continue;
                }
                if out[..count * RECORD]
                    .chunks_exact(RECORD)
                    .any(|s| s[0] == m.kind && s[1] == number)
                {
                    continue;
                }
                let Some(dst) = out.get_mut(count * RECORD..(count + 1) * RECORD) else {
                    break;
                };
                dst.fill(0);
                dst[..8].copy_from_slice(&[
                    m.kind, number, alternate, ep, kind, m.format, m.index, m.frame,
                ]);
                dst[8..10].copy_from_slice(&m.a.to_le_bytes());
                dst[10..12].copy_from_slice(&m.b.to_le_bytes());
                dst[12..16].copy_from_slice(&m.rate.to_le_bytes());
                dst[22..24].copy_from_slice(&packet.to_le_bytes());
                count += 1;
            }
            _ => {}
        }
    }
    count
}
