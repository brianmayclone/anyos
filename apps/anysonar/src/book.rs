//! Favorites and history for every target input. Entries live in the per-user
//! state (and therefore in the JSON export). Favorites are one list for the
//! whole app: every field shows those it can work with (`book_rules`). The
//! history belongs to a field and is filled on every start. Both are shown as
//! chips below the field.
use crate::{
    book_rules::{self, Fit},
    store::{self, MAX_FAV, MAX_HIST},
    ui::{self, Act, Rect},
    App, TF_CERT, TF_DNS, TF_DNS_SERVER, TF_DRIVE_SEARCH, TF_MULTI, TF_PING, TF_PORTS_TARGET, TF_SPEED_HOST, TF_SUBNET,
    TF_TRACE,
};
use anyos_std::{format, String, Vec};

pub const K_PORTS: u8 = 0;
pub const K_MULTI: u8 = 1;
pub const K_PING: u8 = 2;
pub const K_TRACE: u8 = 3;
pub const K_DNS: u8 = 4;
pub const K_DNS_SERVER: u8 = 5;
pub const K_SUBNET: u8 = 6;
pub const K_CERT: u8 = 7;
pub const K_SPEED: u8 = 8;
pub const K_DRIVES: u8 = 9;
pub const KINDS: usize = store::BOOK_KINDS.len();
/// Height of one chip row including spacing.
pub const ROW_H: i32 = 38;

/// Chips shown per field: index of the first one and of the first one that
/// had no room (0 = everything after `from` is visible).
#[derive(Clone, Copy, Default)]
pub struct Page {
    from: usize,
    next: usize,
}

/// Text field and accepted entries of a kind.
fn field(kind: u8) -> (usize, Fit) {
    match kind {
        K_PORTS => (TF_PORTS_TARGET, Fit::Host),
        K_MULTI => (TF_MULTI, Fit::Targets),
        K_PING => (TF_PING, Fit::Hosts(crate::diag::MAX_TARGETS)),
        K_TRACE => (TF_TRACE, Fit::Host),
        K_DNS => (TF_DNS, Fit::DnsName),
        K_DNS_SERVER => (TF_DNS_SERVER, Fit::DnsServer),
        K_SUBNET => (TF_SUBNET, Fit::Subnet),
        K_CERT => (TF_CERT, Fit::TlsHost),
        K_SPEED => (TF_SPEED_HOST, Fit::Host),
        _ => (TF_DRIVE_SEARCH, Fit::Targets4),
    }
}
fn name(kind: u8) -> &'static str {
    store::BOOK_KINDS[(kind as usize).min(KINDS - 1)]
}
/// What the field holds after a click on the entry.
fn value(kind: u8, entry: &str) -> String {
    let cfg = crate::util::net_cfg();
    book_rules::value(field(kind).1, entry, (cfg.ip, crate::util::prefix_len(&cfg.mask) as u8))
}

/// Fitting favorites first, then history without the favorites; bool = is favorite.
pub fn entries(kind: u8) -> Vec<(String, bool)> {
    let fit = field(kind).1;
    let fav = store::favorites();
    let hist = store::target_history(name(kind));
    let hist: Vec<String> = hist.into_iter().filter(|t| !fav.contains(t)).collect();
    let mut out: Vec<(String, bool)> =
        fav.into_iter().filter(|t| book_rules::fits(fit, t)).map(|t| (t, true)).collect();
    out.extend(hist.into_iter().map(|t| (t, false)));
    out
}

fn push_history(kind: u8, t: String) {
    let mut hist = store::target_history(name(kind));
    if hist.first() == Some(&t) {
        return;
    }
    hist.retain(|h| *h != t);
    hist.insert(0, t);
    hist.truncate(MAX_HIST);
    store::set_target_history(name(kind), &hist);
}

/// Remember a target that was just started (newest first, bounded).
pub fn record(kind: u8, text: &str) {
    let Some(t) = store::clean_target(text) else { return };
    if !store::favorites().iter().any(|f| *f == t || value(kind, f) == t) {
        push_history(kind, t);
    }
}

/// Star button: add the current field text to the favorites or remove it.
pub fn toggle_star(app: &mut App, kind: u8) {
    let (field, fit) = field(kind);
    let Some(t) = store::clean_target(&app.field_text(field)) else {
        app.toast("Enter a target first, then mark it as a favorite");
        return;
    };
    let mut fav = store::favorites();
    let shown = |f: &String| book_rules::fits(fit, f);
    let found = fav.iter().position(|f| *f == t).or_else(|| fav.iter().position(|f| shown(f) && value(kind, f) == t));
    if let Some(p) = found {
        fav.remove(p);
        store::set_favorites(&fav);
        push_history(kind, t);
        app.toast("Favorite removed");
    } else if !book_rules::fits(fit, &t) {
        app.toast("This field cannot use the entry; check the spelling");
    } else if fav.len() >= MAX_FAV {
        app.toast(&tr!("At most {} favorites", MAX_FAV));
    } else {
        fav.push(t);
        store::set_favorites(&fav);
        app.toast("Saved as favorite");
    }
}

/// Chip click: copy the entry into the field.
pub fn pick(app: &mut App, kind: u8, idx: u8) {
    if let Some((t, _)) = entries(kind).get(idx as usize) {
        app.set_field(field(kind).0, &value(kind, t));
    }
}

/// Click on the last chip: the entries that had no room, then the first again.
pub fn more(app: &mut App, kind: u8) {
    let page = &mut app.book_pages[(kind as usize).min(KINDS - 1)];
    page.from = page.next;
}

/// Star + favorite chips + history chips on one row; `w` bounds the row.
pub fn draw_row(app: &mut App, x: i32, y: i32, w: i32, kind: u8) {
    let current = app.field_text(field(kind).0);
    let list = entries(kind);
    let is_fav = list.iter().any(|(t, f)| *f && (*t == current || value(kind, t) == current));
    ui::star_button(&mut app.ui, Rect::new(x, y, 28, 28), is_fav, Act::BookStar(kind));
    let mut cx = x + 36;
    if list.is_empty() {
        app.ui.fb.text_fit(cx, y + 8, 11, crate::gfx::FONT_REG, ui::TEXT_FAINT, "Star: keep the current target as a favorite · History appears after the start", x + w - cx);
        return;
    }
    let slot = (kind as usize).min(KINDS - 1);
    let mut from = app.book_pages[slot].from;
    if from >= list.len() {
        from = 0;
    }
    let mut next = 0;
    for (i, (t, fav)) in list.iter().enumerate().skip(from) {
        // Keep room for the chip that leads to the other entries.
        let last = i + 1 == list.len();
        let more_w = if last && from == 0 { 0 } else { ui::book_chip_width("+00", false) + 6 };
        if i > from && cx + ui::book_chip_width(t, *fav) + more_w > x + w {
            next = i;
            break;
        }
        let active = *t == current || value(kind, t) == current;
        cx += ui::book_chip(&mut app.ui, cx, y, t, *fav, active, Act::BookPick(kind, i as u8)) + 6;
    }
    app.book_pages[slot] = Page { from, next };
    if next > 0 {
        ui::book_chip(&mut app.ui, cx, y, &format!("+{}", list.len() - next), false, false, Act::BookMore(kind));
    } else if from > 0 {
        ui::book_chip(&mut app.ui, cx, y, "‹", false, false, Act::BookMore(kind));
    }
}
