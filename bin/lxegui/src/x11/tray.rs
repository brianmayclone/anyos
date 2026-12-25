//! X11 system tray messages for a private LXE display. Only the sending
//! connection may dock its own top-level window or post a balloon for it.
use super::{id, put32, State, ROOT};
use alloc::{string::String, vec::Vec};

/// Rows and choices of the menu of an icon, between the tray helper and this server.
const MENU: &[u8] = b"_ANYOS_TRAY_MENU";

pub(crate) enum Request<'a> {
    Dock(u32),
    Begin(u32, usize, u32, u32),
    Cancel(u32, u32),
    Data(u32, &'a [u8]),
    /// The rows of the menu are ready.
    Menu(u32),
}

impl State {
    pub(crate) fn tray_request<'a>(&self, b: &'a [u8]) -> Option<Request<'a>> {
        if b.len() != 44 || b[0] != 25 || id(b, 4) != ROOT || b[12] != 33 {
            return None;
        }
        let xid = id(b, 16);
        let kind = id(b, 20);
        if b[13] == 8 && self.atom(b"_NET_SYSTEM_TRAY_MESSAGE_DATA") == Some(kind) {
            return Some(Request::Data(xid, &b[24..44]));
        }
        if b[13] == 32 && self.atom(MENU) == Some(kind) {
            return Some(Request::Menu(xid));
        }
        if b[13] != 32 || self.atom(b"_NET_SYSTEM_TRAY_OPCODE") != Some(kind) {
            return None;
        }
        match id(b, 28) {
            0 => Some(Request::Dock(id(b, 32))),
            1 => Some(Request::Begin(
                xid,
                id(b, 36) as usize,
                id(b, 32),
                id(b, 40),
            )),
            2 => Some(Request::Cancel(xid, id(b, 32))),
            _ => None,
        }
    }

    pub(crate) fn tray_menu(&self, xid: u32) -> Option<&[u8]> {
        self.properties.get(&(xid, self.atom(MENU)?)).filter(|p| p.format == 8).map(|p| p.bytes.as_slice())
    }

    /// Tells the tray helper which row of the menu was chosen.
    pub(crate) fn tray_choice(&self, xid: u32, row: i32) -> Option<[u8; 32]> {
        let mut b = [0; 32];
        b[0] = 33;
        b[1] = 32;
        put32(&mut b, 4, xid);
        put32(&mut b, 8, self.atom(MENU)?);
        put32(&mut b, 12, row as u32);
        Some(b)
    }

    pub(crate) fn embedded(&self, xid: u32, now: u32) -> [u8; 32] {
        let mut b = [0; 32];
        b[0] = 33;
        b[1] = 32;
        put32(&mut b, 4, xid);
        put32(&mut b, 8, self.atom(b"_XEMBED").unwrap());
        put32(&mut b, 12, now);
        // XEMBED_EMBEDDED_NOTIFY, detail 0, embedder = display root, version 0.
        put32(&mut b, 24, ROOT);
        b
    }
}

/// The rows as text for a context menu, with the number of each row.
pub(crate) fn menu_rows(bytes: &[u8]) -> Option<(String, Vec<i32>)> {
    let (mut text, mut numbers) = (String::new(), Vec::new());
    for line in String::from_utf8_lossy(bytes).lines().take(64) {
        let mut parts = line.splitn(3, '\t');
        let (number, letters, label) = (parts.next()?.parse().ok()?, parts.next()?, parts.next()?);
        if !numbers.is_empty() {
            text.push('|');
        }
        numbers.push(number);
        if letters.contains('s') {
            text.push('-');
            continue;
        }
        if letters.contains('d') {
            text.push('\u{1d}');
        }
        if letters.contains('c') {
            text.push_str("✓ ");
        }
        // These characters have a meaning in the text of a context menu.
        text.extend(label.chars().filter(|c| !c.is_control()).map(|c| if c == '|' { '/' } else { c }));
        if letters.contains('m') {
            text.push_str(" ›");
        }
    }
    (!numbers.is_empty()).then_some((text, numbers))
}

#[derive(Default)]
pub(crate) struct Message {
    bytes: Vec<u8>,
    length: usize,
    timeout: u32,
    serial: u32,
}
impl Message {
    pub(crate) fn begin(&mut self, length: usize, timeout: u32, serial: u32) {
        self.bytes.clear();
        self.length = if length <= 4096 { length } else { 0 };
        self.timeout = timeout.min(30000);
        self.serial = serial;
    }
    pub(crate) fn cancel(&mut self, serial: u32) {
        if serial == self.serial {
            self.length = 0;
            self.bytes.clear();
        }
    }
    pub(crate) fn append(&mut self, data: &[u8]) -> Option<(&str, u32)> {
        if self.length == 0 {
            return None;
        }
        self.bytes
            .extend_from_slice(&data[..data.len().min(self.length - self.bytes.len())]);
        if self.bytes.len() != self.length {
            return None;
        }
        self.length = 0;
        let text = core::str::from_utf8(&self.bytes)
            .ok()?
            .trim_end_matches('\0');
        (!text.is_empty()).then_some((text, self.timeout))
    }
}

/// XRender uses premultiplied ARGB. Native tray pixels use straight alpha.
pub(crate) fn icon(pixels: &[u32], w: usize, h: usize, depth: u8) -> [u32; 256] {
    let mut out = [0; 256];
    if w == 0 || h == 0 || w.checked_mul(h) != Some(pixels.len()) {
        return out;
    }
    let extent = w.max(h);
    let dw = ((16 * w + extent / 2) / extent).max(1);
    let dh = ((16 * h + extent / 2) / extent).max(1);
    for y in 0..dh {
        for x in 0..dw {
            let p = pixels[((2 * y + 1) * h / (2 * dh)) * w + (2 * x + 1) * w / (2 * dw)];
            let alpha = if depth == 32 { p >> 24 } else { 255 };
            if alpha == 0 {
                continue;
            }
            let channel = |shift: u32| ((((p >> shift) & 255) * 255 + alpha / 2) / alpha).min(255);
            out[(y + (16 - dh) / 2) * 16 + x + (16 - dw) / 2] =
                alpha << 24 | channel(16) << 16 | channel(8) << 8 | channel(0);
        }
    }
    out
}

/// _NET_WM_ICON contains straight-alpha ARGB, unlike the XRender surface.
/// Average covered pixels in premultiplied space to preserve fine edges.
pub(crate) fn application_icon(w: u32, h: u32, bytes: &[u8]) -> [u32; 256] {
    let mut out = [0; 256];
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w.max(h) > 512 || bytes.len() != 4 * w * h {
        return out;
    }
    let extent = w.max(h);
    let dw = ((16 * w + extent / 2) / extent).max(1);
    let dh = ((16 * h + extent / 2) / extent).max(1);
    for y in 0..dh {
        for x in 0..dw {
            let (mut a, mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for row in y * h / dh..((y + 1) * h).div_ceil(dh) {
                for col in x * w / dw..((x + 1) * w).div_ceil(dw) {
                    let p = &bytes[4 * (row * w + col)..];
                    let alpha = p[3] as u32;
                    a += alpha;
                    r += p[2] as u32 * alpha;
                    g += p[1] as u32 * alpha;
                    b += p[0] as u32 * alpha;
                    n += 1;
                }
            }
            if a != 0 {
                out[(y + (16 - dh) / 2) * 16 + x + (16 - dw) / 2] =
                    ((a + n / 2) / n) << 24 | (r / a) << 16 | (g / a) << 8 | b / a;
            }
        }
    }
    out
}
