//! Which graphics card draws for programs, on computers with two of them: for all
//! programs on the Display page, for a single one in its details.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n, ipc, sys};
use libanyui_client as ui;
use libgpu::adapters::{self, Kind, FAILED, HAS_3D, MAKER, PERFORMANCE, SAVING};
use ui::Widget;

use crate::layout;

/// The compositor's CMD_REFRESH_GRAPHICS_CARD
const REFRESH: u32 = 0x104C;
/// Preference of the user, `adapters::pack`ed. Zero is automatic.
const KEY: &str = "graphics_card";
/// Those for single programs, see `adapters::choices`
const PROGRAMS: &str = "graphics_card_programs";

struct Card {
    wanted: u64,
    name: String,
    kind: Kind,
    usable: bool,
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
            kind: adapters::kind(c.bdf, c.vendor, c.device),
            usable: c.flags & FAILED == 0,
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

/// The economical and the fast one of the cards that work, if they differ
fn ends(cards: &[Card]) -> Option<[&Card; 2]> {
    let usable = || cards.iter().filter(|c| c.usable);
    let ends = [usable().min_by_key(|c| c.kind)?, usable().max_by_key(|c| c.kind)?];
    (ends[0].kind < ends[1].kind).then_some(ends)
}

/// The words and values for all programs. None if there is nothing to choose.
fn offers(wanted: u64) -> Option<(String, Vec<u64>)> {
    let mut cards = cards();
    if let Some((bdf, vendor, device)) = adapters::unpack(wanted).filter(|_| !cards.iter().any(|c| c.wanted == wanted)) {
        // It was taken out, or has no driver any more.
        let name = format!("{} ({})", name(bdf, vendor, device), i18n::t("Not available"));
        cards.push(Card { wanted, name, kind: adapters::kind(bdf, vendor, device), usable: false });
    }
    if cards.len() < 2 {
        return None;
    }
    let (mut items, mut values) = (String::from(i18n::t("Automatic")), alloc::vec![0]);
    let mut add = |name: &str, value| {
        items.push('|');
        items.push_str(name);
        values.push(value);
    };
    let ends = ends(&cards);
    if let Some([saving, fast]) = ends {
        add(&format!("{} ({})", i18n::t("Power saving"), saving.name), SAVING);
        add(&format!("{} ({})", i18n::t("Performance"), fast.name), PERFORMANCE);
    }
    // With two different cards these say the same again.
    if ends.is_none() || cards.len() > 2 || adapters::unpack(wanted).is_some() {
        for card in &cards {
            add(&card.name, card.wanted);
        }
    }
    Some((items, values))
}

/// A list that saves each choice and goes back if that fails
fn choice(items: &str, values: Vec<u64>, wanted: u64, save: impl Fn(u64) -> bool + 'static) -> ui::DropDown {
    let choice = ui::DropDown::new(items);
    let mut current = values.iter().position(|&v| v == wanted).unwrap_or(0);
    choice.set_selected_index(current as u32);
    choice.on_selection_changed(move |e| {
        let Some(&value) = values.get(e.index as usize) else { return };
        if save(value) {
            current = e.index as usize;
        } else {
            choice.set_selected_index(current as u32);
            ui::show_notification(i18n::t("Settings"), i18n::t("Could not save your preference."), None, 3500);
        }
    });
    choice
}

/// The choice for all programs. Shows nothing if there is nothing to choose.
pub(super) fn build(card: &ui::Card) {
    let wanted = chosen();
    let Some((items, values)) = offers(wanted) else { return };
    layout::build_separator(card);
    let row = layout::build_setting_row(card, i18n::t("Graphics card for programs"), false);
    let choice = choice(&items, values, wanted, |value| {
        let saved = libconf_schema::profile("settings").write_i64(KEY, value as i64).is_ok();
        if saved {
            ipc::evt_chan_emit(ui::get_compositor_channel(), &[REFRESH, 0, 0, 0, 0]);
        }
        saved
    });
    choice.set_dock(ui::DOCK_FILL);
    choice.set_margin(196, 8, 0, 8);
    choice.set_size(280, 28);
    row.add(&choice);

    let note = ui::Label::new(i18n::t("Applies to programs that you open from now on. The desktop stays on the card with the screen."));
    note.set_dock(ui::DOCK_TOP);
    note.set_size(552, 34);
    note.set_margin(20, 0, 20, 8);
    note.set_font_size(12);
    note.set_text_color(layout::text_dim());
    card.add(&note);
}

fn programs() -> String {
    libconf_schema::profile("settings").read_string(PROGRAMS).unwrap_or_default()
}

/// The choice for one program, which `sessionhost` gives it at its next start. None
/// without an economical and a fast card.
pub(crate) fn for_program(path: &str) -> Option<ui::DropDown> {
    ends(&cards())?;
    let wanted = adapters::choices(&programs()).find(|(_, p)| *p == path).map_or(0, |(wanted, _)| wanted);
    let items = [i18n::t("Like all programs"), i18n::t("Power saving"), i18n::t("Performance")].join("|");
    let path = String::from(path);
    Some(choice(&items, alloc::vec![0, SAVING, PERFORMANCE], wanted, move |value| {
        let old = programs();
        let mut all: String = adapters::choices(&old).filter(|(_, p)| *p != path).map(|(v, p)| format!("{v} {p}\n")).collect();
        if value != 0 {
            all.push_str(&format!("{value} {path}\n"));
        }
        libconf_schema::profile("settings").write_string(PROGRAMS, &all).is_ok()
    }))
}
