//! Notifications of the app on the desktop.
use super::app;
use anyos_std::{format, sys, String};
use libanyui_client as ui;

/// Notifications an app can show at once. It gets one more every few seconds.
pub(super) const MAX_NOTICES: u32 = 5;
pub(super) const NOTICE_MS: u32 = 4_000;

/// Icon of a notification from one with 128 x 128 pixels.
pub(super) fn badge(data: &[u8]) -> [u32; 256] {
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
pub(super) fn short(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return String::from(text);
    }
    let end = (0..=limit - 3).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    format!("{}…", text[..end].trim_end())
}

/// A notification of the app. The title is always its verified name, so that
/// it cannot pretend to be another one or the system.
pub(super) fn notify(text: &str) {
    let a = app();
    let now = sys::uptime_ms();
    if a.notices.0 == MAX_NOTICES {
        a.notices.1 = now;
    }
    let more = now.wrapping_sub(a.notices.1) / NOTICE_MS;
    a.notices.0 = (a.notices.0 + more).min(MAX_NOTICES);
    a.notices.1 = a.notices.1.wrapping_add(more * NOTICE_MS);
    if a.notices.0 == 0 || text.trim().is_empty() {
        return;
    }
    a.notices.0 -= 1;
    ui::show_notification(&short(&a.name, 64), &short(text.trim(), 128), a.badge.as_ref(), 5000);
}
