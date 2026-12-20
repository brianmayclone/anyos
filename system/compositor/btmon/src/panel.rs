use super::{Action, Monitor, Popup, State, WIDTH};
use crate::tray::Surface;
use anyos_std::{format, String};

struct Palette {
    bg: u32,
    card: u32,
    text: u32,
    dim: u32,
    edge: u32,
    accent: u32,
    tint: u32,
}

fn palette(light: bool) -> Palette {
    if light {
        Palette {
            bg: 0xFFF4F4F7,
            card: 0xFFFFFFFF,
            text: 0xFF1D1D1F,
            dim: 0xFF62636A,
            edge: 0xFFDADBE0,
            accent: 0xFF007AFF,
            tint: 0xFFDFEDFF,
        }
    } else {
        Palette {
            bg: 0xFF292A2E,
            card: 0xFF36373B,
            text: 0xFFF5F5F7,
            dim: 0xFFB4B5BC,
            edge: 0xFF494A50,
            accent: 0xFF0A84FF,
            tint: 0xFF224975,
        }
    }
}

// Coverage-sampled Bluetooth mark. The same geometry is used in the menu
// bar and on the colored disc in the panel. Coordinates are in 1/8 pixels.
fn mark(color: u32) -> [u32; 256] {
    let path = [(32, 33), (95, 91), (61, 115), (61, 13), (95, 37), (32, 95)];
    let mut pixels = [0; 256];
    for y in 0..16 {
        for x in 0..16 {
            let mut coverage = 0;
            for dy in [1, 3, 5, 7] {
                for dx in [1, 3, 5, 7] {
                    let px = x * 8 + dx;
                    let py = y * 8 + dy;
                    let inside = path.windows(2).any(|line| {
                        let (ax, ay) = line[0];
                        let vx = line[1].0 - ax;
                        let vy = line[1].1 - ay;
                        let norm = vx * vx + vy * vy;
                        let dot = ((px - ax) * vx + (py - ay) * vy).clamp(0, norm);
                        let ex = px - ax - vx * dot / norm;
                        let ey = py - ay - vy * dot / norm;
                        ex * ex + ey * ey <= 42
                    });
                    coverage += inside as u32;
                }
            }
            pixels[(y * 16 + x) as usize] =
                (color & 0xFFFFFF) | (((color >> 24) * coverage / 16) << 24);
        }
    }
    pixels
}

pub(super) fn icon(model: &Monitor) -> [u32; 256] {
    let colors = palette(model.light);
    let color = match model.status {
        Some(State::Inquiring | State::StartingInquiry) => colors.accent,
        Some(State::Failed) => 0xFFFF9F0A,
        _ if model.available() => colors.text,
        _ => colors.dim,
    };
    mark(color)
}

fn label(s: &Surface, x: i32, center: i32, color: u32, bold: bool, size: u16, text: &str) {
    let id = bold as u32;
    let h = s.line_height(id, size);
    s.text(x, center - h / 2, color, id, size, text);
}

fn centered(s: &Surface, cx: i32, y: i32, color: u32, bold: bool, size: u16, text: &str) {
    let width = s.text_width(bold as u32, size, text) as i32;
    label(s, cx - width / 2, y, color, bold, size, text);
}

fn fit_name(s: &Surface, name: &str) -> String {
    let mut clean: String = name
        .chars()
        .filter(|ch| !ch.is_control())
        .take(48)
        .collect();
    if s.text_width(0, 13, &clean) > 166 {
        while !clean.is_empty() && s.text_width(0, 13, &clean) > 150 {
            clean.pop();
        }
        clean.push_str("...");
    }
    clean
}

// Rounded geometry in logical coordinates, rasterized at the panel's DPI.
fn symbol(s: &mut Surface, x: i32, y: i32, kind: &str, color: u32, base: u32) {
    match kind {
        "Keyboard" | "Keyboard and mouse" => {
            s.draw_rounded_rect_aa(x - 10, y - 7, 20, 14, 3, color);
            for row in 0..2 {
                for col in 0..4 {
                    s.fill_rounded_rect_aa(x - 7 + 4 * col, y - 4 + 3 * row, 2, 2, 1, color);
                }
            }
            s.fill_rounded_rect_aa(x - 5, y + 2, 10, 2, 1, color);
        }
        "Mouse" => {
            s.fill_rounded_rect_aa(x - 7, y - 10, 14, 20, 7, color);
            s.fill_rounded_rect_aa(x - 5, y - 8, 10, 16, 5, base);
            s.fill_rounded_rect_aa(x - 1, y - 6, 2, 6, 1, color);
        }
        "Headset" | "Headphones" => {
            s.fill_circle_aa(x, y, 9, color);
            s.fill_circle_aa(x, y, 7, base);
            s.fill_rect(x - 10, y + 1, 20, 10, base);
            for dx in [-9, 5] {
                s.fill_rounded_rect_aa(x + dx, y - 1, 4, 9, 2, color)
            }
            if kind == "Headset" {
                s.fill_rounded_rect_aa(x, y + 7, 7, 2, 1, color);
            }
        }
        "Phone" => {
            s.draw_rounded_rect_aa(x - 6, y - 10, 12, 20, 3, color);
            s.fill_rounded_rect_aa(x - 2, y + 6, 4, 1, 1, color);
        }
        "Computer" => {
            s.draw_rounded_rect_aa(x - 10, y - 8, 20, 14, 3, color);
            s.fill_rect(x - 1, y + 5, 2, 3, color);
            s.fill_rounded_rect_aa(x - 5, y + 8, 10, 2, 1, color);
        }
        "Speaker" => {
            s.draw_rounded_rect_aa(x - 7, y - 10, 14, 20, 3, color);
            s.draw_circle_aa(x, y + 3, 4, color);
            s.fill_circle_aa(x, y - 5, 1, color);
        }
        _ => {
            for (i, pixel) in mark(color).into_iter().enumerate() {
                if pixel >> 24 != 0 {
                    s.put_pixel(x - 8 + (i % 16) as i32, y - 8 + (i / 16) as i32, pixel)
                }
            }
        }
    }
}

fn status(model: &Monitor) -> &'static str {
    if let Some(p) = model.pairing {
        if model.bonds.failed {
            return "Could not save this device";
        }
        return match p.phase() {
            9 if model.bonds.get(p.address()).is_some() => {
                model.selected.as_ref().map_or("Input", |d| d.kind())
            }
            10 => "Audio",
            11 => "Stereo · 48 kHz · SBC",
            6 => "Encrypted link only",
            9 => "This session only",
            8 => "Disconnecting…",
            _ => "Pairing",
        };
    }
    if model.error {
        return "Request failed";
    }
    match model.status {
        Some(State::Ready) => "Ready",
        Some(State::Resetting | State::ReadingAddress) => "Initializing...",
        Some(State::StartingInquiry | State::Inquiring) => "Searching...",
        Some(State::Cancelling) => "Stopping...",
        Some(State::Failed) => "Controller error",
        Some(State::InquiryFailed) => "Search failed",
        Some(State::Detached) => "Unavailable",
        None => "Status unavailable",
    }
}

fn empty(model: &Monitor) -> (&'static str, &'static str) {
    match model.status {
        Some(State::Ready) if model.searched => {
            ("No devices found", "Make sure the device is discoverable.")
        }
        Some(State::Ready) => ("Find nearby devices", "Select Search to start discovery."),
        Some(State::Inquiring | State::StartingInquiry) => {
            ("Looking for devices", "Keep nearby devices discoverable.")
        }
        Some(State::Cancelling) => ("Stopping discovery", "Waiting for the adapter."),
        Some(State::InquiryFailed) => ("Discovery failed", "Select Search to try again."),
        Some(State::Failed) => (
            "Adapter not responding",
            "Unplug the adapter and reconnect it.",
        ),
        Some(State::Resetting | State::ReadingAddress) => {
            ("Preparing Bluetooth", "Waiting for the adapter.")
        }
        Some(State::Detached) => ("No supported adapter", "Connect a compatible USB adapter."),
        None => ("Status unavailable", "Bluetooth status could not be read."),
    }
}

pub(super) fn draw(win: &Popup, model: &Monitor) {
    let c = palette(model.light);
    let mut s = win.canvas();
    s.fill(0);
    s.fill_rounded_rect_aa(0, 0, WIDTH, win.height, 14, c.edge);
    s.fill_rounded_rect_aa(1, 1, WIDTH - 2, win.height - 2, 13, c.bg);
    s.fill_circle_aa(
        34,
        33,
        18,
        if model.available() { c.accent } else { c.edge },
    );
    let rune = mark(if model.available() { 0xFFFFFFFF } else { c.dim });
    for (i, pixel) in rune.into_iter().enumerate() {
        if pixel >> 24 != 0 {
            s.put_pixel(26 + (i % 16) as i32, 25 + (i / 16) as i32, pixel);
        }
    }
    label(&s, 64, 24, c.text, true, 16, "Bluetooth");
    label(&s, 64, 44, c.dim, false, 12, status(model));
    if let Some(action) = model.action() {
        let color = if model.pressed == Some(action) {
            0xFF005DC6
        } else if model.hover == Some(action) {
            0xFF006BE2
        } else {
            c.accent
        };
        s.fill_rounded_rect_aa(218, 18, 86, 30, 15, color);
        centered(
            &s,
            261,
            33,
            0xFFFFFFFF,
            true,
            13,
            if action == Action::Stop {
                "Stop"
            } else {
                "Search"
            },
        );
    }
    s.fill_rect(16, 60, 288, 1, c.edge);
    let footer = win.height as i32 - 25;
    s.fill_rect(16, footer - 21, 288, 1, c.edge);
    if model.hover == Some(Action::Settings) {
        s.fill_rounded_rect_aa(10, footer - 16, 300, 32, 8, c.tint)
    }
    label(&s, 20, footer, c.text, false, 13, "Bluetooth Settings…");
    for i in -4i32..=4 {
        s.fill_rect(295 - i.abs(), footer + i, 2, 1, c.dim)
    }
    if let Some(device) = &model.candidate {
        let name = fit_name(&s, &device.display_name());
        let x = (WIDTH as i32 - s.text_width(0, 13, &name) as i32 - 28) / 2;
        symbol(&mut s, x + 10, 81, device.kind(), c.accent, c.bg);
        label(&s, x + 28, 81, c.text, false, 13, &name);
        centered(&s, 160, 110, c.text, true, 14, "Switch Bluetooth devices?");
        centered(
            &s,
            160,
            136,
            c.dim,
            false,
            12,
            "Only one device can be active at a time.",
        );
        let current = model
            .selected
            .as_ref()
            .map(|d| fit_name(&s, &d.display_name()))
            .unwrap_or_else(|| "Current device".into());
        centered(
            &s,
            160,
            154,
            c.dim,
            false,
            12,
            &format!("{} will disconnect.", current),
        );
        for (x, yes, title) in [(16, false, "Cancel"), (166, true, "Switch")] {
            let action = Some(Action::Switch(yes));
            let color = if model.pressed == action {
                c.edge
            } else if yes {
                c.accent
            } else if model.hover == action {
                c.edge
            } else {
                c.tint
            };
            s.fill_rounded_rect_aa(x, 184, 134, 34, 17, color);
            centered(
                &s,
                x + 67,
                201,
                if yes { 0xffffffff } else { c.text },
                true,
                13,
                title,
            );
        }
        return;
    }
    if let Some(p) = model.prompt() {
        if let Some(device) = &model.selected {
            let name = fit_name(&s, &device.display_name());
            let x = (WIDTH as i32 - s.text_width(0, 13, &name) as i32 - 28) / 2;
            symbol(&mut s, x + 10, 81, device.kind(), c.accent, c.bg);
            label(&s, x + 28, 81, c.text, false, 13, &name);
        }
        let (title, detail) = match p.phase() {
            1 => ("Connecting…", "Waiting for the device"),
            2 => ("Do the codes match?", ""),
            3 => ("Pair this device?", "Its identity cannot be verified."),
            4 => ("Type on the keyboard, then Enter", ""),
            5 => ("Securing connection…", "Waiting for encryption"),
            10 => (
                "Stereo audio available",
                "Switch system audio to this device?",
            ),
            12 => ("Connecting audio…", "Checking the stereo connection"),
            8 => ("Disconnecting…", ""),
            _ => ("Connection failed", "Please search again"),
        };
        centered(&s, 160, 110, c.text, true, 14, title);
        if matches!(p.phase(), 2 | 4) {
            centered(
                &s,
                160,
                145,
                c.accent,
                true,
                24,
                &format!("{:06}", p.number()),
            );
        } else {
            centered(&s, 160, 141, c.dim, false, 13, detail);
        }
        for yes in [false, true] {
            if p.phase() == 8 || (yes && !matches!(p.phase(), 2 | 3 | 10)) {
                continue;
            }
            let x = if yes {
                166
            } else if matches!(p.phase(), 2 | 3 | 10) {
                16
            } else {
                93
            };
            let action = Some(Action::Answer(p, yes));
            let color = if model.pressed == action {
                c.edge
            } else if yes {
                c.accent
            } else if model.hover == action {
                c.edge
            } else {
                c.tint
            };
            s.fill_rounded_rect_aa(x, 184, 134, 34, 17, color);
            centered(
                &s,
                x + 67,
                201,
                if yes { 0xffffffff } else { c.text },
                true,
                13,
                if yes && p.phase() == 10 {
                    "Use audio"
                } else if yes {
                    "Pair"
                } else if matches!(p.phase(), 6 | 9..=12) {
                    "Disconnect"
                } else {
                    "Cancel"
                },
            );
        }
        return;
    }
    label(
        &s,
        16,
        75,
        c.dim,
        true,
        12,
        if model.known() > 0 {
            "My devices"
        } else {
            "Nearby devices"
        },
    );
    if model.total > 4 {
        let text = format!(
            "{}-{} / {}",
            model.first + 1,
            (model.first + 4).min(model.total),
            model.total
        );
        let width = s.text_width(0, 12, &text) as i32;
        label(&s, 244 - width, 75, c.dim, false, 12, &text);
        for (x, d, a, enabled) in [
            (262, -1, Action::Previous, model.first > 0),
            (290, 1, Action::Next, model.first + 4 < model.total),
        ] {
            if model.hover == Some(a) {
                s.fill_circle_aa(x, 75, 11, c.tint);
            }
            let color = if enabled { c.accent } else { c.edge };
            for i in -4i32..=4 {
                s.fill_rect(x + d * (2 - i.abs()), 75 + i, 2, 1, color);
            }
        }
    }
    if let Some(n) = model.split() {
        let h = 34 * n as u32;
        s.fill_rounded_rect_aa(12, 90, 296, h, 10, c.card);
        label(&s, 16, 105 + h as i32, c.dim, true, 12, "Other devices");
        s.fill_rounded_rect_aa(12, 120 + h as i32, 296, win.height - 174 - h, 10, c.card);
    } else {
        s.fill_rounded_rect_aa(12, 90, 296, win.height - 144, 10, c.card);
    }
    if model.devices.is_empty() {
        let (title, details) = empty(model);
        // Discovery lens.
        s.fill_circle_aa(160, 129, 17, c.tint);
        s.fill_circle_aa(158, 127, 7, c.accent);
        s.fill_circle_aa(158, 127, 5, c.tint);
        for i in 0..6 {
            s.fill_circle_aa(163 + i, 132 + i, 1, c.accent);
        }
        centered(&s, 160, 164, c.text, true, 13, title);
        centered(&s, 160, 185, c.dim, false, 12, details);
    }
    for (i, device) in model.devices.iter().enumerate() {
        let y = model.row_y(i) as i32 + 17;
        let saved = model.bonds.get(device.address);
        if i > 0 && model.split() != Some(i) {
            s.fill_rect(54, y - 17, 240, 1, c.edge)
        }
        let action = Some(Action::Pair(device.address));
        let hovered = model.hover == action && model.status == Some(State::Ready);
        if hovered {
            s.fill_rounded_rect_aa(
                15,
                y - 16,
                290,
                32,
                8,
                if model.pressed == action {
                    c.edge
                } else {
                    c.tint
                },
            )
        }
        let active = model.pairing.is_some_and(|p| p.address() == device.address);
        let base = if active {
            c.accent
        } else if hovered {
            c.card
        } else {
            c.tint
        };
        s.fill_circle_aa(33, y, 14, base);
        symbol(
            &mut s,
            33,
            y,
            device.kind(),
            if active { 0xffffffff } else { c.accent },
            base,
        );
        let name = fit_name(&s, &device.display_name());
        label(&s, 56, y, c.text, false, 13, &name);
        let state = if active {
            if hovered {
                "Disconnect"
            } else {
                "Connected"
            }
        } else if model.status != Some(State::Ready) {
            "Nearby"
        } else if saved.is_some() {
            "Connect"
        } else {
            "Pair…"
        };
        label(
            &s,
            294 - s.text_width(0, 12, state) as i32,
            y,
            if active && !hovered {
                if model.light {
                    0xff177046
                } else {
                    0xff65d994
                }
            } else if hovered {
                c.accent
            } else {
                c.dim
            },
            false,
            12,
            state,
        );
    }
}
