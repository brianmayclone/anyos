//! The login tray owns keyboard and power status across the whole session.
use super::power_policy::{fill_width, level, tray_sample, Alerts, Level};
use super::tray::{small_icon, Popup, Surface};
use anyos_std::{
    format,
    i18n::t,
    sys::{self, PowerSources},
};
use libcompositor_client::TrayClient;

pub const ICON: u32 = 2;
const WIDTH: u32 = 252;
const HEIGHT: u32 = 110;
const GREEN: u32 = 0xff32c976;

fn color(p: PowerSources, ink: u32) -> u32 {
    match level(p) {
        Level::Critical => 0xffff514a,
        Level::Low => 0xffffae35,
        Level::Normal if p.state.is_some_and(|s| s & 2 != 0) => GREEN,
        Level::Normal => ink,
    }
}

/// A bolt around the centre of the icon, wider by `edge` on all sides. The unit
/// is a sixteenth of a logical pixel. Each half is the inside of three lines.
fn bolt(x: i32, y: i32, edge: i32) -> bool {
    let half = |x: i32, y: i32| {
        [(16, -80, -56, 12), (-56, 12, 16, 12), (16, 12, 16, -80)]
            .iter()
            .all(|&(ax, ay, bx, by)| {
                let (dx, dy) = ((bx - ax) as i64, (by - ay) as i64);
                let side = dx * (y - ay) as i64 - dy * (x - ax) as i64;
                // Outside by at most `edge`
                side <= 0 || side * side <= (edge * edge) as i64 * (dx * dx + dy * dy)
            })
    };
    half(x, y) || half(-x, -y)
}

fn icon(p: PowerSources, light: bool) -> super::tray::Icon {
    let mut pixels = [0; 48 * 48];
    let mut canvas = Surface::icon(&mut pixels);
    let ink = if light { 0xff25252d } else { 0xfff7f7fc };
    let tint = color(p, ink);
    canvas.draw_rounded_rect_aa(0, 3, 14, 10, 2, tint);
    canvas.fill_rounded_rect_aa(14, 6, 2, 4, 1, ink);
    if let Some(percent) = p.percent {
        let width = fill_width(percent);
        if width != 0 {
            canvas.fill_rounded_rect_aa(2, 5, width, 6, 1, tint);
        }
    } else {
        canvas.fill_rect(4, 7, 6, 2, ink);
    }
    if p.plugged_in == Some(true) || p.state.is_some_and(|s| s & 2 != 0) {
        // Contrast against both the charge fill and the translucent menu bar.
        canvas.shape(8, 8, 8, 0xff222328, |x, y| bolt(x, y, 16));
        canvas.shape(8, 8, 8, 0xffffffff, |x, y| bolt(x, y, 0));
    }
    pixels
}

fn paint(win: &Popup, p: PowerSources, light: bool) {
    let (ink, secondary, track) = if light {
        (0xff1d1d23, 0xff606069, 0xffe2e2e8)
    } else {
        (0xfff5f5fa, 0xffbebec8, 0xff49494f)
    };
    let mut s = win.panel(light);
    let text = p
        .percent
        .map(|n| format!("{} %", n))
        .unwrap_or_else(|| "—".into());
    s.text(16, 13, ink, 1, 16, t("Battery"));
    s.text(
        236 - s.text_width(1, 16, &text) as i32,
        13,
        ink,
        1,
        16,
        &text,
    );
    s.fill_rounded_rect_aa(16, 40, 220, 6, 3, track);
    if let Some(percent) = p.percent {
        let width = (220 * percent + 50) / 100;
        if width > 0 {
            s.fill_rounded_rect_aa(16, 40, width, 6, (width / 2).min(3) as i32, color(p, GREEN));
        }
    }
    let status = match p.state {
        Some(n) if n & 4 != 0 => "Critical",
        Some(2) => "Charging",
        Some(1) => "Discharging",
        Some(0) if p.percent == Some(100) => "Fully charged",
        Some(0) => "Not charging",
        _ => "Unknown",
    };
    s.text(16, 56, ink, 0, 14, t(status));
    let source = match p.plugged_in {
        Some(true) => "Connected",
        Some(false) => "Disconnected",
        None => "Unknown",
    };
    s.text(
        16,
        79,
        secondary,
        0,
        13,
        &format!("{}: {}", t("Power adapter"), t(source)),
    );
}

#[derive(Default)]
pub struct Monitor {
    latest: Option<PowerSources>,
    last_poll: Option<u32>,
    alerts: Alerts,
    session: Option<u32>,
    popup: Option<Popup>,
}

impl Monitor {
    pub fn close(&mut self, client: &TrayClient) {
        if let Some(win) = self.popup.take() {
            client.destroy_window(&win);
        }
    }

    pub fn dismiss(&mut self, client: &TrayClient, id: u32) {
        if self.popup.as_ref().is_some_and(|win| win.id == id) {
            self.close(client);
        }
    }

    pub fn toggle(&mut self, client: &TrayClient, light: bool) {
        if self.popup.is_some() {
            self.close(client);
        } else if let Some(p) = self.latest {
            if let Some(win) = Popup::open(client, WIDTH, HEIGHT) {
                paint(&win, p, light);
                client.present(&win);
                self.popup = Some(win);
            }
        }
    }

    pub fn update(&mut self, client: &TrayClient, light: bool, theme_changed: bool) {
        if let (Some(win), Some(p)) = (&mut self.popup, self.latest) {
            if win.rescale(client) {
                paint(win, p, light);
                client.present(win);
            }
        }
        let now = sys::uptime_ms();
        if !theme_changed && self.last_poll.is_some_and(|t| now.wrapping_sub(t) < 2000) {
            return;
        }
        self.last_poll = Some(now);
        let sample = sys::power_sources();
        // This service also runs on the login screen, before notifyd starts.
        // Wait one poll after sign-in before consuming the first alert.
        let session = anyos_std::process::desktop_session();
        let alert = if session != self.session {
            self.session = session;
            self.alerts = Alerts::default();
            None
        } else {
            session.and(sample).and_then(|p| self.alerts.update(p))
        };
        let next = tray_sample(self.latest, sample);
        if !theme_changed && self.latest == next && alert.is_none() {
            return;
        }
        let visible = self.latest.is_some();
        self.latest = next;
        let Some(p) = next else {
            if visible {
                self.close(client);
                client.remove_icon(ICON);
            }
            return;
        };
        let pixels = icon(p, light);
        client.set_icon(ICON, &pixels);
        if let Some(win) = &self.popup {
            paint(win, p, light);
            client.present(win);
        }
        if let Some(severity) = alert {
            let title = if severity == Level::Critical {
                "Battery critically low"
            } else {
                "Low battery"
            };
            let hint = t(if p.plugged_in == Some(true) {
                "Check the power adapter."
            } else {
                "Connect the power adapter."
            });
            let text = p
                .percent
                .map(|n| format!("{} % · {}", n, hint))
                .unwrap_or_else(|| hint.into());
            client.show_notification(t(title), &text, Some(&small_icon(&pixels)), 8000);
        }
    }
}
