#![no_std]
#![no_main]

use alloc::format;
use libanyui_client as ui;

mod thanks;

anyos_std::entry!(main);

const WIN_W: u32 = 380;
/// The tile of this program, which shows the anyOS sign.
const LOGO: &str = "/Applications/About anyOS.app/Icon.ico";
const WIN_H: u32 = 472;

/// Query total memory in bytes via sysinfo(0).
/// sysinfo(0) writes [total_frames:u32, free_frames:u32, ...] — each frame is 4 KB.
fn memory_bytes() -> u64 {
    let mut buf = [0u8; 16];
    anyos_std::sys::sysinfo(0, &mut buf);
    let total_frames = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    total_frames as u64 * 4096
}

/// The installed memory, without a place after the mark if it is zero.
fn format_memory(bytes: u64) -> alloc::string::String {
    const GB: u64 = 1 << 30;
    let tenths = (bytes * 10 + GB / 2) / GB;
    match (tenths, tenths % 10) {
        (0..=9, _) => format!("{} MB", bytes >> 20),
        (_, 0) => format!("{} GB", tenths / 10),
        _ => format!("{} GB", anyos_std::i18n::decimal(tenths)),
    }
}

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();

    // Cards that have really worked with the driver of their maker
    let mut cards = libdevices::at_work::all();
    cards.retain(|c| c.done > 0);
    let extra = cards.len() as u32 * 2 * 36;

    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(anyos_std::i18n::t("About anyOS"), -1, -1, WIN_W, WIN_H + extra, flags);

    // ── Root view ────────────────────────────────────────────────────
    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(tc.window_bg);
    win.add(&root);

    // ── Logo ─────────────────────────────────────────────────────────
    let logo = ui::ImageView::new(WIN_W, 88);
    logo.set_dock(ui::DOCK_TOP);
    logo.set_margin(0, 14, 0, 0);
    logo.set_scale_mode(ui::SCALE_FIT);
    logo.load_ico(LOGO, 256);
    root.add(&logo);

    // ── OS name (.anyOS) ─────────────────────────────────────────────
    let name_label = ui::Label::new("anyOS");
    name_label.set_dock(ui::DOCK_TOP);
    name_label.set_size(WIN_W, 40);
    name_label.set_margin(0, 8, 0, 0);
    name_label.set_font(1); // Inter Bold
    name_label.set_font_size(28);
    name_label.set_text_color(tc.text);
    name_label.set_text_align(ui::TEXT_ALIGN_CENTER);
    root.add(&name_label);

    // ── Version ──────────────────────────────────────────────────────
    let version_str = format!("Version {}", env!("ANYOS_VERSION"));
    let version_label = ui::Label::new(&version_str);
    version_label.set_dock(ui::DOCK_TOP);
    version_label.set_size(WIN_W, 20);
    version_label.set_margin(0, 0, 0, 0);
    version_label.set_font_size(13);
    version_label.set_text_color(tc.text_secondary);
    version_label.set_text_align(ui::TEXT_ALIGN_CENTER);
    root.add(&version_label);

    thanks::add(&win, &root, WIN_W);

    // ── System info card ─────────────────────────────────────────────
    let card = ui::Card::new();
    card.set_dock(ui::DOCK_TOP);
    card.set_size(WIN_W, 146 + extra);
    card.set_margin(24, 10, 24, 0);
    root.add(&card);

    // Info rows inside the card
    add_info_row(
        &card,
        anyos_std::i18n::t("Kernel"),
        "anyOS Kernel",
        0,
        tc.text,
        tc.text_secondary,
    );
    add_info_row_divider(&card, 35);
    add_info_row(
        &card,
        anyos_std::i18n::t("Architecture"),
        "x86_64",
        36,
        tc.text,
        tc.text_secondary,
    );
    add_info_row_divider(&card, 71);

    let cpus = format!("{}", anyos_std::sys::cpu_count());
    add_info_row(&card, anyos_std::i18n::t("Processors"), &cpus, 72, tc.text, tc.text_secondary);
    add_info_row_divider(&card, 107);

    let mem = format_memory(memory_bytes());
    add_info_row(&card, anyos_std::i18n::t("Memory"), &mem, 108, tc.text, tc.text_secondary);
    let mut y = 144;
    for c in &cards {
        let version = if c.version.is_empty() { anyos_std::i18n::t("Unknown") } else { &c.version };
        for (label, value) in [("Graphics", c.name.as_str()), ("Graphics driver", version)] {
            add_info_row_divider(&card, y - 1);
            add_info_row(&card, anyos_std::i18n::t(label), value, y, tc.text, tc.text_secondary);
            y += 36;
        }
    }

    // ── Copyright ────────────────────────────────────────────────────
    let copyright1 = ui::Label::new("Copyright 2024-2027");
    copyright1.set_dock(ui::DOCK_TOP);
    copyright1.set_size(WIN_W, 16);
    copyright1.set_margin(0, 14, 0, 0);
    copyright1.set_font_size(11);
    copyright1.set_text_color(tc.text_secondary);
    copyright1.set_text_align(ui::TEXT_ALIGN_CENTER);
    root.add(&copyright1);

    let copyright2 = ui::Label::new("Christian Moeller & Mike Strathmann");
    copyright2.set_dock(ui::DOCK_TOP);
    copyright2.set_size(WIN_W, 16);
    copyright2.set_margin(0, 2, 0, 0);
    copyright2.set_font_size(11);
    copyright2.set_text_color(tc.text_secondary);
    copyright2.set_text_align(ui::TEXT_ALIGN_CENTER);
    root.add(&copyright2);

    // ── OK button ────────────────────────────────────────────────────
    let btn_row = ui::View::new();
    btn_row.set_dock(ui::DOCK_TOP);
    btn_row.set_size(WIN_W, 50);
    btn_row.set_margin(0, 6, 0, 0);

    let btn = ui::Button::new("OK");
    btn.set_position((WIN_W / 2 - 40) as i32, 10);
    btn.set_size(80, 30);
    btn.on_click(|_| {
        ui::quit();
    });
    btn_row.add(&btn);
    root.add(&btn_row);

    // ── Keyboard: ESC to close ───────────────────────────────────────
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::quit();
        }
    });

    win.on_close(|_| {
        ui::quit();
    });

    ui::run();
}

/// Add a label-value row inside the card at absolute y position.
fn add_info_row(
    card: &ui::Card,
    label_text: &str,
    value_text: &str,
    y: i32,
    label_color: u32,
    value_color: u32,
) {
    let label = ui::Label::new(label_text);
    label.set_position(16, y + 8);
    label.set_size(100, 20);
    label.set_font_size(13);
    label.set_text_color(label_color);
    card.add(&label);

    let value = ui::Label::new(value_text);
    value.set_position(116, y + 7);
    value.set_size(200, 20);
    value.set_font_size(13);
    value.set_text_color(value_color);
    value.set_text_align(ui::TEXT_ALIGN_RIGHT);
    card.add(&value);
}

/// Add a thin divider inside the card at absolute y position.
fn add_info_row_divider(card: &ui::Card, y: i32) {
    let div = ui::Divider::new();
    div.set_position(12, y);
    div.set_size(308, 1);
    card.add(&div);
}
