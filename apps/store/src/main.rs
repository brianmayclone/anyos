//! Native anyOS applications, apkg repositories and LXE desktop software.
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod agreement;
mod android;
mod apkg;
mod art;
mod axe;
mod catalog;
mod categories;
mod feed;
mod library;
mod layout;
mod metadata;
mod gallery;
mod identity;
mod grouping;
mod lxe;
mod mac;
mod market;
mod windows_choices;
mod native;
mod originals;
mod progress;
mod reason;
mod source;
mod ui;
mod vendor;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use anyos_std::{dock, fs, i18n::t, process};
use anyui::Widget;
use apkg::{InstalledEntry, PackageInfo, PkgStatus};
use catalog::PackageKey;
use libanyui_client as anyui;
use liblxecore::config::LxeConfig;

const DISCOVER: usize = 0;
const UPDATES: usize = 1;
const INSTALLED: usize = 2;
const PICKS: &[&str] = &[
    "Visual Studio Code",
    "GIMP",
    "Google Chrome",
    "LibreOffice",
    "anyOS Studio",
    "Audacity",
    "Calculator",
    "Surf",
    "Minesweeper",
    "Minecraft Launcher",
    "Firefox ESR",
    "Thunderbird",
    "Paint",
];

struct Outcome {
    full: String,
    message: &'static str,
    short: &'static str,
}

struct AppState {
    packages: Vec<PackageInfo>,
    installed: Vec<InstalledEntry>,
    known: Vec<catalog::Entry>,
    rows: Vec<grouping::Group>,
    visible_shortcuts: Vec<usize>,
    linux_ids: BTreeSet<String>,
    // dpkg can record a package before a cache builder fails. Keep Retry
    // available across navigation and feed refreshes until the worker succeeds.
    incomplete: BTreeSet<String>,
    // Partial setups can still be removed, including after a restart.
    partial: BTreeSet<String>,
    bundles: BTreeMap<String, String>,
    base: usize,
    tab: usize,
    search: String,
    page: usize,
    detail: Option<usize>,
    edition_page: ui::Page,
    market: market::Market,
    inventory: market::Inventory,
    market_dirty: bool,
    market_settings: Option<anyui::Window>,
    terms: Option<anyui::Window>,
    /// The terms of the Store, until this user has accepted them.
    agreement: Option<agreement::Page>,
    win: anyui::Window,
    sidebar: ui::Sidebar,
    content: anyui::View,
    status: anyui::Label,
    outcome: Option<Outcome>,
    details: anyui::Button,
    progress: anyui::ProgressBar,
    dock_progress: dock::Progress,
    stall: progress::Stall,
    artwork: art::Artwork,
    fetch: Vec<feed::Fetch>,
    refresh_pid: Option<u32>,
    refresh_failed: bool,
    refresh_pending: bool,
    starting: bool,
    catalog_job: Option<axe::Refresh>,
    catalog_ring: Option<anyui::Spinner>,
    android_filter: anyui::Checkbox,
    hide_unsupported: bool,
    /// AXE requests awaiting the result from sessionhost.
    opening: Vec<u32>,
    install: Option<process::Thread>,
    installing: String,
    active: Option<PackageKey>,
    rings: core::cell::RefCell<Vec<anyui::Spinner>>,
    launchers: BTreeMap<String, Option<String>>,
    removing: bool,
    log_dialog: Option<LogDialog>,
}

struct LogDialog {
    win: anyui::Window,
    area: anyui::TextArea,
    version: u32,
}

anyos_std::global_app_state!(AppState);

fn sha256_matches(data: &[u8], hex: &str) -> bool {
    hex.len() == 64
        && hex.is_ascii()
        && libtls::crypto::sha256::sha256(data)
            .iter()
            .enumerate()
            .all(|(i, b)| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16) == Ok(*b))
}

/// Whether a network adapter has a link.
fn connected() -> bool {
    anyos_std::net::adapters().iter().any(|a| a.enabled && a.link)
}

fn open_bundle(path: &str) {
    if matches!(process::launch_app(path, ""), 0 | u32::MAX) {
        app().reload();
        anyui::MessageBox::show(
            anyui::MessageBoxType::Alert,
            t("Could not open the app."),
            None,
        );
    }
}

fn action(index: usize) {
    let state = app();
    let pkg = &state.packages[index];
    if state.active.as_ref().is_some_and(|key| *key == pkg.key()) {
        state.detail = Some(index);
        state.render();
        return;
    }
    if let Some(app) = &pkg.android {
        if app.runnable && pkg.present && !(app.update && state.detail.is_none()) {
            let pid = process::spawn("/System/bin/axe", &format!("axe launch {}", app.id));
            if matches!(pid, 0 | u32::MAX) {
                anyui::MessageBox::show(
                    anyui::MessageBoxType::Alert,
                    t("Could not open the app."),
                    None,
                );
            } else {
                // Sessionhost announces the bundle. This is only the request.
                state.opening.push(pid);
            }
            return;
        }
    }
    if let Some(path) = &pkg.bundle {
        // The page of an app offers to open it next to the update.
        if (apkg::get_status(pkg, &state.installed) != PkgStatus::Updatable
            || state.detail == Some(index))
            && pkg.present
            && (pkg.linux.is_none() || lxe::ready(&LxeConfig::load()))
        {
            let path = path.clone();
            if matches!(state.packages[index].refresh_shortcut(), apkg::ShortcutChange::Reload) {
                state.reload();
                return;
            }
            open_bundle(&path);
            return;
        }
    }
    state.detail = Some(index);
    state.render();
}

fn install_linux(index: usize, allow_setup: bool) {
    let state = app();
    if state.install.is_some() || state.detail != Some(index) {
        return;
    }
    if state.packages[index].unavailable() || state.needs_agreement(index) {
        return;
    }
    let Some(entry) = state.packages[index].linux.clone() else {
        return;
    };
    let setup = !lxe::ready(&LxeConfig::load());
    if setup && !allow_setup {
        state.render();
        return;
    }
    let local = match entry.id.as_str() {
        "google-chrome-stable" | "minecraft-launcher" | "mosaic" => {
            let Some(file) = anyui::FileDialog::open_file() else {
                return;
            };
            Some(file)
        }
        _ => None,
    };
    state.removing = false;
    state.installing = entry.name.clone();
    state.clear_outcome();
    state.install = lxe::start(lxe::Job::Linux(lxe::Install {
        app: entry,
        update: state.packages[index].outdated,
        setup,
        local,
    }));
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.render();
    poll();
}

fn remove_linux(index: usize) {
    let state = app();
    if state.install.is_some() || state.detail != Some(index) {
        return;
    }
    let Some(entry) = state.packages[index].linux.clone() else {
        return;
    };
    state.removing = true;
    state.installing = entry.name.clone();
    state.clear_outcome();
    state.install = lxe::start(lxe::Job::LinuxRemove(entry));
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.render();
    poll();
}

fn install_package(index: usize, remove: bool) {
    let state = app();
    if state.install.is_some() || state.detail != Some(index) {
        return;
    }
    if !remove && state.needs_agreement(index) {
        return;
    }
    let pkg = &state.packages[index];
    if pkg.linux.is_some() || (pkg.android.is_some() && state.catalog_job.is_some()) {
        return;
    }
    let status = apkg::get_status(pkg, &state.installed);
    if pkg.windows.is_some() && pkg.product.is_none() { return; }
    if remove && pkg.product.is_none() && pkg.mac.is_none() && pkg.android.is_none() && pkg.managed(&state.installed).is_none() {
        return;
    }
    if !remove && status == PkgStatus::Installed {
        return;
    }
    state.installing = pkg.name.clone();
    state.removing = remove;
    let job = if let Some(product)=&pkg.product{
        if remove && (!pkg.present || !state.inventory.can_remove(product))
            || !remove && (pkg.level() == Some(0) || product.installer.is_none())
        {
            return;
        }
        lxe::Job::Windows{product:(**product).clone(),remove}
    }else if let Some(android) = &pkg.android {
        let allowed = if remove { pkg.present } else { android.runnable && (!pkg.present || android.update) };
        if !allowed {
            return;
        }
        lxe::Job::Android {
            id: android.id.clone(),
            remove,
        }
    } else if pkg.mac.is_some() {
        let Some(command) = mac::command(pkg, remove) else {
            return;
        };
        lxe::Job::Mac { name: pkg.name.clone(), command, remove }
    } else {
        lxe::Job::Native {
            package: pkg.clone(),
            remove,
            upgrade: status == PkgStatus::Updatable,
        }
    };
    state.clear_outcome();
    state.install = lxe::start(job);
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.render();
    poll();
}

fn show_progress(state: &mut AppState) {
    let percent = progress::read();
    for ring in state.rings.borrow().iter() {
        ring.set_progress(percent);
    }
    let task = percent.map_or(dock::Progress::Busy, |n| dock::Progress::Normal(n * 10));
    if task != state.dock_progress && dock::set_progress(0, task) {
        state.dock_progress = task;
    }
    // The installers try again for minutes when the connection breaks.
    let windows = matches!(&state.active, Some(PackageKey::Windows(_)));
    let waiting = !windows
        && state.stall.check(percent, anyos_std::sys::uptime_ms())
        && !state.removing
        && !connected();
    let phase = if waiting {
        "Waiting for the internet connection"
    } else if windows && percent.is_some() {
        "Downloading…"
    } else if lxe::setting_up() {
        "Preparing installation"
    } else if state.removing {
        "Removing"
    } else {
        "Installing"
    };
    let (w, h) = state.win.get_size();
    let width = w.max(MIN_W) - ui::SIDE - 48;
    let (offset, bar_width, fill, suffix) = match percent {
        Some(n) => (0, width, n, format!("  ·  {n}%")),
        None => {
            // Slide a fixed-width segment instead of inventing a percentage.
            let span = width / 4;
            let tick = if anyui::theme::animations_enabled() {
                anyos_std::sys::uptime_ms() % 2400
            } else { 0 };
            let position = tick.min(2400 - tick) * (width - span) / 1200;
            (position, span, 100, String::new())
        }
    };
    state
        .status
        .set_text(&format!("{}  ·  {}{suffix}", t(phase), state.installing));
    state
        .status
        .set_text_color(anyui::theme::colors().text_secondary);
    state.status.set_mark(anyui::Mark::None);
    state.details.set_visible(true);
    state
        .progress
        .set_position((ui::SIDE + 24 + offset) as i32, h.max(MIN_H) as i32 - 18);
    state.progress.set_size(bar_width, 10);
    state.progress.set_state(fill);
    state.progress.set_visible(true);
}

fn show_log() {
    let state = app();
    if let Some(d) = &state.log_dialog {
        d.win.move_to(-1, -1);
        return;
    }
    let (version, text) = lxe::log_snapshot();
    if text.is_empty() {
        return;
    }
    let win = anyui::Window::new(t("Installation details"), -1, -1, 640, 420);
    win.set_modal(&state.win);
    let area = anyui::TextArea::new();
    area.set_position(12, 12);
    area.set_size(616, 360);
    area.set_read_only(true);
    area.set_font(4);
    area.set_font_size(12);
    area.set_text(&text);
    area.set_cursor(text.len() as u32);
    win.add(&area);
    let close = anyui::Button::new(t("Close"));
    close.set_position(528, 380);
    close.set_size(100, 28);
    win.add(&close);
    let w = win.clone();
    close.on_click(move |_| {
        // Programmatic destruction skips the titlebar close callback.
        app().log_dialog = None;
        w.destroy();
    });
    win.on_close(|_| app().log_dialog = None);
    state.log_dialog = Some(LogDialog { win, area, version });
}

fn sync_log() {
    let state = app();
    if let Some(d) = state.log_dialog.as_mut() {
        if d.version != lxe::log_version() {
            let (version, text) = lxe::log_snapshot();
            d.version = version;
            d.area.set_text(&text);
            d.area.set_cursor(text.len() as u32);
        }
    }
}

fn refresh() {
    let state = app();
    if state.install.is_some() || state.refresh_pid.is_some() {
        return;
    }
    state.clear_outcome();
    state.installing.clear();
    state.details.set_visible(false);
    state
        .status
        .set_text_color(anyui::theme::colors().text_secondary);
    state.status.set_mark(anyui::Mark::None);
    state.status.set_text(t("Updating package index..."));
    if state.fetch.is_empty() {
        state.fetch = feed::start();
    }
    if state.catalog_job.is_none() {
        state.catalog_job = axe::refresh(false);
    }
    let pid = process::spawn("/System/bin/apkg", "apkg update");
    if matches!(pid, 0 | u32::MAX) {
        state.finish_refresh(false);
    } else {
        state.refresh_pid = Some(pid);
    }
    state.render();
}

fn poll() {
    sync_log();
    let state = app();
    state.market_dirty |= state.market.poll(&state.search);
    if state.market_dirty && state.detail.is_none(){
        state.filter();
    }
    if state.edition_page.gallery.poll() { state.edition_page.update_photos(); }
    // Present the initial window before scanning package databases.
    if state.starting {
        state.starting = false;
        // Recheck local runtime profiles. Network refresh stays explicit.
        if state.catalog_job.is_none() && axe::available() {
            state.catalog_job = axe::refresh(true);
        }
        state.reload();
        return;
    }
    if let Some(job) = state.catalog_job.as_mut() {
        let previous = job.percent;
        job.drain();
        if previous != job.percent {
            if let Some(ring) = &state.catalog_ring {
                ring.set_progress(job.percent);
            }
        }
    }
    let mut launch_failed = false;
    let mut reinstall = false;
    state
        .opening
        .retain(|pid| match process::try_waitpid(*pid) {
            process::STILL_RUNNING => true,
            code => {
                // axe launch reports a missing or inconsistent shortcut separately.
                reinstall |= code == 2;
                launch_failed |= code != 0;
                false
            }
        });
    if launch_failed {
        anyui::MessageBox::show(
            anyui::MessageBoxType::Alert,
            if reinstall {
                t("The app was changed after its installation. Install it again.")
            } else {
                t("Could not open the app.")
            },
            None,
        );
        return;
    }
    if let Some(worker) = state.install.as_mut() {
        if worker.try_join().is_none() {
            show_progress(state);
            return;
        }
        state.install = None;
        dock::set_progress(0, dock::Progress::Hidden);
        state.dock_progress = dock::Progress::Hidden;
        let active = state.active.take();
        for ring in state.rings.get_mut().drain(..) {
            ring.set_visible(false);
        }
        let detail = state.shown();
        state.progress.set_visible(false);
        let mut result = lxe::finish();
        if let Some(PackageKey::Android(id)) = &active {
            if result.is_ok() && !axe::confirmed(id, !state.removing) {
                result = Err("Android did not confirm the change.");
            }
        }
        if let Some(PackageKey::Linux(id)) = active {
            // A failed or refused update leaves the app installed, and still
            // offers the update.
            let key = PackageKey::Linux(id.clone());
            let present = state.packages.iter().any(|pkg| pkg.present && pkg.key() == key);
            if result.is_ok() || state.removing {
                state.incomplete.remove(&id);
            } else if !present {
                state.incomplete.insert(id);
            }
        }
        let cancelled = matches!(result, Err("Installation cancelled"));
        let unapproved = result.is_err_and(reason::approval_missing);
        let neutral = cancelled || unapproved;
        let reason = (result.is_err() && !neutral).then(lxe::failure_reason).flatten();
        let message = match result {
            Ok(()) if state.removing => t("removed successfully"),
            Ok(()) => t("installed successfully"),
            Err(_) if cancelled && state.removing => t("Removal cancelled"),
            Err(_) if reason.is_some() && state.removing => t("Failed to remove"),
            Err(_) if reason.is_some() => t("Failed to install"),
            Err(e) => t(e),
        };
        state.details.set_visible(true);
        let tc = anyui::theme::colors();
        state.status.set_text_color(tc.text);
        state.status.set_mark(if neutral {
            anyui::Mark::None
        } else if result.is_err() {
            anyui::Mark::Error
        } else {
            anyui::Mark::Success
        });
        let mut summary = format!("{}  ·  {message}", state.installing);
        let short = if unapproved {
            t("Approval missing")
        } else if cancelled {
            t("Cancelled")
        } else if result.is_err() {
            t("Failed")
        } else {
            t("Done")
        };
        state.outcome = Some(Outcome { full: summary.clone(), message, short });
        // The alert blocks until dismissed. Restore the selected page and
        // its actions first so a finished worker no longer appears active.
        let page = state.page;
        state.reload();
        state.page = page;
        if detail.is_some() {
            state.show(detail);
        } else {
            state.render();
        }
        if result.is_err() && !neutral {
            if let Some(reason) = reason {
                summary.push_str("\n");
                summary.push_str(t(&reason));
            }
            if let Some(dialog) = state.log_dialog.take() {
                dialog.win.destroy();
            }
            anyui::MessageBox::show(anyui::MessageBoxType::Alert, &summary, None);
        }
        return;
    }
    state.artwork.originals.get_mut().poll();
    if let Some(pid) = state.refresh_pid {
        let code = process::try_waitpid(pid);
        if code != process::STILL_RUNNING {
            state.finish_refresh(code == 0);
        }
    }
    // Never change a selected package while the user is confirming it. An
    // Android app has nothing to confirm yet while its catalog is updated.
    let waiting = state.catalog_job.is_some()
        && state.detail.is_some_and(|index| state.packages[index].android.is_some());
    if state.detail.is_some() && !waiting {
        return;
    }
    let mut reload = core::mem::take(&mut state.refresh_pending);
    if let Some(pid) = state.catalog_job.as_ref().map(|job| job.pid) {
        let code = process::try_waitpid(pid);
        if code != process::STILL_RUNNING {
            state.catalog_job = None;
            reload = true;
        }
    }
    state.fetch.retain_mut(|job| match job.complete() {
        Some(ok) => {
            reload |= ok;
            false
        }
        None => true,
    });
    state.artwork.poll();
    if reload {
        let detail = state.shown();
        state.reload();
        state.show(detail);
    }
}

fn select(tab: usize) {
    let state = app();
    state.market.clear();
    state.tab = tab;
    if !state.search.is_empty() {
        state.search.clear();
        state.sidebar.search.set_text("");
    }
    state.filter();
}

fn menu(win: &anyui::Window) {
    let mut bar = anyui::MenuBarBuilder::new()
        .menu(t("Store"))
        .item(1, t("Refresh"), 0)
        .item(2, t("Store settings"), 0)
        .item(3, t("Terms of use"), 0)
        .separator()
        .item(4, t("Quit"), 0)
        .end_menu();
    anyui::MenuBar::set(win.id(), bar.build()).on_item(|event| match event.item_id {
        1 => refresh(),
        2 => ui::settings(),
        3 => libstoreterms::show(&app().win),
        4 => close(),
        _ => {}
    });
}

fn close() {
    if app().install.is_some() {
        anyui::MessageBox::show(
            anyui::MessageBoxType::Info,
            t("Wait for installation to finish before closing the store."),
            None,
        );
    } else {
        for pid in app().opening.drain(..) {
            process::detach(pid);
        }
        app().fetch.clear();
        anyui::quit();
    }
}

/// Fits a screen of 1024x768 at 150 %.
/// Half of the smallest usual screen still shows one column.
const MIN_W: u32 = 500;
const MIN_H: u32 = 250;

fn main() {
    if !anyui::init() || !libhttp_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let tc = anyui::theme::colors();
    let (_, _, area_w, area_h) = anyui::work_area();
    let win = anyui::Window::new(
        t("App Store"), -1, -1,
        area_w.saturating_sub(28).clamp(MIN_W, if area_w <= 1024 { 964 } else { 1420 }),
        area_h.saturating_sub(48).clamp(MIN_H, 644),
    );
    win.set_min_size(MIN_W, MIN_H);
    menu(&win);
    let sidebar = ui::Sidebar::new(&win);
    let content = anyui::View::new();
    content.set_color(tc.window_bg);
    win.add(&content);
    // Keep the checkbox alive across asynchronous artwork and page refreshes.
    let android_filter = anyui::Checkbox::new(t("Hide unsupported apps"));
    android_filter.set_visible(false);
    android_filter.on_checked_changed(|event| {
        let state = app();
        state.hide_unsupported = event.checked;
        state.page = 0;
        state.filter();
    });
    win.add(&android_filter);
    let agreement = (!libstoreterms::accepted()).then(|| agreement::Page::new(&win));
    sidebar.search.set_enabled(agreement.is_none());
    let status = anyui::Label::new("");
    status.set_text_color(tc.text_secondary);
    status.set_font_size(12);
    let details = anyui::Button::new(t("Details"));
    details.set_visible(false);
    details.on_click(|_| show_log());
    win.add(&details);
    win.add(&status);
    let progress = anyui::ProgressBar::new(0);
    progress.set_visible(false);
    win.add(&progress);
    let fetch = feed::start();
    unsafe {
        APP = Some(AppState {
            packages: Vec::new(),
            installed: Vec::new(),
            known: Vec::new(),
            rows: Vec::new(),
            visible_shortcuts: Vec::new(),
            linux_ids: BTreeSet::new(),
            incomplete: BTreeSet::new(),
            partial: BTreeSet::new(),
            bundles: BTreeMap::new(),
            base: 0,
            tab: DISCOVER,
            search: String::new(),
            page: 0,
            detail: None,
            edition_page: Default::default(),
            market: market::Market::new(),
            inventory: Default::default(),
            market_dirty:false,
            market_settings:None,
            terms:None,
            agreement,
            win,
            sidebar,
            content,
            status,
            outcome: None,
            details,
            progress,
            artwork: art::Artwork::new(),
            fetch,
            refresh_pid: None,
            refresh_failed: false,
            refresh_pending: false,
            starting: true,
            catalog_job: None,
            catalog_ring: None,
            android_filter,
            hide_unsupported: false,
            opening: Vec::new(),
            install: None,
            dock_progress: dock::Progress::Hidden,
            stall: progress::Stall::default(),
            installing: String::new(),
            active: None,
            rings: core::cell::RefCell::new(Vec::new()),
            launchers: BTreeMap::new(),
            removing: false,
            log_dialog: None,
        });
    }
    app().render();
    app().sidebar.search.on_text_changed(|e| {
        let mut buf = [0; 256];
        let n = anyui::Control::from_id(e.id).get_text(&mut buf);
        let query = core::str::from_utf8(&buf[..n as usize])
            .unwrap_or("")
            .trim();
        if query != app().search {
            let state = app();
            state.market.clear();
            state.search = query.into();
            if !state.search.is_empty() {
                state.tab = DISCOVER;
            }
            state.filter();
        }
    });
    app().win.on_key_down(|e| {
        if e.ctrl() && !e.shift() && !e.alt() && !e.altgr()
            && matches!(char::from_u32(e.char_code), Some('f' | 'F'))
        {
            if app().agreement.is_none() {
                app().sidebar.search.focus();
            }
        } else if e.alt() && !e.ctrl() && !e.shift() && !e.altgr() && e.keycode == anyui::KEY_LEFT {
            app().leave_detail();
        }
    });
    app().win.on_focus(|_| app().check_windows_shortcuts());
    app().win.on_resize(|_| app().render());
    app().win.on_theme_changed(|_| app().render());
    app().win.on_close_request(|_| close());
    let mut args = [0; 256];
    if let Some(name) = process::args(&mut args).strip_prefix("--show ") {
        app().sidebar.search.set_text(name);
        app().search = name.into();
        app().filter();
    }
    anyui::set_timer(100, poll);
    anyui::run();
}
