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

// ---- PNG Encoder ----

/// CRC-32 lookup table (IEEE 802.3 polynomial)
fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0u32;
    while i < 256 {
        let mut crc = i;
        let mut j = 0;
        while j < 8 {
            if crc & 1 != 0 {
                crc = 0xEDB88320 ^ (crc >> 1);
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i as usize] = crc;
        i += 1;
    }
    table
}

fn crc32(table: &[u32; 256], data: &[u8]) -> u32 {
    let mut crc = 0xFFFFFFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn crc32_update(table: &[u32; 256], crc: u32, data: &[u8]) -> u32 {
    let mut c = crc;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Encode ARGB pixel data as a PNG file (uncompressed deflate stored blocks).
fn encode_png(width: u32, height: u32, pixels: &[u32]) -> Vec<u8> {
    let crc_table = crc32_table();

    let row_bytes = 1 + width as usize * 3; // filter byte + RGB
    let total_raw = height as usize * row_bytes;

    // Deflate stored block parameters
    let max_block: usize = 65535;
    let num_full = total_raw / max_block;
    let last_size = total_raw % max_block;
    let num_blocks = num_full + if last_size > 0 { 1 } else { 0 };

    // IDAT data size: zlib_header(2) + blocks(5 each) + raw_data + adler32(4)
    let idat_data_size = 2 + num_blocks * 5 + total_raw + 4;

    // Total PNG: sig(8) + IHDR(25) + IDAT(12+data) + IEND(12)
    let total_size = 8 + 25 + 12 + idat_data_size + 12;
    let mut out = Vec::with_capacity(total_size);

    // PNG Signature
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR chunk
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // color type: RGB
    write_chunk(&mut out, &crc_table, b"IHDR", &ihdr);

    // IDAT chunk — build data inline
    out.extend_from_slice(&(idat_data_size as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(b"IDAT");

    // Zlib header (deflate, no dict, compression level 1)
    out.push(0x78);
    out.push(0x01);

    // Build raw filtered pixel data and write as stored deflate blocks
    // We process the pixel data in chunks of max_block bytes
    let mut adler_a: u32 = 1;
    let mut adler_b: u32 = 0;
    let mut raw_offset = 0usize;
    let mut pixel_row = 0u32;
    let mut pixel_col = 0u32;
    let mut in_filter_byte = true;

    let mut block_buf = Vec::with_capacity(max_block);

    while raw_offset < total_raw {
        block_buf.clear();
        let remaining = total_raw - raw_offset;
        let block_size = remaining.min(max_block);
        let is_last = raw_offset + block_size >= total_raw;

        // Fill block buffer with raw pixel data
        let mut filled = 0;
        while filled < block_size {
            if in_filter_byte {
                block_buf.push(0); // filter byte: None
                in_filter_byte = false;
                filled += 1;
            } else {
                let idx = pixel_row as usize * width as usize + pixel_col as usize;
                let argb = if idx < pixels.len() { pixels[idx] } else { 0 };
                block_buf.push(((argb >> 16) & 0xFF) as u8); // R
                filled += 1;
                if filled < block_size {
                    block_buf.push(((argb >> 8) & 0xFF) as u8); // G
                    filled += 1;
                }
                if filled < block_size {
                    block_buf.push((argb & 0xFF) as u8); // B
                    filled += 1;
                }

                pixel_col += 1;
                if pixel_col >= width {
                    pixel_col = 0;
                    pixel_row += 1;
                    in_filter_byte = true;
                }
            }
        }

        // Update Adler-32
        for &b in &block_buf {
            adler_a = (adler_a + b as u32) % 65521;
            adler_b = (adler_b + adler_a) % 65521;
        }

        // Write stored block header
        out.push(if is_last { 0x01 } else { 0x00 });
        let len = block_size as u16;
        out.push((len & 0xFF) as u8);
        out.push((len >> 8) as u8);
        let nlen = !len;
        out.push((nlen & 0xFF) as u8);
        out.push((nlen >> 8) as u8);

        // Write block data
        out.extend_from_slice(&block_buf);

        raw_offset += block_size;
    }

    // Adler-32 checksum (big-endian)
    let adler = (adler_b << 16) | adler_a;
    out.extend_from_slice(&adler.to_be_bytes());

    // IDAT CRC (over "IDAT" + all data bytes)
    let crc = crc32(&crc_table, &out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());

    // IEND chunk
    write_chunk(&mut out, &crc_table, b"IEND", &[]);

    out
}

fn write_chunk(out: &mut Vec<u8>, crc_table: &[u32; 256], chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    // CRC over type + data
    let mut crc = 0xFFFFFFFFu32;
    crc = crc32_update(crc_table, crc, chunk_type);
    crc = crc32_update(crc_table, crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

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
    app().status.set_text(if fs::write_bytes(&path, &png).is_ok() {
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
