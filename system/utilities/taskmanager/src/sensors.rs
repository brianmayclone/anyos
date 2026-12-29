//! Temperatures and fans of this computer. Only values that a sensor states.

use crate::{format::fit, graph::*, types::ResourceView};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{decimal, t as tr, tf};
use anyos_std::sys;

/// Reading asks buses and disks, so not with every sample.
const PAUSE_MS: u32 = 5000;
const ROW: i32 = 28;

#[derive(Default)]
pub struct Sensors {
    read_at: Option<u32>,
    temperatures: Vec<(String, String)>,
    fans: Vec<(String, String)>,
}

fn celsius(tenths: i32) -> String {
    format!("{}{} °C", if tenths < 0 { "−" } else { "" }, decimal(tenths.unsigned_abs() as u64))
}

impl Sensors {
    pub fn sample(&mut self, now: u32) {
        if self.read_at.is_some_and(|at| now.wrapping_sub(at) < PAUSE_MS) {
            return;
        }
        self.read_at = Some(now);
        self.temperatures.clear();
        for sensor in sys::thermal_read(64) {
            let name = match sensor.label() {
                (name, Some(number)) => format!("{} {}", tr(name), number),
                (name, None) => tr(name).into(),
            };
            self.temperatures.push((name, celsius(sensor.temp_x10)));
        }
        self.fans.clear();
        for (i, speed) in sys::acpi_fans().unwrap_or_default().into_iter().enumerate() {
            let speed = speed.map_or_else(|| tr("Unknown").into(), |rpm| tf("{} rpm", &[&rpm]));
            self.fans.push((tf("Fan {}", &[&(i + 1)]), speed));
        }
    }

    pub fn label(&self) -> String {
        self.temperatures.first().or(self.fans.first()).map_or_else(|| tr("No sensors").into(), |(_, value)| value.clone())
    }

    pub fn draw(&self, s: &Surface, b: Rect) {
        // Beside each other, or below each other in a narrow window
        let narrow = b.w < 440;
        let longest = self.temperatures.len().max(self.fans.len()).max(1) as i32;
        let half = if narrow { b.h } else { b.w } / 2 - 6;
        for (i, (title, rows, none)) in [
            ("Temperatures", &self.temperatures, "No temperature sensor found"),
            ("Fans", &self.fans, "No fan reported by the firmware"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = i as i32 * (half + 12);
            let card = if narrow {
                Rect { y: b.y + at, h: half, ..b }
            } else {
                Rect { x: b.x + at, w: half, h: b.h.min(24 + 32 + longest * ROW), ..b }
            };
            s.card(card);
            let r = card.inset(14, 12);
            let icon = if i == 0 { "temperature" } else { "propeller" };
            s.symbol(r.x, r.y - 1, icon, accent(ResourceView::Sensors));
            s.title(r.x + 27, r.y, r.w - 27, 13, s.theme.text, tr(title));
            if rows.is_empty() {
                s.text(r.x, r.y + 32, r.w, 12, s.theme.text_secondary, tr(none));
            }
            let (shown, more) = fit(rows.len(), (r.h - 32) / ROW);
            let line = |row: usize| r.y + 32 + row as i32 * ROW;
            for (row, (name, value)) in rows.iter().take(shown).enumerate() {
                s.text(r.x, line(row), r.w - 84, 12, s.theme.text_secondary, name);
                s.right(r.x + r.w - 84, line(row), 84, 12, s.theme.text, value);
            }
            if more > 0 && r.h >= 32 + ROW {
                s.text(r.x, line(shown), r.w, 12, s.theme.text_secondary, &tf("{} more", &[&more]));
            }
        }
    }
}
