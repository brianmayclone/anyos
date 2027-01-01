//! Asks once before the graphics driver of a manufacturer starts for the first
//! time, and shows what became of it. The desktop opens it, and Device Manager
//! for a card that was put off or switched off.
use crate::layout;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{authorization, i18n::t, process, sys};
use libanyui_client as ui;
use libdevices::{about::{self, About}, date, display, icons, model};
use ui::Widget;

const W: u32 = 460;
/// Left edge of the texts, beside the picture
const X: u32 = 88;
const LINE: u32 = 16;
const ROW: u32 = 24;
/// What this user put off, as `vvvv:dddd version` with `;` between them. The
/// desktop reads it too.
const LATER: &str = "graphics_later";

/// Another driver has the card until then, see `driverctl graphics-use`.
const RESTART: u32 = 3;
/// The driver had its try and is given up.
const FAILED: u32 = 4;

struct Card {
    place: String,
    id: [u16; 2],
    about: About,
    /// It waits for an answer, so "later" is worth a note.
    asks: bool,
    given_up: bool,
}
impl Card {
    fn note(&self) -> String {
        format!("{:04X}:{:04X} {}", self.id[0], self.id[1], self.about.version)
    }
}
struct Dialog {
    win: ui::Window,
    card: Card,
    title: ui::Label,
    text: ui::Label,
    details: ui::Expander,
    rows: u32,
    later: ui::Button,
    use_it: ui::Button,
    /// What stands on the two, the second may be missing
    words: [&'static str; 2],
    /// Height of the text
    text_height: u32,
    /// `driverctl` while it runs
    tool: Option<u32>,
}
static mut DIALOG: Option<Dialog> = None;
fn dialog() -> Option<&'static mut Dialog> {
    unsafe { (*core::ptr::addr_of_mut!(DIALOG)).as_mut() }
}

/// The card at a place. With `open` only if it waits for an answer.
fn card(place: &str, open: bool) -> Option<Card> {
    let later = libconf_schema::profile("desktop").read_string(LATER).unwrap_or_default();
    sys::driver_targets().into_iter().filter(|d| !d.usb && d.class[0] == 3).find_map(|d| {
        let [bus, slot, function] = d.place;
        let own = format!("{bus:02x}:{slot:02x}.{function}");
        let mut card = Card { about: about::about(d.id)?, place: own, id: d.id, asks: false, given_up: false };
        if card.place != place || open && later.split(';').any(|n| n == card.note()) {
            return None;
        }
        // Reads the whole driver, before there is a window that could hang.
        let board = libinf::Hardware {
            usb: false,
            vendor: d.id[0],
            device: d.id[1],
            subsystem: d.subsystem,
            revision: d.revision,
        };
        let state = display::card(d.place, &board)?;
        (card.asks, card.given_up) = (state.asks(), state.given_up);
        (state.usable && (card.asks || !open)).then_some(card)
    })
}

pub fn run(place: &str, waiting: bool) {
    let Some(card) = card(place, waiting) else { return };
    open(card);
    ui::run();
}

fn open(card: Card) {
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(t("Graphics driver"), -1, -1, W, 220, flags);
    win.set_color(tc.window_bg);
    let image = ui::ImageView::new(48, 48);
    image.set_position(22, 24);
    let pixels = icons::pixels(model::Class::Graphics, model::Binding::Detected, 96);
    image.set_pixels(&pixels, 96, 96);
    image.set_scale_mode(ui::SCALE_STRETCH);
    win.add(&image);
    let label = |size: u32, color: u32| {
        let label = ui::Label::new("");
        label.set_font_size(size);
        label.set_text_color(color);
        win.add(&label);
        label
    };
    let title = label(16, tc.text);
    title.set_font(1);
    title.set_position(X as i32, 22);
    title.set_size(W - X - 20, 26);
    let text = label(13, tc.text_secondary);
    let details = ui::Expander::new(t("Details"));
    let rows: Vec<(&str, String)> = [
        (t("Graphics card"), card.about.name.clone()),
        (t("Manufacturer"), card.about.provider.clone()),
        (t("Version"), [card.about.version.as_str(), &date::shown(&card.about.date)].join("  ").trim().into()),
        // Others are not stored for a graphics card.
        (t("Signature"), t("Valid").into()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect();
    for (name, value) in &rows {
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(W - X - 20, ROW);
        for (text, x, width, color) in [(*name, 18, 104, tc.text_secondary), (value.as_str(), 126, W - X - 150, tc.text)] {
            let part = ui::Label::new(text);
            part.set_position(x, 3);
            part.set_size(width, 18);
            part.set_font_size(12);
            part.set_text_color(color);
            row.add(&part);
        }
        details.add(&row);
    }
    details.set_expanded(false);
    details.on_toggled(|_| arrange());
    win.add(&details);
    let later = ui::Button::new("");
    let use_it = ui::Button::new("");
    use_it.set_color(tc.accent);
    win.add(&later);
    win.add(&use_it);
    later.on_click(|_| put_off());
    use_it.on_click(|_| start());
    win.on_close(|_| put_off());
    win.on_key_down(|key| {
        if key.keycode == ui::KEY_ESCAPE {
            put_off();
        }
    });
    let rows = rows.len() as u32;
    unsafe { DIALOG = Some(Dialog { win, card, title, text, details, rows, later, use_it, words: [""; 2], text_height: 0, tool: None }) };
    ask();
    // Return does not start it by accident.
    later.focus();
    ui::set_timer(200, poll);
}

/// Lines of a text that fit into this width
fn wrapped(text: &str, width: u32) -> (String, u32) {
    let (mut all, mut line, mut lines) = (String::new(), String::new(), 1);
    for word in text.split(' ') {
        let longer = if line.is_empty() { word.into() } else { format!("{line} {word}") };
        if !line.is_empty() && ui::measure_text(&longer, 0, 13).0 > width {
            all.push_str(&line);
            all.push('\n');
            lines += 1;
            line = word.into();
        } else {
            line = longer;
        }
    }
    (all + &line, lines)
}
/// Put everything below the text, whose length depends on the language.
fn arrange() {
    let Some(d) = dialog() else { return };
    let top = 54 + d.text_height + 10;
    let open = if d.details.is_expanded() { d.rows * ROW + 16 } else { 0 };
    d.details.set_position(X as i32 - 6, top as i32);
    d.details.set_size(W - X - 14, 28 + open);
    let y = (top + 28 + open + 18) as i32;
    let mut right = W - 20;
    for (button, word) in [(&d.use_it, d.words[1]), (&d.later, d.words[0])] {
        if word.is_empty() {
            continue;
        }
        let width = (ui::measure_text(word, 0, 13).0 + 32).max(104);
        button.set_size(width, 30);
        right -= width;
        button.set_position(right as i32, y);
        right -= 10;
    }
    d.win.resize(W, y as u32 + 50);
}
fn show(title: &str, texts: &[&'static str], refuse: &'static str, accept: Option<&'static str>) {
    let Some(d) = dialog() else { return };
    d.title.set_text(t(title));
    let all: Vec<&str> = texts.iter().map(|text| t(text)).collect();
    let (text, lines) = wrapped(&all.join(" "), W - X - 24);
    d.text.set_text(&text);
    d.text_height = lines * LINE;
    d.text.set_position(X as i32, 52);
    d.text.set_size(W - X - 20, d.text_height);
    d.words = [t(refuse), accept.map_or("", |text| t(text))];
    d.later.set_text(d.words[0]);
    d.later.set_enabled(d.tool.is_none());
    d.use_it.set_visible(accept.is_some());
    d.use_it.set_text(d.words[1]);
    d.use_it.set_enabled(d.tool.is_none());
    if accept.is_none() {
        d.later.set_color(ui::theme::colors().accent);
    }
    arrange();
}
fn ask() {
    let again = dialog().is_some_and(|d| d.card.given_up);
    let texts = [
        "This driver did not work before.",
        "The screen may turn black for a moment.",
        "If it stays dark, turn the computer off and on again. The previous display then comes back.",
    ];
    show("Use the new graphics driver now?", &texts[usize::from(!again)..], "Later", Some("Use"));
}

/// Does not ask again for this version. Device Manager still has it.
fn put_off() {
    let Some(d) = dialog().filter(|d| d.tool.is_none()) else { return };
    // Closing a result is no answer.
    if d.card.asks && !d.words[1].is_empty() {
        let profile = libconf_schema::profile("desktop");
        let note = d.card.note();
        // Only the present version of a card counts.
        let mut all: Vec<String> = profile.read_string(LATER).unwrap_or_default().split(';').map(String::from).collect();
        all.retain(|n| !n.is_empty() && n.get(..9) != note.get(..9));
        all.push(note);
        let _ = profile.write_string(LATER, &all.join(";"));
    }
    d.win.destroy();
    ui::quit();
}
fn start() {
    let Some(d) = dialog().filter(|d| d.tool.is_none()) else { return };
    // Asks for an administrator by itself.
    let tool = process::spawn("/System/bin/driverctl", &format!("driverctl graphics-use on {}", d.card.place));
    if tool == 0 || tool == u32::MAX {
        return show("Driver could not be started", &["Nothing was changed."], "Close", None);
    }
    d.tool = Some(tool);
    d.details.set_expanded(false);
    show("Testing the graphics driver", &["If the screen stays dark, turn the computer off and on again."], "Later", Some("Use"));
}
fn poll() {
    let Some(d) = dialog() else { return };
    let Some(tool) = d.tool else { return };
    let code = process::try_waitpid(tool);
    if code == process::STILL_RUNNING || code == process::STOPPED {
        return;
    }
    d.tool = None;
    match code {
        0 => show("The graphics driver is in use", &["From now on it starts by itself."], "Done", None),
        // Nobody agreed, so the question is still open.
        authorization::NOT_ALLOWED => ask(),
        RESTART => show("Restart required", &["The graphics driver starts after the next restart."], "Close", None),
        FAILED => show(
            "The graphics driver did not work",
            &["anyOS uses the previous display and does not try this version again."],
            "Close",
            None,
        ),
        _ => show("Driver could not be started", &["Nothing was changed."], "Close", None),
    }
}
