//! Asks once whether the picture of a new graphics driver can be seen, like the
//! question after a change of the resolution. `driverctl graphics-watch` opens it as root,
//! also above the sign-in screen, and waits for the end of this process: 0 is a
//! yes, everything else leads back to the standard display.
use crate::{graphics_driver::{self, W, X}, layout};
use alloc::format;
use anyos_std::{i18n::t, process, sys};
use libanyui_client as ui;
use libdevices::{about, icons, model, sight};
use ui::Widget;

const SECONDS: u32 = 20;
const SEEN: u32 = 0;
const UNSEEN: u32 = 1;

/// The maker of the driver at this place
fn provider(place: &str) -> Option<alloc::string::String> {
    sys::driver_targets().into_iter().filter(|d| !d.usb && d.class[0] == 3).find_map(|d| {
        let [bus, slot, function] = d.place;
        (format!("{bus:02x}:{slot:02x}.{function}") == place).then(|| about::about(d.id))?
    }).map(|about| about.provider).filter(|name| !name.is_empty())
}
fn rest(seconds: u32) -> alloc::string::String {
    t("Without an answer, anyOS restarts in {} seconds with the previous display.").replacen("{}", &format!("{seconds}"), 1)
}

pub fn run(place: &str) -> ! {
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_ALWAYS_ON_TOP;
    let win = ui::Window::new_with_flags(t("Graphics driver"), -1, -1, W, 190, flags);
    win.set_color(tc.window_bg);
    let image = ui::ImageView::new(48, 48);
    image.set_position(22, 24);
    image.set_pixels(&icons::pixels(model::Class::Graphics, model::Binding::Detected, 96), 96, 96);
    image.set_scale_mode(ui::SCALE_STRETCH);
    win.add(&image);
    let title = ui::Label::new(t("Can you see this window?"));
    title.set_font(1);
    title.set_font_size(16);
    title.set_text_color(tc.text);
    title.set_position(X as i32, 22);
    title.set_size(W - X - 20, 26);
    win.add(&title);

    let what = match provider(place) {
        Some(name) => t("The graphics card now uses the driver from {}.").replacen("{}", &name, 1).replace("..", "."),
        None => t("The graphics card now uses a new driver.").into(),
    };
    let (what, lines) = graphics_driver::wrapped(&what, W - X - 24);
    // The number gets shorter, so the lines stay as many as at first.
    let quiet = t("The 20 seconds for an answer begin once somebody uses the computer.");
    let more = [quiet, &rest(SECONDS)].map(|text| graphics_driver::wrapped(text, W - X - 24).1);
    let more = more[0].max(more[1]);
    let text = ui::Label::new("");
    text.set_font_size(13);
    text.set_text_color(tc.text_secondary);
    text.set_position(X as i32, 52);
    text.set_size(W - X - 20, (lines + more) * graphics_driver::LINE);
    let show = move |seconds: Option<u32>| {
        let more = seconds.map_or_else(|| quiet.into(), rest);
        text.set_text(&format!("{what}\n{}", graphics_driver::wrapped(&more, W - X - 24).0));
    };
    show(None);
    win.add(&text);

    // No button has the keys at first: a password that somebody types on a dark
    // screen must not confirm anything. Tab goes to the buttons.
    let y = 52 + (lines + more) * graphics_driver::LINE + 20;
    let mut right = W - 20;
    for (word, end) in [(t("Yes, keep it"), SEEN), (t("No, go back"), UNSEEN)] {
        let button = ui::Button::new(word);
        let width = (ui::measure_text(word, 0, 13).0 + 32).max(104);
        right -= width;
        button.set_position(right as i32, y as i32);
        button.set_size(width, 30);
        right -= 10;
        if end == SEEN {
            button.set_color(layout::accent());
        }
        button.on_click(move |_| process::exit(end));
        win.add(&button);
    }
    win.resize(W, y + 50);
    win.on_close(|_| process::exit(UNSEEN));
    win.on_key_down(|key| {
        if key.keycode == ui::KEY_ESCAPE {
            process::exit(UNSEEN);
        }
    });

    // The sign-in screen can open later and would cover it.
    let front = || ui::focus_by_tid(process::getpid());
    win.on_blur(move |_| front());
    anyos_std::println!("settings: asks for the picture of a new graphics driver");
    let (mut since, mut last) = (None, None);
    ui::set_timer(250, move || {
        since = sight::counting(since);
        let left = since.map(|since| SECONDS.saturating_sub(sys::uptime_ms().wrapping_sub(since) / 1000));
        if left == Some(0) {
            process::exit(UNSEEN);
        }
        if last != left {
            last = left;
            show(left);
        }
    });
    ui::run();
    process::exit(UNSEEN)
}
