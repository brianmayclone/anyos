//! Loads package sources and maintains the current selection.
//! AppState keeps indices valid until the next catalog reload.
use super::*;
use crate::{
    catalog::Coverage,
    grouping::{self, matches_search, Group, Offer},
    identity::{self, Platform},
};

impl PackageInfo {
    pub(super) fn source_id(&self) -> (Platform, &str) {
        if let Some(source) = &self.windows {
            (Platform::Windows, &source.id)
        } else if let Some(app) = &self.android {
            (Platform::Android, &app.id)
        } else if let Some(mac) = &self.mac {
            (Platform::Mac, &mac.bundle)
        } else if let Some(entry) = &self.linux {
            (Platform::Linux, &entry.id)
        } else {
            (Platform::Native, &self.name)
        }
    }

    pub(super) fn product_title(&self) -> &str {
        let (platform, id) = self.source_id();
        match identity::lookup(platform, id) {
            Some("firefox") => "Firefox",
            Some("transmission") => "Transmission",
            _ => self.title(),
        }
    }

    pub(super) fn level(&self) -> Option<u8> {
        let (platform, id) = self.source_id();
        if self.product.as_ref().is_some_and(|p|p.installer.is_none()) || self.android.as_ref().is_some_and(|app| !app.runnable) {
            return Some(0);
        }
        identity::evidence(platform, id, &self.version).or_else(|| {
            if let Some(entry) = &self.linux {
                match entry.coverage {
                    Coverage::Tested => Some(3),
                    Coverage::Limited => Some(2),
                    Coverage::Experimental => None,
                }
            } else {
                self.mac
                    .as_ref()
                    .filter(|mac| mac.offered.is_some())
                    .map(|mac| if mac.tested { 3 } else { 2 })
            }
        })
    }

    pub(super) fn unavailable(&self) -> bool {
        (self.linux.is_some() || (self.product.is_some() && !self.present))
            && self.level() == Some(0)
    }

    pub(super) fn key(&self) -> PackageKey {
        if let Some(source) = &self.windows {
            return PackageKey::Windows(source.clone());
        }
        if let Some(app) = &self.android {
            return PackageKey::Android(app.id.clone());
        }
        if let Some(mac) = &self.mac {
            return PackageKey::Mac(mac.bundle.clone());
        }
        match &self.linux {
            Some(entry) => PackageKey::Linux(entry.id.clone()),
            None => self.bundle.as_ref().map_or_else(
                || PackageKey::Native(self.name.clone()),
                |path| PackageKey::Bundle(path.clone()),
            ),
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
    /// Settings can remove a Windows shortcut while the Store is in the background.
    /// Limit metadata reads to the selected launcher or the visible results.
    pub(super) fn check_windows_shortcuts(&mut self) {
        if self.starting || self.install.is_some() {
            return;
        }
        let mut removed = false;
        let mut detail = self.shown();
        for (index, pkg) in self.packages.iter().enumerate() {
            if !pkg.present || pkg.windows.is_none() {
                continue;
            }
            let Some(path) = &pkg.bundle else { continue };
            if fs::lstat_result(&format!("{path}/Info.conf"), &mut [0; 7])
                == Err(anyos_std::error::Error::NotFound)
            {
                removed = true;
                if self.detail == Some(index) {
                    detail = None;
                    break;
                }
            }
        }
        if removed {
            self.reload();
            self.show(detail);
        } else if let Some(index) = self.detail {
            match self.packages[index].refresh_shortcut() {
                apkg::ShortcutChange::Reload => {
                    // A rename changes sort order but keeps the same launcher key.
                    let bundle = self.packages[index].bundle.clone();
                    self.reload();
                    if let Some(key) = detail {
                        self.detail = self.packages.iter().position(|pkg| {
                            pkg.bundle == bundle && pkg.key() == key
                        });
                        if self.detail.is_some() {
                            self.render();
                        }
                    }
                }
                apkg::ShortcutChange::Version => self.render(),
                apkg::ShortcutChange::Unchanged => {}
            }
        } else if self.visible_shortcuts.iter().any(|&index| {
            matches!(self.packages[index].refresh_shortcut(), apkg::ShortcutChange::Reload)
        }) {
            let page = self.page;
            self.reload();
            if page != 0 {
                self.page = page;
                self.render();
            }
        }
    }

    pub(super) fn reload(&mut self) {
        self.packages = apkg::load_index();
        self.installed = apkg::load_installed();
        let (known, debian) = feed::load();
        self.known = known;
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
        self.partial.clear();
        for entry in &self.known {
            let installation = lxe::installation(&config, &entry.id);
            if installation == lxe::Installation::Partial {
                self.partial.insert(entry.id.clone());
            }
            let mut package = PackageInfo::linux(
                entry.clone(),
                !self.incomplete.contains(&entry.id) && installation == lxe::Installation::Ready,
            );
            package.outdated =
                package.present && liblxecore::runtime::update_available(&config, &entry.id);
            self.packages.push(package);
        }
        // Keep every edition available for searches by another edition's alias.
        for entry in catalog::search_debian(&debian, &self.known, "") {
            let present =
                self.linux_ids.contains(&entry.id) && !self.incomplete.contains(&entry.id);
            self.packages.push(PackageInfo::linux(entry, present));
        }
        self.packages.extend(mac::offers());
        self.bundles.clear();
        apkg::discover(
            &mut self.packages,
            &mut self.bundles,
            &self.installed,
            "/Applications",
            0,
        );
        if let Some(rows) = axe::catalog() {
            self.artwork.originals.get_mut().reload();
            self.packages.extend(rows);
        }
        self.inventory.reload(&mut self.packages);
        self.launchers.clear();
        for pkg in &mut self.packages {
            let (platform, id) = pkg.source_id();
            let category = identity::category(platform, id).or_else(|| {
                if platform == Platform::Android {
                    categories::android(id)
                } else {
                    None
                }
            });
            if let Some(category) = category {
                pkg.category = category.into();
            } else if matches!(pkg.category.as_str(), "android" | "macos") {
                pkg.category = "misc".into();
            }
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

    pub(super) fn discover(&self) -> bool {
        self.tab == DISCOVER && self.search.is_empty()
    }

    pub(super) fn filter(&mut self) {
        self.market_dirty=false;
        self.packages.truncate(self.base);
        self.inventory.append(&mut self.packages,&self.market.products);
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
        self.rows = self.results();
        // Preserve manual apt package entry only when no catalog contains a match.
        if self.rows.is_empty() && !self.search.is_empty() && !self.hide_unsupported {
            if let Some(entry) = catalog::search_debian("", &self.known, &self.search).pop() {
                let present =
                    self.linux_ids.contains(&entry.id) && !self.incomplete.contains(&entry.id);
                let mut pkg = PackageInfo::linux(entry, present);
                if let Some(app) = pkg.linux.as_ref().filter(|_| present) {
                    pkg.bundle = resolve_launcher(app, &self.bundles, &mut self.launchers);
                }
                self.packages.push(pkg);
                self.rows = self.results();
            }
        }
        self.detail = None;
        self.page = 0;
        self.render();
    }

    /// Return to the same results page without filtering the catalog again.
    pub(super) fn leave_detail(&mut self) {
        if self.detail.take().is_some() {
            self.render();
        }
    }

    /// The app whose page is open.
    pub(super) fn shown(&self) -> Option<PackageKey> {
        self.detail.map(|index| self.packages[index].key())
    }

    /// Open the page of an app again after the lists were read anew.
    pub(super) fn show(&mut self, key: Option<PackageKey>) {
        if let Some(key) = key {
            self.detail = self
                .packages
                .iter()
                .position(|pkg| pkg.key() == key)
                .or_else(|| {
                    let PackageKey::Native(name) = &key else {
                        return None;
                    };
                    self.packages.iter().position(|pkg| {
                        pkg.managed(&self.installed)
                            .is_some_and(|p| &p.name == name)
                    })
                });
            self.render();
        }
    }

    fn results(&self) -> Vec<Group> {
        let query = self.search.as_str();
        let offers: Vec<_> = self
            .packages
            .iter()
            .map(|pkg| {
                let (platform, id) = pkg.source_id();
                let level = pkg.level();
                let eligible = match self.tab {
                    INSTALLED => apkg::get_status(pkg, &self.installed) != PkgStatus::Available
                        || pkg.linux.as_ref().is_some_and(|app| self.partial.contains(&app.id)),
                    UPDATES => apkg::get_status(pkg, &self.installed) == PkgStatus::Updatable,
                    DISCOVER => true,
                    tab => ui::matches(tab, &pkg.category),
                } && (pkg.present || !self.hide_unsupported || level != Some(0));
                let rank = if self.discover() {
                    PICKS
                        .iter()
                        .position(|name| {
                            pkg.android.is_none()
                                && pkg.mac.is_none()
                                && pkg.name.eq_ignore_ascii_case(name)
                        })
                        .map(|i| i as u8)
                } else if query.is_empty() {
                    Some(0)
                } else if identity::lookup(platform, id)
                    .is_some_and(|key| key.eq_ignore_ascii_case(query))
                {
                    Some(0)
                } else if pkg.product.as_ref().is_some_and(|p|p.source=="msstore" && self.market.products.iter().any(|q|q.id==p.id)) {
                    Some(if pkg.name.eq_ignore_ascii_case(query){0}else{1})
                } else if pkg.linux.as_ref().is_some_and(|app| app.matches(query))
                    || matches_search(id, query)
                    || matches_search(pkg.title(), query)
                    || matches_search(&pkg.description, query)
                {
                    let names = pkg.linux.as_ref().map_or(id, |app| app.aliases.as_str());
                    Some(catalog::rank(pkg.title(), names, query))
                } else {
                    None
                };
                Offer {
                    platform,
                    id,
                    eligible,
                    rank,
                    level,
                }
            })
            .collect();
        grouping::search(&offers, query)
    }

    pub(super) fn variants(&self, index: usize) -> Vec<usize> {
        let (platform, id) = self.packages[index].source_id();
        let Some(product) = identity::lookup(platform, id) else {
            return alloc::vec![index];
        };
        if let Some(row) = self.rows.iter().find(|row| row.variants.contains(&index)) {
            return row.variants.clone();
        }
        grouping::catalog_variants(product, self.packages.iter().map(|pkg| {
            let (platform, id) = pkg.source_id();
            (platform, id, pkg.level())
        }))
    }

    pub(super) fn finish_refresh(&mut self, success: bool) {
        self.refresh_pid = None;
        self.refresh_failed = !success;
        self.refresh_pending = true;
        // An installation started during refresh owns the status bar.
        if !self.installing.is_empty() {
            return;
        }
        if success {
            self.status.set_text("");
        } else {
            let message = t("Failed to update index");
            let full = if connected() {
                String::from(message)
            } else {
                format!("{} · {message}", t("No network connection"))
            };
            self.status.set_text(message);
            self.status.set_mark(anyui::Mark::Error);
            self.outcome = Some(Outcome { full, message, short: t("Failed") });
        }
    }

    pub(super) fn clear_outcome(&mut self) {
        if self.outcome.take().is_some() {
            self.status.set_tooltip("");
        }
    }

    pub(super) fn render(&mut self) {
        // Keep only installation rings for the current page.
        self.catalog_ring = None;
        self.visible_shortcuts.clear();
        let asking = self.place_agreement();
        self.android_filter
            .set_visible(!asking && !self.search.is_empty() && self.detail.is_none() && !self.starting);
        self.rings.get_mut().clear();
        self.artwork.forget();
        self.edition_page.before_clear(self.detail.is_some());
        self.content.clear();
        let (w, h) = self.win.get_size();
        let w = w.max(MIN_W);
        let h = h.max(MIN_H);
        self.sidebar.position(
            h,
            if self.search.is_empty() {
                self.tab
            } else {
                usize::MAX
            },
        );
        let inner = w - ui::SIDE;
        self.content.set_position(ui::SIDE as i32, 0);
        self.content.set_size(inner, h);
        self.status
            .set_position((ui::SIDE + 24) as i32, h as i32 - 42);
        let status_width = inner - 162;
        self.status.set_size(status_width, 20);
        if let Some(outcome) = &self.outcome {
            // Reserve room for the status mark and label padding.
            let fits = |text: &str| anyui::measure_text(text, 0, 12).0 + 26 <= status_width;
            let shown = if fits(&outcome.full) {
                outcome.full.as_str()
            } else if fits(outcome.message) {
                outcome.message
            } else {
                outcome.short
            };
            self.status.set_text(shown);
            self.status.set_tooltip(if shown == outcome.full { "" } else { &outcome.full });
        }
        self.details.set_position(w as i32 - 124, h as i32 - 48);
        self.details.set_size(100, 26);
        self.progress
            .set_position((ui::SIDE + 24) as i32, h as i32 - 18);
        self.progress.set_size(inner - 48, 10);

        if asking {
            // Its page covers the content.
        } else if self.starting {
            ui::loading(self, inner, h, t("Loading apps…"));
        } else if let Some(index) = self.detail {
            ui::detail(self, index, inner, h);
        } else {
            ui::browse(self, inner, h);
        }
    }
}
