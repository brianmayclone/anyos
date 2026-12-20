//! Favorites and history for every target input. Entries live in the per-user
//! state (and therefore in the JSON export); favorites are starred, history is
//! filled automatically on every start. Both are shown as chips below the field.
use crate::{
    store::{self, MAX_FAV, MAX_HIST},
    ui::{self, Act, Rect},
    App, TF_DNS, TF_DNS_SERVER, TF_MULTI, TF_PING, TF_PORTS_TARGET, TF_TRACE,
};
use anyos_std::{String, Vec};

pub const K_PORTS: u8 = 0;
pub const K_MULTI: u8 = 1;
pub const K_PING: u8 = 2;
pub const K_TRACE: u8 = 3;
pub const K_DNS: u8 = 4;
pub const K_DNS_SERVER: u8 = 5;
/// Height of one chip row including spacing.
pub const ROW_H: i32 = 38;

fn field(kind: u8) -> usize {
    match kind {
        K_PORTS => TF_PORTS_TARGET,
        K_MULTI => TF_MULTI,
        K_PING => TF_PING,
        K_TRACE => TF_TRACE,
        K_DNS => TF_DNS,
        _ => TF_DNS_SERVER,
    }
}
fn name(kind: u8) -> &'static str {
    store::BOOK_KINDS[(kind as usize).min(store::BOOK_KINDS.len() - 1)]
}

/// Favorites first, then history without the favorites; bool = is favorite.
pub fn entries(kind: u8) -> Vec<(String, bool)> {
    let (fav, hist) = store::book_get(name(kind));
    let mut out: Vec<(String, bool)> = fav.iter().map(|t| (t.clone(), true)).collect();
    out.extend(hist.into_iter().filter(|t| !fav.contains(t)).map(|t| (t, false)));
    out
}

/// Remember a target that was just started (newest first, bounded).
pub fn record(kind: u8, text: &str) {
    let Some(t) = store::clean_target(text) else { return };
    let (fav, mut hist) = store::book_get(name(kind));
    if fav.contains(&t) || hist.first() == Some(&t) {
        return;
    }
    hist.retain(|h| *h != t);
    hist.insert(0, t);
    hist.truncate(MAX_HIST);
    store::book_set(name(kind), &fav, &hist);
}

/// Star button: add the current field text to the favorites or remove it.
pub fn toggle_star(app: &mut App, kind: u8) {
    let Some(t) = store::clean_target(&app.field_text(field(kind))) else {
        app.toast("Zuerst ein Ziel eingeben, dann als Favorit markieren");
        return;
    };
    let (mut fav, mut hist) = store::book_get(name(kind));
    if let Some(p) = fav.iter().position(|f| *f == t) {
        fav.remove(p);
        hist.insert(0, t);
        hist.truncate(MAX_HIST);
        app.toast("Favorit entfernt");
    } else if fav.len() >= MAX_FAV {
        app.toast("Höchstens 12 Favoriten pro Eingabefeld");
        return;
    } else {
        hist.retain(|h| *h != t);
        fav.push(t);
        app.toast("Als Favorit gespeichert");
    }
    store::book_set(name(kind), &fav, &hist);
}

/// Chip click: copy the entry into the field.
pub fn pick(app: &mut App, kind: u8, idx: u8) {
    if let Some((t, _)) = entries(kind).get(idx as usize) {
        app.set_field(field(kind), t);
    }
}

/// Star + favorite chips + history chips on one row; `w` bounds the row.
pub fn draw_row(app: &mut App, x: i32, y: i32, w: i32, kind: u8) {
    let current = app.field_text(field(kind));
    let list = entries(kind);
    let is_fav = list.iter().any(|(t, f)| *f && *t == current);
    ui::star_button(&mut app.ui, Rect::new(x, y, 28, 28), is_fav, Act::BookStar(kind));
    let mut cx = x + 36;
    if list.is_empty() {
        app.ui.fb.text(cx, y + 8, 11, crate::gfx::FONT_REG, ui::TEXT_FAINT, "Stern: aktuelles Ziel als Favorit merken · Verlauf erscheint nach dem Start");
        return;
    }
    for (i, (t, fav)) in list.iter().enumerate() {
        let wanted = ui::book_chip_width(t, *fav);
        if cx + wanted > x + w {
            break;
        }
        cx += ui::book_chip(&mut app.ui, cx, y, t, *fav, *t == current, Act::BookPick(kind, i as u8)) + 6;
    }
}
