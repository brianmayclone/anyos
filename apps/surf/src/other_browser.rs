// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Opens a page in another browser. Google does not let people sign in with
//! Surf, so a bar above the page offers this when Google has refused, or when
//! another program opens such a sign-in. The other browser only gets the
//! address, no cookies and nothing that was typed.

mod rules;

use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n::{t, tf}, process};
use libopen::{web, Opened};
use libanyui_client as ui;
use libstd::sync::Mutex;

const SURF: &str = "/Applications/Surf.app";
const STORE: &str = "/Applications/App Store.app";

/// What a tab knows about this. The number is that of the document.
#[derive(Default)]
pub(crate) struct Notice {
    shown: Option<(u32, Why)>,
    /// The page that opened this tab for a sign-in.
    opened_by: Option<String>,
    /// The address with which another program started Surf. It can hold
    /// secrets of a sign-in and must not be shown or logged.
    given: Option<String>,
    /// The page to which the server led from there.
    led_to: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Why {
    Google,
    /// The user wants another browser and has none.
    Missing,
}

struct Bar {
    view: ui::View,
    why: Why,
    /// The name of the other browser.
    name: Option<String>,
    light: bool,
}

static mut BAR: Option<Bar> = None;
/// Pages on whose servers the user has closed the bar. Many only have a small
/// window of Google that asks to sign in.
static mut CLOSED: Vec<String> = Vec::new();

/// Where a request came from that Google has refused.
enum From {
    Document(String),
    Tab(usize, u32),
}

static REFUSED: Mutex<Vec<From>> = Mutex::new(Vec::new());

/// A request that a script of `document` made was answered. Any thread.
pub(crate) fn answered(document: &str, url: &crate::http::Url, status: u16) {
    if rules::refused(&url.host, &url.path, status) {
        tell(From::Document(document.into()));
    }
}

/// The same for a script that the document of a tab names.
pub(crate) fn answered_tab(index: usize, generation: u32, url: &crate::http::Url, status: u16) {
    if rules::refused(&url.host, &url.path, status) {
        tell(From::Tab(index, generation));
    }
}

fn tell(from: From) {
    if let Ok(mut refused) = REFUSED.lock() {
        refused.push(from);
    }
    ui::marshal_dispatch(collect, 0);
}

extern "C" fn collect(_: u64) {
    let Ok(refused) = REFUSED.lock().map(|mut list| core::mem::take(&mut *list)) else { return };
    for from in refused {
        for (index, tab) in crate::state().tabs.iter().enumerate() {
            let its = match &from {
                From::Document(document) => address(index).is_some_and(|page| rules::same_site(&page, document)),
                From::Tab(of, generation) => index == *of && tab.load_state.generation_matches(*generation),
            };
            if its {
                note(index, Why::Google);
            }
        }
    }
    update();
}

/// Another program wants this address opened in the tab.
pub(crate) fn given(index: usize, url: &str) {
    crate::state().tabs[index].other_browser.given = Some(url.into());
}

/// What a tab that a page opens has to know about that page.
pub(crate) fn for_popup(index: usize) -> Notice {
    let given = asked_by_program(index).map(String::from);
    let led_to = crate::state().tabs[index].other_browser.led_to.clone();
    Notice { shown: None, opened_by: address(index), given, led_to }
}

/// The address from another program, as long as the tab shows its page or is
/// at Google because of it.
fn asked_by_program(index: usize) -> Option<&'static str> {
    let tab = crate::state().tabs.get(index)?;
    let given = tab.other_browser.given.as_deref()?;
    let url = address(index)?;
    let page = if rules::is_google(rules::server(&url)) {
        let Some(earlier) = tab.earlier().find(|url| !rules::is_google(rules::server(url))) else { return Some(given) };
        earlier.into()
    } else {
        url
    };
    let led_to = tab.other_browser.led_to.as_deref();
    (rules::same_page(&page, given) || led_to.is_some_and(|other| rules::same_page(&page, other))).then_some(given)
}

/// A page has arrived in this tab, which had asked for `asked`.
pub(crate) fn arrived(index: usize, asked: &str, url: &crate::http::Url, status: u16) {
    let page = address(index);
    let own = &mut crate::state().tabs[index].other_browser;
    if own.given.as_deref().is_some_and(|given| rules::same_page(given, asked)) {
        own.led_to = page;
    }
    let sign_in = || asked_by_program(index).is_some() && address(index).is_some_and(|page| rules::signs_in(&page));
    if rules::refused(&url.host, &url.path, status) || sign_in() {
        note(index, Why::Google);
    }
}

fn note(index: usize, why: Why) {
    let closed = unsafe { &*core::ptr::addr_of!(CLOSED) };
    if why == Why::Google && address(index).is_some_and(|page| closed.iter().any(|other| rules::same_site(other, &page))) {
        return;
    }
    let tab = &mut crate::state().tabs[index];
    tab.other_browser.shown = Some((tab.load_state.generation, why));
}

fn address(index: usize) -> Option<String> {
    crate::state().tabs.get(index)?.current_url.as_ref().map(crate::ui::format_url)
}

/// The page to open elsewhere. While signing in, an address can hold secrets
/// or be of use only once. Then it is the start page of the server.
fn target(index: usize) -> Option<String> {
    let tab = crate::state().tabs.get(index)?;
    // The program waits for exactly this sign-in. Other links of programs may
    // be of use only once, and Surf has used them.
    if let Some(given) = asked_by_program(index) {
        let refused = matches!(tab.other_browser.shown, Some((_, Why::Google)));
        if refused || rules::signs_in(given) || address(index).is_some_and(|page| rules::signs_in(&page)) {
            return rules::handed_over(given);
        }
    }
    let google = tab.current_url.as_ref().is_some_and(|url| rules::is_google(&url.host));
    // A sign-in that began here cannot go on there. Start at the page that
    // asked for it.
    let before = || {
        let earlier = tab.earlier().find(|url| !rules::is_google(rules::server(url)));
        earlier.map(String::from).or_else(|| tab.other_browser.opened_by.clone())
    };
    let page = google.then(before).flatten().or_else(|| address(index))?;
    rules::handed_over(&libwebview::url_privacy::display_url(&page))
}

/// The default browser if that is not Surf, or else the first other one.
fn other() -> Option<web::Browser> {
    let mut others: Vec<_> = web::browsers().into_iter().filter(|browser| browser.app != SURF).collect();
    let default = web::default_browser();
    let index = others.iter().position(|browser| browser.app == default).unwrap_or(0);
    (index < others.len()).then(|| others.swap_remove(index))
}

/// The command in the menu.
pub(crate) fn open_current() {
    let index = crate::state().active_tab;
    if target(index).is_none() {
        return;
    }
    if other().is_some() {
        open();
    } else {
        note(index, Why::Missing);
        update();
    }
}

fn open() {
    let (Some(url), Some(browser)) = (target(crate::state().active_tab), other()) else { return };
    if let Opened::Failed(reason) = web::open_in(&browser.app, &url) {
        failed(reason);
    }
}

fn install() {
    if matches!(process::launch_app(STORE, &format!("\"{STORE}\" --show firefox-esr")), 0 | u32::MAX) {
        failed("The program could not be started.");
    }
}

fn failed(reason: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Alert, t(reason), None);
}

fn close() {
    let st = crate::state();
    let shown = st.tabs[st.active_tab].other_browser.shown.take();
    if let (Some((_, Why::Google)), Some(page)) = (shown, address(st.active_tab)) {
        let closed = unsafe { &mut *core::ptr::addr_of_mut!(CLOSED) };
        if closed.len() == 64 {
            closed.remove(0);
        }
        closed.push(page);
    }
    update();
}

/// Bring the bar in line with the active tab.
pub(crate) fn update() {
    let st = crate::state();
    let tab = &st.tabs[st.active_tab];
    let why = tab.other_browser.shown
        .filter(|(generation, _)| *generation == tab.load_state.generation && !st.fullscreen)
        .map(|(_, why)| why);
    let bar = unsafe { &mut *core::ptr::addr_of_mut!(BAR) };
    let light = ui::theme::is_light();
    if bar.is_none() && why.is_none() || bar.as_ref().is_some_and(|bar| Some(bar.why) == why && bar.light == light) {
        return;
    }
    let before = bar.is_some();
    if let Some(old) = bar.take() {
        old.view.remove();
    }
    let place = &st.other_browser_place;
    if let Some(why) = why {
        let name = other().map(|browser| browser.name);
        let view = build(why, name.as_deref());
        place.add(&view);
        *bar = Some(Bar { view, why, name, light });
    }
    place.set_visible(why.is_some());
    if before != why.is_some() {
        crate::schedule_active_webview_resize(0);
    }
}

/// A browser may have been installed or removed while Surf was in the background.
pub(crate) fn look_again() {
    let bar = unsafe { &mut *core::ptr::addr_of_mut!(BAR) };
    if bar.as_ref().is_some_and(|bar| bar.name != other().map(|browser| browser.name)) {
        if let Some(old) = bar.take() {
            old.view.remove();
        }
        update();
    }
}

pub(crate) const HEIGHT: u32 = 44;

fn build(why: Why, name: Option<&str>) -> ui::View {
    let tc = ui::theme::colors();
    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_FILL);
    bar.set_color(tc.toolbar_bg);
    bar.set_padding(12, 0, 8, 0);

    let shut = ui::IconButton::new("");
    shut.set_dock(ui::DOCK_RIGHT);
    shut.set_size(28, 28);
    shut.set_margin(4, 8, 0, 8);
    shut.set_system_icon("x", ui::IconType::Outline, tc.text_secondary, 16);
    shut.set_tooltip(t("Close"));
    shut.on_click(|_| close());
    bar.add(&shut);

    let (title, action): (_, fn()) = match name {
        Some(name) => (tf("Open in {}", &[&name]), open),
        None => (t("Install Firefox").into(), install),
    };
    let button = ui::Button::new(&title);
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(180, 28);
    button.set_margin(8, 8, 4, 8);
    ui::form::primary(&button);
    button.on_click(move |_| action());
    bar.add(&button);

    let sign = ui::ImageView::new(18, 18);
    sign.set_dock(ui::DOCK_LEFT);
    sign.set_margin(0, 13, 8, 13);
    let size = ui::dpi::scale_size(18, ui::theme::get_scale_factor());
    if let Some(icon) = ui::Icon::system("info-circle", ui::IconType::Outline, tc.text_secondary, size) {
        sign.set_pixels(&icon.pixels, icon.width, icon.height);
    }
    bar.add(&sign);

    let text = ui::Label::new(match why {
        Why::Google => t("Google does not allow signing in with Surf."),
        Why::Missing => t("No other browser is installed."),
    });
    text.set_dock(ui::DOCK_FILL);
    text.set_margin(0, 14, 0, 0);
    text.set_font_size(13);
    text.set_text_color(tc.text);
    bar.add(&text);
    bar
}
