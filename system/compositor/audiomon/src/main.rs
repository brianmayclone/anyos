#![no_std]
#![no_main]

anyos_std::entry!(main);

use libtraypanel as tray;
use anyos_std::{
    audio::{self, CaptureSource, InputSource},
    i18n::t,
};
use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_MOUSE_MOVE, EVT_MOUSE_UP,
    EVT_STATUS_ICON_CLICK, EVT_WINDOW_CLOSE,
};
use tray::{Popup, Surface};

const ICON: u32 = 1;
const WIDTH: u32 = 290;
const ROW: i32 = 62;
/// Height of a request or a running recording
const CAPTURE: i32 = 98;
/// Height of the question of a virtual machine for a USB device
const USB: i32 = 116;
const LEFT: i32 = 60;
const RIGHT: i32 = WIDTH as i32 - 24;

// The coordinates of the audio symbols are quarters of a logical pixel in the
// 16 px status slot. The same symbols serve as the mute buttons.
fn speaker(x: f32, y: f32, level: u8) -> bool {
    let dy = (y - 32.0).abs();
    if (5.0..18.0).contains(&x) && dy <= 10.0 || (17.0..32.0).contains(&x) && dy <= x - 7.0 {
        return true;
    }
    if level == 0 {
        return (38.0..60.0).contains(&x) && (dy - (x - 49.0).abs()).abs() <= 3.0;
    }
    let r = (x - 25.0) * (x - 25.0) + dy * dy;
    dy * 5.0 <= (x - 25.0) * 4.0
        && ((196.0..=361.0).contains(&r)
            || level > 33 && (529.0..=784.0).contains(&r)
            || level > 66 && (1024.0..=1369.0).contains(&r))
}

fn microphone(x: f32, y: f32, level: u8) -> bool {
    let dx = x - 32.0;
    let r = dx * dx + (y - 29.0) * (y - 29.0);
    let dy = y - y.clamp(14.0, 29.0);
    dx * dx + dy * dy <= 100.0
        || (y >= 29.0 && (256.0..=441.0).contains(&r))
        || ((23.0..29.0).contains(&y) && (16.0..=21.0).contains(&dx.abs()))
        || ((47.0..=58.0).contains(&y) && dx.abs() < 3.0)
        || ((56.0..=60.0).contains(&y) && dx.abs() <= 12.0)
        || (level == 0 && (6.0..58.0).contains(&x) && (x - y).abs() < 4.0)
}

/// Draw a symbol of 16 logical pixels around a point.
fn glyph(s: &mut Surface, x: i32, y: i32, input: bool, level: u8, color: u32) {
    s.shape(x, y, 8, color, |x, y| {
        let (x, y) = (x as f32 / 4.0 + 32.0, y as f32 / 4.0 + 32.0);
        if input { microphone(x, y, level) } else { speaker(x, y, level) }
    });
}

#[derive(Clone, Copy, PartialEq)]
struct Levels {
    /// Microphone, camera, screen and the sound of the system
    captures: [Option<audio::CaptureRequest>; 4],
    usb: Option<audio::UsbRequest>,
    has_audio: bool,
    output: u8,
    input: Option<(InputSource, u8)>,
}
impl Levels {
    fn read(menu_open: bool) -> Option<Self> {
        let captures = audio::capture_requests();
        let usb = audio::usb_request();
        let has_audio = audio::audio_is_available();
        // The closed speaker icon only needs output volume. Input-only
        // devices and permission dialogs still need the source and gain.
        let input = if menu_open || !has_audio || usb.is_some() || captures.iter().any(Option::is_some) {
            audio::input_gain(None)
        } else {
            None
        };
        if !has_audio && input.is_none() && captures.iter().all(Option::is_none) && usb.is_none() {
            return None;
        }
        Some(Self {
            captures,
            usb,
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
    /// From top to bottom, the sound of the system first
    fn captures(self) -> impl Iterator<Item = audio::CaptureRequest> {
        self.captures.into_iter().rev().flatten()
    }
    fn asks(self) -> bool {
        self.usb.is_some() || self.captures().any(|r| !r.active)
    }
    fn height(self) -> u32 {
        let usb = if self.usb.is_some() { USB } else { 0 };
        (self.usb_top() + usb + 6) as u32
    }
    /// Where the question for a USB device starts, below everything else
    fn usb_top(self) -> i32 {
        6 + ROW * self.rows() as i32 + CAPTURE * self.captures().count() as i32
    }
}

/// Names come from programs and devices, so only plain characters.
fn plain(name: &[u8], most: usize) -> anyos_std::String {
    let bytes = name.iter().copied().take_while(|v| *v != 0).take(most);
    bytes.map(|ch| if ch.is_ascii_graphic() { ch as char } else { ' ' }).collect()
}

/// A button 30 logical pixels high
fn action(s: &mut Surface, y: i32, x: i32, w: u32, label: &str, color: u32, ink: u32) {
    s.fill_rounded_rect_aa(x, y, w, 30, 10, color);
    let start = x + (w as i32 - s.text_width(0, 13, label) as i32) / 2;
    s.text(start, y + 15 - s.line_height(0, 13) / 2, ink, 0, 13, label);
}

fn draw(win: &Popup, levels: Levels, light: bool) {
    let mut s = win.panel(light);
    let (fg, dim, track, button) = if light {
        (0xff1d1d1f, 0xff5d6069, 0xffd5dae2, 0xffe6ebf3)
    } else {
        (0xfff7f8fa, 0xffbebfc8, 0xff515259, 0xff3d3f47)
    };
    for (i, r) in levels.captures().enumerate() {
        let y = 6 + levels.rows() as i32 * ROW + i as i32 * CAPTURE;
        if levels.rows() > 0 || i > 0 {
            s.fill_rect(18, y, WIDTH - 36, 1, track);
        }
        s.fill_circle_aa(23, y + 20, 5, indicator(r));
        let title = match (r.source, r.active, levels.input) {
            (CaptureSource::Screen, true, _) => t("Screen is being recorded"),
            (CaptureSource::Screen, false, _) => t("Allow screen recording?"),
            (CaptureSource::Sound, true, _) => t("System sound is being recorded"),
            (CaptureSource::Sound, false, _) => t("Allow system sound recording?"),
            (CaptureSource::Camera, true, _) => t("Camera in use"),
            (CaptureSource::Camera, false, _) => t("Allow camera access?"),
            (_, true, _) => t("Recording"),
            (_, _, Some((InputSource::LineIn, _))) => t("Allow line input?"),
            _ => t("Allow microphone access?"),
        };
        s.text(36, y + 20 - s.line_height(0, 14) / 2, fg, 0, 14, title);
        let mut label = plain(&r.name, 24);
        if r.place[0] != 0 {
            // The beginning of a place says who can write there.
            label = anyos_std::format!("{} · {}", label, plain(&r.place, 88));
            if s.text_width(0, 12, &label) > WIDTH - 36 {
                while s.text_width(0, 12, &label) > WIDTH - 48 && label.pop().is_some() {}
                label.push('…');
            }
        }
        s.text(18, y + 41 - s.line_height(0, 12) / 2, dim, 0, 12, &label);
        if r.active {
            action(
                &mut s,
                y + 58,
                18,
                254,
                if r.source == CaptureSource::Camera {
                    t("Stop camera")
                } else {
                    t("Stop recording")
                },
                0xffbd3041,
                0xffffffff,
            );
        } else {
            action(&mut s, y + 58, 18, 112, t("Deny"), button, fg);
            action(&mut s, y + 58, 138, 134, t("Allow once"), 0xff156de1, 0xffffffff);
        }
    }
    if let Some(r) = levels.usb {
        let y = levels.usb_top();
        if y > 6 {
            s.fill_rect(18, y, WIDTH - 36, 1, track);
        }
        s.fill_circle_aa(23, y + 20, 5, 0xffffad27);
        s.text(36, y + 20 - s.line_height(0, 14) / 2, fg, 0, 14, t("Hand over USB device?"));
        let mut device = plain(&r.device, 47);
        while s.text_width(0, 13, &device) > WIDTH - 36 && device.pop().is_some() {}
        s.text(18, y + 42 - s.line_height(0, 13) / 2, fg, 0, 13, &device);
        let label = anyos_std::format!("{} · {} #{}", t("Virtual machine"), plain(&r.program, 18), r.tid);
        s.text(18, y + 60 - s.line_height(0, 12) / 2, dim, 0, 12, &label);
        action(&mut s, y + 76, 18, 112, t("Deny"), button, fg);
        action(&mut s, y + 76, 138, 134, t("Allow once"), 0xff156de1, 0xffffffff);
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
        let ink = if v == 0 { 0xffffffff } else { fg };
        glyph(&mut s, 31, center, !levels.has_audio || row != 0, v, ink);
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
    } else if r.source == CaptureSource::Camera {
        0xff36d679
    } else {
        0xffff5838
    }
}

fn camera(s: &mut Surface, color: u32) {
    s.shape(8, 8, 8, color, |x, y| {
        let (x, y) = (x as f32 / 16.0 + 8.0, y as f32 / 16.0 + 8.5);
        let (dx, dy) = (x - x.clamp(3.5, 8.5), y - y.clamp(6.5, 10.5));
        dx * dx + dy * dy <= 5.8 || (12.0..15.0).contains(&x) && (y - 8.5).abs() <= x - 11.0
    });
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
    let language = anyos_std::i18n::Changes::subscribe();
    loop {
        language.apply();
        if ticks == 0 {
            if let Some(name) = audio::usb_lost() {
                let text = t("Plug this device in again");
                client.show_notification(text, &plain(&name, 47), None, 10_000);
            }
            let next = Levels::read(popup.is_some());
            let theme = anyos_std::ui::window::get_theme() != 0;
            if next != levels || light != theme {
                let old = levels.map_or([None; 4], |v| v.captures);
                let asked = levels.and_then(|v| v.usb);
                let changed = next.map_or([None; 4], |v| v.captures) != old
                    || next.and_then(|v| v.usb) != asked;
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
                    let mut px = [0; 48 * 48];
                    let mut icon = Surface::icon(&mut px);
                    if v.captures().any(|r| r.source == CaptureSource::Camera) {
                        camera(&mut icon, ink);
                    } else {
                        glyph(&mut icon, 8, 8, !v.has_audio, v.value(0), ink);
                    }
                    if changed && v.asks() {
                        popup = Popup::open(&client, WIDTH, v.height());
                        prompt_time = anyos_std::sys::uptime_ms();
                    }
                    // One dot each, so that a camera does not hide a recording
                    let (first, step, size, dot) = match v.captures().count() {
                        0..=2 => (3, 10, 3, 45),
                        3 => (3, 5, 2, 32),
                        _ => (2, 4, 2, 27),
                    };
                    for (i, r) in v.captures().enumerate() {
                        icon.shape(13, first + step * i as i32, size, indicator(r), |x, y| x * x + y * y <= dot * dot);
                    }
                    if v.captures().any(|r| r.active) {
                        let shown = client.try_set_icon(ICON, &px);
                        for r in v.captures().filter(|r| r.active) {
                            if !shown || !audio::capture_indicator_visible(r.id) {
                                audio::decide_capture(r.id, false);
                            }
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
        if let (Some(win), Some(v)) = (&mut popup, levels) {
            if win.rescale(&client) {
                drag = None;
                prompt_time = anyos_std::sys::uptime_ms();
                draw(win, v, light);
                client.present(win);
            }
        }
        while let Some(e) = client.poll_event() {
            let Some(v) = levels else { continue };
            if e.event_type == EVT_STATUS_ICON_CLICK && e.arg1 == ICON {
                drag = None;
                if let Some(win) = popup.take() {
                    client.destroy_window(&win);
                } else {
                    // Refresh before sizing the menu, including after hotplug.
                    let mut current = v;
                    if current.has_audio {
                        current.input = audio::input_gain(None);
                    }
                    if let Some(win) = Popup::open(&client, WIDTH, current.height()) {
                        levels = Some(current);
                        draw(&win, current, light);
                        client.present(&win);
                        popup = Some(win);
                    }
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
                            let usb = y - v.usb_top();
                            if let Some(r) = v.usb.filter(|_| usb >= 0) {
                                let old = anyos_std::sys::uptime_ms().wrapping_sub(prompt_time);
                                if (76..106).contains(&usb) && (18..130).contains(&x) {
                                    audio::decide_usb(r.id, false);
                                } else if (76..106).contains(&usb) && (138..272).contains(&x) && old >= 600 {
                                    audio::decide_usb(r.id, true);
                                }
                                ticks = 0;
                                continue;
                            }
                            let below = y - 6 - ROW * v.rows() as i32;
                            if let Some(r) = v.captures().nth((below / CAPTURE) as usize) {
                                let local = below % CAPTURE;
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
                // A program often asks while it brings up its own window. The
                // question stays until it is answered or runs out.
                EVT_FOCUS_LOST if v.asks() => {}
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
