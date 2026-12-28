//! Paint — drawing application for anyOS.
//!
//! Provides freehand drawing (pencil, brush, eraser), shape tools
//! (line, rectangle, ellipse), flood fill, color picker, and BMP save/load.

#![no_std]
#![no_main]

use anyos_std::i18n;
use anyos_std::{vec, Vec};
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

// ── Color palette (18 colors, 6x3 grid) ─────────────────────────────

const PALETTE: [u32; 18] = [
    0xFF000000, // Black
    0xFFFFFFFF, // White
    0xFFFF0000, // Red
    0xFF00B050, // Green
    0xFF0070C0, // Blue
    0xFFFFD700, // Yellow
    0xFF404040, // Dark Gray
    0xFFC0C0C0, // Light Gray
    0xFF800000, // Dark Red
    0xFF006400, // Dark Green
    0xFF00008B, // Dark Blue
    0xFFFF8C00, // Orange
    0xFF8B4513, // Brown
    0xFFFF69B4, // Pink
    0xFF00CED1, // Cyan
    0xFFFF00FF, // Magenta
    0xFF800080, // Purple
    0xFF008080, // Teal
];

// ── Tool types ───────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Brush,
    Eraser,
    Line,
    Rect,
    Ellipse,
    Fill,
    Picker,
}

const TOOL_ICONS: [&str; 8] = [
    "pencil", "brush", "eraser", "line", "rectangle", "circle", "bucket", "color-picker",
];

fn tool_name(idx: usize) -> &'static str {
    const KEYS: [&str; 8] = [
        "Pencil", "Brush", "Eraser", "Straight Line", "Rectangle", "Ellipse", "Fill", "Picker",
    ];
    if idx < KEYS.len() {
        i18n::t(KEYS[idx])
    } else {
        ""
    }
}

// ── Canvas dimensions ────────────────────────────────────────────────

const CANVAS_W: u32 = 640;
const CANVAS_H: u32 = 480;
const SIDEBAR_W: u32 = 104;
const WIN_W: u32 = SIDEBAR_W + CANVAS_W + 40;
const BARS_H: u32 = ui::bars::TOOLBAR_H + ui::bars::STATUS_H;
const WIN_H: u32 = CANVAS_H + 40 + BARS_H;

// ── Application state (global, accessed from callbacks) ──────────────

static mut APP: Option<PaintApp> = None;

fn app() -> &'static mut PaintApp {
    unsafe { APP.as_mut().unwrap() }
}

struct PaintApp {
    canvas: ui::Canvas,
    tool: Tool,
    brush_size: u32,
    fg_color: u32,
    bg_color: u32,
    is_drawing: bool,
    start_x: i32,
    start_y: i32,
    last_x: i32,
    last_y: i32,
    /// Pixel snapshot for shape preview (save/restore during drag).
    snapshot: Vec<u32>,
    status_pos: ui::Label,
    status_tool: ui::Label,
    fg_swatch: ui::View,
    bg_swatch: ui::View,
    tool_buttons: [ui::IconButton; 8],
    size_label: ui::Label,
}

fn main() {
    if !ui::init() {
        anyos_std::println!("[Paint] Failed to init libanyui");
        return;
    }
    i18n::init();

    let win = ui::Window::new(
        i18n::t("Paint"),
        -1,
        -1,
        WIN_W,
        WIN_H,
    );
    win.set_min_size(440, 480);
    let tc = ui::theme::colors();

    // ── Toolbar (top) ────────────────────────────────────────────────
    let toolbar = ui::bars::toolbar(&win);
    let command = |icon: &str, title: &str| toolbar.add_tool(icon, i18n::t(title));
    let btn_new = command("file-plus", "New");
    let btn_open = command("folder-open", "Open");
    let btn_save = command("device-floppy", "Save");
    toolbar.add_separator();
    let btn_size_down = command("minus", "Thinner");
    let size_label = ui::Label::new("3 px");
    size_label.set_size(48, 30);
    size_label.set_text_align(ui::TEXT_ALIGN_CENTER);
    size_label.set_text_color(tc.text);
    toolbar.add(&size_label);
    let btn_size_up = command("plus", "Thicker");

    // ── Status bar (bottom) ──────────────────────────────────────────
    let status = ui::bars::status_bar(&win);
    let note = |x: i32, width: u32, text: &str| {
        let label = ui::Label::new(text);
        label.set_position(x, 7);
        label.set_size(width, 16);
        label.set_text_color(tc.text_secondary);
        label.set_font_size(12);
        status.add(&label);
        label
    };
    let status_tool = note(16, 150, i18n::t("Pencil"));
    let status_pos = note(180, 120, "0, 0");
    note(310, 120, "640 × 480");

    // ── Tools and colours (left) ─────────────────────────────────────
    let sidebar = ui::View::new();
    sidebar.set_dock(ui::DOCK_LEFT);
    sidebar.set_size(SIDEBAR_W, CANVAS_H);
    sidebar.set_color(tc.sidebar_bg);
    win.add(&sidebar);

    let tool_buttons: [ui::IconButton; 8] = core::array::from_fn(|i| {
        let button = ui::IconButton::new("");
        button.set_flat_style(true);
        button.set_tooltip(tool_name(i));
        sidebar.add(&button);
        button
    });

    let rims = PALETTE.map(|color| {
        // Without a rim, white is lost on a light and black on a dark sidebar.
        let rim = ui::View::new();
        rim.set_size(22, 22);
        rim.set_color(tc.input_border);
        rim.set_style(ui::STYLE_RADIUS, 11);
        sidebar.add(&rim);
        let swatch = ui::View::new();
        swatch.set_position(1, 1);
        swatch.set_size(20, 20);
        swatch.set_color(color);
        swatch.set_style(ui::STYLE_RADIUS, 10);
        rim.add(&swatch);
        for part in [&rim, &swatch] {
            part.on_click_raw(palette_click_handler, color as u64);
        }
        rim
    });

    // The background colour lies half below the drawing colour.
    let current = |color: u32| {
        let ring = ui::View::new();
        ring.set_size(36, 36);
        ring.set_color(tc.input_border);
        ring.set_style(ui::STYLE_RADIUS, 9);
        sidebar.add(&ring);
        let swatch = ui::View::new();
        swatch.set_position(2, 2);
        swatch.set_size(32, 32);
        swatch.set_color(color);
        swatch.set_style(ui::STYLE_RADIUS, 7);
        ring.add(&swatch);
        (ring, swatch)
    };
    let (bg_ring, bg_swatch) = current(0xFFFFFFFF);
    let (fg_ring, fg_swatch) = current(0xFF000000);

    // In a low window everything moves closer, so no colour is hidden.
    let arrange = move |height: u32| {
        let low = height < 12 + 4 * 42 + 12 + 6 * 28 + 12 + 54;
        let (gap, tool, size, dot) = if low { (6, 33, 32, 23) } else { (12, 42, 38, 28) };
        for (i, button) in tool_buttons.iter().enumerate() {
            let i = i as i32;
            button.set_position(12 + (38 - size) / 2 + (i % 2) * 42, gap + (i / 2) * tool);
            button.set_size(size as u32, size as u32);
        }
        let palette_y = gap + 4 * tool + gap;
        for (i, rim) in rims.iter().enumerate() {
            let i = i as i32;
            rim.set_position(13 + (i % 3) * 28, palette_y + (i / 3) * dot);
        }
        let current_y = palette_y + 6 * dot + gap;
        bg_ring.set_position(42, current_y + if low { 14 } else { 18 });
        fg_ring.set_position(22, current_y);
    };
    arrange(win.get_size().1.saturating_sub(BARS_H));

    // ── Sheet (centre) ───────────────────────────────────────────────
    let desk = ui::ScrollView::new();
    desk.set_dock(ui::DOCK_FILL);
    desk.set_color(tc.window_bg);
    win.add(&desk);
    let canvas = ui::Canvas::new(CANVAS_W, CANVAS_H);
    canvas.set_position(20, 20);
    canvas.set_interactive(true);
    canvas.set_pixel_size(CANVAS_W, CANVAS_H);
    canvas.clear(0xFFFFFFFF);
    desk.add(&canvas);

    // In a large window the sheet lies in the middle.
    let win_id = win.id();
    win.on_resize(move |_| {
        let (w, h) = ui::Control::from_id(win_id).get_size();
        arrange(h.saturating_sub(BARS_H));
        let middle = |room: u32, sheet: u32| (room.saturating_sub(sheet) / 2).max(20) as i32;
        app().canvas.set_position(
            middle(w.saturating_sub(SIDEBAR_W), CANVAS_W),
            middle(h.saturating_sub(BARS_H), CANVAS_H),
        );
    });

    // ── Initialize app state ─────────────────────────────────────────
    unsafe {
        APP = Some(PaintApp {
            canvas,
            tool: Tool::Pencil,
            brush_size: 3,
            fg_color: 0xFF000000,
            bg_color: 0xFFFFFFFF,
            is_drawing: false,
            start_x: 0,
            start_y: 0,
            last_x: 0,
            last_y: 0,
            snapshot: Vec::new(),
            status_pos,
            status_tool,
            fg_swatch,
            bg_swatch,
            tool_buttons,
            size_label,
        });
    }

    highlight_active_tool(0);

    // ── Menu bar ──
    let mut mb = ui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("New"), 0)
        .item(2, i18n::t("Open..."), 0)
        .item(3, i18n::t("Save..."), 0)
        .separator()
        .item(4, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("Edit"))
        .item(10, i18n::t("Clear Canvas"), 0)
        .end_menu()
        .menu(i18n::t("Tools"))
        .item(20, i18n::t("Pencil"), 0)
        .item(21, i18n::t("Brush"), 0)
        .item(22, i18n::t("Eraser"), 0)
        .item(23, i18n::t("Straight Line"), 0)
        .item(24, i18n::t("Rectangle"), 0)
        .item(25, i18n::t("Ellipse"), 0)
        .item(26, i18n::t("Fill"), 0)
        .item(27, i18n::t("Picker"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        1 => {
            app().canvas.clear(0xFFFFFFFF);
        }
        2 => {
            open_file();
        }
        3 => {
            save_file();
        }
        4 => ui::quit(),
        10 => {
            app().canvas.clear(0xFFFFFFFF);
        }
        20 => {
            app().tool = Tool::Pencil;
            app().status_tool.set_text(tool_name(0));
            highlight_active_tool(0);
        }
        21 => {
            app().tool = Tool::Brush;
            app().status_tool.set_text(tool_name(1));
            highlight_active_tool(1);
        }
        22 => {
            app().tool = Tool::Eraser;
            app().status_tool.set_text(tool_name(2));
            highlight_active_tool(2);
        }
        23 => {
            app().tool = Tool::Line;
            app().status_tool.set_text(tool_name(3));
            highlight_active_tool(3);
        }
        24 => {
            app().tool = Tool::Rect;
            app().status_tool.set_text(tool_name(4));
            highlight_active_tool(4);
        }
        25 => {
            app().tool = Tool::Ellipse;
            app().status_tool.set_text(tool_name(5));
            highlight_active_tool(5);
        }
        26 => {
            app().tool = Tool::Fill;
            app().status_tool.set_text(tool_name(6));
            highlight_active_tool(6);
        }
        27 => {
            app().tool = Tool::Picker;
            app().status_tool.set_text(tool_name(7));
            highlight_active_tool(7);
        }
        _ => {}
    });

    // ── Register callbacks ───────────────────────────────────────────

    // Canvas events
    app().canvas.on_mouse_down(|x, y, button| {
        on_mouse_down(x, y, button);
    });
    app().canvas.on_draw(|x, y, _button| {
        on_mouse_move(x, y);
    });
    app().canvas.on_mouse_up(|x, y, _button| {
        on_mouse_up(x, y);
    });

    // Tool buttons
    for i in 0..8u32 {
        app().tool_buttons[i as usize].on_click_raw(tool_click_handler, i as u64);
    }

    // File operations
    btn_new.on_click_raw(new_click_handler, 0);
    btn_open.on_click_raw(open_click_handler, 0);
    btn_save.on_click_raw(save_click_handler, 0);

    // Brush size
    btn_size_down.on_click_raw(size_down_handler, 0);
    btn_size_up.on_click_raw(size_up_handler, 0);

    // Open With passes the entire path after the bundle name, including spaces.
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let path = anyos_std::process::args(&mut args);
    if !path.is_empty() {
        load_image(path);
    }

    ui::run();
    ui::shutdown();
}

// ── Callback handlers (extern "C") ───────────────────────────────────

extern "C" fn tool_click_handler(_id: u32, _ev: u32, userdata: u64) {
    let idx = userdata as usize;
    let tool = match idx {
        0 => Tool::Pencil,
        1 => Tool::Brush,
        2 => Tool::Eraser,
        3 => Tool::Line,
        4 => Tool::Rect,
        5 => Tool::Ellipse,
        6 => Tool::Fill,
        7 => Tool::Picker,
        _ => return,
    };
    app().tool = tool;
    app().status_tool.set_text(tool_name(idx));
    highlight_active_tool(idx);
}

extern "C" fn palette_click_handler(_id: u32, _ev: u32, userdata: u64) {
    let color = userdata as u32;
    app().fg_color = color;
    app().fg_swatch.set_color(color);
}

extern "C" fn new_click_handler(_id: u32, _ev: u32, _userdata: u64) {
    app().canvas.clear(0xFFFFFFFF);
}

extern "C" fn open_click_handler(_id: u32, _ev: u32, _userdata: u64) {
    open_file();
}

extern "C" fn save_click_handler(_id: u32, _ev: u32, _userdata: u64) {
    save_file();
}

extern "C" fn size_down_handler(_id: u32, _ev: u32, _userdata: u64) {
    let a = app();
    if a.brush_size > 1 {
        a.brush_size -= 1;
    }
    update_size_label();
}

extern "C" fn size_up_handler(_id: u32, _ev: u32, _userdata: u64) {
    let a = app();
    if a.brush_size < 20 {
        a.brush_size += 1;
    }
    update_size_label();
}

// ── UI helpers ───────────────────────────────────────────────────────

fn highlight_active_tool(active_idx: usize) {
    let a = app();
    let tc = ui::theme::colors();
    for (i, button) in a.tool_buttons.iter().enumerate() {
        let active = i == active_idx;
        button.set_color(if active { tc.accent } else { tc.sidebar_bg });
        let color = if active { 0xFFFFFFFF } else { tc.text };
        button.set_system_icon(TOOL_ICONS[i], ui::IconType::Outline, color, 24);
    }
}

fn update_size_label() {
    let a = app();
    let text = anyos_std::format!("{} px", a.brush_size);
    a.size_label.set_text(&text);
}

fn update_status_pos(x: i32, y: i32) {
    let mut buf = [0u8; 32];
    let len = fmt_pos(x, y, &mut buf);
    if let Ok(s) = core::str::from_utf8(&buf[..len]) {
        app().status_pos.set_text(s);
    }
}

fn fmt_pos(x: i32, y: i32, buf: &mut [u8]) -> usize {
    let mut off = 0;
    off += fmt_i32(x, &mut buf[off..]);
    buf[off] = b',';
    buf[off + 1] = b' ';
    off += 2;
    off += fmt_i32(y, &mut buf[off..]);
    off
}

fn fmt_i32(val: i32, buf: &mut [u8]) -> usize {
    let mut tmp = [0u8; 14];
    let s = anyos_std::fmt::fmt_i32(&mut tmp, val);
    let b = s.as_bytes();
    buf[..b.len()].copy_from_slice(b);
    b.len()
}

fn fmt_u32(val: u32, buf: &mut [u8]) -> usize {
    let mut tmp = [0u8; 12];
    let s = anyos_std::fmt::fmt_u32(&mut tmp, val);
    let b = s.as_bytes();
    buf[..b.len()].copy_from_slice(b);
    b.len()
}

// ── Drawing logic ────────────────────────────────────────────────────

fn on_mouse_down(x: i32, y: i32, button: u32) {
    let a = app();
    a.is_drawing = true;
    a.start_x = x;
    a.start_y = y;
    a.last_x = x;
    a.last_y = y;

    // Right-click picks BG color for palette
    let color = if button == 2 { a.bg_color } else { a.fg_color };

    match a.tool {
        Tool::Pencil => {
            a.canvas.set_pixel(x, y, color);
        }
        Tool::Brush => {
            let sz = a.brush_size;
            a.canvas.fill_circle(x, y, (sz / 2) as i32, color);
        }
        Tool::Eraser => {
            let sz = a.brush_size;
            let bg = a.bg_color;
            a.canvas.fill_circle(x, y, (sz / 2) as i32, bg);
        }
        Tool::Line | Tool::Rect | Tool::Ellipse => {
            // Snapshot current pixels for preview
            let total = (CANVAS_W * CANVAS_H) as usize;
            a.snapshot.resize(total, 0);
            a.canvas.copy_pixels_to(&mut a.snapshot);
        }
        Tool::Fill => {
            a.canvas.flood_fill(x, y, color);
        }
        Tool::Picker => {
            let picked = a.canvas.get_pixel(x, y);
            if picked != 0 {
                a.fg_color = picked;
                a.fg_swatch.set_color(picked);
            }
        }
    }

    update_status_pos(x, y);
}

fn on_mouse_move(x: i32, y: i32) {
    let a = app();
    if !a.is_drawing {
        return;
    }

    let color = a.fg_color;

    match a.tool {
        Tool::Pencil => {
            a.canvas.draw_line(a.last_x, a.last_y, x, y, color);
        }
        Tool::Brush => {
            let sz = a.brush_size;
            a.canvas
                .draw_thick_line(a.last_x, a.last_y, x, y, color, sz);
        }
        Tool::Eraser => {
            let sz = a.brush_size;
            let bg = a.bg_color;
            a.canvas.draw_thick_line(a.last_x, a.last_y, x, y, bg, sz);
        }
        Tool::Line => {
            // Restore snapshot, then draw preview line
            a.canvas.copy_pixels_from(&a.snapshot);
            a.canvas.draw_line(a.start_x, a.start_y, x, y, color);
        }
        Tool::Rect => {
            a.canvas.copy_pixels_from(&a.snapshot);
            let (rx, ry, rw, rh) = rect_from_points(a.start_x, a.start_y, x, y);
            a.canvas.draw_rect(rx, ry, rw, rh, color, 1);
        }
        Tool::Ellipse => {
            a.canvas.copy_pixels_from(&a.snapshot);
            let (rx, ry, rw, rh) = rect_from_points(a.start_x, a.start_y, x, y);
            let cx = rx + (rw as i32) / 2;
            let cy = ry + (rh as i32) / 2;
            let rrx = (rw / 2) as i32;
            let rry = (rh / 2) as i32;
            a.canvas.draw_ellipse(cx, cy, rrx, rry, color);
        }
        _ => {}
    }

    a.last_x = x;
    a.last_y = y;
    update_status_pos(x, y);
}

fn on_mouse_up(x: i32, y: i32) {
    let a = app();
    if !a.is_drawing {
        return;
    }
    a.is_drawing = false;

    let color = a.fg_color;

    match a.tool {
        Tool::Line => {
            // Restore and draw final line
            a.canvas.copy_pixels_from(&a.snapshot);
            a.canvas.draw_line(a.start_x, a.start_y, x, y, color);
            a.snapshot.clear();
        }
        Tool::Rect => {
            a.canvas.copy_pixels_from(&a.snapshot);
            let (rx, ry, rw, rh) = rect_from_points(a.start_x, a.start_y, x, y);
            a.canvas.draw_rect(rx, ry, rw, rh, color, 1);
            a.snapshot.clear();
        }
        Tool::Ellipse => {
            a.canvas.copy_pixels_from(&a.snapshot);
            let (rx, ry, rw, rh) = rect_from_points(a.start_x, a.start_y, x, y);
            let cx = rx + (rw as i32) / 2;
            let cy = ry + (rh as i32) / 2;
            let rrx = (rw / 2) as i32;
            let rry = (rh / 2) as i32;
            a.canvas.draw_ellipse(cx, cy, rrx, rry, color);
            a.snapshot.clear();
        }
        _ => {}
    }

    update_status_pos(x, y);
}

/// Convert two corner points to (x, y, w, h) rectangle.
fn rect_from_points(x0: i32, y0: i32, x1: i32, y1: i32) -> (i32, i32, u32, u32) {
    let rx = x0.min(x1);
    let ry = y0.min(y1);
    let rw = (x1 - x0).unsigned_abs();
    let rh = (y1 - y0).unsigned_abs();
    (rx, ry, rw.max(1), rh.max(1))
}

// ── File operations ──────────────────────────────────────────────────

fn open_file() {
    if let Some(path) = ui::FileDialog::open_file() {
        load_image(&path);
    }
}

fn load_image(path: &str) {
    let data = match anyos_std::fs::read_to_vec(path) {
        Ok(d) => d,
        Err(_) => return,
    };

    // Probe image
    let info = match libimage_client::probe(&data) {
        Some(i) => i,
        None => return,
    };

    // Decode
    let pixel_count = (info.width as usize) * (info.height as usize);
    let mut pixels = vec![0u32; pixel_count];
    let scratch_size = info.scratch_needed as usize;
    let mut scratch = vec![0u8; if scratch_size > 0 { scratch_size } else { 1 }];

    if libimage_client::decode(&data, &mut pixels, &mut scratch).is_err() {
        return;
    }

    // If dimensions match canvas, load directly; otherwise scale to fit
    if info.width == CANVAS_W && info.height == CANVAS_H {
        app().canvas.copy_pixels_from(&pixels);
    } else {
        // Scale to canvas dimensions
        let mut scaled = vec![0u32; (CANVAS_W * CANVAS_H) as usize];
        if libimage_client::scale_image(
            &pixels,
            info.width,
            info.height,
            &mut scaled,
            CANVAS_W,
            CANVAS_H,
            libimage_client::MODE_CONTAIN,
        ) {
            // Fill with white first, then overlay
            app().canvas.clear(0xFFFFFFFF);
            app().canvas.copy_pixels_from(&scaled);
        } else {
            // Fallback: just copy what fits
            app().canvas.copy_pixels_from(&pixels);
        }
    }
}

fn save_file() {
    let path = match ui::FileDialog::save_file(anyos_std::i18n::t("image.bmp")) {
        Some(p) => p,
        None => return,
    };

    // Read pixels from canvas
    let total = (CANVAS_W * CANVAS_H) as usize;
    let mut pixels = vec![0u32; total];
    app().canvas.copy_pixels_to(&mut pixels);

    // Encode to BMP
    let bmp_size = 54 + total * 4;
    let mut bmp_buf = vec![0u8; bmp_size];
    let message = match libimage_client::encode_bmp(&pixels, CANVAS_W, CANVAS_H, &mut bmp_buf) {
        Ok(written) => match anyos_std::fs::write_bytes(&path, &bmp_buf[..written]) {
            Ok(()) => return,
            Err(error) => error.save_message(),
        },
        Err(_) => "Could not save the file",
    };
    ui::MessageBox::show(ui::MessageBoxType::Alert, anyos_std::i18n::t(message), None);
}
