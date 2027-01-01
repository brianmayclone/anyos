//! Keep per-function samples across view changes. Rates are completed driver
//! activity, never inferred GPU load or host memory utilization.
use crate::{
    format::{bytes, speed},
    graph::{accent, mix, Rect, Surface},
    model::rate,
    types::{MetricHistory, ResourceView},
};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t as tr, tf};
use libgpu::adapters::{get, stats, AdapterInfo, Stats, DISPLAY, HAS_3D, MAKER, RENDER, UNKNOWN};

struct Device {
    id: AdapterInfo,
    /// Full name and driver version of a card with the driver of its maker
    maker: Option<libdevices::at_work::AtWork>,
    last: Stats,
    commands: MetricHistory,
    transfers: MetricHistory,
}

pub struct Graphics {
    devices: Vec<Device>,
    selected: usize,
    empty: MetricHistory,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            selected: 0,
            empty: MetricHistory::new(),
        }
    }
}

fn label(bytes: &[u8]) -> &str {
    let name = core::str::from_utf8(bytes)
        .unwrap_or("")
        .trim_end_matches('\0');
    if name.is_empty() {
        tr("Unavailable")
    } else {
        name
    }
}

fn pct(n: u64) -> String {
    if n <= 100 {
        format!("{} %", n)
    } else {
        tr("Unavailable").into()
    }
}

fn memory(n: u64) -> String {
    if n == UNKNOWN {
        tr("Unavailable").into()
    } else {
        bytes(n)
    }
}

fn record(history: &mut MetricHistory, value: u64, prev: u64, ms: u32) {
    if ms == 0 || value == UNKNOWN || prev == UNKNOWN || value < prev {
        history.count = 0;
        history.pos = 0;
    } else {
        history.push(rate(value, prev, ms));
    }
}

impl Graphics {
    pub fn sample(&mut self, ms: u32) {
        let selected = self.devices.get(self.selected).map(|d| d.id.bdf);
        let mut count = 0;
        for i in 0..=u16::MAX {
            let Some(id) = get(i) else { break };
            if self.devices.get(count).is_some_and(|d| {
                (d.id.bdf, d.id.vendor, d.id.device) != (id.bdf, id.vendor, id.device)
            }) {
                self.devices.truncate(count);
            }
            if self.devices.len() == count {
                self.devices.push(Device {
                    id,
                    maker: None,
                    last: Stats::default(),
                    commands: MetricHistory::new(),
                    transfers: MetricHistory::new(),
                });
            }
            let device = &mut self.devices[count];
            let now = if id.driver[0] != 0 || (id.vendor, id.device) == (0x10de, 0x1d34) {
                stats(id.bdf).unwrap_or_default()
            } else {
                Stats::default()
            };
            record(
                &mut device.commands,
                now.submissions,
                device.last.submissions,
                ms,
            );
            record(
                &mut device.transfers,
                now.transfer_bytes,
                device.last.transfer_bytes,
                ms,
            );
            device.last = now;
            // The notes change only when the driver starts.
            if id.flags & MAKER == 0 {
                device.maker = None;
            } else if device.maker.is_none() {
                let place = [(id.bdf >> 8) as u8, (id.bdf >> 3 & 31) as u8, (id.bdf & 7) as u8];
                device.maker = libdevices::at_work::at(place);
            }
            device.id = id;
            if selected == Some(id.bdf) {
                self.selected = count;
            }
            count += 1;
        }
        self.devices.truncate(count);
        if self.selected >= count {
            self.selected = 0;
        }
    }

    pub fn label(&self) -> String {
        match self.devices.len() {
            0 => tr("Unavailable").into(),
            1 => "1 GPU".into(),
            n => format!("{} GPUs", n),
        }
    }

    pub fn history(&self) -> &MetricHistory {
        self.devices
            .get(self.selected)
            .map_or(&self.empty, |d| if d.maker.is_some() { &d.commands } else { &d.transfers })
    }

    pub fn click(&mut self, width: i32, x: i32, y: i32) -> bool {
        let n = self.devices.len();
        if n < 2 || !(14..44).contains(&y) {
            return false;
        }
        self.selected = match width - x {
            29..=58 => (self.selected + 1) % n,
            65..=94 => (self.selected + n - 1) % n,
            _ => return false,
        };
        true
    }

    pub fn draw(&self, s: &Surface, b: Rect) {
        let tc = s.theme;
        let Some(device) = self.devices.get(self.selected) else {
            s.text(
                b.x,
                b.y + 12,
                b.w,
                14,
                tc.text_secondary,
                tr("GPU information unavailable"),
            );
            return;
        };
        let id = device.id;
        let stats = device.last;
        let maker = device.maker.as_ref();
        let role = match (id.flags & DISPLAY != 0, id.flags & (RENDER | MAKER) != 0) {
            (true, true) if id.flags & (HAS_3D | MAKER) != 0 => tr("Display + render"),
            (true, true) => tr("Display"),
            (true, false) => tr("Display"),
            (false, true) => tr("Render"),
            _ if id.driver[0] == 0 => tr("No driver"),
            _ => tr("Standby"),
        };
        let vendor = match id.vendor {
            0x8086 => "Intel",
            0x1002 => "AMD",
            0x10de => "NVIDIA",
            0x1af4 => "VirtIO",
            0x1234 => "QEMU",
            0x15ad => "VMware",
            _ => "PCI",
        };
        let header = Rect { h: 76, ..b };
        s.card(header);
        let arrows = self.devices.len() > 1;
        let title = format!("GPU {}   ·   {}   ·   {}", self.selected, vendor, role);
        s.title(
            b.x + 14,
            b.y + 15,
            b.w - if arrows { 106 } else { 28 },
            15,
            tc.text,
            &title,
        );
        if arrows {
            for (dx, icon) in [(78, "chevron-left"), (42, "chevron-right")] {
                let x = b.x + b.w - dx;
                s.round(
                    Rect::new(x, b.y + 12, 30, 30),
                    9,
                    mix(tc.card_bg, tc.text, 16),
                );
                s.symbol(x + 6, b.y + 18, icon, tc.text);
            }
        }
        let line = format!(
            "{}   ·   {:04X}:{:04X}   ·   {:02X}:{:02X}.{}",
            maker.map_or_else(|| label(&id.driver), |m| m.name.as_str()),
            id.vendor,
            id.device,
            id.bdf >> 8,
            (id.bdf >> 3) & 31,
            id.bdf & 7
        );
        s.text(b.x + 14, b.y + 46, b.w - 28, 12, tc.text_secondary, &line);

        let mut top = b.y + 88;
        let width = (b.w - 12) / 2;
        let has_rates = stats.submissions != UNKNOWN || stats.transfer_bytes != UNKNOWN;
        if b.h >= 360
            && !has_rates
            && stats.vram_total != UNKNOWN
            && stats.vram_total > 0
            && stats.vram_used <= stats.vram_total
        {
            let r = Rect::new(b.x, top, b.w, 108);
            s.card(r);
            s.text(
                r.x + 16,
                top + 14,
                r.w - 32,
                12,
                tc.text_secondary,
                tr("Display memory"),
            );
            let used = tf("{} of {}", &[&bytes(stats.vram_used), &bytes(stats.vram_total)]);
            s.title(r.x + 16, top + 36, r.w - 32, 18, tc.text, &used);
            let area = Rect::new(r.x + 16, top + 76, r.w - 32, 10);
            s.round(area, 5, mix(tc.card_bg, tc.text, 20));
            let w = (stats.vram_used as u128 * area.w as u128 / stats.vram_total as u128) as i32;
            if w > 0 {
                s.round(
                    Rect { w, ..area },
                    5.min(w / 2),
                    accent(ResourceView::Graphics),
                );
            }
            top += 120;
        } else if b.h >= 360 && has_rates {
            let h = ((b.h - 260) * 2 / 3).clamp(90, 190);
            for (i, (caption, history, supported, color)) in [
                (
                    "Command batches",
                    &device.commands,
                    stats.submissions != UNKNOWN,
                    accent(ResourceView::Cpu),
                ),
                (
                    "Surface transfers",
                    &device.transfers,
                    stats.transfer_bytes != UNKNOWN,
                    accent(ResourceView::Graphics),
                ),
            ]
            .iter()
            .enumerate()
            {
                let r = Rect::new(b.x + i as i32 * (width + 12), top, width, h);
                s.card(r);
                s.text(r.x + 14, r.y + 10, r.w - 28, 12, tc.text_secondary, tr(caption));
                let value = if !supported {
                    tr("Unavailable").into()
                } else if history.count == 0 {
                    tr("Sampling…").into()
                } else if i == 0 {
                    format!("{}/s", history.get(0))
                } else {
                    speed(history.get(0))
                };
                s.title(r.x + 14, r.y + 30, r.w - 28, 17, tc.text, &value);
                if history.count > 0 {
                    s.plot(
                        Rect::new(r.x + 14, r.y + 60, r.w - 28, r.h - 72),
                        history.max().max(1),
                        history,
                        *color,
                        None,
                    );
                }
            }
            top += h + 12;
        }
        let values = [
            ("Graphics", pct(stats.graphics_pct)),
            ("Memory load", pct(stats.memory_pct)),
            ("Encode", pct(stats.encode_pct)),
            ("Decode", pct(stats.decode_pct)),
            ("VRAM used", memory(stats.vram_used)),
            ("VRAM total", memory(stats.vram_total)),
            ("Shared buffers", memory(stats.shared_buffers)),
            ("Driver build", match maker {
                Some(m) if !m.version.is_empty() => m.version.clone(),
                _ => label(&stats.version).into(),
            }),
        ];
        let r = Rect::new(b.x, top, b.w, (b.y + b.h - top).min(255));
        s.card(r);
        let step = (r.h - 16) / 4;
        for (i, (key, value)) in values.iter().enumerate() {
            let x = r.x + 14 + (i % 2) as i32 * (width + 12);
            let y = top + 8 + (i / 2) as i32 * step;
            if step >= 40 {
                s.text(x, y + 1, width - 28, 12, tc.text_secondary, tr(key));
                s.title(x, y + 19, width - 28, 14, tc.text, value);
            } else {
                s.text(
                    x,
                    y + (step - 16) / 2,
                    width - 28,
                    11,
                    tc.text_secondary,
                    tr(key),
                );
                s.right(x, y + (step - 16) / 2, width - 28, 11, tc.text, value);
            }
        }
    }
}
