// SPDX-License-Identifier: MIT
//! X11 core fonts. The fixed face uses the same metrics and glyphs as the
//! native 8x16 terminal. The toolkit supplies non-ASCII glyphs in that cell.
use super::{error, put16, put32, reply, word};
use alloc::vec::Vec;

pub const WIDTH: i32 = 8;
pub const ASCENT: i32 = 13;
pub const DESCENT: i32 = 3;
pub const HEIGHT: i32 = ASCENT + DESCENT;
pub const ASCII: &[u8] = include_bytes!("../../../../libs/stdlib/src/ui/font_8x16.bin");

pub const XLFD: &[u8] = b"-misc-fixed-medium-r-normal--16-160-75-75-c-80-iso10646-1";

// At 96 dpi the same 16-pixel cell is 12 points, the default size
// requested by Xt. Both Latin-1 names describe the same glyph range.
const LATIN1: &[u8] = b"-misc-fixed-medium-r-normal--16-120-96-96-c-80-iso8859-1";

const NAMES: &[&[u8]] = &[
    b"fixed",
    b"8x16",
    // Resolve the traditional 6x13 UXTerm alias to our fixed fallback.
    // QueryFont reports its actual 8x16 cell for consistent text layout.
    b"-misc-fixed-medium-r-semicondensed--13-120-75-75-c-60-iso10646-1",
    XLFD,
    LATIN1,
    b"-misc-fixed-medium-r-normal--16-160-75-75-c-80-iso8859-1",
];

// '*' spans arbitrary bytes, '?' spans one. Never recurse on a client pattern.
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star = None;
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                p += 1;
                star = Some((p, n));
            }
            Some(c) if *c == b'?' || c.eq_ignore_ascii_case(&name[n]) => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((resume, previous)) => {
                    p = resume;
                    n = previous + 1;
                    star = Some((p, n));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

fn face(name: &'static [u8]) -> &'static [u8] {
    if name.ends_with(b"-iso8859-1") { name } else { XLFD }
}

pub fn resolve(pattern: &[u8]) -> Option<&'static [u8]> {
    NAMES.iter().copied().find(|name| matches(pattern, name)).map(face)
}

pub fn list(state: &mut super::State, seq: u16, b: &[u8]) -> Vec<u8> {
    if b.len() < 8 || b.len() != 8 + (word(b, 6) as usize).next_multiple_of(4) {
        return error(seq, 16, b[0], 0).to_vec();
    }
    let pattern = &b[8..8 + word(b, 6) as usize];
    let names = NAMES.iter().copied().filter(|name| matches(pattern, name))
        .take(word(b, 4) as usize);
    if b[0] == 50 {
        // ListFontsWithInfo sends a reply per match followed by an empty
        // 60-byte header. All parts belong to the same request sequence.
        let names: Vec<_> = names.collect();
        let mut replies = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let mut item = info(state, seq, face(name), name.len());
            item[1] = name.len() as u8;
            put32(&mut item, 56, (names.len() - i - 1) as u32);
            item[68..68 + name.len()].copy_from_slice(name);
            replies.extend_from_slice(&item);
        }
        replies.extend_from_slice(&reply(seq, 28));
        return replies;
    }
    let mut packed = Vec::new();
    let mut count = 0;
    for name in names {
        packed.push(name.len() as u8);
        packed.extend_from_slice(name);
        count += 1;
    }
    let mut out = reply(seq, packed.len());
    put16(&mut out, 8, count);
    out[32..32 + packed.len()].copy_from_slice(&packed);
    out
}

fn info(state: &mut super::State, seq: u16, face: &[u8], name_len: usize) -> Vec<u8> {
    // Equal minimum/maximum bounds and no per-character table describe
    // a fixed-advance font. Xlib derives XTextWidth directly from these.
    let mut out = reply(seq, 36 + name_len);
    // Clients opening an alias such as "fixed" discover its encoding
    // through the atom-valued FONT property in QueryFont.
    put16(&mut out, 46, 1);
    put32(&mut out, 60, 18); // XA_FONT
    put32(&mut out, 64, state.intern(face));
    for at in [8, 24] {
        put16(&mut out, at + 2, WIDTH as u16);
        put16(&mut out, at + 4, WIDTH as u16);
        put16(&mut out, at + 6, ASCENT as u16);
        put16(&mut out, at + 8, DESCENT as u16);
    }
    put16(&mut out, 42, 255);
    put16(&mut out, 44, b'?' as u16);
    out[50] = if face == XLFD { 255 } else { 0 };
    out[51] = 1;
    put16(&mut out, 52, ASCENT as u16);
    put16(&mut out, 54, DESCENT as u16);
    out
}

pub fn query(state: &mut super::State, seq: u16, b: &[u8]) -> Vec<u8> {
    if b[0] == 47 && b.len() == 8 {
        let face = state.text_fonts.get(&super::id(b, 4)).copied().unwrap_or(XLFD);
        info(state, seq, face, 0)
    } else if b[0] == 48 && b[1] <= 1 && b.len() >= 8 + b[1] as usize * 2 {
        let n = (b.len() - 8) / 2 - b[1] as usize;
        let mut out = reply(seq, 0);
        for at in [8, 12] {
            put16(&mut out, at, ASCENT as u16);
            put16(&mut out, at + 2, DESCENT as u16);
        }
        put32(&mut out, 16, n as u32 * WIDTH as u32);
        put32(&mut out, 24, n as u32 * WIDTH as u32);
        out
    } else {
        error(seq, 16, b[0], 0).to_vec()
    }
}

/// Decode ImageText or a sequence of PolyText items. CHAR2B and the
/// embedded font IDs are big-endian even on a little-endian connection.
pub fn text(
    b: &[u8],
    valid_font: impl Fn(u32) -> bool,
    mut glyph: impl FnMut(i32, char),
) -> Result<(), (u8, u32)> {
    let bad_length = (16, 0);
    let mut data = b.get(16..).ok_or(bad_length)?;
    let stride = if b[0] & 1 == 0 { 1 } else { 2 };
    let image = b[0] >= 76;
    if image && data.len() != (b[1] as usize * stride).next_multiple_of(4) {
        return Err(bad_length);
    }
    let mut x = super::coord(b, 12);
    // A final pad of up to three bytes cannot contain a CHAR2B item.
    while image || data.len() > stride + 1 {
        let count = if image {
            b[1] as usize
        } else if data[0] == 255 {
            let bytes = data.get(1..5).ok_or(bad_length)?;
            let id = u32::from_be_bytes(bytes.try_into().unwrap());
            if !valid_font(id) {
                return Err((7, id)); // BadFont
            }
            data = &data[5..];
            continue;
        } else {
            let count = data[0] as usize;
            x += data[1] as i8 as i32;
            data = &data[2..];
            count
        };
        let bytes = data.get(..count * stride).ok_or(bad_length)?;
        for unit in bytes.chunks_exact(stride) {
            let code = if stride == 1 {
                unit[0] as u16
            } else {
                u16::from_be_bytes([unit[0], unit[1]])
            };
            glyph(
                x,
                char::from_u32(code as u32).unwrap_or(char::REPLACEMENT_CHARACTER),
            );
            x += WIDTH;
        }
        data = &data[bytes.len()..];
        if image {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{id, State};

    #[test]
    fn xt_default_font_has_consistent_latin1_metrics() {
        let pattern = b"-*-*-*-R-*-*-*-120-*-*-*-*-ISO8859-*";
        let mut state = State::default();
        let mut open = alloc::vec![0; 12 + pattern.len().next_multiple_of(4)];
        open[0] = 45;
        put32(&mut open, 4, 17);
        put16(&mut open, 8, pattern.len() as u16);
        open[12..12 + pattern.len()].copy_from_slice(pattern);
        assert!(state.handle(1, &open).unwrap().is_none());
        let reply = query(&mut state, 2, &[47, 0, 2, 0, 17, 0, 0, 0]);
        assert_eq!(id(&reply, 64), state.intern(LATIN1));
        assert_eq!((reply[49], reply[50], word(&reply, 42)), (0, 0, 255));
        assert_eq!(word(&reply, 52) + word(&reply, 54), 16);
    }

    #[test]
    fn font_info_precedes_the_next_reply_and_ends_even_without_matches() {
        let mut state = State::default();
        let mut request = [50, 0, 3, 0, 2, 0, 1, 0, b'*', 0, 0, 0];
        let query = query(&mut state, 9, &[47, 0, 2, 0, 0, 0, 0, 0]);
        let replies = state.handle(9, &request).unwrap().unwrap();
        let mut rest = replies.as_slice();
        for (i, name) in NAMES[..2].iter().enumerate() {
            assert_eq!(rest[0], 1);
            assert_eq!(rest[1] as usize, name.len());
            assert_eq!(word(rest, 2), 9);
            assert_eq!(&rest[8..56], &query[8..56]);
            assert_eq!(id(rest, 56), 1 - i as u32);
            assert_eq!(&rest[60..68], &query[60..68]);
            assert_eq!(&rest[68..68 + name.len()], *name);
            rest = &rest[32 + 4 * id(rest, 4) as usize..];
        }
        let end = reply(9, 28);
        assert_eq!(rest, end);
        request[4] = 0;
        assert_eq!(state.handle(9, &request).unwrap().unwrap(), end);
        request[4] = 2;
        request[8] = b'!';
        assert_eq!(state.handle(9, &request).unwrap().unwrap(), end);
        request[6] = 5;
        assert_eq!(state.handle(9, &request).unwrap().unwrap(), error(9, 16, 50, 0));
    }
}
