//! One fixed-size assistant in logical pixels; all pages share the same footer.
use crate::state::*;
use anyos_std::{kbd, String, Vec};
use libanyui_client as ui;
use ui::Widget;

const LICENSE: &str = concat!(
    "anyOS Software License Agreement\nMIT License\n\n",
    "Copyright (c) 2024-2026 Christian Moeller, Mike Strathmann\n\n",
    "Permission is hereby granted, free of charge, to any person \n",
    "obtaining a copy of this software and associated documentation \n",
    "files (the \"Software\"), to deal in the Software without \n",
    "restriction, including without limitation the rights to use, \n",
    "copy, modify, merge, publish, distribute, sublicense, and/or \n",
    "sell copies of the Software, and to permit persons to whom the \n",
    "Software is furnished to do so, subject to the following \n",
    "conditions:\n\n",
    "The above copyright notice and this permission notice shall be \n",
    "included in all copies or substantial portions of the Software.\n\n",
    "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, \n",
    "EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES \n",
    "OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND \n",
    "NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT \n",
    "HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, \n",
    "WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING \n",
    "FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR \n",
    "OTHER DEALINGS IN THE SOFTWARE.\n\n",
    "By clicking \"Agree\", you accept these terms and conditions.\n\n",
    "INCLUDED THIRD-PARTY SOFTWARE\n\n",
    "Wi-Fi drivers for Realtek devices (rtw89)\n\n",
    include_str!("../../../third_party/rtw89/LICENSE"),
    "\n\nFirmware for Realtek Wi-Fi devices\n\n",
    include_str!("../../../sysroot/System/Drivers/wifi/LICENCE.rtlwifi_firmware.txt"),
    "\n\nFirmware for Intel Wi-Fi devices\n\n",
    include_str!("../../../sysroot/System/Drivers/wifi/LICENCE.iwlwifi_firmware.txt"),
    "\n\nWindows drivers for virtual machines (virtio-win)\n\n",
    include_str!("../../../third_party/virtio-win/LICENSE"),
    "\n\nWi-Fi security (wpa_core)\n\n",
    include_str!("../../../libs/libwifi/LICENSE.wpa_core"),
    "\n\n",
    include_str!("../../../libs/libwifi/PATENTS.wpa_core"),
    "\n\nACPI interpreter (uACPI)\n\n",
    include_str!("../../../third_party/uacpi/LICENSE"),
    "\n\nEncryption (BearSSL)\n\n",
    include_str!("../../../third_party/bearssl/LICENSE.txt"),
    "\n\nVideo codecs (FFmpeg)\n\n",
    include_str!("../../../third_party/ffmpeg/COPYING.LGPLv2.1"),
    "\n\nNTFS resize helper (NTFS-3G)\n\n",
    include_str!("../../../third_party/ntfs-3g/COPYING"),
);

pub const STEPS: [(&str, &str); 6] = [
    ("Welcome", "sparkles"),
    ("License", "file-text"),
    ("Destination", "device-desktop"),
    ("Administrator", "user"),
    ("Review", "list-check"),
    ("Install", "download"),
];

fn text(s: &str, x: i32, y: i32, w: u32, sz: u32, color: u32) -> ui::Label {
    let v = ui::Label::new(s);
    v.set_position(x, y);
    v.set_size(w, sz + 10);
    v.set_font_size(sz);
    v.set_color(0);
    v.set_text_color(color);
    if sz > 15 {
        v.set_font(1);
    }
    v
}

fn center(
    captions: &mut Vec<(ui::Label, &'static str)>,
    page: &ui::View,
    s: &'static str,
    y: i32,
    sz: u32,
    color: u32,
) -> ui::Label {
    let v = text(s, INSET, y, INNER, sz, color);
    if !s.is_empty() {
        captions.push((v, s));
    }
    v.set_text_align(ui::TEXT_ALIGN_CENTER);
    page.add(&v);
    v
}

fn heading(
    captions: &mut Vec<(ui::Label, &'static str)>,
    page: &ui::View,
    title: &'static str,
    desc: &'static str,
) -> ui::Label {
    let tc = ui::theme::colors();
    let v = text(title, INSET, 40, INNER, 25, tc.text);
    page.add(&v);
    if !title.is_empty() {
        captions.push((v, title));
    }
    let subtitle = text(desc, INSET, 82, INNER, 14, tc.text_secondary);
    captions.push((subtitle, desc));
    page.add(&subtitle);
    v
}

fn button(title: &str, x: i32, y: i32, w: u32) -> ui::Button {
    let b = ui::Button::new(title);
    b.set_position(x, y);
    b.set_size(w, 34);
    b
}

fn check(page: &ui::View, title: &str, y: i32) -> ui::Checkbox {
    let v = ui::Checkbox::new(title);
    v.set_position(INSET, y);
    v.set_size(INNER, 26);
    v.set_text_color(ui::theme::colors().text);
    page.add(&v);
    v
}

pub fn symbol(iv: &ui::ImageView, name: &str, color: u32, sz: u32) {
    let fallback = match name {
        "user" => "users",
        "list-check" => "clipboard-check",
        _ => "circle-check",
    };
    if let Some(icon) = [name, fallback, "circle-check"]
        .iter()
        .find_map(|candidate| {
            ui::Icon::system(candidate, ui::IconType::Outline, color, sz)
                .filter(|i| i.pixels.iter().any(|pixel| pixel >> 24 != 0))
        })
    {
        iv.set_pixels(&icon.pixels, sz, sz);
    }
}

fn icon(name: &str, x: i32, y: i32, size: u32, color: u32) -> ui::ImageView {
    let iv = ui::ImageView::new(size, size);
    iv.set_position(x, y);
    symbol(&iv, name, color, size);
    iv
}

/// A drawing from the shared icon catalogue at its physical size.
pub fn drawing(iv: &ui::ImageView, path: &str, size: u32) {
    iv.load_ico(path, ui::dpi::scale_size(size, ui::theme::get_scale_factor()));
    iv.set_scale_mode(ui::SCALE_FIT);
}

fn picture(path: &str, x: i32, y: i32, size: u32) -> ui::ImageView {
    let iv = ui::ImageView::new(size, size);
    iv.set_position(x, y);
    if !path.is_empty() {
        drawing(&iv, path, size);
    }
    iv
}

/// Top of a one-line label whose text is centred on `middle`. Labels start at
/// the line origin and carry two logical pixels of leading.
fn middle(middle: i32, sz: u32) -> i32 {
    middle - (sz as i32 + 2) / 2
}

/// The active accent as a quiet tint over another surface.
pub fn tint(base: u32) -> u32 {
    let accent = ui::theme::colors().accent;
    let mix = |s: u32| (((base >> s & 255) * 3 + (accent >> s & 255)) / 4) << s;
    0xff000000 | mix(16) | mix(8) | mix(0)
}

// A flat, shadow-free selection. Reusing the renderer’s edge coverage
// keeps the corners smooth when the scale is fractional.
#[path = "../../../libs/librender/src/coverage.rs"]
mod coverage;

fn selection() -> ui::ImageView {
    let logical_w = SIDE - 28;
    let scale = ui::theme::get_scale_factor();
    let px = |n| ui::dpi::scale_size(n, scale) as i32;
    let (w, h) = (px(logical_w), px(38));
    let mut pixels = Vec::with_capacity((w * h) as usize);
    let tint = tint(ui::theme::colors().sidebar_bg) & 0x00ffffff;
    for y in 0..h {
        for x in 0..w {
            let alpha = coverage::samples(x.min(w - x - 1), y.min(h - y - 1), px(10)) * 255 / 64;
            pixels.push(tint | (alpha << 24));
        }
    }
    let iv = ui::ImageView::new(logical_w, 38);
    iv.set_pixels(&pixels, w as u32, h as u32);
    iv.set_scale_mode(ui::SCALE_STRETCH);
    iv
}

fn sidebar(win: &ui::Window) -> Vec<(ui::ImageView, ui::Label, ui::ImageView)> {
    let tc = ui::theme::colors();
    let bar = ui::View::new();
    bar.set_size(SIDE, WIN_H);
    bar.set_color(tc.sidebar_bg);
    win.add(&bar);
    let logo = ui::ImageView::from_file(
        if tc.sidebar_bg & 255 < 128 {
            "/System/media/anyos_w.png"
        } else {
            "/System/media/anyos_b.png"
        },
        132,
        46,
    );
    logo.set_position(24, 30);
    logo.set_scale_mode(ui::SCALE_FIT);
    bar.add(&logo);
    let mut steps = Vec::new();
    for (i, (name, _)) in STEPS.iter().enumerate() {
        let card = selection();
        let midpoint = 104 + 46 * i as i32 + 38 / 2;
        card.set_position(14, midpoint - 19);
        bar.add(&card);
        let iv = ui::ImageView::new(19, 19);
        iv.set_position(28, midpoint - 10);
        bar.add(&iv);
        // Left-aligned labels start at the line origin. Include the
        // two logical pixels of leading in the 14 px caption's line box.
        let title = text(name, 58, midpoint - (14 + 2) / 2, SIDE - 72, 14, tc.text);
        bar.add(&title);
        steps.push((card, title, iv));
    }
    let version = option_env!("ANYOS_VERSION").unwrap_or("");
    bar.add(&text(
        &anyos_std::format!("anyOS {}", version),
        28,
        WIN_H as i32 - 46,
        SIDE - 40,
        12,
        tc.text_secondary,
    ));
    steps
}

fn disk_row(page: &ui::View, i: usize) -> Row {
    let tc = ui::theme::colors();
    // A plain surface: cards always use the theme colour, this one is tinted.
    let card = ui::View::new();
    card.set_style(ui::STYLE_RADIUS, 10);
    card.set_position(INSET, 125 + 74 * i as i32);
    card.set_size(INNER, 66);
    // Drawing, size and check mark share the vertical centre of the card.
    let drive = picture("", 14, 11, 44);
    let name = text("", 72, 12, 272, 15, tc.text);
    let detail = text("", 72, 35, 280, 13, tc.text_secondary);
    let size = text("", 352, 33 - 12, 92, 15, tc.text_secondary);
    // Unlike left-aligned text, this is centred in the height of its label.
    size.set_text_align(ui::TEXT_ALIGN_RIGHT);
    let mark = icon("circle-check", 455, 22, 22, tc.accent);
    card.add(&drive);
    card.add(&name);
    card.add(&detail);
    card.add(&size);
    card.add(&mark);
    let hit = text("", 0, 0, INNER, 12, 0);
    hit.set_size(INNER, 66);
    hit.on_click(move |_| crate::select_slot(i));
    card.add(&hit);
    page.add(&card);
    Row {
        card,
        drive,
        name,
        detail,
        size,
        mark,
    }
}

fn password(
    captions: &mut Vec<(ui::Label, &'static str)>,
    page: &ui::View,
    title: &'static str,
    placeholder: &str,
    y: i32,
) -> ui::TextField {
    let label = text(title, INSET, y, INNER, 14, ui::theme::colors().text);
    captions.push((label, title));
    page.add(&label);
    let field = ui::TextField::new();
    field.set_position(INSET, y + 30);
    field.set_size(INNER, 38);
    field.set_password_mode(true);
    field.set_font_size(15);
    field.set_placeholder(placeholder);
    field.set_max_length(64);
    page.add(&field);
    field
}

#[path = "wireless.rs"]
mod wireless;

/// The test boot can reject a card before it reaches the radio inventory.
/// Ordinary boots get no extra controls, timers, scans or GPU queries.
fn show_diagnostics(welcome: &ui::View) {
    use anyos_std::{format, net};
    use libgpu::adapters;
    let index = (0..8).find(|&i| matches!(net::wifi_intel_status(i), Some((201, _, _, _, _))));
    let color = ui::theme::colors().text_secondary;
    let line = |y| {
        let label = text("", INSET, y, INNER, 12, color);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        welcome.add(&label);
        label
    };
    let join = button("Wi-Fi…", INSET + (INNER as i32 - 200) / 2, 323, 200);
    join.set_enabled(false);
    join.on_click(|_| wireless::open());
    welcome.add(&join);
    let wifi = line(370);
    let intel = (0..32)
        .map_while(adapters::get)
        .find(|gpu| (gpu.vendor, gpu.device, gpu.bdf) == (0x8086, 0x9b41, 0x10))
        .map(|_| line(392));
    let mut last_wifi = String::new();
    let mut last_gpu = String::new();
    let update_label = |label: &ui::Label, last: &mut String, message: String| {
        if *last == message {
            return;
        }
        let size = if ui::measure_text(&message, 0, 12).0 > INNER - 8 {
            11
        } else {
            12
        };
        label.set_font_size(size);
        label.set_text(&message);
        *last = message;
    };
    let mut update = move || {
        let status = index.and_then(net::wifi_intel_status);
        let (_, _, blocked, phase, beacons) = status.unwrap_or_default();
        let mut reason = [0; 192];
        let error = net::wifi_ax201_reason(&mut reason);
        let lang = LANGUAGE.load(core::sync::atomic::Ordering::Acquire);
        let localized = |en, de| if matches!(lang, 1 | 4) { de } else { en };
        let client = phase == 6 && blocked != Some(true) && net::wifi_supports(net::WifiSecurity::Wpa2Personal);
        join.set_enabled(client && !wireless::is_open());
        join.set_text(localized("Wi-Fi…", "WLAN…"));
        let complete = format!("{}{} Beacons · {}", beacons, if beacons == 511 { "+" } else { "" },
            if client { localized("Client ready", "Client bereit") } else { localized("Receive only", "Nur Empfang") });
        let message = match (error, blocked, phase) {
            (Some(reason), _, _) => reason,
            (_, _, _) if status.is_none() => localized("Not detected", "Nicht erkannt"),
            (_, Some(true), _) => localized("Radio disabled", "Funk deaktiviert"),
            (_, _, 0) => localized("No scan started", "Keine Suche gestartet"),
            (_, _, 6) => &complete,
            (_, _, 5) => localized("Passive scan failed", "Passive Suche fehlgeschlagen"),
            (_, _, 4) => localized("Passive scan in progress", "Passive Suche läuft"),
            (_, _, 3) => localized("Initializing", "Initialisierung"),
            (_, _, 2) => localized("Starting firmware", "Firmware startet"),
            _ => localized("Checking hardware", "Hardwareprüfung"),
        };
        update_label(
            &wifi,
            &mut last_wifi,
            format!("Intel WLAN · {} · {}", phase, message),
        );
        if let Some(label) = &intel {
            let mut gpu = [0; 192];
            let message = if let Some(why) = adapters::intel_fallback(&mut gpu) {
                format!("Intel 9B41 · 2D fallback · {}", why)
            } else if adapters::stats(0x10).is_some_and(|s| s.submissions != adapters::UNKNOWN) {
                format!("Intel 9B41 · {}", localized("2D active", "2D aktiv"))
            } else {
                String::new()
            };
            update_label(label, &mut last_gpu, message);
        }
    };
    update();
    ui::set_timer(1000, move || {
        if app().page == Page::Welcome {
            update();
        }
    });
}

fn layouts() -> ([kbd::LayoutInfo; 32], usize) {
    let mut layouts = [kbd::LayoutInfo { id: 0, code: [0; 8], label: [0; 4] }; 32];
    let count = kbd::list_layouts(&mut layouts) as usize;
    (layouts, count)
}

/// The keyboard layouts as the items of a list, in the chosen language.
pub fn layout_names() -> String {
    let (layouts, count) = layouts();
    let names: Vec<_> = layouts.iter().take(count).map(kbd::layout_name).collect();
    names.join("|")
}

pub fn build() -> InstallerApp {
    let mut captions = Vec::new();
    let tc = ui::theme::colors();
    let win = ui::Window::new_with_flags(
        "Install anyOS",
        -1,
        -1,
        WIN_W,
        WIN_H,
        // A panel like the device setup. Quit is in the menu.
        ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_SHADOW,
    );
    let steps = sidebar(&win);
    let pages = core::array::from_fn(|i| {
        let v = ui::View::new();
        v.set_position(SIDE as i32, 0);
        v.set_size(BODY, WIN_H - 72);
        v.set_color(tc.window_bg);
        v.set_visible(i == 0);
        win.add(&v);
        v
    });
    let welcome = &pages[Page::Welcome as usize];
    welcome.add(&picture(
        "/install/Installer.app/Icon.ico",
        (BODY as i32 - 72) / 2,
        24,
        72,
    ));
    center(&mut captions, welcome, "Welcome to anyOS", 104, 28, tc.text);
    center(
        &mut captions,
        welcome,
        "Set up your computer in a few steps.",
        146,
        15,
        tc.text_secondary,
    );
    let overview = ui::Card::new();
    overview.set_position(INSET, 186);
    overview.set_size(INNER, 121);
    overview.set_color(tc.card_bg);
    let lang = ui::DropDown::new("English|Deutsch|Français|Italiano|Schwizerdütsch");
    lang.set_selected_index(0);
    lang.on_selection_changed(|e| {
        if (e.index as usize) < LANG_CODES.len() {
            let a = app();
            if a.page != Page::Welcome {
                return;
            }
            LANGUAGE.store(e.index as u32, core::sync::atomic::Ordering::Release);
            anyos_std::env::set("LANG", LANG_CODES[e.index as usize]);
            anyos_std::i18n::init();
            // The clock in the menu bar takes the time zone from the language.
            // This file is in the memory of the running installation medium.
            let _ = anyos_std::fs::write_bytes("/System/settings/language.conf", LANG_CODES[e.index as usize].as_bytes());
            a.refresh_language();
        }
    });
    let (layouts, count) = layouts();
    let available = layouts.get(..count).unwrap_or_default();
    let selected = available.iter().position(|l| l.id == kbd::get_layout()).unwrap_or(0) as u32;
    let keyboard = ui::DropDown::new(&layout_names());
    keyboard.set_selected_index(selected);
    keyboard.set_enabled(!available.is_empty());
    keyboard.on_selection_changed(move |e| {
        if let Some(l) = layouts
            .get(..count)
            .and_then(|list| list.get(e.index as usize))
        {
            if kbd::set_layout(l.id) != 0 {
                ui::MessageBox::show(
                    ui::MessageBoxType::Warning,
                    "Cannot change keyboard layout.",
                    None,
                );
            }
        }
    });
    for (title, y, control) in [
        ("System language", 14, lang),
        ("Keyboard layout", 75, keyboard),
    ] {
        let caption = text(title, 24, middle(y + 16, 15), 182, 15, tc.text);
        captions.push((caption, title));
        overview.add(&caption);
        control.set_position(208, y);
        control.set_size(INNER - 232, 32);
        overview.add(&control);
    }
    let line = ui::Divider::new();
    line.set_position(24, 60);
    line.set_size(INNER - 48, 1);
    overview.add(&line);
    welcome.add(&overview);
    if anyos_std::net::wifi_ax201_test_requested() {
        show_diagnostics(welcome);
    } else {
        center(
            &mut captions,
            welcome,
            "Your keyboard selection applies immediately.",
            326,
            13,
            tc.text_secondary,
        );
        center(
            &mut captions,
            welcome,
            "You can change both settings after installation.",
            348,
            13,
            tc.text_secondary,
        );
    }
    let choice = &pages[Page::Choice as usize];
    heading(&mut captions, choice, "Installation options", "An existing anyOS installation was found.");
    for (upgrade, y, installed, title, detail) in [
        (true, 134, true, "Upgrade anyOS", "Keep accounts, files and settings."),
        (false, 246, false, "New installation", "Choose a destination for a fresh system."),
    ] {
        let card = ui::Card::new();
        card.set_position(INSET, y);
        card.set_size(INNER, 100);
        card.set_color(tc.card_bg);
        let drive = "/System/media/icons/drives/internal.ico";
        card.add(&picture(drive, 20, 22, 56));
        if installed {
            let badge = "/System/media/icons/drives/badge-anyos.ico";
            card.add(&picture(badge, 20, 22, 56));
        }
        let name = text(title, 94, 25, INNER - 140, 17, tc.text);
        let hint = text(detail, 94, 54, INNER - 140, 13, tc.text_secondary);
        captions.push((name, title));
        captions.push((hint, detail));
        card.add(&name);
        card.add(&hint);
        let arrow = icon("chevron-right", INNER as i32 - 40, 41, 18, tc.text_secondary);
        card.add(&arrow);
        let hit = text("", 0, 0, INNER, 12, 0);
        hit.set_size(INNER, 100);
        hit.on_click(move |_| app().choose_mode(upgrade));
        card.add(&hit);
        choice.add(&card);
    }

    let license = &pages[Page::License as usize];
    heading(
        &mut captions,
        license,
        "Software licenses",
        "The terms of anyOS and all included software, drivers and firmware.",
    );
    let agreement = ui::TextArea::new();
    agreement.set_position(INSET, 126);
    agreement.set_size(INNER, 238);
    agreement.set_font_size(13);
    agreement.set_text(LICENSE);
    // TextArea follows the end of new text by default. Start at the agreement title.
    agreement.set_cursor(0);
    agreement.set_read_only(true);
    license.add(&agreement);
    let accept = check(
        license,
        "I accept these licenses, including those of third-party software",
        376,
    );

    let destination = &pages[Page::Destination as usize];
    heading(
        &mut captions,
        destination,
        "Where should anyOS go?",
        "Choose a disk or partition. You’ll confirm the destination later.",
    );
    let mut rows = Vec::new();
    for i in 0..ROWS {
        rows.push(disk_row(destination, i));
    }
    let prev = button("Previous", INSET, 350, 90);
    let more = button("Next", INSET + INNER as i32 - 90, 350, 90);
    destination.add(&prev);
    destination.add(&more);
    let position = center(&mut captions, destination, "", 355, 13, tc.text_secondary);
    let disk_hint = center(&mut captions, destination, "", 209, 14, tc.text_secondary);
    let corefs = check(
        destination,
        "Add a CoreFS partition (128 MiB, experimental)",
        387,
    );
    let account = &pages[Page::Account as usize];
    heading(
        &mut captions,
        account,
        "Local administrator",
        "Sign in as root to manage this computer and recover access.",
    );
    let pw_field1 = password(
        &mut captions,
        account,
        "Password",
        "At least 4 characters",
        123,
    );
    let pw_field2 = password(
        &mut captions,
        account,
        "Confirm password",
        "Repeat your password",
        211,
    );
    let pw_error_label = text("", INSET, 285, INNER, 13, tc.text);
    pw_error_label.set_mark(ui::Mark::Error);
    account.add(&pw_error_label);
    let directory = check(
        account,
        "Set up Active Directory or LDAP after first sign-in",
        329,
    );
    let hint = "Settings will open once you sign in as root. You can also do this later.";
    let label = text(hint, INSET, 365, INNER, 13, tc.text_secondary);
    account.add(&label);
    captions.push((label, hint));

    let review = &pages[Page::Review as usize];
    let review_title = heading(
        &mut captions,
        review,
        "",
        "Check the destination before continuing.",
    );
    let target = ui::Card::new();
    target.set_position(INSET, 130);
    target.set_size(INNER, 97);
    target.set_color(tc.card_bg);
    let review_drive = picture("", 20, 20, 56);
    target.add(&review_drive);
    let review_name = text("", 94, 24, INNER - 112, 17, tc.text);
    let review_detail = text("", 94, 52, INNER - 112, 13, tc.text_secondary);
    target.add(&review_name);
    target.add(&review_detail);
    review.add(&target);
    let review_action = text("", INSET, 251, INNER, 15, tc.text);
    let review_hint = text("", INSET, 285, INNER, 14, tc.text_secondary);
    review.add(&review_action);
    review.add(&review_hint);
    let confirm = check(review, "", 354);
    let progress = &pages[Page::Install as usize];
    let install_icon = icon("download", (BODY as i32 - 48) / 2, 86, 48, tc.accent);
    progress.add(&install_icon);
    let install_logo = ui::ImageView::new(70, 55);
    install_logo.set_position((BODY as i32 - 70) / 2, 134);
    let mut mask = anyos_std::vec![0; 140 * 110];
    if libsvg_client::init() && libsvg_client::render_to_size(
        include_bytes!("../../../system/compositor/compositor/src/desktop/menulogo.svg"),
        &mut mask, 140, 110, 0,
    ) {
        for pixel in &mut mask {
            *pixel = (*pixel & 0xff000000) | (tc.text & 0xffffff);
        }
        install_logo.set_pixels(&mask, 140, 110);
        install_logo.set_scale_mode(ui::SCALE_FIT);
    }
    progress.add(&install_logo);
    let install_title = center(&mut captions, progress, "", 172, 26, tc.text);
    let install_detail = center(&mut captions, progress, "", 226, 14, tc.text_secondary);
    let progress_bar = ui::ProgressBar::new(0);
    progress_bar.set_position(INSET + 32, 230);
    progress_bar.set_size(INNER - 64, 8);
    progress.add(&progress_bar);
    let phase_label = center(
        &mut captions,
        progress,
        "Preparing installation…",
        307,
        14,
        tc.text,
    );
    let status_label = center(&mut captions, progress, "", 255, 13, tc.text_secondary);

    let footer_y = WIN_H as i32 - 54;
    let back = button("Back", WIN_W as i32 - INSET - 284, footer_y, 96);
    let next = button("Continue", WIN_W as i32 - INSET - 176, footer_y, 176);
    let show_log = button("Details", SIDE as i32 + INSET, footer_y, 100);
    let advanced = button("Advanced…", SIDE as i32 + INSET, footer_y, 130);
    win.add(&advanced);
    win.add(&back);
    win.add(&next);
    win.add(&show_log);

    InstallerApp {
        win,
        keyboard,
        captions,
        pages,
        steps,
        rows,
        prev,
        more,
        position,
        corefs,
        disk_hint,
        directory,
        pw_field1,
        pw_field2,
        pw_error_label,
        review_title,
        review_drive,
        review_name,
        review_detail,
        review_action,
        review_hint,
        confirm,
        accept,
        progress_bar,
        phase_label,
        status_label,
        install_title,
        install_logo,
        install_icon,
        install_detail,
        advanced,
        editing: false,
        back,
        next,
        show_log,
        page_offset: 0,
        disks: Vec::new(),
        installed: Vec::new(),
        selected_disk: None,
        upgrade_mode: false,
        has_upgrades: false,
        page: Page::Welcome,
        estimate: Default::default(),
        timer_id: 0,
        license_accepted: false,
        device_pid: None,
        startup_log: crate::tools::startup(),
        log_text: String::new(),
        log_win: None,
        log_textarea: None,
    }
}
