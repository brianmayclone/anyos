use super::{Action, Monitor, Popup, State, HEIGHT, WIDTH};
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

fn status(model: &Monitor) -> &'static str {
    if model.pairing.is_some() {
        return "Temporary pairing";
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
    s.fill_rounded_rect_aa(0, 0, WIDTH, HEIGHT, 14, c.edge);
    s.fill_rounded_rect_aa(1, 1, WIDTH - 2, HEIGHT - 2, 13, c.bg);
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
    if let Some(p) = model.pairing {
        let a = p.address();
        let addr = format!(
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            a[5], a[4], a[3], a[2], a[1], a[0]
        );
        centered(&s, 160, 79, c.dim, false, 12, &addr);
        let (title, detail) = match p.phase() {
            1 => ("Connecting…", "Waiting for the device"),
            2 => ("Do the codes match?", ""),
            3 => ("Pair this device?", "Its identity cannot be verified."),
            4 => ("Type on the keyboard, then Enter", ""),
            5 => ("Securing connection…", "Waiting for encryption"),
            6 if p.input_kind() != 0 => ("Encrypted link", "Connecting input channels…"),
            6 => ("Encrypted link", "No active input or audio profile"),
            9 => (
                "Input connected",
                match p.input_kind() {
                    1 => "Keyboard",
                    2 => "Mouse",
                    _ => "Keyboard and mouse",
                },
            ),
            10 => ("Stereo headset available", "Switch system audio to this device?"),
            11 => ("Bluetooth audio", "Stereo output · 48 kHz · SBC"),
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
            let x = if yes { 166 } else { 16 };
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
    label(&s, 16, 75, c.dim, true, 12, "Nearby devices");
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
    s.fill_rounded_rect_aa(12, 90, 296, 136, 10, c.card);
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
    let row_mark = mark(c.accent);
    for (i, device) in model.devices.iter().enumerate() {
        let y = 107 + 34 * i as i32;
        if i > 0 {
            s.fill_rect(52, y - 17, 244, 1, c.edge);
        }
        let addr = device.address;
        let mut name = fit_name(&s, &device.name);
        if name.trim().is_empty() {
            name = format!(
                "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                addr[5], addr[4], addr[3], addr[2], addr[1], addr[0]
            );
        }
        if model.hover == Some(Action::Pair(device.address)) {
            s.fill_rounded_rect_aa(16, y - 16, 288, 32, 8, c.tint);
        }
        let kind = match (device.class_of_device >> 8) & 31 {
            1 => "Computer",
            2 => "Phone",
            3 => "Network",
            4 => "Audio",
            5 => match (device.class_of_device >> 6) & 3 {
                1 => "Keyboard",
                2 => "Mouse",
                _ => "Peripheral",
            },
            6 => "Imaging",
            7 => "Wearable",
            _ => "Device",
        };
        s.fill_circle_aa(33, y, 11, c.tint);
        for (n, pixel) in row_mark.into_iter().enumerate() {
            if pixel >> 24 != 0 {
                s.put_pixel(25 + (n % 16) as i32, y - 8 + (n / 16) as i32, pixel);
            }
        }
        label(&s, 52, y, c.text, false, 13, &name);
        let kind = if model.status == Some(State::Ready) {
            "Pair…"
        } else {
            kind
        };
        let width = s.text_width(0, 12, kind) as i32;
        label(&s, 294 - width, y, c.dim, false, 12, kind);
    }
}
