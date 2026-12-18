//! Win32 text layout in client pixels. Render into private storage, then
//! return a strip of coverage for the PE's own GDI backing store.
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};
use libfont_client as font;
use libwxeui::{Command, TEXT_CAP};

const CENTER: u32 = 1;
const RIGHT: u32 = 2;
const VCENTER: u32 = 4;
const BOTTOM: u32 = 8;
const WORDBREAK: u32 = 16;
const SINGLELINE: u32 = 32;
const CALCRECT: u32 = 0x400;
const NOPREFIX: u32 = 0x800;

fn normalize(source: &str, flags: u32) -> String {
    let mut chars = source.chars().peekable();
    let mut text = String::new();
    while let Some(mut c) = chars.next() {
        if c == '&' && flags & NOPREFIX == 0 {
            if chars.peek() != Some(&'&') {
                continue;
            }
            chars.next();
        }
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            c = '\n';
        }
        if c == '\n' && flags & SINGLELINE != 0 {
            c = ' ';
        }
        text.push(c);
    }
    text
}

// Wrap only at word boundaries. A long word may extend a calculated rectangle.
fn layout(text: &str, flags: u32, width: u32, measure: impl Fn(&str) -> u32) -> Vec<(&str, u32)> {
    let mut lines = Vec::new();
    for paragraph in text.split_terminator('\n') {
        let mut start = 0;
        if flags & (WORDBREAK | SINGLELINE) == WORDBREAK && width != 0 {
            let mut end = 0;
            for part in paragraph.split_inclusive([' ', '\t']) {
                let next = end + part.len();
                let candidate = paragraph[start..next].trim_end_matches([' ', '\t']);
                if end > start && measure(candidate) > width {
                    let line = paragraph[start..end].trim_end_matches([' ', '\t']);
                    if !line.is_empty() {
                        lines.push((line, measure(line)));
                    }
                    start = end;
                }
                end = next;
            }
        }
        let line = &paragraph[start..];
        lines.push((line, measure(line)));
    }
    lines
}

pub fn execute(cmd: &Command, buf: &mut [u8]) -> Option<u32> {
    let [flags, size, width, height, top, rows] = cmd.args();
    let len = width.checked_mul(rows)? as usize;
    if width > 8192
        || height > 8192
        || !(1..=256).contains(&size)
        || top.checked_add(rows)? > height
        || len > TEXT_CAP
        || (flags & CALCRECT == 0) != (len > 0)
    {
        return None;
    }
    let source = cmd.read_text(buf)?;
    if source.len() > 16384 || source.chars().count() > 4096 {
        return None;
    }
    let text = normalize(source, flags);
    let size = size as u16;
    let step = font::line_height(0, size);
    if !(1..=1024).contains(&step) {
        return None;
    }
    let lines = layout(&text, flags, width, |s| font::measure(0, size, s).0);
    let mut measured = lines.iter().map(|(_, w)| *w).max().unwrap_or(0);
    if lines.len() > 1 && flags & WORDBREAK != 0 {
        measured = measured.max(width);
    }
    let total = step * lines.len() as u32;
    let offset = if flags & (SINGLELINE | CALCRECT) != SINGLELINE {
        0
    } else if flags & BOTTOM != 0 {
        height as i32 - total as i32
    } else if flags & VCENTER != 0 {
        (height as i32 - total as i32) / 2
    } else {
        0
    };
    if len != 0 {
        let mut pixels = vec![0u32; len];
        for (i, (line, w)) in lines.iter().enumerate() {
            let y = offset + (i as i32 * step as i32) - top as i32;
            if y >= rows as i32 {
                break;
            }
            if y + step as i32 <= 0 {
                continue;
            }
            let extra = width as i32 - *w as i32;
            let x = if flags & RIGHT != 0 {
                extra
            } else if flags & CENTER != 0 {
                extra / 2
            } else {
                0
            };
            // Alpha distinguishes untouched pixels from an opaque background.
            let left = x.clamp(0, width as i32) as usize;
            let right = (x + *w as i32).clamp(0, width as i32) as usize;
            for row in y.max(0)..(y + step as i32).min(rows as i32) {
                let base = row as usize * width as usize;
                pixels[base + left..base + right].fill(0xff000000);
            }
            font::draw_string_buf(
                pixels.as_mut_ptr(),
                width,
                rows,
                x,
                y,
                0xffffffff,
                0,
                size,
                line,
            );
        }
        // 0 skips the pixel, 1 means background, 255 is solid foreground.
        for (byte, pixel) in buf[..len].iter_mut().zip(pixels) {
            *byte = if pixel == 0 {
                0
            } else {
                ((pixel >> 8) & 255).max(1) as u8
            };
        }
    }
    cmd.set_args(&[measured, total, (offset + total as i32).max(0) as u32]);
    cmd.set_bytes(&buf[..len]).then_some(1)
}
