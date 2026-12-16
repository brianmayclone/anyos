#![no_std]
#![no_main]

use anyos_std::{
    format,
    i18n::{self, t},
    sys,
};
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

const CLOCK_W: u32 = 300;
const DIAL: u32 = 180;
const WORLD_W: u32 = 284;
const COLUMN_H: u32 = 432;
// anyUI's ScrollView reserves a ten-pixel track and two pixels on each side.
const SCROLLBAR_W: u32 = 14;
const MARGIN: i32 = 16;
const PRESET_W: u32 = 40;
const BUTTON_W: u32 = 128;

// ---- Sin/Cos lookup table (60 positions, scaled by 10000) ----
const SIN60: [i32; 60] = [
    0, 1045, 2079, 3090, 4067, 5000, 5878, 6691, 7431, 8090, 8660, 9135, 9511, 9781, 9945, 10000,
    9945, 9781, 9511, 9135, 8660, 8090, 7431, 6691, 5878, 5000, 4067, 3090, 2079, 1045, 0, -1045,
    -2079, -3090, -4067, -5000, -5878, -6691, -7431, -8090, -8660, -9135, -9511, -9781, -9945,
    -10000, -9945, -9781, -9511, -9135, -8660, -8090, -7431, -6691, -5878, -5000, -4067, -3090,
    -2079, -1045,
];
const COS60: [i32; 60] = [
    10000, 9945, 9781, 9511, 9135, 8660, 8090, 7431, 6691, 5878, 5000, 4067, 3090, 2079, 1045, 0,
    -1045, -2079, -3090, -4067, -5000, -5878, -6691, -7431, -8090, -8660, -9135, -9511, -9781,
    -9945, -10000, -9945, -9781, -9511, -9135, -8660, -8090, -7431, -6691, -5878, -5000, -4067,
    -3090, -2079, -1045, 0, 1045, 2079, 3090, 4067, 5000, 5878, 6691, 7431, 8090, 8660, 9135, 9511,
    9781, 9945,
];

// ---- Timezones ----
struct Timezone {
    name: &'static str,
    city: &'static str,
    offset_min: i32,
}

const TIMEZONES: [Timezone; 8] = [
    Timezone {
        name: "UTC",
        city: "London",
        offset_min: 0,
    },
    Timezone {
        name: "CET",
        city: "Berlin",
        offset_min: 60,
    },
    Timezone {
        name: "EET",
        city: "Helsinki",
        offset_min: 120,
    },
    Timezone {
        name: "MSK",
        city: "Moscow",
        offset_min: 180,
    },
    Timezone {
        name: "IST",
        city: "Mumbai",
        offset_min: 330,
    },
    Timezone {
        name: "CST",
        city: "Shanghai",
        offset_min: 480,
    },
    Timezone {
        name: "JST",
        city: "Tokyo",
        offset_min: 540,
    },
    Timezone {
        name: "EST",
        city: "New York",
        offset_min: -300,
    },
];

// ---- Timer presets (seconds) ----
struct Preset {
    label: &'static str,
    secs: u32,
}

const PRESETS: [Preset; 6] = [
    Preset {
        label: "1m",
        secs: 60,
    },
    Preset {
        label: "3m",
        secs: 180,
    },
    Preset {
        label: "5m",
        secs: 300,
    },
    Preset {
        label: "10m",
        secs: 600,
    },
    Preset {
        label: "15m",
        secs: 900,
    },
    Preset {
        label: "30m",
        secs: 1800,
    },
];

// ---- App state ----
struct AppState {
    win: ui::Window,
    left: ui::View,
    right: ui::View,
    dial: ui::Canvas,
    scale: u32,
    time: ui::Label,
    date: ui::Label,
    world_times: [ui::Label; TIMEZONES.len()],
    zone_names: [ui::Label; TIMEZONES.len()],
    last_minute: Option<(u32, u32, u32, u32)>,
    timer_display: ui::Label,
    timer_status: ui::Label,
    timer_input: ui::TextField,
    start_btn: ui::Button,
    preset_btns: [ui::Button; PRESETS.len()],
    // Timer state
    timer_remaining: u32,
    timer_set: u32,
    timer_active: bool,
    timer_notified: bool,
}

anyos_std::global_app_state!(AppState);

// ---- Time helpers ----
fn get_time() -> (u32, u32, u32, u32, u32, u32) {
    let mut buf = [0u8; 8];
    sys::time(&mut buf);
    let year = buf[0] as u32 | ((buf[1] as u32) << 8);
    (
        year,
        buf[2] as u32,
        buf[3] as u32,
        buf[4] as u32,
        buf[5] as u32,
        buf[6] as u32,
    )
}

fn apply_offset(hour: u32, min: u32, offset_min: i32) -> (u32, u32) {
    let minutes = (hour as i32 * 60 + min as i32 + offset_min).rem_euclid(1440) as u32;
    (minutes / 60, minutes % 60)
}

// ---- Timer actions ----
fn start_timer(secs: u32) {
    let a = app();
    a.timer_set = secs;
    a.timer_remaining = secs;
    a.timer_active = true;
    a.timer_notified = false;
    update_timer_ui();
}

fn toggle_timer() {
    let a = app();
    if a.timer_active {
        a.timer_active = false;
    } else if a.timer_remaining > 0 {
        a.timer_active = true;
        a.timer_notified = false;
    } else {
        a.timer_remaining = a.timer_set;
        a.timer_active = true;
        a.timer_notified = false;
    }
    update_timer_ui();
}

fn reset_timer() {
    let a = app();
    a.timer_active = false;
    a.timer_remaining = 0;
    a.timer_set = 0;
    a.timer_notified = false;
    update_timer_ui();
}

fn tick_timer() {
    let a = app();
    if a.timer_active && a.timer_remaining > 0 {
        a.timer_remaining -= 1;
        if a.timer_remaining == 0 {
            a.timer_active = false;
            if !a.timer_notified {
                a.timer_notified = true;
                ui::show_notification(t("Timer"), t("Time is up"), None, 5000);
            }
        }
        update_timer_ui();
    }
}

fn update_timer_ui() {
    let a = app();
    let remaining = a.timer_remaining;
    let mins = remaining / 60;
    let secs = remaining % 60;
    let tc = ui::theme::colors();
    let display = format!("{:02}:{:02}", mins, secs);
    let expired = remaining == 0 && a.timer_notified;
    let (color, status, action) = if a.timer_active {
        (
            if ui::theme::is_light() {
                0xFF137644
            } else {
                tc.success
            },
            t("Running"),
            t("Pause"),
        )
    } else if expired {
        (tc.destructive, t("Time is up"), t("Restart"))
    } else if remaining > 0 {
        (tc.text, t("Paused"), t("Resume"))
    } else {
        (tc.text, "", t("Start"))
    };
    a.timer_display
        .set_font_size(if mins > 999 { 18 } else { 26 });
    a.timer_display.set_text(&display);
    a.timer_display.set_text_color(color);
    a.timer_status.set_text(status);
    a.timer_status.set_text_color(tc.text_secondary);
    a.start_btn.set_text(action);
    a.start_btn.set_color(tc.accent);
    a.start_btn.set_text_color(0xFFFFFFFF);

    for (preset, btn) in PRESETS.iter().zip(&a.preset_btns) {
        let selected = a.timer_set == preset.secs && remaining != 0;
        btn.set_color(if selected { tc.accent } else { tc.control_bg });
        btn.set_text_color(if selected { 0xFFFFFFFF } else { tc.text });
    }
}

/// Both Return and Start accept typed durations. Invalid text must not
/// silently start an unrelated five-minute timer.
fn submit_timer() {
    let mut buf = [0; 64];
    let input = app().timer_input;
    let n = input.get_text(&mut buf) as usize;
    if n == 0 {
        if app().timer_set > 0 {
            toggle_timer();
        } else {
            start_timer(300);
        }
    } else if let Some(duration) = core::str::from_utf8(&buf[..n.min(buf.len())])
        .ok()
        .and_then(parse_timer_input)
    {
        input.set_text("");
        start_timer(duration);
    } else {
        app().timer_status.set_text(t("Use minutes or mm:ss"));
        app()
            .timer_status
            .set_text_color(ui::theme::colors().destructive);
    }
}

/// Parse user input: "mm:ss" format or plain number as minutes
fn parse_timer_input(input: &str) -> Option<u32> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    if let Some(colon_pos) = input.find(':') {
        let mins_str = &input[..colon_pos];
        let secs_str = &input[colon_pos + 1..];
        let mins = parse_u32(mins_str)?;
        let secs = parse_u32(secs_str)?;
        if secs >= 60 {
            return None;
        }
        let total = mins.checked_mul(60)?.checked_add(secs)?;
        if total == 0 {
            return None;
        }
        return Some(total);
    }

    let val = parse_u32(input)?;
    if val == 0 {
        return None;
    }
    val.checked_mul(60)
}

fn parse_u32(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut result: u32 = 0;
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        result = result.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(result)
}

// Only the dial is a canvas. Labels and list rows use the normal anyUI
// text renderer at the current display resolution.
fn render_clock() {
    let (_, month, day, hour, minute, second) = get_time();
    let a = app();
    let canvas = &a.dial;
    let tc = ui::theme::colors();
    let px = |value: i32| ui::dpi::edge(value, a.scale);
    let center = px(DIAL as i32 / 2);
    let radius = px(84);
    let point = |index: usize, length: i32| {
        (
            center + SIN60[index] * length / 10000,
            center - COS60[index] * length / 10000,
        )
    };
    canvas.clear(tc.window_bg);
    canvas.fill_circle(center, center, radius, tc.card_bg);
    canvas.draw_circle(center, center, radius, tc.card_border);
    for i in 0..60 {
        let major = i % 5 == 0;
        let (x0, y0) = point(i, radius - px(if major { 13 } else { 8 }));
        let (x1, y1) = point(i, radius - px(4));
        if major {
            canvas.draw_thick_line(x0, y0, x1, y1, tc.text, px(2) as u32);
        } else {
            canvas.draw_thick_line(x0, y0, x1, y1, tc.text_secondary, px(1) as u32);
        }
    }

    let (x, y) = point(((hour % 12) * 5 + minute / 12) as usize, px(43));
    canvas.draw_thick_line(center, center, x, y, tc.text, px(4) as u32);
    let (x, y) = point(minute as usize % 60, px(63));
    canvas.draw_thick_line(center, center, x, y, tc.text, px(3) as u32);
    let (x, y) = point(second as usize % 60, px(73));
    let (tail_x, tail_y) = point(second as usize % 60, -px(15));
    canvas.draw_thick_line(tail_x, tail_y, x, y, tc.destructive, px(1) as u32);
    canvas.fill_circle(center, center, px(4), tc.destructive);
    a.time
        .set_text(&format!("{:02}:{:02}:{:02}", hour, minute, second));

    let stamp = (month, day, hour, minute);
    if a.last_minute == Some(stamp) {
        return;
    }
    a.last_minute = Some(stamp);
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let name = t(months.get(month.wrapping_sub(1) as usize).unwrap_or(&""));
    let date = if i18n::lang() == "de" {
        format!("{}. {}", day, name)
    } else {
        format!("{} {}", name, day)
    };
    a.date.set_text(&date);
    for (zone, label) in TIMEZONES.iter().zip(&a.world_times) {
        let (h, m) = apply_offset(hour, minute, zone.offset_min);
        label.set_text(&format!("{:02}:{:02}", h, m));
    }
}

fn refresh_theme() {
    let tc = ui::theme::colors();
    app().date.set_text_color(tc.text_secondary);
    for label in &app().zone_names {
        label.set_text_color(tc.text_secondary);
    }
    update_timer_ui();
    render_clock();
}

fn label(text: &str, x: i32, y: i32, w: u32, h: u32, size: u32) -> ui::Label {
    let l = ui::Label::new(text);
    l.set_position(x, y);
    l.set_size(w, h);
    l.set_font_size(size);
    l
}

struct Layout {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    stacked: bool,
}

impl Layout {
    fn current() -> Self {
        let (x, y, w, h) = ui::work_area();
        let available = h.saturating_sub(44).max(1);
        let stacked = w < CLOCK_W + WORLD_W + 16;
        let width = if stacked {
            CLOCK_W + 16
        } else {
            CLOCK_W + WORLD_W
        };
        let height = if stacked { COLUMN_H * 2 } else { COLUMN_H };
        let width = (width + if height > available { SCROLLBAR_W } else { 0 }).min(w);
        let height = height.min(available);
        Self {
            x: (x + w.saturating_sub(width) / 2) as i32,
            y: (y + h.saturating_sub(height + 28) / 2) as i32,
            width,
            height,
            stacked,
        }
    }

    fn arrange(&self) {
        let a = app();
        let scale = ui::theme::get_scale_factor();
        if scale != a.scale {
            let size = ui::dpi::scale_size(DIAL, scale);
            a.scale = if a.dial.set_pixel_size(size, size) {
                scale
            } else {
                100
            };
        }
        let left = if self.stacked { 8 } else { 0 };
        a.left.set_position(left, 0);
        if self.stacked {
            a.right.set_position(left + 8, COLUMN_H as i32);
        } else {
            a.right.set_position(CLOCK_W as i32, 0);
        }
    }
}

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let layout = Layout::current();
    let win = ui::Window::new_with_flags(
        t("Clock"),
        layout.x,
        layout.y,
        layout.width,
        layout.height,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let scroll = ui::ScrollView::new();
    scroll.set_dock(ui::DOCK_FILL);
    let left = ui::View::new();
    left.set_size(CLOCK_W, COLUMN_H);
    let right = ui::View::new();
    right.set_size(WORLD_W, COLUMN_H);
    let dial = ui::Canvas::new(DIAL, DIAL);
    dial.set_position((CLOCK_W - DIAL) as i32 / 2, 8);
    left.add(&dial);
    let time = label("", 0, 190, CLOCK_W, 34, 27);
    time.set_text_align(ui::TEXT_ALIGN_CENTER);
    left.add(&time);
    let date = label("", 0, 224, CLOCK_W, 19, 14);
    date.set_text_align(ui::TEXT_ALIGN_CENTER);
    left.add(&date);

    let div = ui::Divider::new();
    div.set_position(MARGIN, 255);
    div.set_size(CLOCK_W - 32, 1);
    left.add(&div);
    let timer_header = label(t("Timer"), MARGIN, 267, 95, 20, 15);
    timer_header.set_font(1);
    left.add(&timer_header);
    let timer_status = label("", 110, 269, 174, 18, 12);
    timer_status.set_text_align(ui::TEXT_ALIGN_RIGHT);
    left.add(&timer_status);
    let timer_display = label("00:00", MARGIN, 292, 121, 34, 26);
    left.add(&timer_display);
    let timer_input = ui::TextField::new();
    timer_input.set_position(138, 294);
    timer_input.set_size(146, 29);
    timer_input.set_placeholder(t("mm:ss or minutes"));
    timer_input.on_submit(|_| submit_timer());
    left.add(&timer_input);

    let preset_btns = PRESETS.map(|p| {
        let btn = ui::Button::new(p.label);
        btn.set_size(PRESET_W, 26);
        btn.set_font_size(12);
        btn.on_click(move |_| {
            app().timer_input.set_text("");
            start_timer(p.secs);
        });
        btn
    });
    for (i, btn) in preset_btns.iter().enumerate() {
        btn.set_position(MARGIN + i as i32 * 46, 337);
        left.add(btn);
    }
    let start_btn = ui::Button::new(t("Start"));
    start_btn.set_position(MARGIN, 380);
    start_btn.set_size(BUTTON_W, 34);
    start_btn.on_click(|_| submit_timer());
    left.add(&start_btn);
    let reset_btn = ui::Button::new(t("Reset"));
    reset_btn.set_position(156, 380);
    reset_btn.set_size(BUTTON_W, 34);
    reset_btn.on_click(|_| {
        app().timer_input.set_text("");
        reset_timer();
    });
    left.add(&reset_btn);

    let heading = label(t("World clocks"), 10, 17, WORLD_W - 26, 24, 18);
    heading.set_font(1);
    right.add(&heading);
    let card = ui::Card::new();
    card.set_position(6, 54);
    card.set_size(WORLD_W - 22, 360);
    let zone_names = core::array::from_fn(|i| {
        let y = 8 + i as i32 * 44;
        if i > 0 {
            let divider = ui::Divider::new();
            divider.set_position(14, y - 4);
            divider.set_size(WORLD_W - 50, 1);
            card.add(&divider);
        }
        let name = label(t(TIMEZONES[i].city), 14, y, 140, 20, 14);
        card.add(&name);
        let zone = label(TIMEZONES[i].name, 14, y + 19, 140, 16, 11);
        card.add(&zone);
        zone
    });
    let world_times = core::array::from_fn(|i| {
        let time = label("", 150, 14 + i as i32 * 44, 98, 26, 20);
        time.set_text_align(ui::TEXT_ALIGN_RIGHT);
        card.add(&time);
        time
    });
    right.add(&card);
    scroll.add(&left);
    scroll.add(&right);
    win.add(&scroll);
    unsafe {
        APP = Some(AppState {
            win,
            left,
            right,
            dial,
            scale: 0,
            last_minute: None,
            time,
            date,
            world_times,
            zone_names,
            timer_display,
            timer_status,
            timer_input,
            start_btn,
            preset_btns,
            timer_remaining: 0,
            timer_set: 0,
            timer_active: false,
            timer_notified: false,
        });
    }
    layout.arrange();
    refresh_theme();
    win.on_theme_changed(|_| refresh_theme());
    win.on_resize(|_| {
        let layout = Layout::current();
        let win = app().win;
        if win.get_size() != (layout.width, layout.height) {
            win.resize(layout.width, layout.height);
            win.move_to(layout.x, layout.y);
        }
        layout.arrange();
        render_clock();
    });
    ui::set_timer(1000, || {
        tick_timer();
        render_clock();
    });
    win.on_close(|_| ui::quit());
    ui::run();
}
