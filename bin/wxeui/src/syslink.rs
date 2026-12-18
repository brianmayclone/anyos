//! SysLink text and anchors. The Windows application owns link activation.
//! URLs stay metadata. The host never navigates or starts a process.
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};
use libanyui_client::{self as ui, dpi, Widget};
use libwxeui::*;

struct Anchor {
    id: String,
    url: String,
    state: u32,
}

pub struct Links {
    pub source: String,
    pub font: u32,
    parts: Vec<(String, Option<usize>)>,
    items: Vec<Anchor>,
    controls: Vec<(ui::Control, bool)>,
    label_color: u32,
}

fn decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn attributes(mut s: &str) -> Option<Anchor> {
    let mut item = Anchor {
        id: String::new(),
        url: String::new(),
        state: 2,
    };
    while !s.trim().is_empty() {
        let (key, value) = s.split_once('=')?;
        let value = value.trim_start();
        let quote = value.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        let (value, rest) = value[1..].split_once(quote)?;
        if key.trim().eq_ignore_ascii_case("id") {
            item.id = decode(value);
        } else if key.trim().eq_ignore_ascii_case("href") {
            item.url = decode(value);
        }
        s = rest;
    }
    Some(item)
}

impl Links {
    pub fn new(source: &str, font: u32) -> Self {
        let mut parts = Vec::new();
        let mut items = Vec::new();
        let folded = source.to_ascii_lowercase();
        let mut start = 0;
        for (i, _) in folded.match_indices("<a") {
            if i < start || !matches!(folded.as_bytes().get(i + 2), Some(b'>' | b' ' | b'\t')) {
                continue;
            }
            let Some(end) = folded[i..].find('>').map(|n| n + i) else {
                break;
            };
            let Some(anchor) = attributes(&source[i + 2..end]) else {
                continue;
            };
            let Some(close) = folded[end + 1..].find("</a>").map(|n| n + end + 1) else {
                break;
            };
            parts.push((decode(&source[start..i]), None));
            parts.push((decode(&source[end + 1..close]), Some(items.len())));
            items.push(anchor);
            start = close + 4;
        }
        parts.push((decode(&source[start..]), None));
        Self {
            source: String::from(source),
            font,
            parts,
            items,
            controls: Vec::new(),
            label_color: 0,
        }
    }

    // Render and measure with the same line breaks. Each span uses a native
    // label or LinkLabel. Long text remains bounded by the WXE text channel.
    fn layout(
        &self,
        width: u32,
        mut emit: impl FnMut(&str, Option<usize>, u32, u32, u32, u32),
    ) -> (u32, u32) {
        // Label and LinkLabel rasterize at the desktop scale, even for
        // DPI-virtualized PEs. Glyph hinting changes the advances at that
        // size. Accumulate in physical pixels, rounding only completed spans.
        let scale = ui::theme::get_scale_factor().clamp(100, 300);
        let size = dpi::scale_size(self.font, scale) as u16;
        let measure = |s: &str| ui::measure_text(s, 0, size);
        let logical = |pixels: u32| (pixels as u64 * 100).div_ceil(scale as u64) as u32;
        let line = logical(measure("Ag").1).max(self.font) + 3;
        let (mut x, mut y, mut widest) = (0u32, 0u32, 0u32);
        for (text, link) in &self.parts {
            for (i, row) in text.split('\n').enumerate() {
                if i > 0 {
                    x = 0;
                    y += line;
                }
                let row = row.trim_end_matches('\r');
                let mut start = 0;
                let mut offset = 0;
                let mut length = 0;
                for word in row.split_inclusive(char::is_whitespace) {
                    let advance = measure(word).0;
                    if x + logical(length + advance) > width && (x != 0 || length != 0) {
                        if offset > start {
                            emit(&row[start..offset], *link, x, y, logical(length), line);
                        }
                        start = offset;
                        x = 0;
                        length = 0;
                        y += line;
                    }
                    length += advance;
                    offset += word.len();
                    widest = widest.max(x + logical(length));
                }
                if offset > start {
                    emit(&row[start..], *link, x, y, logical(length), line);
                    x += logical(length);
                }
            }
        }
        (widest, y + line)
    }

    pub fn clear(&mut self) {
        for (ctrl, _) in self.controls.drain(..) {
            ctrl.remove();
        }
    }

    // Plain text shares the PE canvas. Clickable anchors retain the
    // link theme, including their hover and disabled states.
    pub fn set_label_color(&mut self, color: u32) {
        self.label_color = color;
        for (ctrl, plain) in &self.controls {
            if *plain {
                ctrl.set_text_color(color);
            }
        }
    }

    pub fn render(&mut self, parent: ui::Control, hwnd: u32, surface: &'static Surface) {
        self.clear();
        let (width, height) = parent.get_size();
        if width == 0 || height == 0 {
            return;
        }
        let mut controls = Vec::new();
        self.layout(width, |s, anchor, x, y, w, h| {
            if y >= height || x >= width || controls.len() >= 512 {
                return;
            }
            let ctrl = if let Some(index) = anchor {
                let link = ui::LinkLabel::new(s);
                link.set_enabled(self.items[index].state & 2 != 0);
                link.on_click(move |_| surface.push(WM_NOTIFY, index as u32, hwnd));
                *link
            } else {
                let label = ui::Label::new(s);
                label.set_text_color(self.label_color);
                *label
            };
            ctrl.set_font_size(self.font);
            ctrl.set_padding(0, 0, 0, 0);
            ctrl.set_position(x as i32, y as i32);
            ctrl.set_size(w.min(width - x), h.min(height - y));
            parent.add_child(ctrl.id());
            controls.push((ctrl, anchor.is_none()));
        });
        self.controls = controls;
    }

    pub fn message(&mut self, cmd: &Command, parent: ui::Control, scale: u32) -> Option<u32> {
        let [message, index, mask, state, ..] = cmd.args();
        if message == LM_GETIDEALHEIGHT {
            let width = if index == 0 {
                parent.get_size().0
            } else {
                dpi::logical_size(index.min(65535), scale)
            };
            let (w, h) = self.layout(width.max(1), |_, _, _, _, _, _| {});
            let h = dpi::scale_size(h, scale);
            cmd.set_args(&[dpi::scale_size(w, scale), h]);
            return Some(h);
        }
        let item = self.items.get_mut(index as usize)?;
        if message == LM_SETITEM {
            item.state = (item.state & !mask) | (state & mask);
            return Some(1);
        }
        if message != LM_GETITEM {
            return None;
        }
        let mut result = vec![0u8; LINK_TEXT_BYTES];
        encode(&item.id, &mut result[..LINK_ID_BYTES]);
        encode(&item.url, &mut result[LINK_ID_BYTES..]);
        cmd.set_args(&[item.state]);
        Some(cmd.set_bytes(&result) as u32)
    }
}

fn encode(text: &str, dest: &mut [u8]) {
    let mut at = 0;
    for ch in text.chars() {
        if at + ch.len_utf16() * 2 >= dest.len() {
            break;
        }
        for unit in ch.encode_utf16(&mut [0; 2]) {
            dest[at..at + 2].copy_from_slice(&unit.to_le_bytes());
            at += 2;
        }
    }
}
