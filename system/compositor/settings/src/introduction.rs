//! Guided start of an installed system: welcome, Wi-Fi, drivers, time zone and
//! appearance. Wi-Fi comes before the drivers because their download needs a
//! network. On a new installation it runs before anybody signs in and ends
//! with the first account. Otherwise every user sees it once after the first
//! sign-in. The desktop appears when it closes.
mod account;
mod greeting;
use crate::{layout, page_update::new_devices, zone_map::Map, zone_picker};
use alloc::{string::String, vec::Vec};
use anyos_std::{i18n::t, net::WifiState, process, sys};
use libanyui_client as ui;
use ui::{Transition, Widget};

use libwifipanel::{self as wireless, View as Step, Wireless};

/// The list scrolls by itself.
const ROWS: usize = usize::MAX;

/// The width of the pages, less on a small screen, see `page_width`
const WIDEST: u32 = 560;
const H: u32 = 580;
/// With the page for the first account. All pages have the same height.
const H_FIRST: u32 = 648;
/// The buttons below the page
const FOOT: u32 = 66;
/// Room for the scroll bar on a low screen
const BAR: u32 = 14;
/// Two controls side by side need this.
const NARROWEST: u32 = 440;
const HERO: u32 = 200;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Welcome,
    Wifi,
    Drivers,
    TimeZone,
    Appearance,
    Account,
}

struct Intro {
    win: ui::Window,
    page: ui::View,
    /// Shows the page. It scrolls if the screen is too low for all of it.
    scroll: ui::ScrollView,
    /// Where the buttons start
    foot: i32,
    /// The size of the screen that the window was made for
    area: (u32, u32),
    back: ui::LinkLabel,
    skip: ui::LinkLabel,
    next: ui::Button,
    current: Page,
    greeted: bool,
    writing: Option<greeting::Writing>,
    seen: Vec<Page>,
    wifi: Wireless<ROWS>,
    /// Controls of the Wi-Fi page
    list: Option<ui::Card>,
    note: Option<ui::Label>,
    ring: Option<ui::Spinner>,
    password: Option<ui::TextField>,
    /// The network being joined
    joining: Option<anyos_std::net::BssInfo>,
    /// The time on the page with the time zone
    clock: Option<(ui::Label, Option<Map>)>,
    /// When the drivers page had nothing left to do
    settled: Option<u32>,
    /// Before the first sign-in: there is no account yet.
    first: bool,
    draft: account::Draft,
    form: Option<account::Form>,
    account: Option<u16>,
}
static mut INTRO: Option<Intro> = None;

/// The width of the pages. With a large scale a whole one does not fit.
fn page_width() -> u32 {
    let screen = ui::work_area().2;
    if screen < WIDEST + BAR { screen.saturating_sub(BAR).max(NARROWEST) } else { WIDEST }
}

fn height() -> u32 {
    if unsafe { FIRST } { H_FIRST } else { H }
}
static mut FIRST: bool = false;

/// The height of the pages above the buttons
fn page_height() -> u32 {
    height() - FOOT
}

/// The height of the picture. On a low screen it leaves room for what is below.
fn hero() -> u32 {
    if intro().is_some_and(|i| (i.foot as u32) < page_height()) { 120 } else { HERO }
}

/// Where the part below the picture and its texts starts, and how high it is
fn body() -> (u32, u32) {
    (hero() + 96, page_height() - HERO - 96)
}

fn intro() -> Option<&'static mut Intro> {
    unsafe { (*core::ptr::addr_of_mut!(INTRO)).as_mut() }
}

/// The page after `current`. Wi-Fi follows the drivers when one of them made
/// the adapter usable.
fn following(current: Page, seen: &[Page], wifi: bool, drivers: bool, first: bool) -> Option<Page> {
    let new = |page| !seen.contains(&page);
    match current {
        Page::Appearance => first.then_some(Page::Account),
        Page::Account => None,
        _ if wifi && new(Page::Wifi) => Some(Page::Wifi),
        _ if drivers && new(Page::Drivers) => Some(Page::Drivers),
        _ if new(Page::TimeZone) => Some(Page::TimeZone),
        _ => Some(Page::Appearance),
    }
}

/// `first` before the first sign-in. Then it returns the number of the account
/// that was made, and this process belongs to it.
pub fn run(first: bool) -> Option<u16> {
    let flags = ui::WIN_FLAG_BORDERLESS
        | if first { ui::WIN_FLAG_NO_CLOSE } else { 0 }
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_SKIP_TASKBAR
        | ui::WIN_FLAG_SHADOW;
    unsafe { FIRST = first };
    let (width, height) = window_size();
    let win = ui::Window::new_with_flags(t("Welcome to anyOS"), -1, -1, width, height, flags);
    let scroll = ui::ScrollView::new();
    scroll.set_position(0, 0);
    win.add(&scroll);
    let page = ui::View::new();
    page.set_position(0, 0);
    scroll.add(&page);
    let link = || {
        let link = ui::LinkLabel::new("");
        link.set_font_size(14);
        win.add(&link);
        link
    };
    let back = link();
    let skip = link();
    back.on_click(|_| go_back());
    skip.on_click(|_| go_on());
    let next = ui::Button::new("");
    next.set_size(220, 34);
    next.on_click(|_| primary());
    win.add(&next);
    if first {
        power_menu(&win);
    } else {
        win.on_close(|_| close());
    }
    win.on_theme_changed(|_| {
        account::keep();
        build();
    });
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_POWER {
            if let Some(button) = unsafe { POWER } {
                button.open_popup();
            }
        }
        // The text fields submit by themselves.
        if e.keycode == ui::KEY_ENTER && intro().is_some_and(|i| i.password.is_none() && i.form.is_none()) {
            primary();
        }
    });
    let mut wifi = Wireless::new();
    wifi.hold = first;
    unsafe {
        INTRO = Some(Intro {
            win, page, scroll, foot: 0, area: (0, 0), back, skip, next, wifi,
            current: Page::Welcome, greeted: false, writing: None,
            seen: alloc::vec![Page::Welcome],
            list: None, note: None, ring: None, password: None, joining: None, clock: None, settled: None,
            first, draft: Default::default(), form: None, account: None,
        })
    };
    fit();
    build();
    ui::set_timer(250, poll);
    ui::run();
    if let Some(i) = intro() { i.writing = None; }
    if first {
        return unsafe { MADE };
    }
    // Drivers may still be on their way.
    new_devices::finish();
    None
}
static mut MADE: Option<u16> = None;

/// With a large scale the buttons stay in view and the page scrolls.
fn window_size() -> (u32, u32) {
    let whole = height();
    let height = whole.min(ui::work_area().3).max(FOOT + 200);
    (if height < whole { page_width() + BAR } else { page_width() }, height)
}

/// Lay the window out for the screen. Its saved scale may come only after the
/// window, and a monitor can change at any time. True if something changed.
fn fit() -> bool {
    let Some(i) = intro() else { return false };
    let (x, y, w, h) = ui::work_area();
    if i.area == (w, h) {
        return false;
    }
    let first = i.area == (0, 0);
    i.area = (w, h);
    let (width, height) = window_size();
    i.foot = (height - FOOT) as i32;
    if !first {
        i.win.resize(width, height);
        let middle = |start: u32, room: u32, size: u32| (start + room.saturating_sub(size) / 2) as i32;
        i.win.move_to(middle(x, w, width), middle(y, h, height));
    }
    i.scroll.set_size(width, i.foot as u32);
    i.page.set_size(page_width(), page_height());
    i.next.set_position((width as i32 - 220) / 2, i.foot + 14);
    if let Some(button) = unsafe { POWER } {
        button.set_position(width as i32 - 48, 14);
    }
    true
}

/// Nobody has signed in, so there is no other way to turn the computer off.
fn power_menu(win: &ui::Window) {
    let button = ui::IconButton::new("");
    button.set_system_icon("power", ui::IconType::Outline, 0xFFFF_FFFF, 18);
    button.set_flat_style(true);
    button.set_color(0x4000_0000);
    button.set_size(34, 34);
    button.set_tooltip(t("Power"));
    win.add(&button);
    let menu = ui::ContextMenu::new(&[t("Restart"), t("Shut Down")].join("|"));
    menu.on_item_click(|e| match e.index {
        0 => process::reboot(),
        1 => process::shutdown(),
        _ => {}
    });
    win.add(&menu);
    button.set_context_menu(&menu);
    button.on_click(move |_| button.open_popup());
    unsafe { POWER = Some(button) };
}
static mut POWER: Option<ui::IconButton> = None;

fn close() {
    let _ = libconf_schema::profile("settings").write_bool("introduced", true);
    new_devices::detach();
    if let Some(i) = unsafe { (*core::ptr::addr_of_mut!(INTRO)).take() } {
        unsafe { MADE = i.account };
        i.win.destroy();
    }
}

fn go_on() {
    let Some(i) = intro() else { return };
    if i.current == Page::Drivers {
        new_devices::detach();
    }
    i.wifi.cancel();
    let drivers = process::getuid() == 0 && new_devices::needed();
    match following(i.current, &i.seen, wireless::wifi_available(), drivers, i.first) {
        Some(page) => {
            i.current = page;
            i.seen.push(page);
            show(Transition::Forward);
        }
        None => close(),
    }
}

fn go_back() {
    account::keep();
    let Some(i) = intro() else { return };
    if matches!(i.wifi.view, Step::Prompt { .. }) {
        i.wifi.cancel();
    } else if i.seen.len() > 1 {
        i.seen.pop();
        i.current = i.seen[i.seen.len() - 1];
    }
    show(Transition::Back);
}

fn primary() {
    let Some(i) = intro() else { return };
    match i.current {
        Page::Account => account::submit(),
        _ if i.password.is_some() => join(),
        _ => go_on(),
    }
}

fn show(kind: Transition) {
    if let Some(i) = intro() {
        i.scroll.set_scroll_offsets(0, 0);
        i.scroll.begin_transition(kind);
    }
    build();
}

fn label(parent: &ui::View, text: &str, y: u32, h: u32, size: u32, color: u32) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_position(24, y as i32);
    label.set_size(page_width() - 48, h);
    label.set_font_size(size);
    label.set_text_align(ui::TEXT_ALIGN_CENTER);
    label.set_text_color(color);
    parent.add(&label);
    label
}

/// Picture, title and explanation, the same on every page. Returns the note.
fn heading(page: &ui::View, picture: &[u8], height: u32, title: &str, note: &str) -> ui::Label {
    let tc = ui::theme::colors();
    let hero = ui::ImageView::new(page_width(), height);
    hero.set_position(0, 0);
    // Generated at twice the size, see `assets/icons/scenes`.
    if let Some(picture) = ui::Icon::from_bytes(picture) {
        picture.apply_to(&hero);
    }
    hero.set_scale_mode(ui::SCALE_FILL);
    page.add(&hero);
    label(page, title, height + 20, 34, 24, tc.text).set_font(1);
    label(page, note, height + 58, 22, 14, tc.text_secondary)
}

fn build() {
    let Some(i) = intro() else { return };
    let tc = ui::theme::colors();
    i.page.set_color(tc.window_bg);
    i.next.set_color(tc.accent);
    i.next.set_enabled(true);
    (i.list, i.note, i.ring, i.password) = (None, None, None, None);
    i.clock = None;
    i.form = None;
    if i.current == Page::Drivers && new_devices::shown() {
        // Only the palette changed.
        new_devices::detach();
    }
    // A scale or theme change can rebuild the banner while writing.
    let resume = i.writing.take().map(|w| w.start);
    i.page.clear();
    let lower = match i.current {
        Page::Wifi | Page::Appearance | Page::Account => HERO - hero(),
        _ => 0,
    };
    i.page.set_size(page_width(), page_height() - lower);
    let mut skip = false;
    let mut next = "Continue";
    match i.current {
        Page::Welcome => {
            // The texts below the picture fit on a low screen too.
            let height = (i.foot as u32 - 96).min(page_height() - 142);
            heading(&i.page, include_bytes!("introduction/welcome.png"), height,
                t("Welcome to anyOS"), t("Just a few steps and your computer is ready."));
            let text = t("Hello");
            let start = if i.greeted { resume } else { Some(sys::uptime_ms()) };
            match greeting::show(&i.page, text, page_width(), height, start) {
                Ok(writing) => i.writing = writing,
                Err(()) => label(&i.page, text, (height / 2).saturating_sub(54), 96, 72, 0xFFFF_FFFF).set_font(2),
            }
            i.greeted = true;
            next = "Get started";
        }
        Page::Wifi => {
            skip = !i.wifi.status.connected;
            if let Step::Prompt { ap, .. } = &i.wifi.view {
                let name = String::from_utf8_lossy(wireless::name(ap));
                let note = if i.wifi.message.is_empty() {
                    "Enter the password for this network."
                } else {
                    i.wifi.message
                };
                let note = heading(&i.page, include_bytes!("introduction/wifi.png"), hero(), &name, t(note));
                if !i.wifi.message.is_empty() {
                    note.set_mark(ui::Mark::Error);
                    note.set_text_color(ui::theme::colors().text);
                }
                let field = ui::TextField::new();
                field.set_password_mode(true);
                field.set_max_length(64);
                field.set_placeholder(t("Password"));
                field.set_position((page_width() as i32 - 320) / 2, body().0 as i32 + 18);
                field.set_size(320, 34);
                field.set_font_size(15);
                field.on_submit(|_| join());
                i.page.add(&field);
                field.focus();
                i.password = Some(field);
                next = "Connect";
            } else {
                let note = heading(&i.page, include_bytes!("introduction/wifi.png"), hero(),
                    t("Choose a Wi-Fi network"), "");
                let scroll = ui::ScrollView::new();
                scroll.set_position(0, body().0 as i32 - 4);
                scroll.set_size(page_width(), body().1 - 4);
                i.page.add(&scroll);
                let panel = ui::View::new();
                panel.set_dock(ui::DOCK_TOP);
                panel.set_auto_size(true);
                scroll.add(&panel);
                let ring = ui::Spinner::new();
                ring.set_size(28, 28);
                ring.set_position((page_width() as i32 - 28) / 2, body().0 as i32 + 60);
                ring.set_progress(None);
                i.page.add(&ring);
                i.ring = Some(ring);
                i.note = Some(note);
                i.list = Some(layout::build_auto_card(&panel));
                networks();
            }
        }
        Page::Drivers => new_devices::attach(&i.page, page_height()),
        Page::TimeZone => i.clock = Some(time_zone(&i.page)),
        Page::Appearance => appearance(&i.page),
        Page::Account => i.form = Some(account::build(&i.page, &i.draft)),
    }
    if i.current == Page::Account {
        next = "Create account";
    } else if i.current == Page::Appearance && !i.first {
        next = "Start using anyOS";
    }
    i.next.set_text(t(next));
    let back = i.seen.len() > 1 && !i.seen[..i.seen.len() - 1].ends_with(&[Page::Drivers])
        && i.current != Page::Drivers;
    for (link, text, right) in [(&i.back, t("Back"), false), (&i.skip, t("Skip"), true)] {
        let wide = ui::measure_text(text, 0, 14).0 + 4;
        link.set_text(text);
        link.set_size(wide, 22);
        link.set_position(if right { (page_width() - 24 - wide) as i32 } else { 24 }, i.foot + 21);
    }
    i.skip.set_visible(skip);
    i.back.set_visible(back);
}

/// Fill the list of the Wi-Fi page.
fn networks() {
    let Some(i) = intro() else { return };
    let (Some(list), Some(note), Some(ring)) = (&i.list, &i.note, &i.ring) else { return };
    let tc = ui::theme::colors();
    let connected = i.wifi.status.connected;
    note.set_text(t(match i.wifi.message {
        "" if connected => "You are connected.",
        "" if i.wifi.networks.is_empty() => "Searching for networks…",
        "" => "anyOS uses it to load drivers and updates.",
        message => message,
    }));
    let failed = !i.wifi.message.is_empty();
    note.set_mark(if failed { ui::Mark::Error } else { ui::Mark::None });
    note.set_text_color(if failed { tc.text } else { tc.text_secondary });
    list.clear();
    list.set_visible(!i.wifi.networks.is_empty());
    for (n, ap) in i.wifi.networks.iter().enumerate() {
        if n > 0 {
            layout::build_separator(list);
        }
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(page_width() - 48, 44);
        list.add(&row);
        let usable = wireless::wifi_supports(ap.security);
        if let Some(image) = layout::symbol("wifi", 22) {
            image.set_position(18, 11);
            row.add(&image);
        }
        let text = |text: &str, x: i32, w: u32, align: u32, color: u32| {
            let label = ui::Label::new(text);
            label.set_position(x, 12);
            label.set_size(w, 20);
            label.set_font_size(14);
            label.set_text_align(align);
            label.set_text_color(color);
            row.add(&label);
            label
        };
        let name = String::from_utf8_lossy(wireless::name(ap));
        text(&name, 52, page_width() - 310, ui::TEXT_ALIGN_LEFT, if usable { tc.text } else { tc.text_disabled });
        let joining = i.joining.as_ref().is_some_and(|j| wireless::same(j, ap));
        let state = if i.wifi.current(ap) {
            t("Connected")
        } else if joining {
            t("Connecting…")
        } else if !usable {
            t("Not supported")
        } else if ap.security == anyos_std::net::WifiSecurity::Open {
            t("Open network")
        } else {
            ""
        };
        let current = i.wifi.current(ap);
        let state = text(state, page_width() as i32 - 254, 172, ui::TEXT_ALIGN_RIGHT, if current { tc.text } else { tc.text_secondary });
        state.set_mark(if current { ui::Mark::Success } else { ui::Mark::None });
        if usable && !connected && i.joining.is_none() {
            let hit = ui::Label::new("");
            hit.set_position(0, 0);
            hit.set_size(page_width() - 48, 44);
            hit.on_click(move |_| choose(n));
            row.add(&hit);
        }
    }
    ring.set_visible(i.wifi.networks.is_empty());
    i.next.set_enabled(connected);
    i.skip.set_visible(!connected);
}

fn choose(index: usize) {
    let Some(i) = intro() else { return };
    i.wifi.select(index);
    match &i.wifi.view {
        Step::Prompt { .. } => show(Transition::Forward),
        Step::Details(ap) => {
            // Open or already known
            i.joining = Some(ap.clone());
            i.wifi.submit(sys::uptime_ms());
            i.wifi.view = Step::List;
            networks();
        }
        Step::List => {}
    }
}

fn join() {
    let Some(i) = intro() else { return };
    let Some(field) = &i.password else { return };
    let mut buf = [0u8; 64];
    let len = (field.get_text(&mut buf) as usize).min(buf.len());
    if let Step::Prompt { ap, key, .. } = &mut i.wifi.view {
        *key = wireless::Secret::new();
        core::str::from_utf8(&buf[..len]).unwrap_or("").chars().for_each(|c| key.push(c));
        i.joining = Some(ap.clone());
    }
    for byte in &mut buf {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    i.wifi.message = "";
    i.wifi.submit(sys::uptime_ms());
    if matches!(i.wifi.view, Step::Prompt { .. }) {
        // Refused at once, for example because the password is too short
        i.joining = None;
        build();
    } else {
        show(Transition::Back);
    }
}

fn poll() {
    if fit() {
        account::keep();
        build();
    }
    let Some(i) = intro() else { return };
    if let Some((clock, map)) = &i.clock {
        clock.set_text(&zone_picker::time_text());
        if let Some(map) = map {
            map.refresh();
        }
    }
    if i.current == Page::Account {
        return account::poll();
    }
    if i.current == Page::Drivers {
        // Goes on by itself, but the result can still be read.
        let Some(pause) = new_devices::settled() else {
            i.settled = None;
            return;
        };
        let now = sys::uptime_ms();
        if now.wrapping_sub(*i.settled.get_or_insert(now)) >= pause {
            i.settled = None;
            go_on();
        }
        return;
    }
    if i.current != Page::Wifi {
        return;
    }
    let before = (i.wifi.status.state, i.wifi.networks.len(), i.joining.is_some());
    let changed = i.wifi.poll(sys::uptime_ms(), true);
    if !i.wifi.available {
        // Unplugged
        return go_on();
    }
    if i.wifi.status.connected {
        i.joining = None;
    } else if i.wifi.status.state == WifiState::Disconnected {
        // The message says why, and the password is asked for again if it helps.
        if i.joining.take().is_some() && matches!(i.wifi.view, Step::Prompt { .. }) {
            return show(Transition::Forward);
        }
    }
    let after = (i.wifi.status.state, i.wifi.networks.len(), i.joining.is_some());
    if changed || before != after {
        networks();
    }
}

/// The map at the top, like the pictures of the other pages
const MAP: u32 = 259;

fn time_zone(page: &ui::View) -> (ui::Label, Option<Map>) {
    let tc = ui::theme::colors();
    // A higher page has more air between the parts.
    let air = (page_height() + FOOT - H) / 2;
    label(page, t("Where are you?"), MAP + 20, 34, 24, tc.text).set_font(1);
    label(page, t("Click your region on the map. The clock also follows summer time."), MAP + 58, 22, 14, tc.text_secondary);
    let time = label(page, &zone_picker::time_text(), MAP + 84 + air / 2, 56, 44, tc.text);
    time.set_font(2);
    let lists = alloc::rc::Rc::new(core::cell::Cell::new(None));
    let shown = lists.clone();
    let map = Map::new(page, page_width(), MAP, move |id| {
        time.set_text(&zone_picker::time_text());
        if let Some(lists) = shown.get() {
            zone_picker::show(lists, id);
        }
    });
    let own = map.clone();
    let built = zone_picker::build(move |_| {
        time.set_text(&zone_picker::time_text());
        if let Some(map) = &own {
            map.follow();
        }
    });
    lists.set(built);
    let Some((area, city)) = built else { return (time, map) };
    for (n, (title, list)) in [("Time zone", area), ("City", city)].into_iter().enumerate() {
        let wide = (page_width() - 100) / 2;
        let x = 44 + n as i32 * (wide as i32 + 12);
        let y = (MAP + 152 + air) as i32;
        let title = label(page, t(title), 0, 20, 13, tc.text_secondary);
        title.set_position(x + 2, y);
        title.set_size(wide - 2, 20);
        title.set_text_align(ui::TEXT_ALIGN_LEFT);
        list.set_position(x, y + 24);
        list.set_size(wide, 32);
        page.add(&list);
    }
    (time, map)
}

fn appearance(page: &ui::View) {
    let tc = ui::theme::colors();
    let light = ui::theme::is_light();
    heading(page, include_bytes!("introduction/look.png"), hero(),
        t("Choose your look"), t("You can change it at any time in Settings under Display."));
    let wide = (page_width() - 120) / 2;
    let size = (wide, wide * 142 / 220);
    // The picture and its name are in the middle of the room below the texts.
    let (start, room) = body();
    let top = (start + room.saturating_sub(size.1 + 40) / 2) as i32;
    let looks: [(&str, &[u8], bool); 2] = [
        ("Light", include_bytes!("introduction/look-light.png"), true),
        ("Dark", include_bytes!("introduction/look-dark.png"), false),
    ];
    for (n, (name, picture, value)) in looks.into_iter().enumerate() {
        let x = 44 + n as i32 * (wide as i32 + 32);
        let chosen = value == light;
        // A ring around the chosen picture
        let ring = ui::View::new();
        ring.set_position(x - 5, top - 5);
        ring.set_size(size.0 + 10, size.1 + 10);
        ring.set_style(ui::STYLE_RADIUS, 14);
        ring.set_color(if chosen { tc.accent } else { tc.window_bg });
        page.add(&ring);
        let gap = ui::View::new();
        gap.set_position(x - 2, top - 2);
        gap.set_size(size.0 + 4, size.1 + 4);
        gap.set_style(ui::STYLE_RADIUS, 12);
        gap.set_color(tc.window_bg);
        page.add(&gap);
        let image = ui::ImageView::new(size.0, size.1);
        image.set_position(x, top);
        if let Some(picture) = ui::Icon::from_bytes(picture) {
            picture.apply_to(&image);
        }
        image.set_scale_mode(ui::SCALE_STRETCH);
        page.add(&image);
        let name = label(page, t(name), 0, 24, 15, if chosen { tc.text } else { tc.text_secondary });
        name.set_position(x, top + 16 + size.1 as i32);
        name.set_size(size.0, 24);
        let hit = ui::Label::new("");
        hit.set_position(x, top);
        hit.set_size(size.0, size.1 + 40);
        hit.on_click(move |_| {
            if ui::theme::is_light() != value {
                if let Some(i) = intro() {
                    i.win.begin_transition(Transition::Fade);
                }
                ui::set_theme(value);
            }
        });
        page.add(&hit);
    }
}
