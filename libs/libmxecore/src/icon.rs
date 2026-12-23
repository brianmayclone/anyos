//! Icons: `.icns` in, one picture as Windows icon out.
use alloc::{vec, vec::Vec};

/// Side length and 0xAARRGGBB pixels or a PNG file.
enum Picture<'a> {
    Png(&'a [u8]),
    Pixels(u32, Vec<[u8; 4]>),
}

fn blocks(data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = if data.starts_with(b"icns") { data.get(8..).unwrap_or(&[]) } else { &[] };
    core::iter::from_fn(move || {
        let kind = rest.get(..4)?.try_into().ok()?;
        let len = u32::from_be_bytes(rest.get(4..8)?.try_into().ok()?) as usize;
        let body = rest.get(8..len)?;
        rest = &rest[len..];
        Some((kind, body))
    })
}

fn png_side(data: &[u8]) -> Option<u32> {
    let head = data.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    let (w, h) = (head.get(..4)?, head.get(4..8)?);
    (w == h).then(|| u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
}

/// Three runlength-coded colour planes, one after the other.
fn planes(data: &[u8], count: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(count * 3);
    let mut at = 0;
    while out.len() < count * 3 {
        let code = *data.get(at)? as usize;
        at += 1;
        if code < 128 {
            out.extend_from_slice(data.get(at..at + code + 1)?);
            at += code + 1;
        } else {
            out.resize(out.len() + code - 125, *data.get(at)?);
            at += 1;
        }
    }
    (out.len() == count * 3).then_some(out)
}

fn old(data: &[u8], colours: &[u8; 4], mask: &[u8; 4], side: u32) -> Option<Vec<[u8; 4]>> {
    let count = (side * side) as usize;
    let find = |kind: &[u8; 4]| blocks(data).find(|(k, _)| k == kind).map(|(_, b)| b);
    let body = find(colours)?;
    // The largest format starts with four zero bytes.
    let body = if colours == b"it32" { body.get(4..)? } else { body };
    let rgb = planes(body, count)?;
    let alpha = find(mask).filter(|m| m.len() == count)?;
    Some((0..count).map(|i| [rgb[2 * count + i], rgb[count + i], rgb[i], alpha[i]]).collect())
}

fn picture(data: &[u8]) -> Option<Picture<'_>> {
    // 128 pixels fit the Dock best. An icon file cannot name more than 256.
    let rank = |side: u32| [128, 256, 64, 48, 32, 16].iter().position(|&s| s == side);
    let png = blocks(data).filter_map(|(_, body)| Some((rank(png_side(body)?)?, body))).min_by_key(|(r, _)| *r);
    let sizes = [(b"it32", b"t8mk", 128), (b"ih32", b"h8mk", 48), (b"il32", b"l8mk", 32), (b"is32", b"s8mk", 16)];
    match png {
        Some((rank, body)) if rank < 3 => Some(Picture::Png(body)),
        _ => sizes.iter().find_map(|&(c, m, side)| Some(Picture::Pixels(side, old(data, c, m, side)?)))
            .or(png.map(|(_, body)| Picture::Png(body))),
    }
}

/// `None` if the file has no picture that anyOS can show.
pub fn from_icns(data: &[u8]) -> Option<Vec<u8>> {
    let (side, body) = match picture(data)? {
        Picture::Png(body) => (png_side(body)?, body.to_vec()),
        Picture::Pixels(side, pixels) => {
            let stride = side.div_ceil(32) as usize * 4;
            let mut body = Vec::new();
            let image = side * side * 4;
            for field in [40, side, side * 2, 1 | 32 << 16, 0, image, 0, 0, 0, 0] {
                body.extend(field.to_le_bytes());
            }
            // Rows from bottom to top, then a mask that the alpha makes unnecessary.
            for row in pixels.chunks_exact(side as usize).rev() {
                body.extend(row.iter().flatten());
            }
            body.resize(body.len() + stride * side as usize, 0);
            (side, body)
        }
    };
    let mut ico = vec![0, 0, 1, 0, 1, 0, side as u8, side as u8, 0, 0, 1, 0, 32, 0];
    ico.extend((body.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(body);
    Some(ico)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icns(parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let body: Vec<u8> = parts.iter().flat_map(|(k, b)| [&k[..], &(b.len() as u32 + 8).to_be_bytes(), b].concat()).collect();
        [b"icns", &(body.len() as u32 + 8).to_be_bytes()[..], &body].concat()
    }

    #[test]
    fn old_format() {
        // Red 1, green 2, blue 3 as runs of 130 and 126 pixels.
        let rgb: Vec<u8> = (1..=3).flat_map(|c| [255, c, 251, c]).collect();
        let data = icns(&[(b"is32", rgb), (b"s8mk", vec![9; 256])]);
        let ico = from_icns(&data).unwrap();
        assert_eq!((ico[6], ico.len()), (16, 22 + 40 + 1024 + 64));
        assert!(ico[62..62 + 1024].chunks(4).all(|p| p == [3, 2, 1, 9]));
        for end in 0..data.len() {
            assert!(from_icns(&data[..end]).is_none());
        }
    }

    #[test]
    fn png_is_preferred() {
        let png = |side: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &side.to_be_bytes()[..], &side.to_be_bytes(), b"rest"].concat();
        let ico = from_icns(&icns(&[(b"ic10", png(1024)), (b"ic08", png(256)), (b"ic07", png(128))])).unwrap();
        assert_eq!((ico[6], &ico[22..]), (128, &png(128)[..]));
        assert_eq!(from_icns(&icns(&[(b"ic08", png(256))])).unwrap()[6], 0);
        assert!(from_icns(&icns(&[(b"ic10", png(1024))])).is_none());
    }
}
