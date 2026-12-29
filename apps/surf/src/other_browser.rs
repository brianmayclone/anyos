// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Opens a page in Firefox. Google does not let people sign in with Surf, so a
//! bar above the page offers this when Google has refused. Firefox only gets
//! the address, no cookies and nothing that was typed.

mod rules;

use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n::t, process};
use libanyui_client as ui;
use libstd::sync::Mutex;
use ui::Widget;

const DESKTOP_ENTRY: &str = "lxe_desktop=firefox-esr.desktop";
const LINUX: &str = "/System/bin/lxe";
const STORE: &str = "/Applications/App Store.app";

/// What a tab knows about this. The number is that of the document.
#[derive(Default)]
pub(crate) struct Notice {
    shown: Option<(u32, Why)>,
    /// The page that opened this tab for a sign-in.
    pub(crate) opened_by: Option<String>,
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
    installed: bool,
    light: bool,
}

static mut BAR: Option<Bar> = None;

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

/// A page has arrived in this tab.
pub(crate) fn arrived(index: usize, url: &crate::http::Url, status: u16) {
    if rules::refused(&url.host, &url.path, status) {
        note(index, Why::Google);
    }
}

fn note(index: usize, why: Why) {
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
    let google = tab.current_url.as_ref().is_some_and(|url| rules::is_google(&url.host));
    let page = match &tab.other_browser.opened_by {
        Some(opener) if google => opener.clone(),
        _ => address(index)?,
    };
    rules::handed_over(&libwebview::url_privacy::display_url(&page))
}

fn installed() -> bool {
    anyos_std::icons::collect_app_bundles().iter().any(|bundle| {
        fs::read_to_string(&format!("{bundle}/Info.conf"))
            .is_ok_and(|info| info.lines().any(|line| line == DESKTOP_ENTRY))
    })
}

/// The command in the menu.
pub(crate) fn open_current() {
    let index = crate::state().active_tab;
    if target(index).is_none() {
        return;
    }
    if installed() {
        open();
    } else {
        note(index, Why::Missing);
        update();
    }
}

fn open() {
    let Some(url) = target(crate::state().active_tab) else { return };
    start(LINUX, &format!("gui firefox-esr {url}"));
}

fn install() {
    start(STORE, "--show firefox-esr");
}

fn start(program: &str, args: &str) {
    if matches!(process::launch_app(program, &format!("\"{program}\" {args}")), 0 | u32::MAX) {
        ui::MessageBox::show(ui::MessageBoxType::Alert, t("The program could not be started."), None);
    }
}

fn close() {
    let st = crate::state();
    st.tabs[st.active_tab].other_browser.shown = None;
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
        let installed = installed();
        let view = build(why, installed);
        place.add(&view);
        *bar = Some(Bar { view, why, installed, light });
    }
    place.set_visible(why.is_some());
    if before != why.is_some() {
        crate::schedule_active_webview_resize(0);
    }
}

/// Firefox may have been installed while Surf was in the background.
pub(crate) fn look_again() {
    let bar = unsafe { &mut *core::ptr::addr_of_mut!(BAR) };
    if bar.as_ref().is_some_and(|bar| bar.installed != installed()) {
        if let Some(old) = bar.take() {
            old.view.remove();
        }
        update();
    }
}

pub(crate) const HEIGHT: u32 = 44;

fn build(why: Why, installed: bool) -> ui::View {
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

    let (title, action): (_, fn()) =
        if installed { (t("Open in Firefox"), open) } else { (t("Install Firefox"), install) };
    let button = ui::Button::new(title);
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(150, 28);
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
