//! Common layout helpers for the Settings app.
//!
//! Provides reusable building blocks for constructing settings page UIs with
//! consistent styling: page headers, section cards, setting rows, info rows,
//! toggles, and separators.  All colors come from the active theme palette.

use libanyui_client as ui;
#[allow(unused_imports)]
use ui::Widget;

// ── Theme colour accessors ────────────────────────────────────────────────

/// Page/panel background.
pub fn bg() -> u32 {
    ui::theme::colors().window_bg
}
/// Card background.
pub fn card_bg() -> u32 {
    ui::theme::colors().card_bg
}
/// Primary text colour.
pub fn text() -> u32 {
    ui::theme::colors().text
}
/// Dimmed / secondary text colour.
pub fn text_dim() -> u32 {
    ui::theme::colors().text_secondary
}
/// Accent colour (links, selection highlights).
pub fn accent() -> u32 {
    ui::theme::colors().accent
}

/// The chosen row of the sidebar, as in the Finder.
pub fn selection() -> u32 {
    ui::theme::colors().control_bg
}

/// Symbols on screen, to draw them again when the display scale changes.
static mut SYMBOLS: anyos_std::Vec<(ui::ImageView, &'static str, u32)> = anyos_std::Vec::new();

pub fn symbol(name: &'static str, size: u32) -> Option<ui::ImageView> {
    let view = symbol_icon(name, size)?.into_image_view(size, size);
    let symbols = unsafe { &mut *core::ptr::addr_of_mut!(SYMBOLS) };
    if symbols.len() >= 128 {
        // Pages are built again and again; forget those that are gone.
        symbols.retain(|(view, _, _)| view.get_size().0 != 0);
    }
    symbols.push((view, name, size));
    Some(view)
}

/// Draw all symbols for the current scale of the display.
pub fn refresh_symbols() {
    for (view, name, size) in unsafe { &*core::ptr::addr_of!(SYMBOLS) } {
        if let Some(icon) = symbol_icon(name, *size) {
            view.set_pixels(&icon.pixels, icon.width, icon.height);
        }
    }
}

fn symbol_icon(name: &str, size: u32) -> Option<ui::Icon> {
    let color = match name {
        "user" | "world" | "home" | "wifi" => 0xFF398DDE,
        "refresh" | "bolt" | "check" => 0xFF2CB07E,
        "volume" | "apps" | "layout-bottombar" => 0xFFA36CDA,
        "devices" | "database" | "cpu" => 0xFFE88B39,
        _ => 0xFF469CC0,
    };
    // Drawn at the physical size, otherwise the lines turn coarse when scaled.
    let physical = (size * ui::theme::get_scale_factor().max(100) + 50) / 100;
    ui::Icon::system(name, ui::IconType::Outline, color, physical)
}

pub fn section_title(parent: &ui::View, title: &str) {
    let label = ui::Label::new(title);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(552, 21);
    label.set_font_size(14);
    label.set_margin(26, 10, 24, 0);
    label.set_text_color(text());
    parent.add(&label);
}

// ── Page header ─────────────────────────────────────────────────────────────

/// Build a page header with a large title and an optional subtitle.
///
/// Both labels are docked to the top of `panel` with appropriate margins.
pub fn build_page_header(panel: &ui::View, title: &str, subtitle: &str) {
    let title_lbl = ui::Label::new(title);
    title_lbl.set_dock(ui::DOCK_TOP);
    title_lbl.set_size(600, 40);
    title_lbl.set_font_size(24);
    title_lbl.set_text_color(text());
    title_lbl.set_margin(24, 16, 24, 0);
    panel.add(&title_lbl);

    if !subtitle.is_empty() {
        let sub = ui::Label::new(subtitle);
        sub.set_dock(ui::DOCK_TOP);
        sub.set_size(600, 20);
        sub.set_auto_size(true);
        sub.set_font_size(12);
        sub.set_text_color(text_dim());
        sub.set_margin(24, 2, 24, 10);
        panel.add(&sub);
    }
}

// ── Section cards ───────────────────────────────────────────────────────────

/// Build a fixed-height section card inside `parent`.
pub fn build_section_card(parent: &ui::View, height: u32) -> ui::Card {
    let card = ui::Card::new();
    card.set_dock(ui::DOCK_TOP);
    card.set_size(600, height);
    card.set_margin(24, 8, 24, 8);
    card.set_color(card_bg());
    parent.add(&card);
    card
}

/// Build a section card that auto-sizes based on its content.
pub fn build_auto_card(parent: &ui::View) -> ui::Card {
    let card = ui::Card::new();
    card.set_dock(ui::DOCK_TOP);
    card.set_size(600, 0);
    card.set_margin(24, 8, 24, 8);
    card.set_color(card_bg());
    card.set_auto_size(true);
    parent.add(&card);
    card
}

// ── Setting rows ────────────────────────────────────────────────────────────

/// Build a standard setting row inside a card.
///
/// The row is 44px tall, docked to the top, and contains a left-aligned label.
/// If `first` is `true` an extra top margin is added. Returns the row View so
/// that additional controls (toggles, value labels, etc.) can be placed in it.
pub fn build_setting_row(card: &ui::Card, label_text: &str, first: bool) -> ui::View {
    labelled_row(card, label_text, 400, first)
}

fn labelled_row(card: &ui::Card, label_text: &str, label_width: u32, first: bool) -> ui::View {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 44);
    row.set_margin(20, if first { 5 } else { 0 }, 20, 4);

    let lbl = ui::Label::new(label_text);
    lbl.set_position(0, 12);
    lbl.set_size(label_width, 20);
    lbl.set_text_color(text());
    lbl.set_font_size(13);
    row.add(&lbl);

    card.add(&row);
    row
}

// ── Info rows ───────────────────────────────────────────────────────────────

/// Build a read-only information row (label on the left, value on the right).
pub fn build_info_row(card: &ui::Card, label_text: &str, value_text: &str, first: bool) {
    build_info_row_marked(card, label_text, value_text, ui::Mark::None, first);
}

/// Build a read-only information row with a symbol in front of the value.
pub fn build_info_row_marked(
    card: &ui::Card,
    label_text: &str,
    value_text: &str,
    mark: ui::Mark,
    first: bool,
) {
    let row = labelled_row(card, label_text, 192, first);
    let val = ui::Label::new(value_text);
    val.set_dock(ui::DOCK_FILL);
    val.set_margin(196, 12, 0, 12);
    val.set_size(340, 20);
    // A state is normal text beside its symbol, plain values step back.
    val.set_text_color(if mark == ui::Mark::None { text_dim() } else { text() });
    val.set_font_size(13);
    val.set_mark(mark);
    row.add(&val);
}

// ── Folding section ─────────────────────────────────────────────────────────

/// A heading that shows or hides what follows. Returns the part that folds.
/// `open` keeps the state while pages are built again.
pub fn build_fold(parent: &ui::View, title: &str, open: &'static core::sync::atomic::AtomicBool) -> ui::View {
    use core::sync::atomic::Ordering::Relaxed;
    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(600, 32);
    head.set_margin(18, 8, 24, 0);
    let button = ui::IconButton::new(title);
    button.set_flat_style(true);
    button.set_font_size(14);
    button.set_text_color(text());
    button.set_size(ui::measure_text(title, 0, 14).0 + 48, 30);
    head.add(&button);
    parent.add(&head);
    let body = ui::View::new();
    body.set_dock(ui::DOCK_TOP);
    body.set_size(600, 0);
    body.set_auto_size(true);
    body.set_color(bg());
    parent.add(&body);
    let show = move |shown: bool| {
        let icon = if shown { "chevron-down" } else { "chevron-right" };
        button.set_system_icon(icon, ui::IconType::Outline, text_dim(), 16);
        body.set_visible(shown);
    };
    show(open.load(Relaxed));
    button.on_click(move |_| show(!open.fetch_xor(true, Relaxed)));
    body
}

// ── Toggle control ──────────────────────────────────────────────────────────

/// Add a toggle switch to an existing setting row, positioned at the right edge.
pub fn add_toggle_to_row(row: &ui::View, initial: bool) -> ui::Toggle {
    let toggle = ui::Toggle::new(initial);
    toggle.set_dock(ui::DOCK_RIGHT);
    toggle.set_size(40, 24);
    toggle.set_margin(8, 10, 0, 10);
    row.add(&toggle);
    toggle
}

// ── Separator ───────────────────────────────────────────────────────────────

/// Add a thin horizontal divider line inside a card.
pub fn build_separator(card: &ui::Card) {
    let div = ui::Divider::new();
    div.set_dock(ui::DOCK_TOP);
    div.set_size(552, 1);
    div.set_margin(20, 0, 20, 0);
    card.add(&div);
}
