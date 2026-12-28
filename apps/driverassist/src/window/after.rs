//! The pages after a visit: what works now, and why it is over.
use alloc::{format, rc::Rc, string::String};
use anyos_std::driver_visit;
use core::cell::Cell;
use libanyui_client as ui;
use ui::{steps, theme};

use super::{heading, mark, BELOW_MARK, EDGE, WIDE};
use crate::{
    drivers,
    state::{self, Why},
    t,
};

/// What works now. It stays until somebody has read it.
pub fn finished(view: &ui::View, all: &[(String, bool)]) {
    let c = theme::colors();
    let asks = drivers::offered();
    // The question needs the place of a line.
    let rows = if asks { 5 } else { 6 };
    let good = all.iter().filter(|r| r.1).count();
    let note = match (good, all.len()) {
        (_, 0) => t("There was nothing to do on this computer.", "An diesem Rechner war nichts zu tun."),
        (g, n) if g == n => t("Everything that was tested works.", "Alles, was geprüft wurde, funktioniert."),
        _ => t("This is the result.", "Das ist das Ergebnis."),
    };
    heading(view, t("Finished, thank you!", "Fertig, danke!"), note, 18);
    let shown = if all.len() > rows { rows - 1 } else { all.len() };
    let mut y = 92;
    // What does not work yet is not left out.
    let (bad, works): (alloc::vec::Vec<_>, alloc::vec::Vec<_>) = all.iter().partition(|r| !r.1);
    for (name, works) in bad.into_iter().chain(works).take(shown) {
        let mark = ui::ImageView::new(20, 20);
        mark.set_position(EDGE, y - 1);
        mark.set_system_icon(if *works { "circle-check" } else { "circle-x" }, ui::IconType::Outline, c.text_secondary, 20);
        view.add(&mark);
        steps::label(view, name, EDGE + 32, y, 270, 13, c.text);
        let state = if *works { t("works", "funktioniert") } else { t("not yet", "noch nicht") };
        steps::label(view, state, EDGE + 312, y, WIDE - 312, 13, c.text_secondary);
        y += 28;
    }
    if all.len() > shown {
        let more = format!("{} {}", all.len() - shown, t("more", "weitere"));
        steps::label(view, &more, EDGE + 32, y, WIDE - 32, 13, c.text_secondary);
    }
    if asks {
        let keep = ui::Checkbox::new(t("Keep the new drivers on this computer", "Neue Treiber auf diesem Rechner behalten"));
        keep.set_position(EDGE, 240);
        keep.set_size(WIDE, 24);
        view.add(&keep);
        let about = t("They load at every start, until anyOS brings its own.", "Sie laden bei jedem Start, bis anyOS eigene mitbringt.");
        steps::label(view, about, EDGE + 28, 266, WIDE - 28, 13, c.text_secondary);
        let wanted = Rc::new(Cell::new(false));
        let w = wanted.clone();
        keep.on_checked_changed(move |e| w.set(e.checked));
        let failed = steps::label(view, "", EDGE, 314, WIDE - 126, 13, c.text_secondary);
        let asking = Rc::new(Cell::new(false));
        steps::button(view, t("Restart", "Neu starten"), 0, true, move |_| {
            if asking.get() {
                return;
            }
            if !wanted.get() {
                driver_visit::decide(false);
                return state::confirm();
            }
            asking.set(true);
            // Only an administrator can agree, whatever this program says.
            #[cfg(assist_test_radio)]
            anyos_std::println!("ASSIST tries {} {:?} {}", driver_visit::decide(true), driver_visit::ask(), driver_visit::decide(true));
            failed.set_text(t("Waiting for permission…", "Warten auf die Erlaubnis…"));
            let (asking, timer) = (asking.clone(), Rc::new(Cell::new(0)));
            let own = timer.clone();
            timer.set(ui::set_timer(200, move || {
                let answer = driver_visit::ask();
                if answer == driver_visit::Answer::Waiting {
                    return;
                }
                ui::kill_timer(own.get());
                asking.set(false);
                // On the disk before the visit ends, which forgets the question.
                if answer == driver_visit::Answer::Allowed && driver_visit::decide(true) {
                    anyos_std::println!("ASSIST keeps the drivers");
                    return state::confirm();
                }
                if state::own_session() && !state::confirmed() {
                    failed.set_text(t("They were not kept. Try again, or untick it.", "Nicht behalten. Nochmal versuchen oder abwählen."));
                }
            }));
        });
        return;
    }
    let next = t("After the restart you can sign in as usual.", "Nach dem Neustart kannst du dich wie gewohnt anmelden.");
    steps::label(view, next, EDGE, 262, WIDE, 13, c.text_secondary);
    if driver_visit::tries_drivers() {
        let drivers = t("Drivers that were tried are gone then.", "Ausprobierte Treiber sind danach wieder weg.");
        steps::label(view, drivers, EDGE, 282, WIDE, 13, c.text_secondary);
    }
    steps::button(view, t("Restart", "Neu starten"), 0, true, |_| state::confirm());
}

pub fn restart() {
    driver_visit::end();
    driver_visit::restart();
}

pub fn over(view: &ui::View, why: Why) {
    if state::confirmed() {
        // Until the other side knows it, for a few seconds.
        return heading(view, t("The computer restarts", "Der Rechner startet neu"), t("Then you can sign in as usual.", "Danach kannst du dich wie gewohnt anmelden."), 64);
    }
    let (title, text) = match why {
        Why::Here => (t("Ended", "Beendet"), t("Nothing more is read or sent.", "Es wird nichts mehr gelesen oder gesendet.")),
        Why::There => (t("The visit is over", "Der Besuch ist zu Ende"), t("Thank you for your help!", "Danke für deine Hilfe!")),
        Why::WrongNumber => (t("That did not work", "Das hat nicht geklappt"), t("The number is wrong or no longer valid.", "Die Nummer ist falsch oder nicht mehr gültig.")),
        Why::NotKept => (t("That did not work", "Das hat nicht geklappt"), t("anyOS could not save the visit on this computer.", "anyOS konnte den Besuch auf diesem Rechner nicht speichern.")),
        Why::NotAllowed => (t("Not permitted", "Nicht erlaubt"), t("This needs the password of an administrator.", "Dafür ist das Passwort eines Administrators nötig.")),
        Why::NoNetwork => (t("No connection", "Keine Verbindung"), t("Check the network and try again.", "Prüfe das Netzwerk und versuche es erneut.")),
    };
    let symbol = if matches!(why, Why::Here | Why::There) { "circle-check" } else { "alert-triangle" };
    if state::own_session() {
        let next = t("After a restart you can sign in as usual.", "Nach einem Neustart kannst du dich wie gewohnt anmelden.");
        heading(view, title, &format!("{text}\n{next}"), BELOW_MARK);
        mark(view, symbol);
        steps::button(view, t("Restart", "Neu starten"), 0, true, |_| restart());
        return;
    }
    heading(view, title, text, BELOW_MARK);
    mark(view, symbol);
    steps::button(view, t("Close", "Schließen"), 0, true, |_| ui::quit());
    if matches!(why, Why::WrongNumber | Why::NoNetwork | Why::NotAllowed) {
        steps::button(view, t("Try again", "Nochmal"), 1, false, |_| state::again());
    }
}
