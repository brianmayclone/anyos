//! Data-only catalogs. A row can identify a package but can never supply a
//! command, URL, path, or flags to an installer.
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};

// Some desktop programs require an engine listed only in Debian Recommends.
// Keep these reviewed package pairs independent of the remote AppStream feed.
const COMPANIONS: &str = include_str!("../debian-companions.tsv");
// AppStream sometimes lists the package with the desktop data instead
// of the executable. Only reviewed package IDs can redirect installation.
const PROGRAMS: &str = include_str!("../debian-programs.tsv");

fn desktop_packages() -> impl Iterator<Item = (&'static str, &'static str)> {
    PROGRAMS.lines().filter_map(|line| line.split_once('\t'))
}

pub fn desktop_data(package: &str) -> &str {
    desktop_packages()
        .find_map(|(data, app)| (package == app).then_some(data))
        .unwrap_or(package)
}

fn program(package: &str) -> &str {
    desktop_packages()
        .find_map(|(data, app)| (package == data).then_some(app))
        .unwrap_or(package)
}

const HEADER: &str = "anyos-store-v1\tbookworm\tamd64";
pub const MAX_BYTES: usize = 128 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coverage {
    Tested,
    Limited,
    Experimental,
}

impl Coverage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tested => "Tested",
            Self::Limited => "Tested, limited",
            Self::Experimental => "Not tested",
        }
    }
}

#[derive(Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub coverage: Coverage,
    pub aliases: String,
}

/// WXE replaces punctuation in launcher IDs, so distinct menu links can
/// share an ID. Catalog products have no menu link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsSource {
    pub id: String,
    pub link: Option<String>,
}

/// An installation follows the package across sorting, search and page
/// changes. Native packages and Linux packages have separate ID spaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageKey {
    Android(String),
    Mac(String),
    Native(String),
    Bundle(String),
    Windows(WindowsSource),
    Linux(String),
}

/// A suite occupies one catalog row. An explicit module search should
/// select the corresponding local application without changing what is installed.
pub fn office_module(query: &str) -> Option<(&'static str, &'static str)> {
    let lower = query.trim().to_ascii_lowercase();
    let key = lower.strip_suffix(":amd64").or_else(|| lower.strip_suffix(":any")).unwrap_or(&lower);
    match normalized(key).as_str() {
        "calc" | "scalc" | "libreofficecalc" => Some(("libreoffice-calc", "LibreOffice Calc")),
        "writer" | "swriter" | "libreofficewriter" => Some(("libreoffice-writer", "LibreOffice Writer")),
        "impress" | "simpress" | "libreofficeimpress" => Some(("libreoffice-impress", "LibreOffice Impress")),
        "draw" | "sdraw" | "libreofficedraw" => Some(("libreoffice-draw", "LibreOffice Draw")),
        _ => None,
    }
}

/// Use local package ownership to resolve a desktop entry when its ID
/// differs from the Debian package. Only consider display metadata when
/// disambiguating multiple entries owned by the same package.
pub fn launcher<'a>(
    id: &str,
    display: &str,
    desktop: &'a alloc::collections::BTreeMap<String, String>,
    manifest: impl FnOnce() -> Option<String>,
) -> Option<&'a String> {
    let preferred = match id {
        "slack-desktop" => "slack",
        "code" => "com.microsoft.VSCode",
        "google-chrome-stable" => "google-chrome",
        "libreoffice" => "libreoffice-writer",
        "mosaic" => "anyos-mosaic",
        _ => id,
    };
    if let Some(path) = desktop.get(preferred) {
        return Some(path);
    }
    let list = manifest()?;
    let mut candidates = list.lines().filter_map(|line| {
        let leaf = line
            .strip_prefix("/usr/share/applications/")?
            .strip_suffix(".desktop")?;
        if leaf.contains('/') {
            return None;
        }
        let key = leaf.strip_prefix("debian-").unwrap_or(leaf);
        desktop.get(leaf).map(|path| (key, path))
    });
    let (key, first) = candidates.next()?;
    // A package can publish a reverse-DNS desktop ID alongside a settings
    // helper. Require both the package ID and title to match its final
    // component, and count competing matches across the entire manifest.
    let matches = |key: &str| {
        key.eq_ignore_ascii_case(display)
            || key.rsplit_once('.').is_some_and(|(namespace, leaf)| {
                namespace.contains('.')
                    && namespace.split('.').all(|part| !part.is_empty())
                    && leaf == id
                    && leaf.eq_ignore_ascii_case(display)
            })
    };
    let mut selected = matches(key).then_some(first);
    let mut multiple = false;
    for (key, path) in candidates {
        if path != first {
            multiple = true;
        }
        if matches(key) {
            if selected.is_some_and(|other| other != path) {
                return None;
            }
            selected = Some(path);
        }
    }
    // Suites without a designated primary application stay on Details.
    if multiple {
        selected
    } else {
        Some(first)
    }
}

pub fn valid_package(id: &str) -> bool {
    (2..=96).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
}

fn normalized(input: &str) -> String {
    let lower = input.trim().to_ascii_lowercase();
    let key = lower.strip_suffix(".desktop").unwrap_or(&lower);
    key.bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase() as char)
        .collect()
}

fn names(app: &Entry) -> impl Iterator<Item = String> + '_ {
    core::iter::once(app.id.as_str())
        .chain(core::iter::once(app.name.as_str()))
        .chain(app.aliases.split(','))
        .map(normalized)
        .filter(|key| !key.is_empty())
}

impl Entry {
    fn matches_id(&self, key: &str) -> bool {
        !key.is_empty() && names(self).any(|name| name == key)
    }

    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        let q = q
            .strip_suffix(":amd64")
            .or_else(|| q.strip_suffix(":any"))
            .unwrap_or(&q);
        self.id.contains(q)
            || self.name.to_ascii_lowercase().contains(q)
            || self.description.to_ascii_lowercase().contains(q)
            || (!self.aliases.is_empty()
                && (self.aliases.to_ascii_lowercase().contains(q)
                    || self.matches_id(&normalized(q))))
    }

    fn experimental(id: &str, name: &str, category: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            category: category.into(),
            description: format!("Debian · {id}"),
            coverage: Coverage::Experimental,
            aliases: String::new(),
        }
    }

    /// Packages that LXE did not install from a list cannot be removed yet.
    pub fn remove_command(&self) -> Option<String> {
        match self.id.as_str() {
            "chatgpt" | "claude-desktop" | "claude-code" | "code" | "slack-desktop" => {
                Some(format!("lxe desktop-remove {}", self.id))
            }
            // Its setup names the parts of the suite.
            "libreoffice" => Some(String::from(
                "lxe apt remove -y libreoffice-core libreoffice-writer libreoffice-calc libreoffice-impress libreoffice-style-colibre",
            )),
            // As above, for its Python add-ons.
            "blender" => Some(String::from("lxe apt remove -y blender python3-numpy")),
            "teams-web" => None,
            _ => {
                self.command()?;
                Some(format!("lxe apt remove -y {}", self.id))
            }
        }
    }

    pub fn command(&self) -> Option<String> {
        match self.id.as_str() {
            "blender" | "libreoffice" | "gimp" => Some(format!("lxe {} --setup", self.id)),
            "chatgpt" | "claude-desktop" | "claude-code" | "code" | "slack-desktop" | "teams-web" => Some(format!("lxe desktop-install {}", self.id)),
            "vulkan-tools" => Some(String::from("lxe vulkan --setup")),
            "google-chrome-stable" | "minecraft-launcher" | "geekbench" | "mosaic" => None,
            id if valid_package(id) => {
                let mut command = format!("lxe apt install -y {id}");
                for (app, package) in COMPANIONS.lines().filter_map(|line| line.split_once('\t')) {
                    if app == id {
                        if !valid_package(package) || command.len() + 1 + package.len() > 255 {
                            return None;
                        }
                        command.push(' ');
                        command.push_str(package);
                    }
                }
                Some(command)
            }
            _ => None,
        }
    }
}

/// Validate the complete file before replacing a usable catalog.
pub fn parse(input: &str) -> Option<Vec<Entry>> {
    if input.len() > MAX_BYTES || !input.ends_with('\n') {
        return None;
    }
    let mut lines = input.lines();
    if lines.next() != Some(HEADER) {
        return None;
    }
    let mut entries: Vec<Entry> = Vec::new();
    for row in lines {
        let mut fields = row.split('\t');
        let coverage = match fields.next()? {
            "tested" => Coverage::Tested,
            "limited" => Coverage::Limited,
            "experimental" => Coverage::Experimental,
            _ => return None,
        };
        let (id, name, category, description, aliases) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        if fields.next().is_some()
            || !valid_package(id)
            || entries.len() >= 512
            || entries.iter().any(|e| e.id == id)
            || name.is_empty()
            || name.len() > 96
            || category.len() > 24
            || description.len() > 200
            || aliases.len() > 500
            || [name, category, description, aliases]
                .iter()
                .any(|s| s.chars().any(char::is_control))
        {
            return None;
        }
        entries.push(Entry {
            id: id.into(),
            name: name.into(),
            category: category.into(),
            description: description.into(),
            coverage,
            aliases: aliases.into(),
        });
    }
    (!entries.is_empty()).then_some(entries)
}

pub fn merge(bundled: &str, remote: Option<&str>) -> Vec<Entry> {
    let mut entries = parse(bundled).unwrap_or_default();
    if let Some(mut remote) = remote.and_then(parse) {
        remote.sort_by_key(|row| row.coverage == Coverage::Experimental);
        let mut reserved: BTreeSet<_> = entries.iter().flat_map(names).collect();
        for row in remote {
            // Preserve all locally tested identifiers and aliases if a release
            // predates a test or the server has a shorter list.
            if let Some(old) = entries.iter_mut().find(|e| e.id == row.id) {
                if (old.coverage == Coverage::Limited && row.coverage == Coverage::Tested)
                    || (old.coverage == Coverage::Experimental
                        && row.coverage != Coverage::Experimental)
                {
                    old.coverage = row.coverage;
                    old.description = row.description;
                }
                // An older vendor entry must never gain the aliases of a
                // different, tested application.
                for alias in row.aliases.split(',').filter(|s| !s.is_empty()) {
                    if reserved.insert(normalized(alias)) {
                        old.aliases.push(',');
                        old.aliases.push_str(alias);
                    }
                }
            } else if !names(&row).any(|key| reserved.contains(&key)) {
                reserved.extend(names(&row));
                entries.push(row);
            }
        }
    }
    entries
}

/// Validate before publishing. Never accept a partially valid list.
pub fn valid_debian(input: &str) -> bool {
    if input.len() > MAX_BYTES || !input.ends_with('\n') {
        return false;
    }
    let mut seen = BTreeSet::new();
    for row in input.lines() {
        let mut fields = row.split('\t');
        let (Some(id), Some(name), Some(category), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return false;
        };
        if !valid_package(id)
            || seen.len() >= 4096
            || !seen.insert(id)
            || name.trim().is_empty()
            || name.len() > 128
            || name.chars().any(char::is_control)
            || category.is_empty()
            || category.len() > 24
            || !category.bytes().all(|b| b.is_ascii_lowercase())
        {
            return false;
        }
    }
    !seen.is_empty()
}

/// Resolve aliases before creating a Debian result, including exact package
/// names typed by the user that are missing from the offline AppStream data.
/// How well the names of an app fit the search, best first. The last place is
/// for apps that only mention the word in their description.
pub fn rank(title: &str, names: &str, query: &str) -> u8 {
    let q = query.trim().to_lowercase();
    let title = title.to_lowercase();
    let word = |text: &str| {
        text.match_indices(q.as_str())
            .any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric))
    };
    if title == q {
        0
    } else if title.starts_with(&q) {
        1
    } else if word(&title) {
        2
    } else if title.contains(&q) || names.to_lowercase().contains(&q) {
        3
    } else {
        4
    }
}

pub fn search_debian(index: &str, known: &[Entry], query: &str) -> Vec<Entry> {
    let query = query.trim().to_ascii_lowercase();
    let q = query
        .strip_suffix(":amd64")
        .or_else(|| query.strip_suffix(":any"))
        .unwrap_or(&query);
    let key = normalized(q);
    let mut results = Vec::new();
    let reserved: BTreeSet<_> = known.iter().flat_map(names).collect();
    if reserved.contains(&key) {
        return results;
    }
    for line in index.lines() {
        let mut fields = line.split('\t');
        let (Some(id), Some(name), Some(category)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let data = id;
        let id = program(data);
        if !q.is_empty() && !id.contains(q) && !data.contains(q) && !name.to_ascii_lowercase().contains(q) {
            continue;
        }
        if !valid_package(id)
            || reserved.contains(&normalized(id))
            || reserved.contains(&normalized(name))
        {
            continue;
        }
        let mut entry = Entry::experimental(id, name, category);
        if data != id {
            entry.aliases = data.into();
        }
        if id == q {
            results.insert(0, entry);
        } else {
            results.push(entry);
        }
    }
    if results.is_empty() && valid_package(q) && !known.iter().any(|app| app.matches(q)) {
        results.push(Entry::experimental(program(q), q, "utils"));
    }
    results
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    OfferSetup,
    Install,
    Failed,
}

pub fn gate(ready: bool, setup_attempted: bool) -> Gate {
    match (ready, setup_attempted) {
        (true, _) => Gate::Install,
        (false, false) => Gate::OfferSetup,
        (false, true) => Gate::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DEBIAN, TESTED};
    fn tested(remote: Option<&str>) -> Vec<Entry> {
        merge(TESTED, remote)
    }
    fn debian(known: &[Entry], query: &str) -> Vec<Entry> {
        search_debian(DEBIAN, known, query)
    }
    #[test]
    fn protected_even_offline_or_with_old_catalog() {
        let older = format!("{HEADER}\ntested\tgthumb\tgThumb\tgraphics\tViewer\torg.gnome.gThumb\n");
        for input in [None, Some("bad data"), Some(older.as_str())] {
            let apps = tested(input);
            for query in [
                "GIMP",
                "GNU Image Manipulation Program",
                "Gimp-2.10",
                "org.gimp.GIMP",
                "Libre Office Writer",
                "libreoffice-calc:amd64",
                "LibreOffice Draw",
                "LibreOffice Impress",
                "vkcube",
                "BLENDER",
                "org.inkscape.Inkscape.desktop",
                "sqlitebrowser",
                "org.kicad.KiCad.desktop",
                "org.kde.kdenlive.desktop",
                "Blender-Data",
                "AuDaCiTy",
                "audacity-data",
                "Google-Chrome",
                "Firefox",
                "firefox-esr:amd64",
                "org.mozilla.firefox.desktop",
                "Thunderbird",
                "thunderbird.desktop",
                "org.mozilla.Thunderbird",
                "chrome",
                "Geekbench7",
                "Mosaic Studio",
                "node",
                "cargo",
                "Minecraft",
                "minecraft-launcher",
                "minecraft.deb",
                "Default-JRE",
                "Feh",
                "xloadimage",
                "org.blender.Blender.desktop",
                "org.gimp.GIMP.desktop",
                "LibreOffice-Calc.desktop",
                "libreoffice-calc:any",
            ] {
                assert!(apps.iter().any(|app| app.matches(query)), "{query}");
                assert!(debian(&apps, query).is_empty(), "{query}");
            }
            assert!(debian(&apps, "").iter().all(|entry| ![
                "gimp",
                "audacity",
                "libreoffice-writer",
                "thunderbird",
                "firefox-esr",
                "blender"
            ]
            .contains(&entry.id.as_str())));
            assert_eq!(
                apps.iter()
                    .find(|app| app.id == "audacity")
                    .unwrap()
                    .coverage,
                Coverage::Limited
            );
        }
        let apps = tested(Some(&older));
        assert!(debian(&apps, "gthumb").is_empty());
    }
    #[test]
    fn mixed_catalog_never_downgrades_or_duplicates_tested_apps() {
        let local = tested(None);
        let remote=format!("{HEADER}\nlimited\tgimp\tImage editor\tgraphics\tOld status\told-gimp\ntested\tunrelated\tBlender\tgraphics\tCollision\tbad\n");
        let merged = tested(Some(&remote));
        assert_eq!(merged.len(), local.len());
        assert_eq!(
            merged.iter().find(|e| e.id == "gimp").unwrap().coverage,
            Coverage::Tested
        );
        assert!(debian(&merged, "old-gimp").is_empty());
        for query in ["", "libreoffice", "gimp", "blen", "aud", "writer"] {
            for entry in debian(&merged, query) {
                for key in names(&entry) {
                    assert!(!merged.iter().any(|row| row.matches_id(&key)));
                }
            }
        }
        let forged = remote.replace("limited", "experimental");
        assert_eq!(
            tested(Some(&forged))
                .iter()
                .find(|app| app.id == "gimp")
                .unwrap()
                .coverage,
            Coverage::Tested
        );
        assert_eq!(tested(Some(&forged)).len(), local.len());
        let aliases=format!("{HEADER}\nexperimental\tchatgpt\tChatGPT\toffice\tStale aliases\tblender,org.gimp.GIMP\nexperimental\tstale-id\tOld app\tgraphics\tOld status\tNew App\ntested\tnew-app\tNew App\tgraphics\tCurrent status\tnewapp\n");
        let merged = tested(Some(&aliases));
        for query in ["blender", "org.gimp.GIMP", "new-app"] {
            assert!(!merged
                .iter()
                .any(|entry| entry.matches(query) && entry.coverage == Coverage::Experimental));
            assert!(debian(&merged, query).is_empty());
        }
    }

    #[test]
    fn desktop_clients_use_vendor_installers_even_through_aliases() {
        let apps = tested(None);
        for (query, id) in [
            ("Slack", "slack-desktop"),
            ("Microsoft Teams", "teams-web"),
            ("VS Code", "code"),
            ("com.microsoft.VSCode.desktop", "code"),
            ("ChatGPT", "chatgpt"),
            ("openai-chatgpt", "chatgpt"),
            ("Claude Desktop", "claude-desktop"),
            ("anthropic-claude", "claude-desktop"),
            ("com.anthropic.Claude.desktop", "claude-desktop"),
            ("Claude Code", "claude-code"),
            ("claude-code.desktop", "claude-code"),
        ] {
            let app = apps.iter().find(|app| app.matches(query)).unwrap();
            assert_eq!(app.command(), Some(format!("lxe desktop-install {id}")));
            assert_eq!(app.coverage, Coverage::Limited);
            assert!(debian(&apps, query).is_empty());
        }
    }

    #[test]
    fn container_tools_install_the_debian_packages() {
        let apps = tested(None);
        for (query, id) in [
            ("podman", "podman"),
            ("docker", "docker.io"),
            ("dockerd", "docker.io"),
        ] {
            let item = apps.iter().find(|app| app.matches(query)).unwrap();
            assert_eq!(item.id, id);
            assert_eq!(item.category, "dev");
            assert_eq!(item.coverage, Coverage::Limited);
            assert_eq!(item.command(), Some(format!("lxe apt install -y {id}")));
            assert!(debian(&apps, query).is_empty());
        }
    }

    #[test]
    fn bundled_index_is_well_formed() {
        let mut packages = BTreeSet::new();
        for line in DEBIAN.lines() {
            let row = line.split('\t').collect::<Vec<_>>();
            assert_eq!(row.len(), 3);
            assert!(valid_package(row[0]) && packages.insert(row[0]));
            assert!(!row[1].is_empty() && !row[2].is_empty());
        }
        for entry in tested(None) {
            assert!(!entry.coverage.label().is_empty() && !entry.category.is_empty());
            assert_ne!(entry.coverage, Coverage::Experimental);
        }
    }

    #[test]
    fn desktop_data_alias_installs_the_program() {
        let apps = tested(None);
        for query in ["codeblocks-common", "codeblocks", "Code::Blocks IDE"] {
            let entries = debian(&apps, query);
            assert_eq!(entries.len(), 1);
            let app = &entries[0];
            assert!(app.matches(query));
            assert_eq!(app.id, "codeblocks");
            assert_eq!(desktop_data(&app.id), "codeblocks-common");
            assert_eq!(app.coverage, Coverage::Experimental);
            assert_eq!(app.command().as_deref(), Some("lxe apt install -y codeblocks"));
        }
    }

    #[test]
    fn appstream_and_manual_packages() {
        let apps = tested(None);
        assert!(debian(&apps, "").len() > 1500);
        for id in ["xiphos", "some-editor-5.0+amd64"] {
            let entries = debian(&apps, id);
            let e = entries.first().unwrap();
            assert_eq!(e.coverage, Coverage::Experimental);
            assert_eq!(e.command(), Some(format!("lxe apt install -y {id}")));
        }
        assert_eq!(
            apps.iter()
                .find(|e| e.id == "libreoffice")
                .unwrap()
                .command()
                .unwrap(),
            "lxe libreoffice --setup"
        );
    }
    #[test]
    fn never_accept_shell_text_or_options() {
        for id in [
            "--help",
            "./file.deb",
            "vlc;echo x",
            "a b",
            "a|b",
            "$(id)",
            "x\ny",
            "/evil",
            "a\0b",
            "1",
        ] {
            assert!(!valid_package(id), "{id}");
            assert!(parse(&format!(
                "{HEADER}\ntested\t{id}\tName\tgraphics\tDesc\taliases\n"
            ))
            .is_none());
        }
        assert!(parse(&TESTED.replace("bookworm", "other")).is_none());
        assert!(parse(TESTED.trim_end()).is_none());
    }
    #[test]
    fn setup_must_finish_before_app_installation() {
        assert_eq!(gate(false, false), Gate::OfferSetup);
        assert_eq!(gate(false, true), Gate::Failed);
        assert_eq!(gate(true, true), Gate::Install);
        assert_eq!(gate(true, false), Gate::Install);
    }
}

#[cfg(test)]
mod launcher_tests {
    use super::*;
    use alloc::collections::BTreeMap;

    #[test]
    fn explicit_office_modules_do_not_select_the_default_writer() {
        for query in ["Calc", "LibreOffice Calc", "libreoffice-calc:amd64", "scalc", "LibreOffice-Calc.desktop"] {
            assert_eq!(office_module(query), Some(("libreoffice-calc", "LibreOffice Calc")));
        }
        for query in ["LibreOffice", "office", "calculator", "other-calc", ""] {
            assert_eq!(office_module(query), None);
        }
        assert_eq!(office_module("sdraw").unwrap().0, "libreoffice-draw");
        assert_eq!(office_module("simpress").unwrap().0, "libreoffice-impress");
        assert_eq!(office_module("Libre Office Writer").unwrap().0, "libreoffice-writer");
    }

    #[test]
    fn package_owns_main_desktop_and_settings_helper() {
        let entries = BTreeMap::from([
            ("org.xfce.mousepad".into(), "/Mousepad.app".into()),
            ("org.xfce.mousepad-settings".into(), "/Text Editor Settings.app".into()),
            ("org.other.mousepad".into(), "/Other.app".into()),
        ]);
        let main = "/usr/share/applications/org.xfce.mousepad.desktop";
        let settings = "/usr/share/applications/org.xfce.mousepad-settings.desktop";
        let other = "/usr/share/applications/org.other.mousepad.desktop";
        let resolve = |id, list| launcher(id, "Mousepad", &entries, || Some(list));
        for list in [format!("{main}\n{settings}"), format!("{settings}\n{main}")] {
            assert_eq!(resolve("mousepad", list.clone()), entries.get("org.xfce.mousepad"));
            assert!(resolve("editor", list).is_none());
        }
        assert!(resolve("mousepad", format!("{settings}\n{main}\n{other}")).is_none());
        assert!(resolve("mousepad", String::new()).is_none());
    }

    #[test]
    fn prefer_exact_identity_and_reject_ambiguous_suites() {
        let entries = BTreeMap::from([
            ("debian-uxterm".into(), "/UXTerm.app".into()),
            ("debian-xterm".into(), "/XTerm.app".into()),
            ("com.microsoft.VSCode".into(), "/Visual Studio Code.app".into()),
            ("writer".into(), "/Writer.app".into()),
            ("libreoffice-writer".into(), "/Office.app".into()),
            ("org.example.Paint".into(), "/Drawing.app".into()),
        ]);
        assert_eq!(
            launcher("code", "Visual Studio Code", &entries, || None),
            entries.get("com.microsoft.VSCode")
        );
        assert_eq!(
            launcher("libreoffice", "libreoffice", &entries, || None),
            entries.get("libreoffice-writer")
        );
        assert_eq!(
            launcher("draw", "draw", &entries, || Some(
                "/usr/share/applications/org.example.Paint.desktop".into()
            )),
            entries.get("org.example.Paint")
        );
        assert!(launcher("suite", "suite", &entries, || Some("/usr/share/applications/writer.desktop\n/usr/share/applications/org.example.Paint.desktop".into())).is_none());
        assert!(launcher("tools", "tools", &entries, || None).is_none());
        assert_eq!(
            launcher("xterm", "UXTerm", &entries, || {
                Some("/usr/share/applications/debian-xterm.desktop\n/usr/share/applications/debian-uxterm.desktop".into())
            }),
            entries.get("debian-uxterm")
        );
        assert_ne!(
            PackageKey::Linux("paint".into()),
            PackageKey::Native("paint".into())
        );
    }
}
