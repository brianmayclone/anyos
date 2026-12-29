//! Native anyOS applications, apkg repositories and LXE desktop software.
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod android;
mod apkg;
mod art;
mod axe;
mod catalog;
mod feed;
mod lxe;
mod mac;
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
const NATIVE: usize = 1;
const DEBIAN: usize = 2;
const ANDROID: usize = 3;
const MACOS: usize = 4;
const INSTALLED: usize = 5;
const UPDATES: usize = 6;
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

struct AppState {
    packages: Vec<PackageInfo>,
    installed: Vec<InstalledEntry>,
    known: Vec<catalog::Entry>,
    debian: String,
    linux_ids: BTreeSet<String>,
    // dpkg can record a package before a cache builder fails. Keep Retry
    // available across navigation and feed refreshes until the worker succeeds.
    incomplete: BTreeSet<String>,
    bundles: BTreeMap<String, String>,
    base: usize,
    tab: usize,
    search: String,
    page: usize,
    detail: Option<usize>,
    win: anyui::Window,
    sidebar: ui::Sidebar,
    content: anyui::View,
    status: anyui::Label,
    details: anyui::Button,
    progress: anyui::ProgressBar,
    dock_progress: dock::Progress,
    stall: progress::Stall,
    artwork: art::Artwork,
    fetch: Vec<feed::Fetch>,
    refresh_pid: Option<u32>,
    starting: bool,
    catalog_job: Option<axe::Refresh>,
    catalog_ring: Option<anyui::Spinner>,
    android_filter: anyui::Checkbox,
    android_checked: bool,
    android_cached: bool,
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

impl PackageInfo {
    fn key(&self) -> PackageKey {
        if let Some(app) = &self.android {
            return PackageKey::Android(app.id.clone());
        }
        if let Some(mac) = &self.mac {
            return PackageKey::Mac(mac.bundle.clone());
        }
        match &self.linux {
            Some(entry) => PackageKey::Linux(entry.id.clone()),
            None => PackageKey::Native(self.name.clone()),
        }
    }
}

fn resolve_launcher(
    entry: &catalog::Entry,
    desktop: &BTreeMap<String, String>,
    cache: &mut BTreeMap<String, Option<String>>,
) -> Option<String> {
    let id = entry.id.as_str();
    if let Some(path) = cache.get(id) {
        return path.clone();
    }
    let result = catalog::launcher(id, &entry.name, desktop, || {
        if desktop.is_empty() || !catalog::valid_package(id) {
            return None;
        }
        let root = LxeConfig::load().rootfs;
        let path = format!("{root}/var/lib/dpkg/info/{id}.list");
        let mut st = [0; 7];
        if fs::lstat(&path, &mut st) != 0 || st[0] != 0 || st[2] & 1 != 0 || st[1] > 1024 * 1024 {
            return None;
        }
        fs::read_to_string(&path).ok()
    })
    .cloned();
    cache.insert(id.into(), result.clone());
    result
}

impl AppState {
    fn reload(&mut self) {
        self.packages = apkg::load_index();
        self.installed = apkg::load_installed();
        (self.known, self.debian) = feed::load();
        let config = LxeConfig::load();
        // Keep thousands of filesystem checks out of the search input handler.
        self.linux_ids = fs::read_to_string(&format!("{}/var/lib/dpkg/status", config.rootfs))
            .unwrap_or_default()
            .split("\n\n")
            .filter(|p| p.lines().any(|line| line == "Status: install ok installed"))
            .filter_map(|p| {
                p.lines()
                    .find_map(|line| line.strip_prefix("Package: "))
                    .map(String::from)
            })
            .collect();
        for entry in &self.known {
            let mut package = PackageInfo::linux(
                entry.clone(),
                !self.incomplete.contains(&entry.id) && lxe::installed(&config, &entry.id),
            );
            package.outdated = package.present && liblxecore::runtime::update_available(&config, &entry.id);
            self.packages.push(package);
        }
        self.packages.extend(mac::offers());
        self.bundles.clear();
        apkg::discover(&mut self.packages, &mut self.bundles, "/Applications", 0);
        if let Some(rows) = axe::catalog() {
            self.artwork.originals.get_mut().reload();
            self.packages.extend(rows);
        }
        self.launchers.clear();
        for pkg in &mut self.packages {
            if let Some(app) = &pkg.linux {
                if pkg.present {
                    pkg.bundle = resolve_launcher(app, &self.bundles, &mut self.launchers);
                }
            }
        }
        self.packages.sort_by_cached_key(PackageInfo::sort_key);
        self.base = self.packages.len();
        self.filter();
    }

    fn discover(&self) -> bool {
        self.tab == DISCOVER && self.search.is_empty()
    }

    fn filter(&mut self) {
        self.packages.truncate(self.base);
        if let Some(pkg) = self.packages.iter_mut().find(|p| {
            p.present
                && p.linux
                    .as_ref()
                    .is_some_and(|entry| entry.id == "libreoffice")
        }) {
            if let Some((id, label)) = catalog::office_module(&self.search) {
                pkg.name = label.into();
                pkg.bundle = self.bundles.get(id).cloned();
            } else if let Some(entry) = &pkg.linux {
                pkg.name = entry.name.clone();
                pkg.bundle = self.launchers.get(&entry.id).cloned().flatten();
            }
        }
        if matches!(self.tab, DEBIAN | INSTALLED) || !self.search.is_empty() || self.tab > UPDATES {
            for entry in catalog::search_debian(&self.debian, &self.known, &self.search) {
                let present =
                    self.linux_ids.contains(&entry.id) && !self.incomplete.contains(&entry.id);
                if self.tab == INSTALLED && !present {
                    continue;
                }
                if self.tab > UPDATES && !ui::matches(self.tab, &entry.category) {
                    continue;
                }
                let bundle = if present {
                    resolve_launcher(&entry, &self.bundles, &mut self.launchers)
                } else {
                    None
                };
                let mut pkg = PackageInfo::linux(entry, present);
                pkg.bundle = bundle;
                self.packages.push(pkg);
            }
        }
        self.detail = None;
        self.page = 0;
        self.render();
    }

    /// The app whose page is open.
    fn shown(&self) -> Option<PackageKey> {
        self.detail.map(|index| self.packages[index].key())
    }

    /// Open the page of an app again after the lists were read anew.
    fn show(&mut self, key: Option<PackageKey>) {
        if let Some(key) = key {
            self.detail = self.packages.iter().position(|pkg| pkg.key() == key);
            self.render();
        }
    }

    fn results(&self) -> Vec<usize> {
        if self.discover() {
            let rows: Vec<usize> = PICKS
                .iter()
                .filter_map(|name| {
                    self.packages
                        .iter()
                        .position(|p| p.android.is_none() && p.mac.is_none() && p.name.eq_ignore_ascii_case(name))
                })
                .collect();
            return rows;
        }
        let mut rows: Vec<usize> = self
            .packages
            .iter()
            .enumerate()
            .filter_map(|(i, pkg)| {
                match self.tab {
                    ANDROID if !pkg.android.as_ref().is_some_and(|app| {
                        app.visible(self.hide_unsupported)
                    }) => return None,
                    NATIVE if pkg.android.is_some() || pkg.linux.is_some() || pkg.mac.is_some() => return None,
                    MACOS if pkg.mac.is_none() => return None,
                    DEBIAN if pkg.linux.is_none() => return None,
                    INSTALLED if apkg::get_status(pkg, &self.installed) == PkgStatus::Available => {
                        return None
                    }
                    UPDATES if apkg::get_status(pkg, &self.installed) != PkgStatus::Updatable => {
                        return None
                    }
                    idx if idx > UPDATES && !ui::matches(idx, &pkg.category) => return None,
                    _ => {}
                }
                if self.search.is_empty()
                    || pkg
                        .linux
                        .as_ref()
                        .is_some_and(|app| app.matches(&self.search))
                    || pkg
                        .android
                        .as_ref()
                        .is_some_and(|app| apkg::matches_search(&app.id, &self.search))
                    || apkg::matches_search(&pkg.name, &self.search)
                    || apkg::matches_search(pkg.title(), &self.search)
                    || apkg::matches_search(&pkg.description, &self.search)
                {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        if !self.search.is_empty() {
            rows.sort_by_cached_key(|&i| {
                let pkg = &self.packages[i];
                let names = pkg.linux.as_ref().map_or(pkg.name.as_str(), |app| app.aliases.as_str());
                catalog::rank(pkg.title(), names, &self.search)
            });
        }
        if self.tab == ANDROID {
            rows.sort_by_key(|&i| {
                !self.packages[i]
                    .android
                    .as_ref()
                    .is_some_and(|app| app.runnable)
            });
        }
        rows
    }

    fn render(&mut self) {
        // Keep only installation rings for the current page.
        self.catalog_ring = None;
        self.android_filter.set_visible(self.tab == ANDROID && self.detail.is_none() && !self.starting);
        self.rings.get_mut().clear();
        self.artwork.originals.get_mut().forget();
        self.content.clear();
        let (w, h) = self.win.get_size();
        let w = w.max(MIN_W);
        let h = h.max(MIN_H);
        self.sidebar.position(h, self.tab);
        let inner = w - ui::SIDE;
        self.content.set_position(ui::SIDE as i32, 0);
        self.content.set_size(inner, h);
        self.status
            .set_position((ui::SIDE + 24) as i32, h as i32 - 42);
        self.status.set_size(inner - 162, 20);
        self.details.set_position(w as i32 - 124, h as i32 - 48);
        self.details.set_size(100, 26);
        self.progress
            .set_position((ui::SIDE + 24) as i32, h as i32 - 18);
        self.progress.set_size(inner - 48, 10);

        if self.starting {
            ui::loading(self, inner, h, t("Loading apps…"));
        } else if let Some(index) = self.detail {
            ui::detail(self, index, inner, h);
        } else {
            ui::browse(self, inner, h);
        }
    }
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
            || pkg.linux.is_some() && state.detail == Some(index))
            && pkg.present
            && (pkg.linux.is_none() || lxe::ready(&LxeConfig::load()))
        {
            open_bundle(&path.clone());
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
    state.install = lxe::start(lxe::Job::Linux(lxe::Install {
        app: entry,
        setup,
        local,
    }));
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.detail = None;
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
    state.install = lxe::start(lxe::Job::LinuxRemove(entry));
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.detail = None;
    state.render();
    poll();
}

fn install_package(index: usize, remove: bool) {
    let state = app();
    if state.install.is_some() || state.detail != Some(index) {
        return;
    }
    let pkg = &state.packages[index];
    if pkg.linux.is_some() || (pkg.android.is_some() && state.catalog_job.is_some()) {
        return;
    }
    let status = apkg::get_status(pkg, &state.installed);
    if remove && pkg.mac.is_none() && pkg.bundle.is_some() && !state.installed.iter().any(|p| p.name == pkg.name) {
        return;
    }
    if !remove && status == PkgStatus::Installed {
        return;
    }
    state.installing = pkg.name.clone();
    state.removing = remove;
    let job = if let Some(android) = &pkg.android {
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
    state.install = lxe::start(job);
    if state.install.is_none() {
        state.status.set_mark(anyui::Mark::Error);
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.active = Some(state.packages[index].key());
    state.detail = None;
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
    let waiting = state.stall.check(percent, anyos_std::sys::uptime_ms())
        && !state.removing
        && !connected();
    let phase = if waiting {
        "Waiting for the internet connection"
    } else if lxe::setting_up() {
        "Installing LXE"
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
    state.refresh_pid = Some(process::spawn("/System/bin/apkg", "apkg update"));
}

fn poll() {
    sync_log();
    let state = app();
    // Present the initial window before scanning package databases.
    if state.starting {
        state.starting = false;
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
                result = Err("AXE did not confirm the change.");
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
        let reason = result.is_err().then(lxe::failure_reason).flatten();
        let message = match result {
            Ok(()) if state.removing => t("removed successfully"),
            Ok(()) => t("installed successfully"),
            Err(_) if reason.is_some() && state.removing => t("Failed to remove"),
            Err(_) if reason.is_some() => t("Failed to install"),
            Err(e) => t(e),
        };
        state.details.set_visible(true);
        let tc = anyui::theme::colors();
        state.status.set_text_color(tc.text);
        state.status.set_mark(if result.is_err() { anyui::Mark::Error } else { anyui::Mark::Success });
        let mut summary = format!("{}  ·  {message}", state.installing);
        state.status.set_text(&summary);
        if result.is_err() {
            if let Some(reason) = reason {
                summary.push_str("\n");
                summary.push_str(t(&reason));
            }
            if let Some(dialog) = state.log_dialog.take() {
                dialog.win.destroy();
            }
            anyui::MessageBox::show(anyui::MessageBoxType::Alert, &summary, None);
        }
        let page = state.page;
        state.reload();
        state.page = page;
        if detail.is_some() {
            state.show(detail);
        } else {
            state.render();
        }
        return;
    }
    state.artwork.originals.get_mut().poll();
    // Never change a selected package while the user is confirming it. An
    // Android app has nothing to confirm yet while its catalog is updated.
    let waiting = state.catalog_job.is_some()
        && state.detail.is_some_and(|index| state.packages[index].android.is_some());
    if state.detail.is_some() && !waiting {
        return;
    }
    let mut reload = false;
    if let Some(pid) = state.catalog_job.as_ref().map(|job| job.pid) {
        let code = process::try_waitpid(pid);
        if code != process::STILL_RUNNING {
            state.catalog_job = None;
            state.android_checked = code == 0;
            if state.android_cached && code != 0 && state.install.is_none() {
                state.catalog_job = axe::refresh(false);
            }
            state.android_cached = false;
            reload |= code == 0 || state.catalog_job.is_none();
        }
    }
    if let Some(pid) = state.refresh_pid {
        if process::try_waitpid(pid) != process::STILL_RUNNING {
            state.refresh_pid = None;
            if state.installing.is_empty() {
                state.status.set_text("");
            }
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
    let redraw = state.artwork.poll();
    if reload {
        let detail = state.shown();
        state.reload();
        state.show(detail);
    } else if redraw {
        state.render();
    }
}

fn select(tab: usize) {
    let state = app();
    state.tab = tab;
    // Leave the large F-Droid index off the normal Store startup path.
    if tab == ANDROID
        && state.catalog_job.is_none()
        && state.install.is_none()
        && !state.android_checked
    {
        // Runtime profiles may have changed since the last system update.
        // Re-evaluate the signed local index once, before fetching a new one.
        if state.packages.iter().any(|pkg| pkg.android.is_some()) {
            state.catalog_job = axe::refresh(true);
            state.android_cached = state.catalog_job.is_some();
        }
        if state.catalog_job.is_none() {
            state.catalog_job = axe::refresh(false);
        }
    }
    if !state.search.is_empty() {
        state.search.clear();
        state.sidebar.search.set_text("");
    }
    state.filter();
}

/// Fits a screen of 1024x768 at 150 %.
/// Half of the smallest usual screen still shows one column.
const MIN_W: u32 = 500;
const MIN_H: u32 = 370;

fn main() {
    if !anyui::init() || !libhttp_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let tc = anyui::theme::colors();
    let (_, _, area_w, area_h) = anyui::work_area();
    let win = anyui::Window::new(
        t("App Store"), -1, -1,
        area_w.saturating_sub(28).clamp(MIN_W, 964),
        area_h.saturating_sub(48).clamp(MIN_H, 644),
    );
    win.set_min_size(MIN_W, MIN_H);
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
        state.render();
    });
    win.add(&android_filter);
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
            debian: String::new(),
            linux_ids: BTreeSet::new(),
            incomplete: BTreeSet::new(),
            bundles: BTreeMap::new(),
            base: 0,
            tab: DISCOVER,
            search: String::new(),
            page: 0,
            detail: None,
            win,
            sidebar,
            content,
            status,
            details,
            progress,
            artwork: art::Artwork::new(),
            fetch,
            refresh_pid: None,
            starting: true,
            catalog_job: None,
            catalog_ring: None,
            android_filter,
            android_checked: false,
            android_cached: false,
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
            state.search = query.into();
            if !state.search.is_empty() && state.tab != ANDROID {
                state.tab = DISCOVER;
            }
            state.filter();
        }
    });
    app().win.on_resize(|_| app().render());
    app().win.on_theme_changed(|_| app().render());
    app().win.on_close_request(|_| {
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
    });
    let mut args = [0; 256];
    if let Some(name) = process::args(&mut args).strip_prefix("--show ") {
        app().sidebar.search.set_text(name);
        app().search = name.into();
        app().filter();
    }
    anyui::set_timer(100, poll);
    anyui::run();
}
