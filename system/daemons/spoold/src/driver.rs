// SPDX-License-Identifier: MIT
//! A system endpoint selects both the transport and the accepted document.
//! PostScript and PCL are generated from plain text. Client code is never executed.
use crate::ipp::{self, Format};
use alloc::{format, vec::Vec};
#[derive(Clone)]
pub enum Driver {
    Ipp(ipp::Printer, Format),
    Socket([u8; 4], u16, Format),
    Usb(u32, Format),
}
impl Driver {
    pub fn parse(uri: &str) -> Option<Self> {
        let (uri, language) = match uri.strip_prefix("pcl5+") {
            Some(target) => (target, Format::Pcl5),
            None => (uri, Format::PostScript),
        };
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
                language,
            ));
        }
        if let Some(addr) = uri.strip_prefix("socket://") {
            let (addr, port) = addr.split_once(':').unwrap_or((addr, "9100"));
            let p = ipp::Printer::parse(&format!("ipp://{}:{}/print", addr, port))?;
            return Some(Self::Socket(p.ipv4()?, p.port, language));
        }
        if language == Format::Pcl5 {
            return ipp::Printer::parse(uri).map(|p| Self::Ipp(p, language));
        }
        if let Some(addr) = uri.strip_prefix("ps+ipp://") {
            return ipp::Printer::parse(&format!("ipp://{}", addr))
                .map(|p| Self::Ipp(p, Format::PostScript));
        }
        ipp::Printer::parse(uri).map(|p| Self::Ipp(p, Format::Pdf))
    }
    pub fn text(&self) -> bool {
        self.format() != Format::Pdf
    }
    pub fn format(&self) -> Format {
        match self {
            Self::Ipp(_, f) | Self::Usb(_, f) | Self::Socket(_, _, f) => *f,
        }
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

/// PCL 5 quick reference, HP bpl13205. Reset, select ISO Latin-1,
/// fixed-pitch Courier at 10 cpi and 6 lines per inch. Keep the printer's
/// paper size. Only this encoder may introduce control sequences.
pub fn pcl5(data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() > crate::protocol::TEXT_LIMIT || !valid_text(data) {
        return None;
    }
    const WIDTH: usize = 76;
    const ROWS: usize = 58;
    let mut out = b"\x1bE\x1b(0N\x1b(s0p10h12v0s0b3T\x1b&l6D".to_vec();
    let mut lines = 0;
    for line in core::str::from_utf8(data).ok()?.lines() {
        let mut col = 0;
        for c in line.chars().chain(core::iter::once('\n')) {
            if c == '\r' {
                continue;
            }
            let spaces = if c == '\t' { 8 - col % 8 } else { 1 };
            for _ in 0..spaces {
                if col == WIDTH || c == '\n' {
                    lines += 1;
                    if lines > ROWS * 100 {
                        return None;
                    }
                    if lines % ROWS == 0 {
                        out.extend_from_slice(b"\r\x0c")
                    } else {
                        out.extend_from_slice(b"\r\n")
                    }
                    col = 0;
                }
                if c != '\n' {
                    out.push(if c == '\t' { b' ' } else { c as u8 });
                    col += 1;
                }
            }
        }
    }
    if lines % ROWS != 0 {
        out.truncate(out.len() - 2);
        out.push(12)
    }
    out.extend_from_slice(b"\x1bE");
    Some(out)
}
