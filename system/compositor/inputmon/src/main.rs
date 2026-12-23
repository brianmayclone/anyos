#![no_std]
#![no_main]

anyos_std::entry!(main);

#[path = "../../shared/src/tray.rs"]
mod tray;
mod power;
mod power_policy;
use tray::Popup;

use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_STATUS_ICON_CLICK,
    EVT_WINDOW_CLOSE,
};
use libconf_schema::{manifest, RegistryScope, ServiceSchema};

// ── Constants ────────────────────────────────────────────────────────────────

const ICON_ID: u32 = 1;
const POPUP_W: u32 = 240;
const BORDERLESS: u32 = 0x01;

const PAD: i32 = 16;
const ROW_H: i32 = 32;

// Theme colors
const COLOR_CARD_BG: u32 = 0xFF2C2C2C;
const COLOR_TEXT: u32 = 0xFFE6E6E6;
const COLOR_DIVIDER: u32 = 0xFF444444;
const COLOR_RADIO_ON: u32 = 0xFF007AFF;
const COLOR_RADIO_OFF: u32 = 0xFF666666;
const COLOR_RADIO_DOT: u32 = 0xFFFFFFFF;

const FONT_SIZE_LARGE: u16 = 16;
const FONT_SIZE_NORMAL: u16 = 13;
const INPUTMON_DIRS: &[&str] = &["config"];
const INPUTMON_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[];
const INPUTMON_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const INPUTMON_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/input",
    RegistryScope::User,
    1,
    INPUTMON_DIRS,
    INPUTMON_DEFAULTS,
    INPUTMON_MIGRATIONS,
);
const INPUTMON_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("inputmon", &INPUTMON_MANIFEST);

fn draw_layout_icon(
    pixels: &mut tray::Icon,
    layouts: &[anyos_std::kbd::LayoutInfo],
    current_id: u32,
) {
    pixels.fill(0);
    let dark = anyos_std::ui::window::get_theme() == 0;
    let (tile, ink) = if dark { (0xffe6e6ec,0xff292932) } else { (0xff34343b,0xfff9f9ff) };
    let code = core::str::from_utf8(find_label(layouts, current_id)).unwrap_or("?");
    let label = code.get(..2).unwrap_or(code);
    let mut surface = tray::Surface::icon(pixels);
    surface.fill_rounded_rect_aa(0, 1, 16, 14, 3, tile);
    let mut size = 10;
    while size > 7 && surface.text_width(1, size, label) > 14 {
        size -= 1;
    }
    let x = (16 - surface.text_width(1, size, label) as i32) / 2;
    let y = anyos_std::ui::window::font_caption_y(16, 1, size);
    surface.text(x, y, ink, 1, size, label);
}

fn find_label(layouts: &[anyos_std::kbd::LayoutInfo], id: u32) -> &[u8] {
    for l in layouts {
        if l.id == id {
            let len = l.label.iter().position(|&b| b == 0).unwrap_or(4);
            return &l.label[..len];
        }
    }
    b"??"
}

// ── Config persistence ───────────────────────────────────────────────────────

fn load_config() {
    let id = INPUTMON_SCHEMA.read_i64("config/layout")
        .and_then(|id|u32::try_from(id).ok())
        .unwrap_or_else(anyos_std::kbd::system_layout);
    anyos_std::kbd::set_layout(id);
}

fn save_config(id: u32) {
    let _ = INPUTMON_SCHEMA.write_i64("config/layout", id as i64);
}

// ── Popup drawing ────────────────────────────────────────────────────────────

fn popup_height(layout_count: usize) -> u32 {
    (PAD + 28 + 8 + (layout_count as i32) * ROW_H + PAD) as u32
}

fn draw_popup(
    win: &Popup,
    layouts: &[anyos_std::kbd::LayoutInfo],
    layout_count: usize,
    current_id: u32,
) {
    let h = popup_height(layout_count);
    let mut surface = win.canvas();

    let light = anyos_std::ui::window::get_theme() != 0;
    let ink = if light { 0xFF20232A } else { COLOR_TEXT };
    // Card background
    surface.fill(0x00000000);
    surface.fill_rounded_rect_aa(
        0,
        0,
        POPUP_W,
        h,
        8,
        if light { 0xFFFAFAFC } else { COLOR_CARD_BG },
    );

    let mut y = PAD;

    // Title
    surface.text(PAD, y + 4, ink, 0, FONT_SIZE_LARGE, "Keyboard");
    y += 28;

    // Divider
    surface.fill_rect(
        PAD,
        y,
        POPUP_W - PAD as u32 * 2,
        1,
        if light { 0xFFDDDDE3 } else { COLOR_DIVIDER },
    );
    y += 8;

    // Layout rows with radio buttons
    for i in 0..layout_count {
        let selected = layouts[i].id == current_id;

        // Radio button
        let radio_cx = PAD + 10;
        let radio_cy = y + 14;
        if selected {
            surface.fill_circle_aa(radio_cx, radio_cy, 7, COLOR_RADIO_ON);
            surface.fill_circle_aa(radio_cx, radio_cy, 3, COLOR_RADIO_DOT);
        } else {
            surface.draw_circle_aa(radio_cx, radio_cy, 7, COLOR_RADIO_OFF);
        }

        // Label text
        let code = anyos_std::kbd::code_str(&layouts[i].code);
        let label_text = anyos_std::kbd::label_str(&layouts[i].label);
        let mut text_buf = [0u8; 16];
        let tlen = fmt_layout_text(label_text, code, &mut text_buf);
        let text = core::str::from_utf8(&text_buf[..tlen]).unwrap_or("");
        surface.text(PAD + 28, y + 8, ink, 0, FONT_SIZE_NORMAL, text);

        y += ROW_H;
    }
}

fn fmt_layout_text<'a>(label: &str, code: &str, buf: &'a mut [u8; 16]) -> usize {
    let mut pos = 0;
    for &b in label.as_bytes() {
        if pos < 16 {
            buf[pos] = b;
            pos += 1;
        }
    }
    while pos < 4 {
        if pos < 16 {
            buf[pos] = b' ';
            pos += 1;
        }
    }
    if pos < 16 {
        buf[pos] = b' ';
        pos += 1;
    }
    if pos < 16 {
        buf[pos] = b' ';
        pos += 1;
    }
    for &b in code.as_bytes() {
        if pos < 16 {
            buf[pos] = b;
            pos += 1;
        }
    }
    pos
}

// ── Main ─────────────────────────────────────────────────────────────────────

fn main() {
    anyos_std::process::sleep(500);
    let _ = INPUTMON_SCHEMA.register();

    // Initialize libfont
    if !libfont_client::init() {
        anyos_std::println!("inputmon: libfont init failed");
        return;
    }

    let client = match TrayClient::init() {
        Some(c) => c,
        None => return,
    };

    load_config();
    anyos_std::i18n::init();
    let mut battery = power::Monitor::default();

    let mut layouts = [anyos_std::kbd::LayoutInfo {
        id: 0,
        code: [0; 8],
        label: [0; 4],
    }; 8];
    let layout_count = anyos_std::kbd::list_layouts(&mut layouts) as usize;
    let mut current_id = anyos_std::kbd::get_layout();

    let mut icon_pixels = [0u32; 48 * 48];
    draw_layout_icon(&mut icon_pixels, &layouts[..layout_count], current_id);
    client.set_icon(ICON_ID, &icon_pixels);

    let mut popup: Option<Popup> = None;
    let mut theme = anyos_std::ui::window::get_theme();

    loop {
        while let Some(event) = client.poll_event() {
            match event.event_type {
                EVT_STATUS_ICON_CLICK if event.arg1 == power::ICON => {
                    if let Some(win) = popup.take() {
                        client.destroy_window(&win);
                    }
                    battery.toggle(&client, theme != 0);
                }
                EVT_STATUS_ICON_CLICK if event.arg1 == ICON_ID => {
                    battery.close(&client);
                    if popup.is_some() {
                        if let Some(ref p) = popup {
                            client.destroy_window(p);
                        }
                        popup = None;
                    } else {
                        open_popup(
                            &client,
                            &mut popup,
                            &layouts[..layout_count],
                            layout_count,
                            current_id,
                        );
                    }
                }
                EVT_MOUSE_DOWN => {
                    if let Some(ref win) = popup {
                        if event.window_id == win.id {
                            let click_y = win.logical(event.arg2);
                            let first_row_y = PAD + 28 + 8;
                            if click_y >= first_row_y {
                                let row = ((click_y - first_row_y) / ROW_H) as usize;
                                if row < layout_count {
                                    let new_id = layouts[row].id;
                                    anyos_std::kbd::set_layout(new_id);
                                    current_id = new_id;
                                    save_config(new_id);

                                    draw_layout_icon(
                                        &mut icon_pixels,
                                        &layouts[..layout_count],
                                        new_id,
                                    );
                                    client.set_icon(ICON_ID, &icon_pixels);

                                    draw_popup(win, &layouts[..layout_count], layout_count, new_id);
                                    client.present(win);
                                }
                            }
                        }
                    }
                }
                EVT_KEY_DOWN if event.arg1 != 0x103 => {}
                EVT_FOCUS_LOST | EVT_WINDOW_CLOSE | EVT_KEY_DOWN => {
                    battery.dismiss(&client, event.window_id);
                    if let Some(ref win) = popup {
                        if event.window_id == win.id {
                            client.destroy_window(win);
                            popup = None;
                        }
                    }
                }
                _ => {}
            }
        }
        let next = anyos_std::ui::window::get_theme();
        battery.update(&client, next != 0, theme != next);
        if theme != next {
            theme = next;
            draw_layout_icon(&mut icon_pixels, &layouts[..layout_count], current_id);
            client.set_icon(ICON_ID, &icon_pixels);
            if let Some(ref win) = popup {
                draw_popup(win, &layouts[..layout_count], layout_count, current_id);
                client.present(win);
            }
        }
        anyos_std::process::sleep(100);
    }
}

fn open_popup(
    client: &TrayClient,
    popup: &mut Option<Popup>,
    layouts: &[anyos_std::kbd::LayoutInfo],
    layout_count: usize,
    current_id: u32,
) {
    let h = popup_height(layout_count);
    let win = match Popup::open(client, POPUP_W, h, BORDERLESS) {
        Some(w) => w,
        None => return,
    };
    draw_popup(&win, layouts, layout_count, current_id);
    client.present(&win);
    *popup = Some(win);
}
