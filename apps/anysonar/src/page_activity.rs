//! History dialog shared by the Sonar, Ping, Traceroute and DNS pages: a
//! list of stored runs (newest first) and a detail view of one run.
use crate::activity::{self, Entry};
use crate::gfx::{FONT_BOLD, FONT_MONO, FONT_REG};
use crate::page_ports::wrapped;
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{geo, store, util, App};
use anyos_std::{format, String};

const ROW_H: i32 = 50;
pub const SCROLL_ID: u8 = 8;

/// Kind code behind the `ActOpen` index.
pub fn kind_at(i: u8) -> Option<&'static str> {
    activity::KINDS.get(i as usize).copied()
}

/// "Verlauf" button left of the page's main action button.
pub fn button(app: &mut App, area: Rect, kind: &str) {
    let Some(i) = activity::KINDS.iter().position(|k| *k == kind) else { return };
    let r = Rect::new(area.right() - 150 - 8 - 110, area.y + 6, 110, 38);
    ui::button(&mut app.ui, r, "Verlauf", Act::ActOpen(i as u8), BtnStyle::Secondary, true);
}

pub fn open(app: &mut App, i: u8) {
    if let Some(k) = kind_at(i) {
        app.act_view = Some(k);
        app.act_sel = None;
        app.act_scroll = 0;
        app.act_clear_at = 0;
    }
}

pub fn close(app: &mut App) {
    app.act_view = None;
    app.act_sel = None;
}

/// Second click within four seconds deletes the shown kind.
pub fn clear(app: &mut App) {
    let Some(kind) = app.act_view else { return };
    let now = util::now_ms();
    if app.act_clear_at != 0 && now.wrapping_sub(app.act_clear_at) < 4000 {
        store::activity_clear(kind);
        app.act_clear_at = 0;
        app.act_sel = None;
        app.act_scroll = 0;
        app.toast("Verlauf gelöscht");
    } else {
        app.act_clear_at = now;
        app.toast("Nochmal klicken zum endgültigen Löschen");
    }
}

fn report(e: &Entry) -> String {
    format!("{}\nNetz bei Abschluss {}\n{}\n{}\n\n{}", e.at, if e.network.is_empty(){"unbekannt (alter Eintrag)"}else{e.network.as_str()}, if e.target.is_empty() { "–" } else { e.target.as_str() }, e.summary, e.detail)
}

pub fn draw_modal(app: &mut App, w: i32, h: i32) {
    let Some(kind) = app.act_view else { return };
    app.ui.hits.clear();
    app.ui.scrolls.clear();
    app.tf_want.fill(None);
    app.graph.rect = None;
    app.ui.fb.texts.clear(); // page text is queued above all pixels; drop it under the modal
    app.ui.fb.blend_rect(0, 0, w, h, crate::gfx::rgb(0, 4, 12), 220);
    let mw = 700.min(w - 40);
    let mh = 520.min(h - 40);
    let r = Rect::new((w - mw) / 2, (h - mh) / 2, mw, mh);
    geo::ensure(&mut app.geo_pool);
    let title = format!("VERLAUF · {}", activity::kind_label(kind).to_uppercase());
    let c = ui::card_opaque(&mut app.ui, r, &title);
    let list = store::activity_list(kind);
    let by = c.bottom() - 38;

    if let Some(e) = app.act_sel.and_then(|i| list.get(i)) {
        let lines = wrapped(&report(e), c.w - 4);
        let n = ((c.h - 54) / 19).max(1) as usize;
        app.act_scroll = app.act_scroll.min(lines.len().saturating_sub(n));
        for (i, line) in lines.iter().skip(app.act_scroll).take(n).enumerate() {
            app.ui.fb.text_fit(c.x, c.y + 4 + i as i32 * 19, 12, FONT_MONO, ui::TEXT_DIM, line, c.w - 4);
        }
        ui::button(&mut app.ui, Rect::new(c.x, by, 110, 34), "← Liste", Act::ActBack, BtnStyle::Secondary, true);
        ui::button(&mut app.ui, Rect::new(c.x + 118, by, 34, 34), "↑", Act::ActScroll(-5), BtnStyle::Secondary, app.act_scroll > 0);
        ui::button(&mut app.ui, Rect::new(c.x + 158, by, 34, 34), "↓", Act::ActScroll(5), BtnStyle::Secondary, app.act_scroll + n < lines.len());
    } else {
        app.act_sel = None;
        let area = Rect::new(c.x - 6, c.y + 2, c.w + 12, by - c.y - 10);
        let visible = (area.h / ROW_H).max(1) as usize;
        app.act_scroll = app.act_scroll.min(list.len().saturating_sub(visible));
        app.ui.scrolls.push((area, SCROLL_ID));
        for (vi, e) in list.iter().enumerate().skip(app.act_scroll).take(visible) {
            let y = area.y + (vi - app.act_scroll) as i32 * ROW_H;
            let rr = Rect::new(area.x, y, area.w - 10, ROW_H - 4);
            let hov = app.ui.hovered(&rr);
            let fb = &mut app.ui.fb;
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 9, if hov { ui::PANEL_HI } else { ui::PANEL }, if hov { 220 } else { 140 });
            fb.text(rr.x + 12, y + 8, 13, FONT_BOLD, ui::TEXT, &e.at);
            let tx = rr.x + 150;
            // Address targets carry their country at the end of the row.
            let ip = crate::address::Target::parse(e.target.trim()).ok().map(|t| t.ip);
            let tag = ip.map(|ip| geo::tag_width(ip, true).min(160)).unwrap_or(0);
            let room = rr.right() - tx - 12 - if tag > 0 { tag + 12 } else { 0 };
            fb.text_fit(tx, y + 8, 13, FONT_BOLD, ui::TEAL, if e.target.is_empty() { "–" } else { &e.target }, room);
            if let (Some(ip), true) = (ip, tag > 0) {
                geo::draw_tag(fb, rr.right() - 12 - tag, y + 9, ip, true, tag);
            }
            fb.text_fit(rr.x + 12, y + 28, 12, FONT_REG, ui::TEXT_DIM, &e.summary, rr.w - 24);
            app.ui.hit(rr, Act::ActSelect(vi));
        }
        let fb = &mut app.ui.fb;
        if list.is_empty() {
            fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 20, 14, FONT_BOLD, ui::TEXT_DIM, "Noch kein Verlauf");
            fb.text_center(c.x + c.w / 2, c.y + c.h / 2 + 2, 12, FONT_REG, ui::TEXT_FAINT, "Beendete Läufe werden hier automatisch gespeichert");
        }
        ui::scrollbar(fb, Rect::new(area.right() - 6, area.y, 4, area.h), list.len(), visible, app.act_scroll);
        let confirm = app.act_clear_at != 0 && util::now_ms().wrapping_sub(app.act_clear_at) < 4000;
        ui::button(&mut app.ui, Rect::new(c.x, by, 200, 34), if confirm { "Wirklich löschen?" } else { "Verlauf löschen" }, Act::ActClear, BtnStyle::Danger, !list.is_empty());
        let note = format!("{} von höchstens {} Einträgen", list.len(), activity::MAX_PER_KIND);
        app.ui.fb.text_fit(c.x + 212, by + 10, 12, FONT_REG, ui::TEXT_FAINT, &note, c.w - 340);
    }
    ui::button(&mut app.ui, Rect::new(c.right() - 112, by, 112, 34), "Schließen", Act::ActClose, BtnStyle::Secondary, true);
}
