//! Slow-path bitmap updates (MS-RDPBCGR 2.2.9.1.1.3.1.2).
use super::*;
#[path = "scan.rs"]
mod scan;

const UPDATE: usize = OUT_HEADER + 18;
const RECT_HEADER: usize = 18;
const PAYLOAD: usize = MAX_PACKET - UPDATE - 4 - RECT_HEADER;
const MAX_WIDTH: usize = 256;
const COMPRESSED: u16 = 0x0401; // BITMAP_COMPRESSION | NO_BITMAP_COMPRESSION_HDR

/// MS-RDPEGDI 2.2.2.5.1.2. Encode a planar run as one or more run-only
/// segments. Counts one and two are escape values for long runs.
fn run(out: &mut Vec<u8>, mut n: usize) {
    while n > 0 {
        let take = match n {
            48 | 49 => 44,
            _ => n.min(47),
        };
        let code = match take {
            3..=15 => take,
            16..=31 => ((take - 16) << 4) | 1,
            _ => ((take - 32) << 4) | 2,
        };
        out.push(code as u8);
        n -= take;
    }
}

/// Emit groups of at most 15 literals followed by their optional run.
fn segment(out: &mut Vec<u8>, mut raw: &[u8], mut repeats: usize) {
    while raw.len() >= 15 {
        out.push(0xf0);
        out.extend_from_slice(&raw[..15]);
        raw = &raw[15..];
    }
    if !raw.is_empty() {
        let short = if repeats < 16 { repeats } else { 0 };
        out.push(((raw.len() << 4) | short) as u8);
        out.extend_from_slice(raw);
        repeats -= short;
    }
    run(out, repeats);
}

fn plane_row(out: &mut Vec<u8>, row: &[u8]) {
    let mut from = 0;
    scan::bytes(row).each::<true>(row.len(), |start, end| {
        segment(out, &row[from..start], end - start);
        from = end;
    });
    segment(out, &row[from..], 0);
}

/// MS-RDPBCGR 2.2.9.1.1.3.1.2.4: regular color runs and literal images.
/// A row has at most MAX_WIDTH pixels, so the two-byte form always fits.
fn color_order(out: &mut Vec<u8>, code: u8, count: usize) {
    if count < 32 {
        out.push(code | count as u8);
    } else {
        out.extend_from_slice(&[code, (count - 32) as u8]);
    }
}

fn interleaved(out: &mut Vec<u8>, row: &[u32]) {
    let mut from = 0;
    scan::pixels(row).each::<false>(row.len(), |start, end| {
        let first = start - 1;
        if first > from {
            color_order(out, 0x80, first - from);
            scan::bgr(out, &row[from..first]);
        }
        let n = end - first;
        if n < 32 {
            let order = (row[first] << 8) | 0x60 | n as u32;
            out.extend_from_slice(&order.to_le_bytes());
        } else {
            color_order(out, 0x60, n);
            out.extend_from_slice(&row[first].to_le_bytes()[..3]);
        }
        from = end;
    });
    if from < row.len() {
        color_order(out, 0x80, row.len() - from);
        scan::bgr(out, &row[from..]);
    }
}

/// Validated source rectangle. Its first row starts at pixels[0].
struct Tile<'a> {
    pixels: &'a [u32],
    stride: usize,
    width: usize,
    height: usize,
}

impl Tile<'_> {
    fn row(&self, y: usize) -> &[u32] {
        let start = y * self.stride;
        &self.pixels[start..start + self.width]
    }

    /// MS-RDPEGDI 3.1.9, lossless RGB without alpha. The first transmitted
    /// scanline is absolute. Each subsequent scanline is a folded signed
    /// difference against the pixel directly below, modulo 256.
    fn planar(&self, out: &mut Vec<u8>) {
        out.push(0x30); // NA | RLE
        let mut line = [0u8; MAX_WIDTH];
        for shift in [16, 8, 0] {
            for y in (0..self.height).rev() {
                let src = self.row(y);
                let dst = &mut line[..self.width];
                if y + 1 == self.height {
                    for (v, &p) in dst.iter_mut().zip(src) {
                        *v = (p >> shift) as u8;
                    }
                } else {
                    let below = self.row(y + 1);
                    if self.width >= 3 && src == below {
                        run(out, self.width);
                        continue;
                    }
                    for ((v, &p), &q) in dst.iter_mut().zip(src).zip(below) {
                        let delta = ((p >> shift) as u8).wrapping_sub((q >> shift) as u8);
                        *v = (delta << 1) ^ ((delta as i8 >> 7) as u8);
                    }
                }
                plane_row(out, dst);
            }
        }
    }

    /// Return the bitmap width (which may include right padding) and flags.
    fn encode(&self, out: &mut Vec<u8>, bpp: u16, compress: bool) -> (usize, u16) {
        out.clear();
        let padded = if bpp == 24 {
            (self.width + 3) & !3
        } else {
            self.width
        };
        let bytes = bpp as usize / 8;
        if compress && self.width >= 4 {
            if bpp == 32 {
                self.planar(out);
            } else {
                for y in (0..self.height).rev() {
                    interleaved(out, self.row(y));
                }
            }
            if out.len() < padded * self.height * bytes && out.len() <= PAYLOAD {
                return (self.width, COMPRESSED);
            }
            out.clear();
        }
        for y in (0..self.height).rev() {
            let row = self.row(y);
            if bytes == 4 && cfg!(target_endian = "little") {
                // SAFETY: u32 is fully initialized, the byte slice borrows
                // exactly this validated, immutable scanline.
                out.extend_from_slice(unsafe {
                    core::slice::from_raw_parts(row.as_ptr().cast::<u8>(), row.len() * 4)
                });
            } else {
                if bytes == 3 {
                    scan::bgr(out, row);
                } else {
                    for p in row {
                        out.extend_from_slice(&p.to_le_bytes());
                    }
                }
                // Pad in whole pixels, clipping with destRight. This also
                // works with clients which compute stride from width alone.
                out.resize(out.len() + (padded - self.width) * bytes, 0);
            }
        }
        (padded, 0)
    }
}

fn flush(link: &mut impl Link, out: &mut Vec<u8>, count: u16) -> Result<()> {
    let share = (out.len() - OUT_HEADER) as u16;
    out[OUT_HEADER..OUT_HEADER + 2].copy_from_slice(&share.to_le_bytes());
    out[UPDATE - 6..UPDATE - 4].copy_from_slice(&share.to_le_bytes());
    out[UPDATE + 2..UPDATE + 4].copy_from_slice(&count.to_le_bytes());
    send(link, out)
}

impl Session {
    /// Send only the changed area of a top-down XRGB framebuffer. Stride
    /// is measured in pixels. Reuse scratch space and coalesce small encoded
    /// rectangles into a single TLS write, with no delay for later frames.
    pub fn send_bitmap(
        &mut self,
        link: &mut impl Link,
        pixels: &[u32],
        stride: usize,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
    ) -> Result<()> {
        let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
        require(
            w > 0
                && h > 0
                && x + w <= self.width as usize
                && y + h <= self.height as usize
                && x + w <= stride,
            "invalid bitmap rectangle",
        )?;
        let end = (y + h - 1)
            .checked_mul(stride)
            .and_then(|v| v.checked_add(x + w));
        require(
            end.is_some_and(|v| v <= pixels.len()),
            "invalid framebuffer bounds",
        )?;
        let out = &mut self.tx;
        let mut count = 0;
        let mut left = x;
        while left < x + w {
            let width = (x + w - left).min(MAX_WIDTH);
            let budget = PAYLOAD / (((width + 3) & !3) * (self.bpp as usize / 8));
            let mut top = y;
            while top < y + h {
                let height = (y + h - top).min(budget).min(64);
                let tile = Tile {
                    pixels: &pixels[top * stride + left..],
                    stride,
                    width,
                    height,
                };
                let (encoded, flags) = tile.encode(&mut self.scratch, self.bpp, self.compress);
                let size = self.scratch.len();
                if count > 0 && out.len() + RECT_HEADER + size > MAX_PACKET {
                    flush(link, out, count)?;
                    count = 0;
                }
                if count == 0 {
                    begin_data(out, 2, 4);
                    words(out, &[1, 0]);
                }
                words(
                    out,
                    &[
                        left as u16,
                        top as u16,
                        (left + width - 1) as u16,
                        (top + height - 1) as u16,
                        encoded as u16,
                        height as u16,
                        self.bpp,
                        flags,
                        size as u16,
                    ],
                );
                out.extend_from_slice(&self.scratch);
                count += 1;
                top += height;
            }
            left += width;
        }
        flush(link, out, count)
    }
}
