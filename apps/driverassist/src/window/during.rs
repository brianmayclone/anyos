//! The page while something goes on.
use libanyui_client as ui;
use libassist::message::Phase;
use ui::{steps, theme};

use super::{heading, Shared, EDGE, WIDE};
use crate::{
    state::{self, Step},
    t,
};

pub fn sentence(phase: Phase) -> (&'static str, &'static str) {
    match phase {
        Phase::Looking => (t("Looking at the devices", "Geräte werden angesehen"), t("You do not have to do anything.", "Du musst nichts tun.")),
        Phase::Reading => (t("Reading a device", "Ein Gerät wird gelesen"), t("Nothing is changed.", "Es wird nichts verändert.")),
        Phase::Writing => (t("A driver is being written", "Ein Treiber wird geschrieben"), t("This can take a while.", "Das kann eine Weile dauern.")),
        Phase::Building => (t("The driver is being built", "Der Treiber wird gebaut"), t("In a moment it will be tried here.", "Gleich wird er hier ausprobiert.")),
        Phase::Trying => (t("Trying the driver", "Der Treiber wird ausprobiert"), t("If the screen stays black, switch the computer off and on.", "Bleibt der Rechner schwarz, schalte ihn aus und wieder ein.")),
        Phase::Works => (t("The driver works", "Der Treiber funktioniert"), t("Well done, thank you!", "Geschafft, danke!")),
        Phase::WorksNot => (t("Not yet right", "Noch nicht richtig"), t("The next try follows.", "Es folgt der nächste Versuch.")),
        Phase::Restarting => (t("The computer restarts", "Der Rechner startet neu"), t("It continues by itself. You do not have to sign in.", "Es geht danach von allein weiter, ohne Anmeldung.")),
        Phase::Waiting => (t("Waiting for the developer", "Die Entwicklung denkt nach"), t("You do not have to do anything.", "Du musst nichts tun.")),
        Phase::Finished => (t("Finished for now", "Fürs Erste fertig"), t("You can end the visit now.", "Du kannst den Besuch jetzt beenden.")),
    }
}

pub fn busy(view: &ui::View, page: &Shared, title: &str, text: &str) {
    heading(view, title, text, 64);
    // Nothing goes on any more once it is finished.
    if !matches!(page.borrow().shown, Step::Visit(Phase::Finished, ..)) {
        let spinner = ui::Spinner::new();
        spinner.set_position((steps::WIDTH as i32 - 24) / 2, 188);
        spinner.set_size(24, 24);
        view.add(&spinner);
        page.borrow_mut().spinner = spinner.start();
    }
    steps::button(view, t("End", "Beenden"), 0, true, |_| state::end());
    // Without a connection nothing is sent, and there is another button.
    if page.borrow().shown != Step::Interrupted {
        sent_line(view);
    }
}

/// One short line about what was sent.
fn sent_line(view: &ui::View) {
    let text = match state::sent() {
        0 => return,
        state::DEVICES => t("Sent: devices", "Gesendet: Geräteliste"),
        state::MESSAGES => t("Sent: system messages", "Gesendet: Systemmeldungen"),
        _ => t("Sent: devices, system messages", "Gesendet: Geräteliste, Systemmeldungen"),
    };
    let color = theme::colors().text_secondary;
    steps::label(view, text, EDGE, steps::HEIGHT as i32 - 47, WIDE - 130, 12, color);
}
