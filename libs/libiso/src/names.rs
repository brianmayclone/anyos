//! Names, dates and the additional entries of Rock Ridge (IEEE P1282).
use alloc::{string::String, vec::Vec};

const MOST_NAME: usize = 255;
const MOST_LINK: usize = 1024;

/// A name that can be a file name here.
pub(super) fn clean(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if c == '/' || c.is_control() { '_' } else { c };
        if out.len() + c.len_utf8() > MOST_NAME {
            break;
        }
        out.push(c);
    }
    if matches!(out.as_str(), "." | "..") {
        out.clear();
    }
    out
}

/// Without the version number, as in "README.TXT;1".
fn without_version(name: &str) -> &str {
    let name = match name.rsplit_once(';') {
        Some((name, version)) if version.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => name,
    };
    name.strip_suffix('.').unwrap_or(name)
}

pub(super) fn plain(raw: &[u8]) -> String {
    clean(without_version(&String::from_utf8_lossy(raw)).to_ascii_lowercase().as_str())
}

pub(super) fn wide(raw: &[u8]) -> String {
    let units = raw.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

pub(super) fn joliet(raw: &[u8]) -> String {
    clean(without_version(&wide(raw)))
}

/// Seconds since 1970 from the date of a record, 0 if it is not a date.
pub(super) fn seconds(date: &[u8]) -> u32 {
    let &[year, month, day, hour, minute, second, zone] = date else { return 0 };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return 0;
    }
    // Years begin in March here, so that a leap day is their last day.
    let year = 1900 + year as i64 - (month < 3) as i64;
    let month = (month as i64 + 9) % 12;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day as i64 - 1 - 719_468;
    let time = days * 86_400 + hour as i64 * 3600 + minute as i64 * 60 + second as i64;
    u32::try_from(time - zone as i8 as i64 * 900).unwrap_or(0)
}

#[derive(Default)]
pub(super) struct Extras {
    pub name: Vec<u8>,
    pub link: Vec<u8>,
    /// Block of a folder that was moved because it was too deep.
    pub child: Option<u64>,
    /// This is the place where such a folder was moved to.
    pub moved: bool,
    /// The last piece of the link continues in the next entry.
    unfinished: bool,
}

impl Extras {
    /// Take the entries of one area. Returns the next area: block, offset, size.
    pub fn add(&mut self, mut area: &[u8]) -> Option<(u64, u64, u64)> {
        let mut next = None;
        while let [a, b, len, _, ..] = *area {
            let Some((entry, rest)) = area.split_at_checked(len as usize).filter(|_| len >= 4) else { break };
            area = rest;
            let data = &entry[4..];
            match &[a, b] {
                b"CE" if data.len() >= 24 => {
                    next = Some((super::word(data, 0), super::word(data, 8), super::word(data, 16)));
                }
                b"ST" => break,
                b"NM" => if let [flags, text @ ..] = data {
                    if flags & 6 == 0 && self.name.len() + text.len() <= MOST_NAME {
                        self.name.extend_from_slice(text);
                    }
                },
                b"SL" => if let [_, pieces @ ..] = data {
                    self.link(pieces);
                },
                b"CL" if data.len() >= 4 => self.child = Some(super::word(data, 0)),
                b"RE" => self.moved = true,
                _ => {}
            }
        }
        next
    }

    fn link(&mut self, mut pieces: &[u8]) {
        while let [flags, len, rest @ ..] = pieces {
            let Some((text, rest)) = rest.split_at_checked(*len as usize) else { break };
            pieces = rest;
            let text: &[u8] = match flags & 14 {
                2 => b".",
                4 => b"..",
                8 => b"/",
                _ => text,
            };
            let slash = !self.unfinished && !self.link.is_empty() && !self.link.ends_with(b"/");
            if self.link.len() + slash as usize + text.len() > MOST_LINK {
                break;
            }
            if slash {
                self.link.push(b'/');
            }
            self.link.extend_from_slice(text);
            self.unfinished = flags & 1 != 0;
        }
    }
}
