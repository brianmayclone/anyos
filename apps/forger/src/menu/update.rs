//! Update status beside the About button. The store manages the anyOS build.
use super::{width, wrap, View, ACCENT, TEXT};
use crate::update::{self, Failure, Status};
use alloc::format;
use anyos_std::i18n::t;

/// Only a confirmed restart ends the current game.
pub(super) fn draw(v: &mut View, mut right: i32, y: i32) -> bool {
    let status = update::status();
    let mut progress = None;
    let label;
    let text = match status {
        Status::Idle => return false,
        Status::Ready => {
            let name = t("New version: restart");
            let w = width(name, 14) + 36;
            return v.button(right - w, y, w, name, true);
        }
        Status::Checking => t("Checking for updates…"),
        Status::Verifying => t("Checking the download…"),
        Status::Unpacking => t("Unpacking the update…"),
        Status::Downloading { bytes, total } => {
            let name = t("Downloading update");
            label = if let Some(size) = total.filter(|&n| n > 0) {
                let percent = (bytes.saturating_mul(100) / size).min(99) as i32;
                progress = Some(percent);
                format!("{name}  {percent}%")
            } else {
                format!("{name}  {}.{:01} MB", bytes / 1_000_000, bytes / 100_000 % 10)
            };
            &label
        }
        Status::Failed(why) => {
            let name = t("Try again");
            let w = width(name, 14) + 30;
            if v.button(right - w, y, w, name, true) {
                update::retry();
            }
            right -= w + 12;
            match why {
                Failure::Network => t("Download failed. Check your connection."),
                Failure::Verify => t("The update could not be verified."),
                Failure::Storage => t("Cannot save the update. Check free space."),
                Failure::Busy => t("Update files are in use."),
                Failure::Start => t("The update could not start."),
                Failure::Unavailable => t("Update unavailable for this system."),
            }
        }
    };
    let wide = (right - 20).clamp(120, 420);
    let lines = wrap(text, 14, wide - 24);
    let w = (lines.iter().map(|line| width(line, 14)).max().unwrap_or(0) + 24).min(wide);
    let h = 16 + 18 * lines.len() as i32;
    let (x, top) = (right - w, y + 34 - h);
    v.p.fill(x, top, w, h, 8, 0xD0101418);
    for (i, line) in lines.iter().enumerate() {
        v.p.text(x + 12, top + 7 + 18 * i as i32, 14, TEXT, line);
    }
    if let Some(percent) = progress {
        v.p.fill(x + 10, y + 29, w - 20, 3, 1, 0x55FFFFFF);
        v.p.fill(x + 10, y + 29, (w - 20) * percent / 100, 3, 1, ACCENT);
    }
    false
}
