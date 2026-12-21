//! The login tray owns keyboard and power status across the whole session.
use super::power_policy::{fill_width, level, Alerts, Level};
use super::tray::{Popup, Surface};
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

fn icon(p: PowerSources, light: bool) -> [u32; 256] {
    let mut pixels = [0; 256];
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
        for (y, (x, width)) in [
            (8, 1),
            (7, 2),
            (6, 2),
            (5, 3),
            (4, 6),
            (4, 6),
            (6, 3),
            (6, 2),
            (5, 2),
            (5, 1),
        ]
        .into_iter()
        .enumerate()
        {
            canvas.fill_rect(x - 1, y as i32 + 3, width + 2, 1, 0xff222328);
            canvas.fill_rect(x, y as i32 + 3, width, 1, 0xffffffff);
        }
    }
    pixels
}

fn paint(win: &Popup, p: PowerSources, light: bool) {
    let (bg, ink, secondary, track) = if light {
        (0xfffafafc, 0xff1d1d23, 0xff606069, 0xffe2e2e8)
    } else {
        (0xff29292c, 0xfff5f5fa, 0xffbebec8, 0xff49494f)
    };
    let mut s = win.canvas();
    s.fill(0);
    s.fill_rounded_rect_aa(0, 0, WIDTH, HEIGHT, 12, bg);
    let text = p
        .percent
        .map(|n| format!("{}%", n))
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
            if let Some(win) = Popup::open(client, WIDTH, HEIGHT, super::BORDERLESS) {
                paint(&win, p, light);
                client.present(&win);
                self.popup = Some(win);
            }
        }
    }

    pub fn update(&mut self, client: &TrayClient, light: bool, theme_changed: bool) {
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
        let next = sample.filter(|p| p.slots > 0 && p.present != Some(0));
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
                .map(|n| format!("{}% · {}", n, hint))
                .unwrap_or_else(|| hint.into());
            client.show_notification(t(title), &text, Some(&pixels), 8000);
        }
    }
}
