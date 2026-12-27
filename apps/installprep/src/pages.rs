//! What the window shows
use crate::{of, worker, App, List, Page, WIDTH};
use anyos_std::{format, i18n::{self, t}, String, Vec};
use libanyui_client::{self as ui, form, steps, theme};
use libprep::{
    chips::{Class, Tested, CHIPS},
    release,
    system::{Error, Stage},
};

const CLASSES: [Class; 5] = [Class::Wifi, Class::Bluetooth, Class::Ethernet, Class::Input, Class::Storage];

fn name(class: Class) -> &'static str {
    t(match class {
        Class::Wifi => "Wi-Fi",
        Class::Bluetooth => "Bluetooth",
        Class::Ethernet => "Wired network",
        Class::Input => "Touchpads of Intel notebooks",
        Class::Storage => "Storage controllers for more disks",
    })
}
fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000_000 => format!("{} MB", bytes.div_ceil(1_000_000)),
        _ => format!("{} GB", i18n::decimal((bytes / 100_000_000) as _)),
    }
}

/// "2026-12-26" the way the user writes it
fn day(date: &str) -> String {
    let time = i18n::stored_time(&format!("{date} 00:00:00"));
    time.split(' ').next().unwrap_or(date).into()
}

/// Small button at the right end of a line
fn side(row: &ui::View, text: &str, width: u32, click: impl FnMut(&ui::ClickEvent) + 'static) {
    let b = ui::Button::new(text);
    b.set_dock(ui::DOCK_RIGHT);
    b.set_size(width, 26);
    b.set_margin(8, 9, 0, 10);
    b.on_click(click);
    row.add(&b);
}
fn switch(row: &ui::View, on: bool, mut change: impl FnMut(bool) + 'static) {
    let s = ui::Toggle::new(on);
    s.set_dock(ui::DOCK_RIGHT);
    s.set_size(40, 24);
    s.set_margin(8, 10, 0, 11);
    s.on_checked_changed(move |e| change(e.checked));
    row.add(&s);
}
fn text(row: &ui::View, x: i32, width: u32, text: &str, quiet: bool) -> ui::Label {
    let c = theme::colors();
    let l = steps::label(row, text, x, 12, width, 13, if quiet { c.text_secondary } else { c.text });
    l
}

pub fn start(app: &mut App) {
    app.page = Page::Start;
    app.shown = None;
    let v = app.body;
    v.clear();
    let foot = form::footer(&v);
    let make = form::action(&foot, t(if app.stick.is_some() { "Write USB Stick" } else { "Create ISO File" }), 150, ui::DOCK_RIGHT);
    form::primary(&make);
    let ready = matches!(app.list, List::Ready { .. });
    make.set_enabled(ready && (app.stick.is_some() || !app.target.is_empty()) && (app.agreed || !app.any_driver()));
    make.on_click(|_| crate::app().make());
    let hint = match app.list {
        List::Ready { .. } if app.any_driver() && !app.agreed => t("Please confirm your rights to the drivers first."),
        List::Ready { current: false } => t("No connection. These versions were known last time."),
        _ => "",
    };
    form::status(&foot).set_text(hint);
    let page = form::page(&v);

    let (_, card) = form::section(&page, t("Installer"));
    version(app, &card);

    let (_, card) = form::section(&page, t("Additional drivers from Microsoft"));
    for class in CLASSES {
        let (all, some) = (of(class).count(), of(class).filter(|i| app.chips[*i]).count());
        let row = form::line(&card, "", false);
        text(&row, 0, 250, name(class), false);
        text(&row, 260, 100, &if some == 0 || some == all { String::new() } else { t("{} of {}").replacen("{}", &format!("{some}"), 1).replacen("{}", &format!("{all}"), 1) }, true);
        switch(&row, some > 0, move |on| {
            let app = crate::app();
            of(class).for_each(|i| app.chips[i] = on);
            app.suggest();
            start(app);
        });
        side(&row, t("Details"), 86, move |_| models(crate::app(), class));
    }
    let row = form::line(&card, "", true);
    text(&row, 0, 480, t("I have the rights and licenses needed to use these drivers."), false);
    switch(&row, app.agreed, |on| {
        let app = crate::app();
        app.agreed = on;
        start(app);
    });
    form::note(&page, t("The drivers belong to their makers and are loaded directly from Microsoft."));
    form::note(&page, t("Every signature is checked. Many were never tried with anyOS on a real device."));

    let (_, card) = form::section(&page, t(if app.sticks.is_empty() { "ISO File" } else { "Target" }));
    if !app.sticks.is_empty() {
        choice(app, &form::line(&card, "", app.stick.is_some()));
    }
    if app.stick.is_some() {
        form::note(&page, t("Everything on the USB stick will be erased."));
        return;
    }
    let row = form::line(&card, "", true);
    side(&row, t("Change..."), 96, |_| {
        let app = crate::app();
        app.browse();
        start(app);
    });
    text(&row, 0, 430, &short(&app.target, 62), false);
}
/// A file, or one of the sticks
fn choice(app: &App, row: &ui::View) {
    let sticks = app.sticks.iter().map(|s| format!("{}  \u{b7}  {}", s.name.replace('|', " "), size(s.bytes)));
    let all: Vec<String> = core::iter::once(t("ISO File").into()).chain(sticks).collect();
    let list = ui::DropDown::new(&all.join("|"));
    list.set_dock(ui::DOCK_FILL);
    list.set_margin(0, 8, 0, 8);
    list.set_selected_index(app.stick.as_ref().and_then(|s| app.sticks.iter().position(|o| o == s)).map_or(0, |n| n as u32 + 1));
    list.on_selection_changed(|e| {
        let app = crate::app();
        app.stick = (e.index as usize).checked_sub(1).and_then(|n| app.sticks.get(n)).cloned();
        start(app);
    });
    row.add(&list);
}
/// The end of a long path says more than its beginning.
fn short(path: &str, most: usize) -> String {
    let n = path.chars().count();
    if n <= most { path.into() } else { format!("\u{2026}{}", path.chars().skip(n - most + 1).collect::<String>()) }
}
fn version(app: &mut App, card: &ui::Card) {
    match app.list {
        List::Loading => {
            text(&form::line(card, "", true), 0, 400, t("Looking for versions..."), true);
        }
        List::Failed => {
            let row = form::line(card, "", true);
            text(&row, 0, 420, t("The versions could not be loaded. Check your internet connection."), false);
            side(&row, t("Retry"), 96, |_| {
                let app = crate::app();
                app.ask();
                start(app);
            });
        }
        List::Ready { .. } => {
            let line = |r: &release::Release| {
                let preview = if r.preview { String::from("  \u{b7}  Testing") } else { String::new() };
                format!("anyOS {}  \u{b7}  {}  \u{b7}  {}{preview}", r.version, day(&r.date), size(r.bytes))
            };
            let have = app.loaded();
            let testing = app.releases[app.release].preview;
            let row = form::line(card, "", !testing);
            let remove = || {
                side(&row, t("Delete Download"), 144, |_| {
                    let app = crate::app();
                    app.forget();
                    start(app);
                });
            };
            if app.older {
                if have > 0 {
                    remove();
                }
                let all: Vec<String> = app.releases.iter().map(line).collect();
                let list = ui::DropDown::new(&all.join("|"));
                list.set_dock(ui::DOCK_FILL);
                list.set_margin(0, 8, if have > 0 { 4 } else { 0 }, 8);
                list.set_selected_index(app.release as u32);
                list.on_selection_changed(|e| {
                    let app = crate::app();
                    app.release = (e.index as usize).min(app.releases.len() - 1);
                    app.suggest();
                    start(app);
                });
                row.add(&list);
            } else {
                text(&row, 0, 290, &line(&app.releases[app.release]), false);
                if app.releases.len() > 1 {
                    side(&row, t("Older Versions"), 130, |_| {
                        let app = crate::app();
                        app.older = true;
                        start(app);
                    });
                }
                if have > 0 {
                    remove();
                }
            }
            if testing {
                text(&form::line(card, "", true), 0, 480, t("Testing: only for a computer without important data."), false);
            }
        }
    }
}

/// Single models of one class
fn models(app: &mut App, class: Class) {
    app.page = Page::Models(class);
    let v = app.body;
    v.clear();
    let foot = form::footer(&v);
    let back = form::action(&foot, t("Done"), 110, ui::DOCK_RIGHT);
    form::primary(&back);
    back.on_click(|_| {
        let app = crate::app();
        app.suggest();
        start(app);
    });
    let page = form::page(&v);
    let (_, card) = form::section(&page, name(class));
    let all: Vec<_> = of(class).collect();
    for (n, i) in all.iter().copied().enumerate() {
        let row = form::line(&card, "", n + 1 == all.len());
        text(&row, 0, 250, CHIPS[i].name, false);
        let tested = match CHIPS[i].tested {
            Tested::Device => "Tried on the device",
            Tested::Emulated => "Tried in simulation",
            Tested::No => "Not tried yet",
        };
        text(&row, 260, 200, t(tested), true);
        switch(&row, app.chips[i], move |on| crate::app().chips[i] = on);
    }
}

/// Picture, title and one line below, as in other windows for one task
fn head(app: &mut App, page: Page, symbol: &str, title: &str, detail: &str) -> ui::View {
    app.page = page;
    app.shown = None;
    let v = app.body;
    let c = theme::colors();
    steps::page(&v, steps::symbol(symbol, c.text), title, detail);
    v
}
pub fn work(app: &mut App) {
    let v = head(app, Page::Work, "disc", "", "");
    let c = theme::colors();
    let title = steps::label(&v, "", 108, 28, WIDTH - 132, 20, c.text);
    title.set_font(1);
    let note = steps::label(&v, "", 108, 60, WIDTH - 132, 13, c.text_secondary);
    let bar = ui::ProgressBar::new(0);
    bar.set_position(24, 128);
    bar.set_size(WIDTH - 48, 8);
    v.add(&bar);
    let foot = form::footer(&v);
    let cancel = form::action(&foot, t("Cancel"), 110, ui::DOCK_RIGHT);
    cancel.on_click(move |_| {
        worker::cancel();
        cancel.set_enabled(false);
    });
    app.shown = Some((bar, title, note));
    progress(app);
}
pub fn progress(app: &mut App) {
    let Some((bar, title, note)) = &app.shown else { return };
    let (stage, part) = worker::progress();
    let (a, b) = match stage {
        Stage::Installer => ("Loading anyOS", "It is kept, so the next time is quicker."),
        Stage::Drivers => ("Loading drivers", "Directly from Microsoft, with a check of every signature."),
        Stage::Building => ("Creating the ISO file", "Only a moment."),
        Stage::Writing => ("Writing the USB stick", "Leave the stick connected."),
        Stage::Checking => ("Comparing the USB stick", "Leave the stick connected."),
    };
    title.set_text(&format!("{}  \u{b7}  {} %", t(a), part / 10));
    note.set_text(t(b));
    bar.set_state(part / 10);
}
fn lines(v: &ui::View, mut y: i32, text: &str) -> i32 {
    y = steps::paragraph(v, text, y, theme::colors().text);
    y + 8
}
pub fn done(app: &mut App, added: usize, missing: &[&str]) {
    let stick = app.stick.clone();
    let v = match &stick {
        Some(s) => head(app, Page::End, "circle-check", t("Your USB stick is ready"), &s.name),
        None => head(app, Page::End, "circle-check", t("Your ISO file is ready"), &short(&app.target.clone(), 46)),
    };
    let text = match added {
        0 => t("It contains anyOS without additional drivers.").into(),
        1 => t("One driver package was added.").into(),
        n => t("{} driver packages were added.").replace("{}", &format!("{n}")),
    };
    let mut y = lines(&v, 124, &text);
    if !missing.is_empty() {
        y = lines(&v, y, &format!("{} {}", t("No suitable driver was found for:"), missing.join(", ")));
    }
    lines(&v, y, t(if stick.is_some() { "Start the other computer from the stick. Many computers show a choice when F12, F11 or Esc is pressed while they start." } else { "Write the file to a USB stick with Install-Preparation on another computer, or start it in a virtual machine." }));
    let foot = form::footer(&v);
    let quit = form::action(&foot, t("Done"), 110, ui::DOCK_RIGHT);
    form::primary(&quit);
    quit.on_click(|_| ui::quit());
    let again = form::action(&foot, t("Create Another"), 150, ui::DOCK_RIGHT);
    again.on_click(|_| {
        let app = crate::app();
        app.named = false;
        app.suggest();
        start(app);
    });
}
pub fn failed(app: &mut App, error: Error) {
    let v = head(app, Page::End, "alert-triangle", t(if app.stick.is_some() { "The USB stick was not written" } else { "The ISO file was not created" }), t("What was loaded so far is kept."));
    let text = match error {
        Error::Network => t("The connection was interrupted. Check your internet connection and try again.").into(),
        Error::Damaged => t("A download was damaged and has been discarded. Please try again.").into(),
        Error::Space(n) => t("{} more free space is needed. Delete something or choose another place.").replace("{}", &size(n)),
        Error::Full => t("There is not enough free space. Delete something or choose another place.").into(),
        Error::Denied => t("Without permission the USB stick cannot be written.").into(),
        Error::Gone => t("The USB stick is no longer there. Its content may be incomplete.").into(),
        Error::Busy => t("The USB stick is in use. Close its files and windows and try again.").into(),
        Error::Small(n) => t("The USB stick is too small. It needs at least {}.").replace("{}", &size(n)),
        Error::Defective => t("The USB stick did not return what was written. It is probably defective.").into(),
        Error::Disk if app.stick.is_some() => t("Reading or writing the USB stick failed.").into(),
        Error::Disk | Error::Stopped => t("The file could not be written. Choose another place.").into(),
    };
    lines(&v, 124, &text);
    let foot = form::footer(&v);
    let again = form::action(&foot, t("Retry"), 110, ui::DOCK_RIGHT);
    form::primary(&again);
    again.on_click(|_| crate::app().make());
    let back = form::action(&foot, t("Back"), 110, ui::DOCK_RIGHT);
    back.on_click(|_| start(crate::app()));
}
