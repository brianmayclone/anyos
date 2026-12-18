//! Native anyOS applications, apkg repositories and LXE desktop software.
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod apkg;
mod art;
mod catalog;
mod feed;
mod lxe;
mod progress;
mod source;
mod ui;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use anyos_std::{fs, i18n::t, process};
use anyui::Widget;
use apkg::{InstalledEntry, PackageInfo, PkgStatus};
use libanyui_client as anyui;
use liblxecore::config::LxeConfig;

const DISCOVER: usize = 0;
const NATIVE: usize = 1;
const DEBIAN: usize = 2;
const INSTALLED: usize = 3;
const UPDATES: usize = 4;
const PICKS: &[&str] = &[
    "GIMP",
    "Google Chrome",
    "LibreOffice",
    "anyOS Code",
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
    artwork: art::Artwork,
    fetch: Vec<feed::Fetch>,
    refresh_pid: Option<u32>,
    install: Option<process::Thread>,
    installing: String,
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
            self.packages.push(PackageInfo::linux(
                entry.clone(),
                lxe::installed(&config, &entry.id),
            ));
        }
        self.bundles.clear();
        apkg::discover(&mut self.packages, &mut self.bundles, "/Applications", 0);
        self.packages.sort_by(|a, b| a.name.cmp(&b.name));
        self.base = self.packages.len();
        self.filter();
    }

    fn discover(&self) -> bool {
        self.tab == DISCOVER && self.search.is_empty()
    }

    fn filter(&mut self) {
        self.packages.truncate(self.base);
        if matches!(self.tab, DEBIAN | INSTALLED) || !self.search.is_empty() || self.tab > UPDATES {
            for entry in catalog::search_debian(&self.debian, &self.known, &self.search) {
                let present = self.linux_ids.contains(&entry.id);
                if self.tab == INSTALLED && !present {
                    continue;
                }
                if self.tab > UPDATES && !ui::matches(self.tab, &entry.category) {
                    continue;
                }
                let bundle = self
                    .bundles
                    .get(&entry.id)
                    .or_else(|| self.bundles.get(&entry.name))
                    .cloned();
                let mut pkg = PackageInfo::linux(entry, present);
                pkg.bundle = bundle;
                self.packages.push(pkg);
            }
        }
        self.detail = None;
        self.page = 0;
        self.render();
    }

    fn results(&self) -> Vec<usize> {
        if self.discover() {
            let rows: Vec<usize> = PICKS
                .iter()
                .filter_map(|name| {
                    self.packages
                        .iter()
                        .position(|p| p.name.eq_ignore_ascii_case(name))
                })
                .collect();
            return rows;
        }
        self.packages
            .iter()
            .enumerate()
            .filter_map(|(i, pkg)| {
                match self.tab {
                    NATIVE if pkg.linux.is_some() => return None,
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
                    || apkg::matches_search(&pkg.name, &self.search)
                    || apkg::matches_search(&pkg.description, &self.search)
                {
                    Some(i)
                } else {
                    None
                }
            })
            .collect()
    }

    fn render(&mut self) {
        self.content.clear();
        let (w, h) = self.win.get_size();
        let w = w.max(710);
        let h = h.max(500);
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

        if let Some(index) = self.detail {
            ui::detail(self, index, inner);
        } else {
            ui::browse(self, inner, h);
        }
    }
}

fn action(index: usize) {
    let state = app();
    let pkg = &state.packages[index];
    if let Some(path) = &pkg.bundle {
        if apkg::get_status(pkg, &state.installed) != PkgStatus::Updatable
            && pkg.present
            && (pkg.linux.is_none() || lxe::ready(&LxeConfig::load()))
        {
            if process::launch_app(path, "") == u32::MAX {
                state.status.set_text(t("Could not open the app."));
            }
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
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.detail = None;
    state.render();
    poll();
}

fn install_native(index: usize, remove: bool) {
    let state = app();
    if state.install.is_some() || state.detail != Some(index) {
        return;
    }
    let pkg = &state.packages[index];
    if pkg.linux.is_some() {
        return;
    }
    let status = apkg::get_status(pkg, &state.installed);
    if remove && pkg.bundle.is_some() && !state.installed.iter().any(|p| p.name == pkg.name) {
        return;
    }
    if !remove && status == PkgStatus::Installed {
        return;
    }
    state.installing = pkg.name.clone();
    state.removing = remove;
    state.install = lxe::start(lxe::Job::Native {
        package: pkg.clone(),
        remove,
        upgrade: status == PkgStatus::Updatable,
    });
    if state.install.is_none() {
        state.status.set_text(t("The installer could not start."));
        return;
    }
    state.detail = None;
    state.render();
    poll();
}

fn show_progress(state: &AppState) {
    let percent = progress::read();
    let phase = if lxe::setting_up() {
        "Installing LXE"
    } else if state.removing {
        "Removing"
    } else {
        "Installing"
    };
    let (w, h) = state.win.get_size();
    let width = w.max(710) - ui::SIDE - 48;
    let (offset, bar_width, fill, suffix) = match percent {
        Some(n) => (0, width, n, format!("  ·  {n}%")),
        None => {
            // Slide a fixed-width segment instead of inventing a percentage.
            let span = width / 4;
            let tick = anyos_std::sys::uptime_ms() % 2400;
            let position = tick.min(2400 - tick) * (width - span) / 1200;
            (position, span, 100, String::new())
        }
    };
    state
        .status
        .set_text(&format!("{}  ·  {}{suffix}", t(phase), state.installing));
    state.status.set_text_color(anyui::theme::colors().text_secondary);
    state.details.set_visible(true);
    state
        .progress
        .set_position((ui::SIDE + 24 + offset) as i32, h.max(500) as i32 - 18);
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
    state.status.set_text_color(anyui::theme::colors().text_secondary);
    state.status.set_text(t("Updating package index..."));
    if state.fetch.is_empty() {
        state.fetch = feed::start();
    }
    state.refresh_pid = Some(process::spawn("/System/bin/apkg", "apkg update"));
}

fn poll() {
    sync_log();
    let state = app();
    if let Some(worker) = state.install.as_mut() {
        if worker.try_join().is_none() {
            show_progress(state);
            return;
        }
        state.install = None;
        state.progress.set_visible(false);
        let result = lxe::finish();
        let message = match result {
            Ok(()) if state.removing => t("removed successfully"),
            Ok(()) => t("installed successfully"),
            Err(e) => t(e),
        };
        state.details.set_visible(true);
        let tc = anyui::theme::colors();
        state.status.set_text_color(if result.is_err() { tc.destructive } else { tc.success });
        let mut summary = format!("{}  ·  {message}", state.installing);
        state.status.set_text(&summary);
        if result.is_err() {
            if let Some(reason) = lxe::failure_reason() {
                summary.push_str("\n");
                summary.push_str(t(&reason));
            }
            if let Some(dialog) = state.log_dialog.take() {
                dialog.win.destroy();
            }
            anyui::MessageBox::show(anyui::MessageBoxType::Alert, &summary, None);
        }
        state.reload();
        return;
    }
    // Never change a selected package while the user is confirming it.
    if state.detail.is_some() {
        return;
    }
    let mut reload = false;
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
        state.reload();
    } else if redraw {
        state.render();
    }
}

fn select(tab: usize) {
    let state = app();
    state.tab = tab;
    if !state.search.is_empty() {
        state.search.clear();
        state.sidebar.search.set_text("");
    }
    state.filter();
}

fn main() {
    if !anyui::init() || !libhttp_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let tc = anyui::theme::colors();
    let win = anyui::Window::new(t("App Store"), -1, -1, 964, 644);
    win.set_min_size(710, 500);
    let sidebar = ui::Sidebar::new(&win);
    let content = anyui::View::new();
    content.set_color(tc.window_bg);
    win.add(&content);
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
            install: None,
            installing: String::new(),
            removing: false,
            log_dialog: None,
        });
    }
    app().reload();
    app().sidebar.search.on_text_changed(|e| {
        let mut buf = [0; 256];
        let n = anyui::Control::from_id(e.id).get_text(&mut buf);
        let query = core::str::from_utf8(&buf[..n as usize])
            .unwrap_or("")
            .trim();
        if query != app().search {
            let state = app();
            state.search = query.into();
            if !state.search.is_empty() {
                state.tab = DISCOVER;
            }
            state.filter();
        }
    });
    app().win.on_resize(|_| app().render());
    app().win.on_close_request(|_| {
        if app().install.is_some() {
            anyui::MessageBox::show(
                anyui::MessageBoxType::Info,
                t("Wait for installation to finish before closing the store."),
                None,
            );
        } else {
            app().fetch.clear();
            anyui::quit();
        }
    });
    anyui::set_timer(100, poll);
    anyui::run();
}
