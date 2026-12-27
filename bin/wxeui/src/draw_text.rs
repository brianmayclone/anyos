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
const HIDEPREFIX: u32 = 0x0010_0000;
const PREFIXONLY: u32 = 0x0020_0000;
/// TEXT_FIXED of libwxecore/fixed_font.h: all characters have the same width.
const FIXED: u32 = 0x0800_0000;
const CONSOLE_FONT: u32 = 4;

fn normalize(source: &str, flags: u32) -> String {
    let mut chars = source.chars().peekable();
    let mut text = String::new();
    while let Some(mut c) = chars.next() {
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

/// Static controls preserve explicit newlines and wrap their display text
/// independently of the caption returned to GetWindowText.
pub fn wrap_label(source: &str, width: u32, font: u16) -> String {
    let text = normalize(source, WORDBREAK);
    let lines = layout(&text, WORDBREAK, width, |s| libanyui_client::measure_text(s, 0, font).0);
    lines.iter().map(|(line, _)| *line).collect::<Vec<_>>().join("\n")
}

// WXE-private multiline query. Reuse the bounded byte reply of DRAW_TEXT
// for UTF-16 line starts instead of issuing a font request for every word.
// The high bit alone must never change how a normal DrawText call behaves.
const LINE_STARTS: u32 = 0x4000_0000 | WORDBREAK | NOPREFIX;
const LINE_REPLY: u32 = 0x574c;

fn line_starts(source: &str, text: &str, lines: &[(&str, u32)], len: usize) -> Option<Vec<u8>> {
    if lines.len().checked_mul(2)? > len {
        return None;
    }
    let mut reply = vec![0u8; len];
    let mut raw = source.chars().peekable();
    let mut prev = 0;
    let mut units = 0u16;
    for (i, (line, _)) in lines.iter().enumerate() {
        let start = (line.as_ptr() as usize).checked_sub(text.as_ptr() as usize)?;
        // normalize() folds CRLF into a single character. Count both
        // original positions and preserve surrogate pairs in the PE ABI.
        for _ in text.get(prev..start)?.chars() {
            let ch = raw.next()?;
            units = units.checked_add(ch.len_utf16() as u16)?;
            if ch == '\r' && raw.peek() == Some(&'\n') {
                raw.next();
                units = units.checked_add(1)?;
            }
        }
        reply[i * 2..i * 2 + 2].copy_from_slice(&units.to_le_bytes());
        prev = start;
    }
    Some(reply)
}

pub fn execute(cmd: &Command, buf: &mut [u8]) -> Option<u32> {
    let [flags, size, width, height, top, rows] = cmd.args();
    let face = if flags & FIXED != 0 { CONSOLE_FONT } else { 0 };
    let flags = flags & !FIXED;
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
    let (text, marks) = libwxeui::mnemonic::parse(&normalize(source, flags), flags & NOPREFIX != 0);
    let size = size as u16;
    let step = font::line_height(face, size);
    if !(1..=1024).contains(&step) {
        return None;
    }
    let lines = layout(&text, flags, width, |s| font::measure(face, size, s).0);
    if flags == LINE_STARTS && top == 0 && rows == height {
        let reply = line_starts(source, &text, &lines, len)?;
        cmd.set_args(&[lines.len() as u32, step, LINE_REPLY]);
        return cmd.set_bytes(&reply).then_some(1);
    }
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
            if flags & PREFIXONLY == 0 {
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
                    face,
                    size,
                    line,
                );
            }
            if flags & HIDEPREFIX == 0 && !marks.is_empty() {
                // Lines borrow slices of the normalized display string. Use byte
                // positions so multibyte characters and repeated words stay distinct.
                let start = line.as_ptr() as usize - text.as_ptr() as usize;
                let first = marks.partition_point(|&p| p < start);
                let mut from = 0;
                let mut pen = x;
                let thickness = (size as i32 / 16).max(1);
                let y0 = y + (step as i32 - (size as i32 / 6).max(thickness)).max(0);
                for &p in &marks[first..] {
                    let pos = p - start;
                    if pos >= line.len() {
                        break;
                    }
                    let end = pos + line[pos..].chars().next()?.len_utf8();
                    pen += font::measure(face, size, &line[from..pos]).0 as i32;
                    let next = pen + font::measure(face, size, &line[pos..end]).0 as i32;
                    let l = pen.clamp(0, width as i32) as usize;
                    let r = next.clamp(0, width as i32) as usize;
                    for row in y0.max(0)..(y0 + thickness).min(rows as i32) {
                        let base = row as usize * width as usize;
                        pixels[base + l..base + r].fill(0xffffffff);
                    }
                    pen = next;
                    from = end;
                }
            }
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
