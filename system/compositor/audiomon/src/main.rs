#![no_std]
#![no_main]

anyos_std::entry!(main);

#[path = "../../shared/src/tray.rs"]
mod tray;
use anyos_std::{
    audio::{self, InputSource},
    i18n::t,
};
use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_MOUSE_MOVE, EVT_MOUSE_UP,
    EVT_STATUS_ICON_CLICK, EVT_WINDOW_CLOSE,
};
use tray::Popup;

const ICON: u32 = 1;
const WIDTH: u32 = 290;
const ROW: i32 = 62;
const LEFT: i32 = 60;
const RIGHT: i32 = WIDTH as i32 - 24;

// Four samples per axis keep the speaker and concentric waves legible
// in the small 16 px status slot. The same glyph serves as the mute button.
fn speaker(x: i32, y: i32, level: u8) -> bool {
    let dy = (y - 32).abs();
    if (5..18).contains(&x) && dy <= 10 || (17..32).contains(&x) && dy <= x - 7 {
        return true;
    }
    if level == 0 {
        return (38..60).contains(&x) && (dy - (x - 49).abs()).abs() <= 3;
    }
    let r = (x - 25) * (x - 25) + dy * dy;
    dy * 5 <= (x - 25) * 4
        && ((196..=361).contains(&r)
            || level > 33 && (529..=784).contains(&r)
            || level > 66 && (1024..=1369).contains(&r))
}

fn glyph(input: bool, level: u8, color: u32) -> [u32; 256] {
    let mut px = [0; 256];
    for y in 0..64i32 {
        for x in 0..64i32 {
            let dx = x - 32;
            let r = dx * dx + (y - 29) * (y - 29);
            let ink = if !input {
                speaker(x, y, level)
            } else {
                dx * dx + (y - y.clamp(14, 29)).pow(2) <= 100
                    || (y >= 29 && (256..=441).contains(&r))
                    || (y >= 23 && y < 29 && (16..=21).contains(&dx.abs()))
                    || (y >= 47 && y <= 58 && dx.abs() < 3)
                    || ((56..=60).contains(&y) && dx.abs() <= 12)
                    || (level == 0 && (6..58).contains(&x) && (x - y).abs() < 4)
            };
            if ink {
                px[(y / 4 * 16 + x / 4) as usize] += 1;
            }
        }
    }
    for p in &mut px {
        *p = ((*p * 255 / 16) << 24) | (color & 0xffffff);
    }
    px
}

#[derive(Clone, Copy, PartialEq)]
struct Levels {
    capture: Option<audio::CaptureRequest>,
    has_audio: bool,
    output: u8,
    input: Option<(InputSource, u8)>,
}
impl Levels {
    fn read() -> Option<Self> {
        let capture = audio::capture_request();
        let has_audio = audio::audio_is_available();
        let input = audio::input_gain(None);
        if !has_audio && input.is_none() && capture.is_none() {
            return None;
        }
        Some(Self {
            capture,
            has_audio,
            output: if has_audio {
                audio::audio_get_volume().min(100)
            } else {
                0
            },
            input,
        })
    }
    fn value(self, row: usize) -> u8 {
        if self.has_audio && row == 0 {
            self.output
        } else {
            self.input.map_or(0, |(_, n)| n)
        }
    }
    fn rows(self) -> usize {
        usize::from(self.has_audio) + usize::from(self.input.is_some())
    }
    fn height(self) -> u32 {
        12 + ROW as u32 * self.rows() as u32 + if self.capture.is_some() { 98 } else { 0 }
    }
}

fn draw(win: &Popup, levels: Levels, light: bool) {
    let mut s = win.canvas();
    let (bg, fg, dim, track, button) = if light {
        (0xfff7f8fb, 0xff1d1d1f, 0xff5d6069, 0xffd5dae2, 0xffe6ebf3)
    } else {
        (0xff28292e, 0xfff7f8fa, 0xffbebfc8, 0xff515259, 0xff3d3f47)
    };
    s.fill(0);
    s.fill_rounded_rect_aa(0, 0, WIDTH, win.height, 14, bg);
    if let Some(r) = levels.capture {
        let y = 6 + levels.rows() as i32 * ROW;
        if levels.has_audio {
            s.fill_rect(18, y, WIDTH - 36, 1, track);
        }
        s.fill_circle_aa(23, y + 20, 5, indicator(r));
        let title = match (r.active, levels.input) {
            (true, _) if r.camera => t("Camera in use"),
            (false, _) if r.camera => t("Allow camera access?"),
            (true, _) => t("Recording"),
            (_, Some((InputSource::LineIn, _))) => t("Allow line input?"),
            _ => t("Allow microphone access?"),
        };
        s.text(36, y + 20 - s.line_height(0, 14) / 2, fg, 0, 14, title);
        let mut name = anyos_std::String::new();
        for ch in r.name.iter().copied().take_while(|v| *v != 0).take(16) {
            name.push(if ch.is_ascii_graphic() {
                ch as char
            } else {
                ' '
            });
        }
        let label = anyos_std::format!("{} · #{}", name, r.tid);
        s.text(18, y + 41 - s.line_height(0, 12) / 2, dim, 0, 12, &label);
        let mut action = |x: i32, w: u32, label: &str, color: u32, ink: u32| {
            s.fill_rounded_rect_aa(x, y + 58, w, 30, 10, color);
            let start = x + (w as i32 - s.text_width(0, 13, label) as i32) / 2;
            s.text(start, y + 73 - s.line_height(0, 13) / 2, ink, 0, 13, label);
        };
        if r.active {
            action(
                18,
                254,
                if r.camera {
                    t("Stop camera")
                } else {
                    t("Stop recording")
                },
                0xffbd3041,
                0xffffffff,
            );
        } else {
            action(18, 112, t("Deny"), button, fg);
            action(138, 134, t("Allow once"), 0xff156de1, 0xffffffff);
        }
    }
    for row in 0..levels.rows() {
        let y = 6 + row as i32 * ROW;
        if row != 0 {
            s.fill_rect(18, y, WIDTH - 36, 1, track);
        }
        let label = match (row == 0 && levels.has_audio, levels.input) {
            (true, _) => t("Volume"),
            (_, Some((InputSource::LineIn, _))) => t("Line In"),
            _ => t("Microphone"),
        };
        let v = levels.value(row);
        let center = y + ROW / 2;
        s.fill_circle_aa(31, center, 16, if v == 0 { 0xffca404e } else { button });
        let icon = glyph(!levels.has_audio || row != 0, v, if v == 0 { 0xffffffff } else { fg });
        for (i, p) in icon.iter().enumerate() {
            let alpha = p >> 24;
            if alpha == 0 {
                continue;
            }
            let base = if v == 0 { 0xffca404eu32 } else { button };
            let channel = |shift: u32| {
                ((((p >> shift) & 255) * alpha + ((base >> shift) & 255) * (255 - alpha)) / 255)
                    << shift
            };
            s.fill_rect(
                23 + (i % 16) as i32,
                center - 8 + (i / 16) as i32,
                1,
                1,
                0xff000000 | channel(0) | channel(8) | channel(16),
            );
        }
        let number = anyos_std::format!("{} %", v);
        let right = WIDTH as i32 - 17 - s.text_width(0, 12, &number) as i32;
        s.text(LEFT, y + 19 - s.line_height(0, 14) / 2, fg, 0, 14, label);
        s.text(
            right,
            y + 19 - s.line_height(0, 12) / 2,
            dim,
            0,
            12,
            &number,
        );
        let width = (RIGHT - LEFT) as u32;
        let fill = (v as u32 * width + 50) / 100;
        s.fill_rounded_rect_aa(LEFT, y + 39, width, 6, 3, track);
        if fill >= 6 {
            s.fill_rounded_rect_aa(LEFT, y + 39, fill, 6, 3, 0xff2788fc);
        }
        let x = LEFT + fill as i32;
        s.fill_circle_aa(x, y + 43, 9, track);
        s.fill_circle_aa(x, y + 42, 8, 0xffffffff);
    }
}

fn indicator(r: audio::CaptureRequest) -> u32 {
    if !r.active {
        0xffffad27
    } else if r.camera {
        0xff36d679
    } else {
        0xffff5838
    }
}

fn camera_icon(color: u32) -> [u32; 256] {
    let mut px = [0; 256];
    for y in 4..13i32 {
        for x in 0..16i32 {
            let dx = x - x.clamp(3, 8);
            let dy = y - y.clamp(6, 10);
            if dx * dx + dy * dy <= 5 || ((12..15).contains(&x) && (y - 8).abs() <= x - 11) {
                px[(y * 16 + x) as usize] = color;
            }
        }
    }
    px
}

fn main() {
    anyos_std::process::sleep(500);
    if !libfont_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let Some(client) = TrayClient::init() else {
        return;
    };
    let mut popup: Option<Popup> = None;
    let mut levels: Option<Levels> = None;
    let mut saved = [50u8; 2];
    let mut drag = None;
    let mut light = false;
    let mut ticks = 0;
    let mut prompt_time = 0;
    loop {
        if ticks == 0 {
            let next = Levels::read();
            let theme = anyos_std::ui::window::get_theme() != 0;
            if next != levels || light != theme {
                let changed = next.and_then(|v| v.capture) != levels.and_then(|v| v.capture);
                if changed
                    || next.map(|v| v.has_audio) != levels.map(|v| v.has_audio)
                    || next.map(|v| v.input.map(|m| m.0)) != levels.map(|v| v.input.map(|m| m.0))
                {
                    if let Some(win) = popup.take() {
                        client.destroy_window(&win);
                    }
                    drag = None;
                }
                light = theme;
                let had_device = levels.is_some();
                levels = next;
                if let Some(v) = levels {
                    let ink = if light { 0xff1d1d1f } else { 0xfff1f1f4 };
                    let mut px = if v.capture.is_some_and(|r| r.camera) {
                        camera_icon(ink)
                    } else {
                        glyph(!v.has_audio, v.value(0), ink)
                    };
                    if let Some(r) = v.capture {
                        if changed && !r.active {
                            popup = Popup::open(&client, WIDTH, v.height(), 1);
                            prompt_time = anyos_std::sys::uptime_ms();
                        }
                        for y in 0..6i32 {
                            for x in 10..16i32 {
                                if (2 * x - 25).pow(2) + (2 * y - 5).pow(2) <= 32 {
                                    px[(y * 16 + x) as usize] = indicator(r);
                                }
                            }
                        }
                    }
                    if let Some(r) = v.capture.filter(|r| r.active) {
                        if !client.try_set_icon(ICON, &px) || !audio::capture_indicator_visible(r.id)
                        {
                            audio::decide_capture(r.id, false);
                        }
                    } else {
                        client.set_icon(ICON, &px);
                    }
                    if let Some(win) = &popup {
                        draw(win, v, light);
                        client.present(win);
                    }
                } else if had_device {
                    client.remove_icon(ICON);
                }
            }
        }
        ticks = (ticks + 1) % 25;
        while let Some(e) = client.poll_event() {
            let Some(v) = levels else { continue };
            if e.event_type == EVT_STATUS_ICON_CLICK && e.arg1 == ICON {
                drag = None;
                if let Some(win) = popup.take() {
                    client.destroy_window(&win);
                } else if let Some(win) = Popup::open(&client, WIDTH, v.height(), 1) {
                    draw(&win, v, light);
                    client.present(&win);
                    popup = Some(win);
                }
                continue;
            }
            let Some(win) = &popup else { continue };
            if win.id != e.window_id {
                continue;
            }
            match e.event_type {
                EVT_MOUSE_DOWN | EVT_MOUSE_MOVE => {
                    let x = win.logical(e.arg1);
                    let y = win.logical(e.arg2);
                    let mut toggle = false;
                    if e.event_type == EVT_MOUSE_DOWN {
                        drag = None;
                        if y < 6 {
                            continue;
                        }
                        let row = ((y - 6) / ROW) as usize;
                        if row >= v.rows() {
                            if let Some(r) = v.capture {
                                let local = y - 6 - ROW * v.rows() as i32;
                                if (58..88).contains(&local) && (18..272).contains(&x) {
                                    if r.active || x < 130 {
                                        audio::decide_capture(r.id, false);
                                    } else if x >= 138
                                        && anyos_std::sys::uptime_ms().wrapping_sub(prompt_time)
                                            >= 600
                                    {
                                        audio::decide_capture(r.id, true);
                                    }
                                    ticks = 0;
                                }
                            }
                            continue;
                        }
                        let ry = (y - 6) % ROW;
                        if (x - 31).abs() <= 17 && (ry - ROW / 2).abs() <= 17 {
                            toggle = true;
                        } else if !(LEFT - 10..=RIGHT + 10).contains(&x) || (ry - 42).abs() > 14 {
                            continue;
                        }
                        drag = Some(row);
                    }
                    let Some(row) = drag else { continue };
                    let channel = usize::from(!v.has_audio || row != 0);
                    let old = v.value(row);
                    if old > 0 {
                        saved[channel] = old;
                    }
                    let value = if toggle {
                        drag = None;
                        if old > 0 {
                            0
                        } else {
                            saved[channel]
                        }
                    } else {
                        let span = RIGHT - LEFT;
                        (((x - LEFT).clamp(0, span) * 100 + span / 2) / span) as u8
                    };
                    if old != value {
                        if channel == 0 {
                            audio::audio_set_volume(value);
                        } else {
                            audio::input_gain(Some(value));
                        }
                        ticks = 0;
                    }
                }
                EVT_MOUSE_UP => drag = None,
                EVT_KEY_DOWN if e.arg1 != 0x103 => {}
                EVT_FOCUS_LOST | EVT_WINDOW_CLOSE | EVT_KEY_DOWN => {
                    client.destroy_window(win);
                    popup = None;
                    drag = None;
                }
                _ => {}
            }
        }
        anyos_std::process::sleep(if popup.is_some() { 16 } else { 60 });
    }
}
