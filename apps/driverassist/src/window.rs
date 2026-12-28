//! One small window that leads through the visit.
use alloc::{format, rc::Rc, string::String};
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use anyos_std::driver_visit;
use libassist::{message::Phase, power::Power, ticket::Ticket};
use ui::{steps, theme, Icon, Widget};

use crate::{
    drivers, facts, relay,
    state::{self, Step, Why},
    t, visit, wifi,
};

const NAME: &str = "Remote Driver Assistance";
const ICON: &str = "/Applications/Remote Driver Assistance.app/Icon.ico";
/// Of `Label::set_text_align`.
const CENTRE: u32 = 1;
const EDGE: i32 = 24;
/// The picture above every page, `assets/icons/scenes/header.svg`.
const HEADER: &[u8] = include_bytes!("header.png");
const HEADER_HEIGHT: u32 = 96;
const ICON_SIZE: u32 = 68;
const BELOW_MARK: i32 = 88;
const WIDE: u32 = steps::WIDTH - 2 * EDGE as u32;

struct Page {
    view: ui::View,
    shown: Step,
    spinner: u32,
    power: Power,
    sent: u8,
    /// The wireless networks are shown instead of the step.
    wifi: Option<wifi::Form>,
}
type Shared = Rc<RefCell<Page>>;

pub fn open() {
    let mut flags = ui::WIN_FLAG_NOT_RESIZABLE;
    if state::own_session() {
        // It is all there is on the screen, and only its button ends the visit.
        flags |= ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
        // Tests close it to see what the desktop does without this program.
        if !relay::TEST {
            flags |= ui::WIN_FLAG_NO_CLOSE;
        }
    }
    let win = ui::Window::new_with_flags(NAME, -1, -1, steps::WIDTH, steps::HEIGHT + HEADER_HEIGHT, flags);
    header(&win);
    let view = ui::View::new();
    view.set_dock(ui::DOCK_FILL);
    view.set_color(theme::colors().window_bg);
    win.add(&view);
    let page = Rc::new(RefCell::new(Page { view, shown: Step::Consent, spinner: 0, power: facts::power().0, sent: 0, wifi: None }));
    show(&page);
    let p = page.clone();
    win.on_theme_changed(move |_| {
        p.borrow().view.set_color(theme::colors().window_bg);
        // Typing would be lost, and these pages have theme colours only in text.
        if p.borrow().shown != Step::Number && p.borrow().wifi.is_none() {
            show(&p);
        }
    });
    let p = page.clone();
    ui::set_timer(2000, move || {
        let now = facts::power().0;
        if core::mem::replace(&mut p.borrow_mut().power, now) == now {
            return;
        }
        anyos_std::println!("ASSIST power {now:?}");
        let shown = p.borrow().shown.clone();
        match shown {
            // Plugging it in is answer enough.
            Step::Power if now == Power::Mains => go(Step::Number),
            Step::Power | Step::Visit(..) if !wifi::is_open() => show(&p),
            _ => {}
        }
    });
    ui::set_timer(150, move || {
        if state::own_session() && state::working() && driver_visit::restarts().is_none() {
            // The time ran out, even if the network hangs.
            state::set(Step::Over(Why::There));
        }
        if state::confirmed() && !state::working() {
            restart();
        }
        let step = state::step();
        if matches!(step, Step::Over(_) | Step::Finished(_) | Step::Visit(Phase::Restarting, _)) {
            wifi::close();
        }
        let form = page.borrow().wifi.clone();
        if form.is_some() != wifi::is_open() {
            if form.is_some() {
                anyos_std::println!("ASSIST {step:?}");
            }
            page.borrow_mut().shown = step;
            show(&page);
            return;
        }
        if let Some(form) = form {
            form.tick();
            return;
        }
        let sent = state::sent();
        if page.borrow().shown != step || page.borrow().sent != sent {
            anyos_std::println!("ASSIST {step:?}");
            page.borrow_mut().shown = step;
            page.borrow_mut().sent = sent;
            show(&page);
        }
    });
}

/// The waves of Install-Preparation with the icon of the app. It stays while
/// the pages change.
fn header(win: &ui::Window) {
    let top = ui::View::new();
    top.set_dock(ui::DOCK_TOP);
    top.set_size(steps::WIDTH, HEADER_HEIGHT);
    let waves = ui::ImageView::new(steps::WIDTH, HEADER_HEIGHT);
    if let Some(picture) = Icon::from_bytes(HEADER) {
        picture.apply_to(&waves);
    }
    waves.set_scale_mode(ui::SCALE_FILL);
    top.add(&waves);
    let icon = ui::ImageView::new(ICON_SIZE, ICON_SIZE);
    icon.set_position((steps::WIDTH - ICON_SIZE) as i32 / 2, (HEADER_HEIGHT - ICON_SIZE) as i32 / 2);
    icon.set_scale_mode(ui::SCALE_FIT);
    if let Some(picture) = Icon::load_scaled(ICON, ui::dpi::scale_size(ICON_SIZE, theme::get_scale_factor())) {
        picture.apply_to(&icon);
    }
    top.add(&icon);
    win.add(&top);
}

/// Empties the page and writes the title with one line below it.
fn heading(view: &ui::View, title: &str, note: &str, y: i32) {
    let c = theme::colors();
    view.clear();
    let title = steps::label(view, title, EDGE, y, WIDE, 22, c.text);
    title.set_font(1);
    title.set_text_align(CENTRE);
    for (n, line) in note.split('\n').enumerate() {
        steps::label(view, line, EDGE, y + 34 + 22 * n as i32, WIDE, 13, c.text_secondary).set_text_align(CENTRE);
    }
}

/// The symbol above a heading that starts at `BELOW_MARK`.
fn mark(view: &ui::View, name: &str) {
    let mark = ui::ImageView::new(40, 40);
    mark.set_position((steps::WIDTH as i32 - 40) / 2, 32);
    mark.set_system_icon(name, ui::IconType::Outline, theme::colors().text_secondary, 40);
    view.add(&mark);
}

fn go(step: Step) {
    state::set(step);
}

fn show(page: &Shared) {
    let (view, step, spinner) = {
        let mut p = page.borrow_mut();
        (p.view, p.shown.clone(), core::mem::take(&mut p.spinner))
    };
    if spinner != 0 {
        ui::Spinner::stop(spinner);
    }
    page.borrow_mut().wifi = None;
    if wifi::is_open() {
        anyos_std::println!("ASSIST Wireless");
        heading(
            &view,
            t("Choose your wireless network", "Wähle dein WLAN aus"),
            t("Its name and password stay on this computer\nand are not saved.", "Name und Passwort bleiben auf diesem Rechner\nund werden nicht gespeichert."),
            18,
        );
        page.borrow_mut().wifi = Some(wifi::show(&view));
        return;
    }
    match step {
        Step::Finished(all) => finished(&view, &all),
        Step::Consent => consent(&view),
        Step::Power => power(&view, page),
        Step::Number => number(&view, page),
        Step::Connecting => busy(&view, page, t("Connecting…", "Verbinden…"), t("This can take a moment.", "Das kann einen Moment dauern.")),
        Step::Asking => busy(
            &view,
            page,
            t("Permission needed", "Erlaubnis nötig"),
            t("The system asks for the password.", "Das System fragt nach dem Passwort."),
        ),
        Step::SigningOut => busy(
            &view,
            page,
            t("Connected", "Verbunden"),
            t("The computer signs out and continues by itself.", "Der Rechner meldet sich ab und macht von allein weiter."),
        ),
        Step::Interrupted => {
            busy(
                &view,
                page,
                t("Connection interrupted", "Verbindung unterbrochen"),
                t("It continues by itself as soon as possible.", "Es geht von allein weiter, sobald es möglich ist."),
            );
            // Nobody is signed in, so there is no other place to choose one.
            if state::own_session() && wifi::available() {
                steps::button(&view, t("Wi-Fi…", "WLAN…"), 1, false, |_| wifi::choose());
            }
        }
        Step::Visit(phase, device) => {
            let (title, text) = sentence(phase);
            let text = if device.is_empty() { String::from(text) } else { format!("{text}\n{}: {device}", t("Device", "Gerät")) };
            let text = match page.borrow().power {
                Power::Battery => format!("{text}\n{}", t("Please plug the computer in.", "Bitte schließe den Rechner an den Strom an.")),
                _ => text,
            };
            busy(&view, page, title, &text);
        }
        Step::Over(why) => over(&view, why),
    }
}

fn consent(view: &ui::View) {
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
    heading(view, NAME, what, 18);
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
fn power(view: &ui::View, page: &Shared) {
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

fn number(view: &ui::View, page: &Shared) {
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

fn sentence(phase: Phase) -> (&'static str, &'static str) {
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

fn busy(view: &ui::View, page: &Shared, title: &str, text: &str) {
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

/// What works now. It stays until somebody has read it.
fn finished(view: &ui::View, all: &[(String, bool)]) {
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

fn restart() {
    driver_visit::end();
    driver_visit::restart();
}

fn over(view: &ui::View, why: Why) {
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
