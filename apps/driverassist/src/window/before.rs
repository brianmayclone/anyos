//! The pages before a visit: consent, power and the number.
use alloc::string::String;
use anyos_std::driver_visit;
use libanyui_client as ui;
use libassist::{power::Power, ticket::Ticket};
use ui::{steps, theme};

use super::{go, heading, mark, name, Shared, BELOW_MARK, CENTRE, EDGE, WIDE};
use crate::{facts, state::Step, t, visit};

pub fn consent(view: &ui::View) {
    let c = theme::colors();
    let (what, danger) = if driver_visit::tries_drivers() {
        (
            t("Drivers for your devices are tried on this computer.", "Hier werden Treiber für deine Geräte ausprobiert."),
            t("It signs out, may crash and restarts. Save your work.", "Er meldet sich ab und kann abstürzen. Sichere deine Arbeit."),
        )
    } else {
        (
            t("This version only reads. It does not try drivers yet.", "Diese Version liest nur. Sie probiert noch keine Treiber aus."),
            t("The computer signs out and may restart. Save your work.", "Er meldet sich ab und kann neu starten. Sichere deine Arbeit."),
        )
    };
    heading(view, name(), what, 18);
    let mut y = 94;
    let mut points = alloc::vec![
        ("cpu", t("Devices and system messages are read and sent encrypted.", "Geräte und Systemmeldungen werden verschlüsselt gesendet.")),
        ("lock", t("Names, serial numbers and network addresses are removed.", "Namen, Seriennummern und Netzwerkadressen werden entfernt.")),
        ("world", t("Model and test results are published, without your name.", "Modell und Testergebnisse werden veröffentlicht, ohne Namen.")),
        ("eye-off", t("Nobody sees your screen or your files, or can type here.", "Niemand sieht Bildschirm oder Dateien oder kann hier tippen.")),
        ("alert-triangle", t("Only use a computer without important data.", "Nutze nur einen Rechner ohne wichtige Daten.")),
        ("logout", danger),
        ("clock", t("It holds for 8 hours, also after restarts. End it any time.", "Das gilt 8 Stunden, auch nach Neustarts. Beenden geht immer.")),
    ];
    if driver_visit::tries_drivers() {
        points.insert(6, ("power", t("If the screen stays black, switch it off and on again.", "Bleibt der Bildschirm schwarz, schalte ihn aus und wieder ein.")));
    }
    // Eight points leave the buttons as much room as seven.
    let step = if points.len() > 7 { 23 } else { 26 };
    for (icon, text) in points {
        let mark = ui::ImageView::new(20, 20);
        mark.set_position(EDGE, y + 1);
        mark.set_system_icon(icon, ui::IconType::Outline, c.text_secondary, 20);
        view.add(&mark);
        steps::label(view, text, EDGE + 32, y, WIDE - 32, 13, c.text);
        y += step;
    }
    steps::button(view, t("Agree", "Zustimmen"), 0, true, |_| {
        go(if facts::power().0 == Power::Mains { Step::Number } else { Step::Power });
    });
    steps::button(view, t("Cancel", "Abbrechen"), 1, false, |_| ui::quit());
}

/// A driver is not tried on a computer that may run out of power, unless the
/// person wants it.
pub fn power(view: &ui::View, page: &Shared) {
    let c = theme::colors();
    let (title, text) = match page.borrow().power {
        Power::Battery => (t("Please plug the computer in", "Bitte an den Strom anschließen"), t("It runs on battery at the moment.", "Der Rechner läuft gerade mit Akku.")),
        _ => (
            t("Is the computer plugged in?", "Ist der Rechner am Strom?"),
            t("anyOS cannot tell on this computer yet.", "anyOS kann das auf diesem Rechner noch nicht erkennen."),
        ),
    };
    heading(view, title, text, BELOW_MARK);
    mark(view, "plug");
    let mut y = 168;
    for line in [
        t("This can take hours. If the power runs out meanwhile,", "Das kann Stunden dauern. Geht dabei der Strom aus,"),
        t("files can be damaged.", "können Dateien beschädigt werden."),
    ] {
        steps::label(view, line, EDGE, y, WIDE, 13, c.text).set_text_align(CENTRE);
        y += 22;
    }
    let on = ui::Button::new(t("Continue Anyway", "Trotzdem fortfahren"));
    on.set_size(170, 34);
    on.set_position(steps::WIDTH as i32 - EDGE - 170, steps::HEIGHT as i32 - 54);
    on.on_click(|_| go(Step::Number));
    view.add(&on);
    let cancel = ui::Button::new(t("Cancel", "Abbrechen"));
    cancel.set_size(116, 34);
    cancel.set_position(steps::WIDTH as i32 - EDGE - 296, steps::HEIGHT as i32 - 54);
    cancel.on_click(|_| ui::quit());
    view.add(&cancel);
}

pub fn number(view: &ui::View, page: &Shared) {
    let c = theme::colors();
    heading(view, t("Enter the number", "Nummer eingeben"), t("You get it from the developer.", "Du bekommst sie von der Entwicklung."), 28);
    let field = ui::TextField::new();
    field.set_position(EDGE, 118);
    field.set_size(WIDE, 48);
    field.set_font_size(24);
    field.set_max_length(14);
    field.set_placeholder("0000 0000 0000");
    view.add(&field);
    let hint = steps::label(view, "", EDGE, 178, WIDE, 13, c.text_secondary);
    // The digits in groups, however they are typed.
    let form = move |text: &str| {
        let digits: String = text.chars().filter(char::is_ascii_digit).take(12).collect();
        digits.as_bytes().chunks(4).map(|p| core::str::from_utf8(p).unwrap_or("")).collect::<alloc::vec::Vec<_>>().join(" ")
    };
    field.on_text_changed(move |e| {
        let (typed, formed) = (e.text(), form(&e.text()));
        if typed != formed {
            field.set_text(&formed);
            field.set_cursor(formed.len() as u32);
        }
    });
    let page = page.clone();
    let connect = move || {
        let mut text = [0; 32];
        let n = field.get_text(&mut text) as usize;
        let text = core::str::from_utf8(&text[..n.min(32)]).unwrap_or("");
        match Ticket::read(text) {
            Some(ticket) => {
                visit::start(ticket);
                page.borrow_mut().shown = Step::Number;
            }
            None => {
                hint.set_text(t("The number has twelve digits.", "Die Nummer hat zwölf Ziffern."));
                // The next digit follows the others instead of replacing them.
                field.focus();
                field.set_cursor(text.len() as u32);
                field.set_selection(text.len() as u32, text.len() as u32);
            }
        }
    };
    let submit = connect.clone();
    field.on_submit(move |_| submit());
    steps::button(view, t("Connect", "Verbinden"), 0, true, move |_| connect());
    steps::button(view, t("Cancel", "Abbrechen"), 1, false, |_| ui::quit());
    field.focus();
}
