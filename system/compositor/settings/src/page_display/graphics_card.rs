//! Which graphics card draws for programs, on computers with two of them.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n, ipc, sys};
use libanyui_client as ui;
use libgpu::adapters::{self, FAILED, HAS_3D, MAKER};
use ui::Widget;

use crate::layout;

/// The compositor's CMD_REFRESH_GRAPHICS_CARD
const REFRESH: u32 = 0x104C;
/// Preference of the user, `adapters::pack`ed. Zero is automatic.
const KEY: &str = "graphics_card";

struct Card {
    wanted: u64,
    name: String,
}

fn name(bdf: u16, vendor: u16, device: u16) -> String {
    sys::pci_devices()
        .unwrap_or_default()
        .iter()
        .find(|p| (p.vendor, p.product) == (vendor, device) && [p.bus as u16, p.device as u16] == [bdf >> 8, bdf >> 3 & 31])
        .map_or_else(|| format!("{vendor:04X}:{device:04X}"), libdevices::products::name)
}

/// Cards that can draw for programs, and one that did until it failed.
fn cards() -> Vec<Card> {
    let mut cards: Vec<Card> = (0..32)
        .map_while(adapters::get)
        .filter(|c| c.flags & (HAS_3D | MAKER | FAILED) != 0)
        .map(|c| Card {
            wanted: adapters::pack(c.bdf, c.vendor, c.device),
            name: match name(c.bdf, c.vendor, c.device) {
                name if c.flags & FAILED != 0 => format!("{} ({})", name, i18n::t("Not available")),
                name => name,
            },
        })
        .collect();
    // Two cards of the same model
    for i in 0..cards.len() {
        if cards.iter().filter(|c| c.name == cards[i].name).count() > 1 {
            let bdf = cards[i].wanted as u16;
            cards[i].name.push_str(&format!(" · {:02x}:{:02x}.{}", bdf >> 8, bdf >> 3 & 31, bdf & 7));
        }
    }
    cards
}

fn chosen() -> u64 {
    libconf_schema::profile("settings").read_i64(KEY).unwrap_or(0) as u64
}

/// Shows nothing if there is nothing to choose.
pub(super) fn build(card: &ui::Card) {
    let mut cards = cards();
    let wanted = chosen();
    let known = |cards: &[Card]| cards.iter().any(|c| c.wanted == wanted);
    if let Some((bdf, vendor, device)) = adapters::unpack(wanted).filter(|_| !known(&cards)) {
        // It was taken out, or has no driver any more.
        let name = format!("{} ({})", name(bdf, vendor, device), i18n::t("Not available"));
        cards.push(Card { wanted, name });
    }
    if cards.len() < 2 {
        return;
    }
    layout::build_separator(card);
    let row = layout::build_setting_row(card, i18n::t("Graphics card for programs"), false);
    let mut items = String::from(i18n::t("Automatic"));
    for card in &cards {
        items.push('|');
        items.push_str(&card.name);
    }
    let choice = ui::DropDown::new(&items);
    choice.set_dock(ui::DOCK_FILL);
    choice.set_margin(196, 8, 0, 8);
    choice.set_size(280, 28);
    let values: Vec<u64> = core::iter::once(0).chain(cards.iter().map(|c| c.wanted)).collect();
    let mut current = values.iter().position(|&v| v == wanted).unwrap_or(0);
    choice.set_selected_index(current as u32);
    choice.on_selection_changed(move |e| {
        let Some(&value) = values.get(e.index as usize) else { return };
        if libconf_schema::profile("settings").write_i64(KEY, value as i64).is_ok() {
            current = e.index as usize;
            ipc::evt_chan_emit(ui::get_compositor_channel(), &[REFRESH, 0, 0, 0, 0]);
        } else {
            choice.set_selected_index(current as u32);
            ui::show_notification(i18n::t("Settings"), i18n::t("Could not save your preference."), None, 3500);
        }
    });
    row.add(&choice);

    let note = ui::Label::new(i18n::t("Applies to programs that you open from now on. The desktop stays on the card with the screen."));
    note.set_dock(ui::DOCK_TOP);
    note.set_size(552, 34);
    note.set_margin(20, 0, 20, 8);
    note.set_font_size(12);
    note.set_text_color(layout::text_dim());
    card.add(&note);
}
