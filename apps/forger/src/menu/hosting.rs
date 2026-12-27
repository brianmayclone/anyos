//! The page to open the own world to others: password, players and internet
//! before, invitation and players while it is open.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::view::{View, ROW};
use super::{page, Action, Menu};
use crate::net::gate::invite;
use crate::net::hosting::SIZES;
use crate::pasteboard;
use crate::paint::*;
use crate::session::Session;
use crate::state::GameState;

const LINE: i32 = 18;

pub(super) fn draw(m: &mut Menu, v: &mut View, s: &GameState) -> Option<Action> {
    match &s.session {
        Session::Host { door, server } => opened(m, v, door, server),
        _ => closed(m, v),
    }
}

fn lines(v: &View, x: i32, y: &mut i32, w: i32, color: u32, text: &str) {
    for line in wrap(text, 13, w) {
        v.p.text(x, *y, 13, color, &line);
        *y += LINE;
    }
}

fn closed(m: &mut Menu, v: &mut View) -> Option<Action> {
    let mut out = None;
    let (x, mut y, w, foot) = page(v, t("Open to others"), 420);
    let before = m.house.secret.is_some();
    let plan = &mut m.plan;
    let sizes = SIZES.map(|n| format!("{}", n)).join("|");
    v.choice(x, y, w, t("Players"), &sizes, &mut plan.size);
    y += ROW;
    if v.switch(x, y, w, t("Also over the internet"), &mut plan.internet) && plan.internet {
        // There is no such game without one.
        plan.locked = true;
    }
    y += ROW;
    if v.switch(x, y, w, t("Ask for a password"), &mut plan.locked) && !plan.locked {
        plan.internet = false;
    }
    y += ROW;
    if plan.locked {
        let hint = if before { t("A new password, or empty for the last one") } else { t("Password") };
        if v.secret(x, y + 2, w, hint, &mut plan.password, 128) {
            out = Some(Action::Open(true));
        }
        y += 48;
    }
    let note = match plan.internet {
        true => tf("Your router has to pass on port {} (TCP) to this computer, {}. The connection is encrypted.", &[&format!("{}", m.house.port), &m.own_address]),
        false => String::from(t("Only computers in your network can join. The connection is encrypted.")),
    };
    y += 8;
    lines(v, x + 12, &mut y, w - 24, QUIET, &note);
    if v.button(x + w - 160, foot, 160, t("Open"), true) {
        out = Some(Action::Open(true));
    }
    if v.button(x, foot, 120, t("Back"), false) {
        out = Some(Action::Back);
    }
    out
}

fn opened(m: &mut Menu, v: &mut View, door: &crate::net::lan::Door, server: &crate::net::server::Server) -> Option<Action> {
    let mut out = None;
    let (x, mut y, w, foot) = page(v, t("Open to others"), 480);
    let address = match m.house.port {
        crate::net::protocol::PORT => m.own_address.clone(),
        port => format!("{}:{}", m.own_address, port),
    };
    let invitation = invite(&address, &door.key());
    v.p.text(x + 12, y, 13, QUIET, t("Invitation"));
    y += 22;
    let room = if pasteboard::THERE { w - 132 } else { w };
    v.p.fill(x, y, room, 34, 8, 0x70000000);
    let mut shown = invitation.clone();
    while width(&shown, 14) > room - 40 {
        shown.pop();
    }
    if shown.len() < invitation.len() {
        shown.push('…');
    }
    v.p.text(x + 12, y + 8, 14, TEXT, &shown);
    if pasteboard::THERE && v.button(x + w - 120, y, 120, t("Copy"), true) {
        out = Some(Action::Invite(invitation));
    }
    y += 46;
    let mut note = String::from(t("Others enter it under Play together. It holds the key of your game, so nobody can pretend to be it."));
    if m.house.internet {
        note = format!("{} {}", note, tf("Over the internet, they write your public address in place of {}.", &[&m.own_address]));
    }
    lines(v, x + 12, &mut y, w - 24, QUIET, &note);
    y += 14;
    let playing = server.guests.iter().filter(|g| g.name.is_some()).count() + 1;
    v.p.text(x + 12, y, 13, QUIET, &tf("{} of {} players", &[&format!("{}", playing), &format!("{}", m.house.limits.players)]));
    y += 24;
    let names: alloc::vec::Vec<&String> = server.guests.iter().filter_map(|g| g.name.as_ref()).collect();
    let room = ((foot - 12 - y) / ROW).max(1) as usize;
    let at = super::scrolled(m, v, pasteboard::THERE as usize, names.len(), room);
    for name in names.iter().skip(at).take(room) {
        v.p.text(x + 12, y + 8, 14, TEXT, name);
        if v.button(x + w - 136, y, 120, t("Send away"), false) {
            out = Some(Action::Away(String::from(name.as_str())));
        }
        y += ROW;
    }
    if v.button(x + w - 160, foot, 160, t("Close the game"), false) {
        out = Some(Action::Open(false));
    }
    if v.button(x, foot, 120, t("Back"), true) {
        out = Some(Action::Back);
    }
    out
}
