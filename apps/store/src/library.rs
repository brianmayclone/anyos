//! Loads package sources and maintains the current selection.
//! AppState keeps indices valid until the next catalog reload.
use super::*;

impl PackageInfo {
    pub(super) fn key(&self) -> PackageKey {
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
    pub(super) fn reload(&mut self) {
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

    pub(super) fn discover(&self) -> bool {
        self.tab == DISCOVER && self.search.is_empty()
    }

    pub(super) fn filter(&mut self) {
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
    pub(super) fn shown(&self) -> Option<PackageKey> {
        self.detail.map(|index| self.packages[index].key())
    }

    /// Open the page of an app again after the lists were read anew.
    pub(super) fn show(&mut self, key: Option<PackageKey>) {
        if let Some(key) = key {
            self.detail = self.packages.iter().position(|pkg| pkg.key() == key);
            self.render();
        }
    }

    pub(super) fn results(&self) -> Vec<usize> {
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

    pub(super) fn render(&mut self) {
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
