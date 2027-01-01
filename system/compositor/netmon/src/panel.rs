//! Compact tray surfaces. Layout and hit-testing use the same row geometry.
use crate::tray::Surface;
use crate::{
    ip, mac, net,
    wireless::{self, name, Trial, View},
    Action, Menu, Popup, ROWS, ROW_H, Y_LIST,
};
use anyos_std::{
    format,
    i18n::{t, tf},
    String,
};

#[derive(Clone, Copy)]
struct Theme {
    bg: u32,
    card: u32,
    text: u32,
    dim: u32,
    line: u32,
    accent: u32,
    over: u32,
    off: u32,
    error: u32,
}
fn palette(light: bool) -> Theme {
    if light {
        Theme {
            bg: 0xfff4f4f7,
            card: 0xffffffff,
            text: 0xff1d1d1f,
            dim: 0xff62636a,
            line: 0xffdadbe0,
            accent: 0xff007aff,
            over: 0xffddeaff,
            off: 0xffb7bac2,
            error: 0xffd70015,
        }
    } else {
        Theme {
            bg: 0xff292a2e,
            card: 0xff36373b,
            text: 0xfff5f5f7,
            dim: 0xffb4b5bc,
            line: 0xff494a50,
            accent: 0xff0a84ff,
            over: 0xff424d61,
            off: 0xff686971,
            error: 0xffff6961,
        }
    }
}
const WHITE: u32 = 0xffffffff;
const GREEN: u32 = 0xff34c759;

fn label(ap: &net::BssInfo) -> String {
    let bytes = name(ap);
    if bytes.is_empty() {
        return String::from(t("Hidden network"));
    }
    if let Ok(s) = core::str::from_utf8(bytes) {
        if !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        {
            return String::from(s);
        }
    }
    let mut s = String::from("0x");
    for byte in bytes {
        s.push_str(&format!("{:02X}", byte));
    }
    s
}
/// "Open" alone is what a button does with a file.
fn protection(ap: &net::BssInfo) -> &'static str {
    match ap.security {
        net::WifiSecurity::Open => t("Open network"),
        other => t(other.label()),
    }
}

fn fitted(surface: &Surface, mut s: String, max: u32, font: u32, size: u16) -> String {
    if surface.text_width(font, size, &s) <= max {
        return s;
    }
    let ellipsis = surface.text_width(font, size, "…");
    while !s.is_empty() && surface.text_width(font, size, &s) + ellipsis > max {
        s.pop();
    }
    s.push('…');
    s
}

// Icons in sixteenths of a pixel around their centre
fn square(v: i32) -> i32 {
    v * v
}
/// Distance to a rectangle around the centre, squared
fn beside(x: i32, y: i32, half_w: i32, half_h: i32) -> i32 {
    square((x.abs() - half_w).max(0)) + square((y.abs() - half_h).max(0))
}
/// A monitor on its stand
fn eth(s: &mut Surface, x: i32, y: i32, c: u32) {
    s.shape(x, y, 10, c, |x, y| {
        let screen = beside(x, y + 22, 88, 56);
        (square(16)..=square(38)).contains(&screen)
            || (x.abs() <= 20 && (72..=104).contains(&y))
            || beside(x, y - 108, 48, 0) <= square(11)
    });
}
fn padlock(s: &mut Surface, x: i32, y: i32, c: u32) {
    s.shape(x, y, 9, c, |x, y| {
        let shackle = (square(38)..=square(58)).contains(&(square(x) + square((-32 - y).max(0))));
        beside(x, y - 40, 60, 36) <= square(24) || (shackle && y < 0 && y > -96)
    });
}
fn gear(s: &mut Surface, x: i32, y: i32, c: u32) {
    s.shape(x, y, 10, c, |x, y| {
        let r = square(x) + square(y);
        // Four bars through the centre make eight teeth.
        let diagonal = |v: i32| v.abs() * 5 <= 26 * 7;
        let tooth = x.abs() <= 26 || y.abs() <= 26 || diagonal(x + y) || diagonal(x - y);
        r >= square(44) && (r <= square(96) || (tooth && r <= square(128)))
    });
}
/// A radar screen: circle, sweep towards the upper right, and a target
fn sonar(s: &mut Surface, x: i32, y: i32, c: u32) {
    s.shape(x, y, 10, c, |x, y| {
        let r = square(x) + square(y);
        let ring = (square(108)..=square(128)).contains(&r);
        let inner = (square(56)..=square(74)).contains(&r) && !(x > 0 && y < 0);
        let sweep = x >= 0 && y <= 0 && (x + y).abs() <= 14 && r <= square(118);
        ring || inner || sweep || r <= square(20)
    });
}
/// Waves over a dot. `y` is the centre of the dot.
fn signal(s: &mut Surface, x: i32, y: i32, c: u32, muted: u32, bars: u8) {
    for n in 0..4u8 {
        let color = if bars > n { c } else { muted };
        s.shape(x, y, 14, color, |x, y| {
            if n == 0 {
                return square(x) + square(y) <= square(27);
            }
            // Arcs of a quarter circle with round ends
            let radius = 12 + 60 * n as i32;
            let end = radius * 181 / 256;
            let reach = square(x) + square(y);
            (-y >= x.abs() && (square(radius - 16)..=square(radius + 16)).contains(&reach))
                || square(x.abs() - end) + square(y + end) <= square(16)
        });
    }
}

pub(super) fn icon_state(m: &Menu) -> (crate::status::Link, u32) {
    let link = crate::status::select(
        m.wifi.available && m.wifi.status.connected,
        m.via_wifi,
        m.via_wifi || m.lans.iter().any(crate::up),
    );
    (link, palette(m.light).text)
}

struct Panel<'a> {
    s: Surface<'a>,
    p: Theme,
    m: &'a Menu,
}
impl Panel<'_> {
    /// Text as it is, such as the name of a network. The other functions
    /// translate what they draw.
    fn text(&self, x: i32, y: i32, c: u32, font: u32, size: u16, text: &str) {
        self.s.text(x, y, c, font, size, text);
    }
    fn right(&self, x: i32, y: i32, c: u32, text: &str) {
        let text = t(text);
        self.text(x - self.s.text_width(0, 12, text) as i32, y, c, 0, 12, text);
    }
    fn title(&self, x: i32, y: i32, text: &str) {
        self.text(x, y, self.p.text, 1, 16, t(text));
    }
    fn problem(&mut self, x: i32, y: i32, right: i32, text: &str) {
        // Up to two lines around the place of a single one
        let (text, width) = (t(text), (right - x - 20) as u32);
        let fits = |line: &str| self.s.text_width(0, 12, line) <= width;
        let split = text.match_indices(' ').map(|(at, _)| at).take_while(|at| fits(&text[..*at])).last();
        let lines = match split {
            Some(at) if !fits(text) => [&text[..at], &text[at + 1..]],
            _ => [text, ""],
        };
        self.s.shape(x + 7, y + 7, crate::marks::REACH, self.p.error, crate::marks::failed);
        let y = if lines[1].is_empty() { y } else { y - 7 };
        for (n, line) in lines.into_iter().enumerate() {
            let line = fitted(&self.s, String::from(line), width, 0, 12);
            self.text(x + 20, y + 15 * n as i32, self.p.text, 0, 12, &line);
        }
    }
    fn hint(&self, x: i32, y: i32, text: &str) {
        let text = fitted(&self.s, String::from(t(text)), (304 - x) as u32, 0, 12);
        self.text(x, y, self.p.dim, 0, 12, &text);
    }
    fn card(&mut self, y: i32, h: u32, hover: bool) {
        self.s.fill_rounded_rect_aa(
            16,
            y,
            288,
            h,
            11,
            if hover { self.p.over } else { self.p.card },
        );
    }
    fn toggle(&mut self, y: i32, on: bool) {
        self.s.fill_rounded_rect_aa(
            256,
            y,
            38,
            22,
            11,
            if on { self.p.accent } else { self.p.off },
        );
        self.s
            .fill_circle_aa(if on { 283 } else { 267 }, y + 11, 9, WHITE);
    }
    fn button(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        action: Action,
        text: &str,
        primary: bool,
        enabled: bool,
    ) {
        let hover = self.m.hover == action && enabled;
        let bg = if !enabled {
            self.p.card
        } else if primary {
            if hover {
                0xff146ce3
            } else {
                self.p.accent
            }
        } else if hover {
            self.p.over
        } else {
            self.p.card
        };
        let fg = if !enabled {
            self.p.dim
        } else if primary {
            WHITE
        } else {
            self.p.text
        };
        self.s.fill_rounded_rect_aa(x, y, w, 32, 8, bg);
        let text = t(text);
        self.text(
            x + (w as i32 - self.s.text_width(0, 13, text) as i32) / 2,
            y + 7,
            fg,
            0,
            13,
            text,
        );
    }
    fn header(&self, name: &str) {
        let back = format!("‹  {}", t("Back"));
        self.text(18, 16, self.p.accent, 0, 13, &back);
        let x = 94.max(18 + self.s.text_width(0, 13, &back) as i32 + 18);
        self.title(x, 14, name);
    }
    fn pair(&self, y: i32, key: &str, value: &str) {
        self.hint(28, y, key);
        self.right(290, y, self.p.text, value);
    }

    fn ethernet(&mut self, info: &net::Adapter) {
        let many = self.m.lans.len() > 1;
        self.header(if many { &info.name } else { "Ethernet" });
        self.card(48, 132, false);
        for (i, (k, v)) in [
            ("IP address", ip(info.ip)),
            ("Subnet mask", ip(info.mask)),
            ("Router", ip(info.gateway)),
            ("DNS server", ip(info.dns)),
            ("MAC address", mac(info.mac)),
        ]
        .iter()
        .enumerate()
        {
            self.pair(56 + i as i32 * 24, k, v);
        }
        let title = if self.m.dhcp.is_some() {
            "Renewing…"
        } else {
            "Renew DHCP lease"
        };
        self.button(
            16,
            190,
            154,
            Action::Renew,
            title,
            true,
            self.m.dhcp.is_none() && crate::up(info),
        );
        if self.m.dhcp.is_none() {
            self.right(302, 199, self.p.dim, self.m.renewal);
        }
    }

    fn list(&mut self) {
        let w = &self.m.wifi;
        let p = self.p;
        self.title(18, 14, "Network");
        let active = icon_state(self.m).0 != crate::status::Link::Offline;
        let state = t(if active { "Connected" } else { "Offline" });
        let start = 302 - self.s.text_width(0, 12, state) as i32;
        self.text(start, 17, p.dim, 0, 12, state);
        let x = start - 10;
        self.s
            .fill_circle_aa(x, 24, 4, if active { GREEN } else { p.off });
        let hot = self.m.hover == Action::Sonar;
        self.s
            .fill_rounded_rect_aa(134, 12, 24, 24, 12, if hot { p.over } else { p.card });
        sonar(&mut self.s, 146, 24, if hot { p.text } else { p.dim });
        let gh = self.m.hover == Action::Gear;
        self.s
            .fill_rounded_rect_aa(164, 12, 24, 24, 12, if gh { p.over } else { p.card });
        let gc = if gh { p.text } else { p.dim };
        gear(&mut self.s, 176, 24, gc);
        if self.m.lans.is_empty() {
            self.wired(46, "Ethernet", None, 0);
        }
        for (row, lan) in self.m.lans.iter().enumerate() {
            let name = match self.m.lans.len() {
                1 => String::from("Ethernet"),
                _ => format!("Ethernet {}", row + 1),
            };
            self.wired(46 + row as i32 * crate::LAN_H, &name, Some(lan), row);
        }
    }
    fn wired(&mut self, y: i32, name: &str, lan: Option<&net::Adapter>, row: usize) {
        let p = self.p;
        self.card(y, 64, self.m.hover == Action::Lan(row) && lan.is_some());
        let up = lan.is_some_and(crate::up);
        self.s
            .fill_circle_aa(48, y + 32, 19, if up { p.accent } else { p.off });
        eth(&mut self.s, 48, y + 32, WHITE);
        self.text(78, y + 11, p.text, 1, 14, name);
        let Some(lan) = lan else { return self.hint(78, y + 33, "No adapter") };
        let ip_text = ip(lan.ip);
        let status = if !lan.enabled {
            "Off"
        } else if !lan.link {
            "Cable disconnected"
        } else if lan.ip == [0; 4] {
            "Waiting for IP address"
        } else {
            &ip_text
        };
        self.hint(78, y + 33, status);
        self.text(222, y + 20, p.dim, 0, 18, "›");
        self.toggle(y + 21, lan.enabled);
    }

    /// Drawn as if there were one wired adapter above
    fn wireless(&mut self) {
        let w = &self.m.wifi;
        let p = self.p;
        self.title(18, 126, "Wi-Fi");
        if !w.available {
            self.right(302, 129, p.dim, "Unavailable");
            self.card(159, 62, self.m.hover == Action::Driver);
            signal(&mut self.s, 46, 195, p.dim, p.dim, 4);
            self.text(
                70,
                170,
                p.text,
                1,
                13,
                t(if w.detected {
                    "Adapter detected"
                } else {
                    "No Wi-Fi adapter"
                }),
            );
            self.hint(
                70,
                191,
                match w.offer {
                    Some((_, Trial::Available)) => "Try the driver of anyOS",
                    Some((_, Trial::Pending)) => "Driver test at the next restart",
                    Some((_, Trial::Selected)) => "The driver of anyOS did not start",
                    None if w.detected => "Radio driver is not ready",
                    None => "Connect a compatible adapter",
                },
            );
            if w.offer.is_some() {
                self.text(286, 180, p.dim, 0, 18, "›");
            }
            return;
        }
        self.toggle(126, w.enabled);
        if !w.enabled {
            self.hint(18, 168, "Wi-Fi is off");
            return;
        }
        self.hint(
            18,
            164,
            if w.status.connected {
                "Networks"
            } else {
                "Available networks"
            },
        );
        let action = match w.status.state {
            net::WifiState::Scanning => "Scanning…",
            net::WifiState::Associating | net::WifiState::Authenticating => "Joining…",
            net::WifiState::Connected => "Connected",
            _ => "Refresh",
        };
        self.right(
            301,
            164,
            if self.m.hover == Action::Refresh {
                p.text
            } else {
                p.accent
            },
            action,
        );
        if w.networks.is_empty() {
            self.card(Y_LIST, 58, false);
            self.hint(
                31,
                Y_LIST + 20,
                if w.status.state == net::WifiState::Scanning {
                    "Searching for networks…"
                } else {
                    "No networks found"
                },
            );
            return;
        }
        let count = (w.networks.len() - w.offset).min(ROWS);
        self.card(Y_LIST, count as u32 * ROW_H as u32, false);
        for (i, ap) in w.networks.iter().skip(w.offset).take(ROWS).enumerate() {
            let y = Y_LIST + i as i32 * ROW_H;
            let selected = w.current(ap);
            if i > 0 {
                self.s.fill_rect(59, y, 229, 1, p.line);
            }
            if self.m.hover == Action::Select(w.offset + i) {
                self.s
                    .fill_rounded_rect_aa(19, y + 2, 282, ROW_H as u32 - 4, 9, p.over);
            }
            if selected {
                self.s.fill_circle_aa(40, y + 19, 14, p.accent);
            }
            let bars = match ap.rssi {
                i8::MIN => 0,
                ..=-78 => 1,
                ..=-68 => 2,
                ..=-58 => 3,
                _ => 4,
            };
            signal(
                &mut self.s,
                40,
                y + 25,
                if selected { WHITE } else { p.text },
                if selected { 0xff81c4ff } else { p.off },
                bars,
            );
            let name = fitted(&self.s, label(ap), 164, 0, 13);
            self.text(62, y + 4, p.text, 0, 13, &name);
            self.text(62, y + 21, p.dim, 0, 11, protection(ap));
            if selected {
                self.right(289, y + 11, p.accent, "Joined");
            } else if w.known(ap) {
                self.right(289, y + 11, p.dim, "Known");
            } else if !matches!(
                ap.security,
                net::WifiSecurity::Open | net::WifiSecurity::Owe
            ) {
                padlock(&mut self.s, 282, y + 19, p.dim);
            }
        }
        if !w.message.is_empty() {
            // Next to the arrows
            self.problem(18, 386, if w.networks.len() > ROWS { 240 } else { 304 }, w.message);
        } else if w.networks.len() > ROWS {
            self.hint(
                18,
                386,
                &tf(
                    "{}–{} of {}",
                    &[&(1 + w.offset), &(w.offset + count), &w.networks.len()],
                ),
            );
        }
        if w.offset > 0 {
            self.text(249, 381, p.accent, 0, 18, "‹");
        }
        if w.offset + ROWS < w.networks.len() {
            self.text(283, 381, p.accent, 0, 18, "›");
        }
    }

    fn network(&mut self, ap: &net::BssInfo) {
        let w = &self.m.wifi;
        self.header("Wi-Fi");
        self.card(50, 62, false);
        self.s.fill_circle_aa(46, 81, 18, self.p.accent);
        signal(&mut self.s, 46, 86, WHITE, WHITE, 4);
        self.text(
            76,
            60,
            self.p.text,
            1,
            14,
            &fitted(&self.s, label(ap), 211, 1, 14),
        );
        self.hint(76, 82, protection(ap));
        let capable = wireless::wifi_supports(ap.security) && !name(ap).is_empty();
        let mut valid = capable;
        let mut button = "Join";
        if let View::Prompt { key, remember, .. } = &w.view {
            self.s
                .fill_rounded_rect_aa(16, 126, 288, 38, 9, self.p.card);
            self.s
                .draw_rounded_rect_aa(16, 126, 288, 38, 9, self.p.accent);
            let n = core::str::from_utf8(key.value())
                .unwrap_or("")
                .chars()
                .count();
            valid &= ap.security.accepts(key.value());
            if n == 0 {
                self.hint(29, 137, "Password");
            }
            for i in 0..n.min(29) as i32 {
                self.s.fill_circle_aa(31 + 9 * i, 145, 2, self.p.text);
            }
            if self.m.caret {
                self.s
                    .fill_rect(27 + n.min(29) as i32 * 9, 137, 1, 16, self.p.accent);
            }
            self.text(18, 179, self.p.text, 0, 13, t("Connect automatically"));
            self.toggle(177, *remember);
            if w.message.is_empty() && !ap.security.accepts(b"a") {
                self.hint(18, 207, "The password has at least 8 characters.");
            }
        } else {
            self.card(126, 70, false);
            self.pair(137, "Channel", &format!("{}", ap.channel));
            self.pair(164, "BSSID", &mac(ap.bssid));
            if w.current(ap) {
                button = "Disconnect";
                valid = true;
            } else if !capable && w.message.is_empty() {
                self.problem(18, 207, 304, wireless::unsupported(ap.security));
            } else if ap.security == net::WifiSecurity::Open {
                self.hint(18, 207, "Open network · no encryption");
            }
        }
        if !w.message.is_empty() {
            self.problem(18, 207, 304, w.message);
        }
        self.button(16, 236, 117, Action::Back, "Cancel", false, true);
        self.button(144, 236, 160, Action::Join, button, true, valid);
        if w.known(ap) {
            self.button(
                16,
                282,
                288,
                Action::Forget,
                "Forget this network",
                false,
                true,
            );
        }
    }
}

pub(super) fn draw(win: &Popup, m: &Menu) {
    let mut t = Panel {
        s: win.panel(m.light),
        p: palette(m.light),
        m,
    };
    if let Some(info) = m.detail() {
        t.ethernet(info);
    } else {
        match &m.wifi.view {
            View::List => {
                t.list();
                let below = t.s.below(m.extra());
                Panel { s: below, p: t.p, m }.wireless();
            }
            View::Prompt { ap, .. } | View::Details(ap) => t.network(ap),
        }
    }
}
