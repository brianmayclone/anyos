//! Screenshot — takes a picture of the whole screen, shows it and saves it as PNG.

#![no_std]
#![no_main]

use anyos_std::{fs, i18n, sys, String, Vec};
use libanyui_client as ui;
use ui::{form, Widget};

anyos_std::entry!(main);

const WIN_W: u32 = 560;
const WIN_H: u32 = 430;
/// Time for our own window to leave the screen before the picture is taken.
const HIDE_MS: u32 = 600;

struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

struct AppState {
    win: ui::Window,
    preview: ui::ImageView,
    hint: ui::Label,
    status: ui::Label,
    save: ui::Button,
    delay: u32,
    timer: u32,
    picture: Option<Picture>,
}

anyos_std::global_app_state!(AppState);

use png_write::encode_png;

// ---- Screen capture ----
fn capture_screen() -> Option<(u32, u32, Vec<u32>)> {
    // Get screen size to know buffer size
    let (sw, sh) = anyos_std::ui::window::screen_size();
    if sw == 0 || sh == 0 {
        return None;
    }

    let pixel_count = sw as usize * sh as usize;
    let mut buf: Vec<u32> = Vec::with_capacity(pixel_count);
    buf.resize(pixel_count, 0);

    let mut info = [0u32; 3];
    if sys::capture_screen(&mut buf, &mut info) {
        Some((info[0], info[1], buf))
    } else {
        None
    }
}

fn save_picture() {
    let Some(picture) = app().picture.as_ref() else {
        return;
    };
    let Some(mut path) = ui::FileDialog::save_file(anyos_std::i18n::t("screenshot.png")) else {
        return;
    };
    if !path.ends_with(".png") {
        path.push_str(".png");
    }
    let png = encode_png(picture.width, picture.height, &picture.pixels);
    app().status.set_text(if png.is_some_and(|bytes| fs::write_bytes(&path, &bytes).is_ok()) {
        i18n::t("Saved")
    } else {
        i18n::t("The picture could not be saved.")
    });
}

/// Step aside, wait for the chosen delay, take the picture and come back.
fn start_capture() {
    let a = app();
    if a.timer != 0 {
        return;
    }
    a.win.minimize();
    a.timer = ui::set_timer(HIDE_MS + a.delay * 1000, || {
        ui::kill_timer(app().timer);
        app().timer = 0;
        let taken = capture_screen().map(|(width, height, pixels)| Picture {
            width,
            height,
            pixels,
        });
        // A minimized window returns through the Dock only, so open a new one.
        let old = core::mem::replace(app(), build(app().delay));
        let failed = taken.is_none();
        app().picture = taken.or(old.picture);
        old.win.destroy();
        show_picture();
        if failed {
            app().status.set_text(i18n::t("The screen could not be captured."));
        }
    });
}

fn show_picture() {
    let a = app();
    a.save.set_enabled(a.picture.is_some());
    a.hint.set_visible(a.picture.is_none());
    a.preview.set_visible(a.picture.is_some());
    if let Some(p) = &a.picture {
        a.preview.set_pixels(&p.pixels, p.width, p.height);
        a.status
            .set_text(&anyos_std::format!("{} × {}", p.width, p.height));
    }
}

fn build(delay: u32) -> AppState {
    let win = ui::Window::new(i18n::t("Screenshot"), -1, -1, WIN_W, WIN_H);
    win.set_min_size(480, 320);
    let tc = ui::theme::colors();

    let footer = form::footer(&win);
    let shoot = form::action(&footer, i18n::t("Take Picture"), 140, ui::DOCK_RIGHT);
    form::primary(&shoot);
    let save = form::action(&footer, i18n::t("Save As..."), 130, ui::DOCK_RIGHT);
    let status = form::status(&footer);

    let options = ui::View::new();
    options.set_dock(ui::DOCK_TOP);
    options.set_size(WIN_W, 54);
    options.set_color(tc.window_bg);
    win.add(&options);
    let caption = ui::Label::new(i18n::t("Delay"));
    caption.set_position(24, 19);
    caption.set_size(110, 20);
    caption.set_text_color(tc.text);
    options.add(&caption);
    let choice = ui::SegmentedControl::new(&anyos_std::format!(
        "{}|3 s|10 s",
        i18n::t("None")
    ));
    choice.set_position(140, 13);
    choice.set_size(240, 28);
    choice.set_state(match delay {
        3 => 1,
        10 => 2,
        _ => 0,
    });
    choice.on_active_changed(|e| app().delay = [0, 3, 10][(e.index as usize).min(2)]);
    options.add(&choice);

    let stage = ui::View::new();
    stage.set_dock(ui::DOCK_FILL);
    stage.set_margin(24, 0, 24, 0);
    stage.set_color(tc.card_bg);
    stage.set_style(ui::STYLE_RADIUS, 10);
    win.add(&stage);
    let hint = ui::Label::new(i18n::t("Take a picture of the whole screen."));
    hint.set_dock(ui::DOCK_FILL);
    hint.set_text_align(ui::TEXT_ALIGN_CENTER);
    hint.set_text_color(tc.text_secondary);
    let preview = ui::ImageView::new(WIN_W - 72, WIN_H - 160);
    preview.set_dock(ui::DOCK_FILL);
    preview.set_margin(12, 12, 12, 12);
    preview.set_scale_mode(ui::SCALE_FIT);
    stage.add(&hint);
    stage.add(&preview);

    let mut menu = ui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("Take Picture"), 0)
        .item(2, i18n::t("Save As..."), 0)
        .separator()
        .item(3, i18n::t("Quit"), 0)
        .end_menu();
    ui::MenuBar::set(win.id(), menu.build()).on_item(|e| match e.item_id {
        1 => start_capture(),
        2 => save_picture(),
        3 => ui::quit(),
        _ => {}
    });
    shoot.on_click(|_| start_capture());
    save.on_click(|_| save_picture());
    win.on_close(|_| ui::quit());

    AppState {
        win,
        preview,
        hint,
        status,
        save,
        delay,
        timer: 0,
        picture: None,
    }
}

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let state = build(0);
    unsafe {
        APP = Some(state);
    }
    show_picture();
    ui::run();
}
