#![no_std]
#![no_main]

use anyos_std::{format, String};
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

// ---- Sample text ----
const SAMPLE: &str = "The quick brown fox jumps over the lazy dog";
const SAMPLE_UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const SAMPLE_LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const SAMPLE_DIGITS: &str = "0123456789";
const SAMPLE_SYMBOLS: &str = "!@#$%^&*()-=[]{}|;':\",./<>?";

// ---- Preview sizes ----
const SIZES: [u16; 5] = [48, 36, 24, 18, 13];

// ---- State ----
struct AppState {
    font_id: u32,
    font_path: String,
    font_name: String,
    scroll_y: i32,
    scroll_max: i32,
    canvas: ui::Canvas,
    win: ui::Window,
    needs_redraw: bool,
}

anyos_std::global_app_state!(AppState);

fn basename(path: &str) -> &str {
    anyos_std::path::basename(path)
}

fn render() {
    let tc = ui::theme::colors();
    let (bg, text, text_dim, divider, cell_bg) =
        (tc.window_bg, tc.text, tc.text_secondary, tc.separator, tc.card_bg);
    let a = app();
    let canvas = &a.canvas;
    let font_id = a.font_id;
    let scroll_y = a.scroll_y;

    // Get canvas dimensions from the canvas height (which updates on dock resize)
    let canvas_h = canvas.get_height();
    let ww = canvas.get_stride() as i32;
    let wh = canvas_h as i32;
    // Samples continue on the next line instead of leaving the window.
    let sample = |mut y: i32, size: u16, text_value: &str| {
        let mut rest = text_value;
        while !rest.is_empty() {
            let (line, next) = fit(rest, font_id as u16, size, (ww - 32).max(1) as u32);
            let (_, height) = ui::measure_text(line, font_id as u16, size);
            if y > -(height as i32) && y < wh {
                canvas.draw_text(16, y, text, font_id, size, line);
            }
            y += height as i32;
            rest = next;
        }
        y
    };

    canvas.clear(bg);

    let mut y: i32 = 12 - scroll_y;

    // Font name header
    let name = if a.font_name.is_empty() {
        anyos_std::i18n::t("System Font (Inter)")
    } else {
        &a.font_name
    };
    canvas.draw_text(16, y, text, 1, 18, name); // font_id 1 = bold
    y += 28;

    if !a.font_path.is_empty() {
        canvas.draw_text(16, y, text_dim, 0, 13, &a.font_path);
        y += 20;
    }

    // Divider
    canvas.fill_rect(16, y, (ww - 32) as u32, 1, divider);
    y += 12;

    // Sample text at different sizes
    for &sz in &SIZES {
        let label = format!("{}px", sz);
        canvas.draw_text(16, y, text_dim, 0, 11, &label);
        y += 14;

        y = sample(y, sz, anyos_std::i18n::t(SAMPLE)) + 16;
    }

    // Divider
    canvas.fill_rect(16, y, (ww - 32) as u32, 1, divider);
    y += 16;

    // Character sets
    canvas.draw_text(16, y, text_dim, 0, 13, anyos_std::i18n::t("Uppercase"));
    y += 18;
    y = sample(y, 24, SAMPLE_UPPER) + 8;

    canvas.draw_text(16, y, text_dim, 0, 13, anyos_std::i18n::t("Lowercase"));
    y += 18;
    y = sample(y, 24, SAMPLE_LOWER) + 8;

    canvas.draw_text(16, y, text_dim, 0, 13, anyos_std::i18n::t("Digits"));
    y += 18;
    y = sample(y, 24, SAMPLE_DIGITS) + 8;

    canvas.draw_text(16, y, text_dim, 0, 13, anyos_std::i18n::t("Symbols"));
    y += 18;
    y = sample(y, 24, SAMPLE_SYMBOLS) + 8;

    // Divider
    canvas.fill_rect(16, y, (ww - 32) as u32, 1, divider);
    y += 16;

    // Character grid (ASCII 33-126)
    canvas.draw_text(16, y, text_dim, 0, 13, anyos_std::i18n::t("Character Grid"));
    y += 20;

    let cell_sz: i32 = 40;
    let cols = ((ww - 32) / (cell_sz + 4)).max(1);
    let mut col: i32 = 0;
    for ch in 33u8..=126 {
        let cx = 16 + col * (cell_sz + 4);
        let cy = y;

        if cy > -cell_sz && cy < wh + cell_sz {
            canvas.fill_rect(cx, cy, cell_sz as u32, cell_sz as u32, cell_bg);

            let mut buf = [0u8; 4];
            let s = (ch as char).encode_utf8(&mut buf);
            let (tw, th) = ui::measure_text(s, font_id as u16, 20);
            let tx = cx + (cell_sz - tw as i32) / 2;
            let ty = cy + (cell_sz - th as i32) / 2;
            canvas.draw_text(tx, ty, text, font_id, 20, s);
        }

        col += 1;
        if col >= cols {
            col = 0;
            y += cell_sz + 4;
        }
    }
    if col > 0 {
        y += cell_sz + 4;
    }
    a.scroll_max = (y + scroll_y + 8 - wh).max(0);
    // The window may have grown at the end of the page.
    if scroll_y > a.scroll_max {
        a.scroll_y = a.scroll_max;
        render();
    }
}

/// The part of `text` that fits into `width` and the rest. Words stay whole.
fn fit(text: &str, font: u16, size: u16, width: u32) -> (&str, &str) {
    if ui::measure_text(text, font, size).0 <= width {
        return (text, "");
    }
    let mut end = text.chars().next().map_or(0, char::len_utf8);
    for (i, _) in text.char_indices().skip(2) {
        if ui::measure_text(&text[..i], font, size).0 > width {
            break;
        }
        end = i;
    }
    let cut = text[..end].rfind(' ').filter(|n| *n > 0).unwrap_or(end);
    (&text[..cut], text[cut..].trim_start())
}

fn scroll_by(delta: i32) {
    let a = app();
    a.scroll_y = (a.scroll_y + delta).clamp(0, a.scroll_max);
    a.needs_redraw = true;
}

fn unreadable(path: &str) {
    let text = anyos_std::i18n::tf("Cannot open {}", &[&basename(path)]);
    ui::MessageBox::show(ui::MessageBoxType::Alert, &text, None);
}

fn open_font() {
    if let Some(path) = ui::FileDialog::open_file() {
        if let Some(fid) = libfont_client::load(&path) {
            let a = app();
            a.font_id = fid;
            a.font_name = String::from(basename(&path));
            a.scroll_y = 0;
            a.win.set_title(&anyos_std::i18n::tf("Font Viewer - {}", &[&(&a.font_name)]));
            a.font_path = path;
            a.needs_redraw = true;
        } else {
            unreadable(&path);
        }
    }
}

fn main() {
    // Reads the files that are opened. The window has its own access to fonts.
    if !ui::init() || !libfont_client::init() {
        return;
    }
    anyos_std::i18n::init();

    let win = ui::Window::new(anyos_std::i18n::t("Font Viewer"), -1, -1, 640, 500);
    win.set_min_size(360, 260);
    win.set_color(ui::theme::colors().window_bg);

    // Menu
    let mut mb = ui::MenuBarBuilder::new()
        .menu(anyos_std::i18n::t("Font Viewer"))
        .item(100, anyos_std::i18n::t("About Font Viewer"), 0)
        .separator()
        .item(199, anyos_std::i18n::t("Quit"), 0)
        .end_menu()
        .menu(anyos_std::i18n::t("File"))
        .item(200, anyos_std::i18n::t("Open Font..."), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        100 => ui::show_about(),
        199 => ui::quit(),
        200 => open_font(),
        _ => {}
    });

    // Canvas (DOCK_FILL)
    let canvas = ui::Canvas::new(640, 500);
    canvas.set_dock(ui::DOCK_FILL);
    win.add(&canvas);

    // Check if a font path was passed as argument
    let mut font_id: u32 = 0;
    let mut font_path = String::new();
    let mut font_name = String::new();

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf);
    if !args.is_empty() {
        let path = args.trim();
        if !path.is_empty() {
            if let Some(fid) = libfont_client::load(path) {
                font_id = fid;
                font_path = String::from(path);
                font_name = String::from(basename(path));
                win.set_title(&anyos_std::i18n::tf("Font Viewer - {}", &[&(basename(path))]));
            } else {
                unreadable(path);
            }
        }
    }

    // Initialize global state
    unsafe {
        APP = Some(AppState {
            font_id,
            font_path,
            font_name,
            scroll_y: 0,
            scroll_max: 0,
            canvas,
            win,
            needs_redraw: true,
        });
    }

    // Initial render
    render();

    // Keyboard events for scrolling
    app().win.on_key_down(|ke| match ke.keycode {
        ui::KEY_UP => scroll_by(-40),
        ui::KEY_DOWN => scroll_by(40),
        ui::KEY_PAGE_UP => scroll_by(-200),
        ui::KEY_PAGE_DOWN => scroll_by(200),
        ui::KEY_HOME => scroll_by(i32::MIN / 2),
        ui::KEY_END => scroll_by(i32::MAX / 2),
        _ => {}
    });

    app().canvas.on_wheel(|steps| scroll_by(-steps * 40));

    // Resize handler
    app().win.on_resize(|_| {
        app().needs_redraw = true;
    });

    // Redraw timer (check if needs_redraw, render if so)
    ui::set_timer(32, || {
        if app().needs_redraw {
            app().needs_redraw = false;
            render();
        }
    });

    app().win.on_theme_changed(|_| render());
    app().win.on_close(|_| {
        ui::quit();
    });

    ui::run();
}
