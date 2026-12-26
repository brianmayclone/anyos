//! Notifications of the app on the desktop.
use anyos_std::{format, sys, String};
use libanyui_client as ui;

/// Notifications an app can show at once. It gets one more every few seconds.
const MAX_NOTICES: u32 = 5;
const NOTICE_MS: u32 = 4_000;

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

/// How many notifications an app may still show.
pub struct Notices {
    left: u32,
    /// Since when it waits for one more.
    since: u32,
}

impl Notices {
    pub const fn new() -> Self {
        Self { left: MAX_NOTICES, since: 0 }
    }

    /// Show one. The title is always the verified name of the app, so that it
    /// cannot pretend to be another one or the system.
    pub fn show(&mut self, name: &str, badge: Option<&[u32; 256]>, text: &str) {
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
        ui::show_notification(&short(name, 64), &short(text.trim(), 128), badge, 5000);
    }
}
