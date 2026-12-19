// SPDX-License-Identifier: MIT
//! A system endpoint selects both the transport and the accepted document.
//! PostScript is generated from plain text. Client code is never executed.
use crate::ipp;
use alloc::{format, vec::Vec};
#[derive(Clone)]
pub enum Driver {
    Ipp(ipp::Printer, bool),
    Socket([u8; 4], u16),
    Usb(u32),
}
impl Driver {
    pub fn parse(uri: &str) -> Option<Self> {
        if let Some(id) = uri.strip_prefix("usb://") {
            let (v, p) = id.split_once(':')?;
            if v.len() != 4
                || p.len() != 4
                || !v.bytes().chain(p.bytes()).all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            return Some(Self::Usb(
                (u32::from_str_radix(v, 16).ok()? << 16) | u32::from_str_radix(p, 16).ok()?,
            ));
        }
        if let Some(addr) = uri.strip_prefix("socket://") {
            let (addr, port) = addr.split_once(':').unwrap_or((addr, "9100"));
            let p = ipp::Printer::parse(&format!("ipp://{}:{}/print", addr, port))?;
            return Some(Self::Socket(p.ipv4()?, p.port));
        }
        if let Some(addr) = uri.strip_prefix("ps+ipp://") {
            return ipp::Printer::parse(&format!("ipp://{}", addr)).map(|p| Self::Ipp(p, true));
        }
        ipp::Printer::parse(uri).map(|p| Self::Ipp(p, false))
    }
    pub fn text(&self) -> bool {
        !matches!(self, Self::Ipp(_, false))
    }
}
pub fn valid_text(data: &[u8]) -> bool {
    core::str::from_utf8(data).is_ok_and(|s| {
        s.chars()
            .all(|c| matches!(c,' '..='~'|'\u{a0}'..='\u{ff}'|'\r'|'\n'|'\t'))
    })
}
/// Emit DSC pages with safe literal strings. Octal escapes keep the output
/// 7-bit and prevent embedded text from introducing PostScript operators.
pub fn postscript(data: &[u8]) -> Option<Vec<u8>> {
    use core::fmt::Write;
    if data.is_empty() || data.len() > crate::protocol::TEXT_LIMIT || !valid_text(data) {
        return None;
    }
    let mut out=alloc::string::String::from("%!PS-Adobe-3.0\n%%Pages: (atend)\n%%EndComments\n/Courier findfont dup length dict begin {1 index /FID ne {def} {pop pop} ifelse} forall /Encoding ISOLatin1Encoding def currentdict end /AnyMono exch definefont pop\n");
    let mut line = 0;
    let mut row = alloc::string::String::new();
    for s in core::str::from_utf8(data).ok()?.lines() {
        let mut col = 0;
        for ch in s.chars().chain(core::iter::once('\n')) {
            if col >= 80 || ch == '\n' {
                if line >= 60 * 100 {
                    return None;
                }
                if line % 60 == 0 {
                    let n = line / 60 + 1;
                    writeln!(
                        out,
                        "%%Page: {0} {0}\n/AnyMono findfont 10 scalefont setfont",
                        n
                    )
                    .ok()?;
                }
                writeln!(out, "45 {} moveto ({}) show", 750 - line % 60 * 12, row).ok()?;
                line += 1;
                if line % 60 == 0 {
                    out.push_str("showpage\n")
                }
                row.clear();
                col = 0;
            }
            match ch {
                '\n' | '\r' => continue,
                '\t' => {
                    let n = 8 - col % 8;
                    for _ in 0..n {
                        row.push(' ')
                    }
                    col += n;
                    continue;
                }
                '(' | ')' | '\\' => {
                    row.push('\\');
                    row.push(ch)
                }
                c if c as u32 > 126 => write!(row, "\\{:03o}", c as u32).ok()?,
                c => row.push(c),
            }
            col += 1;
        }
    }
    if line % 60 != 0 {
        out.push_str("showpage\n")
    }
    writeln!(out, "%%Trailer\n%%Pages: {}\n%%EOF", (line + 59) / 60).ok()?;
    Some(out.into_bytes())
}
