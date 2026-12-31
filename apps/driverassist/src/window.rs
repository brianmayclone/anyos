//! One small window that leads through the visit.
use alloc::{format, rc::Rc, string::String};
use core::cell::RefCell;
use libanyui_client as ui;
use anyos_std::driver_visit;
use libassist::{message::Phase, power::Power};
use ui::{steps, theme, Icon};

use crate::{
    facts, relay,
    state::{self, Step, Why},
    t, wifi,
};
use after::{finished, over, restart};
use before::{consent, number, power};
use during::{busy, sentence};

mod after;
mod before;
mod during;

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

fn name() -> &'static str {
    crate::t("Remote Driver Assistance", "Treiber-Fernhilfe")
}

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
    let win = ui::Window::new_with_flags(name(), -1, -1, steps::WIDTH, steps::HEIGHT + HEADER_HEIGHT, flags);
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
