//! Notifications of the app on the desktop.
use super::{text, word};
use anyos_std::{format, sys, String, Vec};
use libanyui_client as ui;

/// Notifications an app can show at once. It gets one more every few seconds.
const MAX_NOTICES: u32 = 5;
const NOTICE_MS: u32 = 4_000;
pub const SHOWN_MS: u32 = 5_000;

/// Icon of a notification from one with 128 x 128 pixels.
pub fn badge(data: &[u8]) -> [u32; 256] {
    core::array::from_fn(|i| {
        let (x, y) = (i % 16 * 8, i / 16 * 8);
        let mut sum = [0u32; 4];
        for at in (0..64).map(|p| ((y + p / 8) * 128 + x + p % 8) * 4) {
            let alpha = data[at + 3] as u32;
            for c in 0..3 {
                sum[c] += data[at + c] as u32 * alpha;
            }
            sum[3] += alpha;
        }
        let color = |c: usize| sum[c] / sum[3].max(1);
        (sum[3] / 64) << 24 | color(2) << 16 | color(1) << 8 | color(0)
    })
}

/// The beginning of a text in at most `limit` bytes.
fn short(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return String::from(text);
    }
    let end = (0..=limit - 3).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    format!("{}…", text[..end].trim_end())
}

/// Starts an app with what one of its notifications stands for.
pub const NOTICE: &str = "--notice ";

/// Notifications of the app that are shown, and how many more it may show.
pub struct Notices {
    shown: Option<ui::Notifications>,
    /// Numbers of the desktop and of the app.
    numbers: Vec<(u32, u32)>,
    left: u32,
    /// Since when it waits for one more.
    since: u32,
}

impl Notices {
    pub const fn new() -> Self {
        Self { shown: None, numbers: Vec::new(), left: MAX_NOTICES, since: 0 }
    }

    /// Show one. The title is always the verified name of the app, so that it
    /// cannot pretend to be another one or the system. `data` is the number of
    /// the notification in the app and its text.
    pub fn show(&mut self, name: &str, badge: Option<&[u32; 256]>, data: &[u8]) {
        let Some(number) = word(data, 0) else { return };
        let text = text(&data[4..], 200);
        let now = sys::uptime_ms();
        if self.left == MAX_NOTICES {
            self.since = now;
        }
        let more = now.wrapping_sub(self.since) / NOTICE_MS;
        self.left = (self.left + more).min(MAX_NOTICES);
        self.since = self.since.wrapping_add(more * NOTICE_MS);
        if self.left == 0 || text.trim().is_empty() {
            return;
        }
        self.left -= 1;
        let shown = self.shown.get_or_insert_with(ui::Notifications::new);
        let own = shown.show(&short(name, 64), &short(text.trim(), 128), badge, SHOWN_MS);
        if self.numbers.len() == 16 {
            self.numbers.remove(0);
        }
        self.numbers.push((own, number));
    }

    /// The number in the app of a notification the user has clicked on.
    pub fn clicked(&mut self) -> Option<u32> {
        let own = self.shown.as_mut()?.clicked()?;
        let at = self.numbers.iter().position(|(n, _)| *n == own)?;
        Some(self.numbers.remove(at).1)
    }
}
