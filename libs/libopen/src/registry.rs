//! Programs and their file types in confd, see `docs/file-types.md`.
use crate::types::{self, Fit};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, icons, user_dirs};
use libconf::{ConfClient, ConfItem, ConfValue, RegistryScope};

const SCOPES: [RegistryScope; 2] = [RegistryScope::User, RegistryScope::System];

/// A program that can open a file.
#[derive(Clone)]
pub struct Program {
    /// Full path of the bundle
    pub app: String,
    pub name: String,
    /// It names the type and does not just take every file.
    pub fits: bool,
}

/// An ending with the programs that can open it.
pub struct FileType {
    pub ending: String,
    /// The program that opens it now. Empty if the user is asked.
    pub app: String,
    /// The program without a choice of the user, or empty
    pub usual: String,
    /// `app` and `usual` are among them.
    pub programs: Vec<Program>,
}

/// Ending and MIME type of a file, in lower case. `mime` can be empty.
pub fn kind(path: &str, mime: &str) -> (String, String) {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut ending = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => ending.to_ascii_lowercase(),
        _ => String::new(),
    };
    // Without parameters such as the character set
    let mut mime = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    // Servers send this for everything they do not know.
    if !types::is_mime(&mime) || mime == "application/octet-stream" {
        mime = types::mime_of(&ending).into();
    }
    if ending.is_empty() {
        // What a server says must not start an installation.
        ending = Some(types::ending_of(&mime)).filter(|e| !types::is_fixed(e)).unwrap_or("").into();
    }
    (ending, mime)
}

/// The program that opens this kind of file without a question.
pub fn default_for(ending: &str, mime: &str) -> Option<String> {
    if types::is_fixed(ending) {
        return built_in(ending);
    }
    let mut client = client();
    if let Some(client) = &mut client {
        for scope in SCOPES {
            for path in [ending_path(ending), mime_path(mime)].into_iter().flatten() {
                let item = client.get(scope, &path).ok();
                if let Some(app) = item.and_then(text).filter(|app| exists(app)) {
                    return Some(app);
                }
            }
        }
    }
    if let Some(app) = built_in(ending) {
        return Some(app);
    }
    let mut fitting = programs(&mut client?, |opens| types::fit(opens, ending, mime)).into_iter().filter(|program| program.fits);
    let only = fitting.next()?;
    fitting.next().is_none().then_some(only.app)
}

/// The programs that can open this kind of file, the fitting ones first.
pub fn programs_for(ending: &str, mime: &str) -> Vec<Program> {
    client().map_or(Vec::new(), |mut client| programs(&mut client, |opens| types::fit(opens, ending, mime)))
}

/// The programs that take folders with this ending as documents, the one the
/// user chose first. The flag says that it was chosen or is the only one.
pub fn programs_for_folder(ending: &str) -> (Vec<Program>, bool) {
    let Some(mut client) = client().filter(|_| !ending.is_empty()) else { return (Vec::new(), false) };
    let fit = |opens: &str| if types::fits_folder(opens, ending) { Fit::Type } else { Fit::No };
    let mut found = programs(&mut client, fit);
    let chosen = ending_path(ending)
        .and_then(|path| client.get(RegistryScope::User, &path).ok())
        .and_then(text)
        .and_then(|app| found.iter().position(|program| program.app == app));
    if let Some(at) = chosen {
        found[..=at].rotate_right(1);
    }
    let clear = chosen.is_some() || found.len() == 1;
    (found, clear)
}

fn programs(client: &mut ConfClient, fit: impl Fn(&str) -> Fit) -> Vec<Program> {
    fitting(&records(client), fit)
}

fn fitting(records: &[(Program, String)], fit: impl Fn(&str) -> Fit) -> Vec<Program> {
    let mut found: Vec<Program> = Vec::new();
    for (program, opens) in records {
        let fit = fit(opens);
        if fit != Fit::No {
            found.push(Program { fits: fit == Fit::Type, ..program.clone() });
        }
    }
    found.sort_by(|a, b| b.fits.cmp(&a.fits).then_with(|| a.name.cmp(&b.name)));
    found
}

/// All programs that are still there, with what they open.
fn records(client: &mut ConfClient) -> Vec<(Program, String)> {
    let mut found = Vec::new();
    for scope in SCOPES {
        let items = client.list(scope, types::PROGRAMS).unwrap_or_default();
        for item in &items {
            let Some(record) = item.path.strip_suffix("/opens") else { continue };
            let Some(ConfValue::String(opens)) = &item.value else { continue };
            let value = |name: &str| {
                let path = format!("{record}/{name}");
                items.iter().find(|item| item.path == path).cloned().and_then(text)
            };
            let (Some(app), Some(name)) = (value("app"), value("name")) else { continue };
            if exists(&app) {
                found.push((Program { app, name, fits: false }, opens.clone()));
            }
        }
    }
    found
}

/// All endings that a program opens, sorted. Fixed ones are left out.
pub fn file_types() -> Vec<FileType> {
    let Some(mut client) = client() else { return Vec::new() };
    let records = records(&mut client);
    let [mine, system] = SCOPES.map(|scope| defaults(&mut client, scope));
    let table = icons::MimeDb::load();
    let mut endings: Vec<String> = mine.iter().chain(&system).map(|(ending, _)| ending.clone()).collect();
    endings.extend(table.entries().iter().filter(|entry| !entry.app.is_empty()).map(|entry| entry.ext.clone()));
    endings.extend(records.iter().flat_map(|(_, opens)| types::endings(opens)));
    endings.retain(|ending| !types::is_fixed(ending));
    endings.sort();
    endings.dedup();
    let of = |list: &[(String, String)], ending: &str| {
        list.iter().find(|(e, app)| e == ending && exists(app)).map(|(_, app)| app.clone())
    };
    endings
        .into_iter()
        .filter_map(|ending| {
            let mime = types::mime_of(&ending);
            let mut programs = fitting(&records, |opens| types::fit(opens, &ending, mime));
            let mut exact = programs.iter().filter(|program| program.fits);
            let only = exact.next().filter(|_| exact.next().is_none()).map(|program| program.app.clone());
            let usual = of(&system, &ending)
                .or_else(|| table.app_for_ext(&ending).filter(|app| exists(app)).map(String::from))
                .or(only)
                .unwrap_or_default();
            let app = of(&mine, &ending).unwrap_or_else(|| usual.clone());
            for app in [&usual, &app] {
                if !app.is_empty() && !programs.iter().any(|program| program.app == *app) {
                    let name = icons::app_bundle_name(app);
                    programs.insert(0, Program { app: app.clone(), name, fits: true });
                }
            }
            (!programs.is_empty()).then_some(FileType { ending, app, usual, programs })
        })
        .collect()
}

fn defaults(client: &mut ConfClient, scope: RegistryScope) -> Vec<(String, String)> {
    let items = client.list(scope, "files/defaults/ext").unwrap_or_default();
    items
        .into_iter()
        .filter_map(|item| {
            let ending = item.path.rsplit('/').next()?.to_ascii_lowercase();
            Some((ending, text(item)?))
        })
        .collect()
}

/// The choice of the user: always open this ending with `app`.
pub fn set_default(ending: &str, app: &str) -> bool {
    let ending = ending.to_ascii_lowercase();
    if types::is_fixed(&ending) {
        return false;
    }
    let (Some(path), Some(mut client)) = (ending_path(&ending), client()) else { return false };
    client.set(RegistryScope::User, &path, ConfValue::String(app.into())).is_ok()
}

/// Back to the default of the system.
pub fn reset_default(ending: &str) -> bool {
    let ending = ending.to_ascii_lowercase();
    let (Some(path), Some(mut client)) = (ending_path(&ending), client()) else { return false };
    client.del(RegistryScope::User, &path).is_ok()
}

/// Whether the user chose a program for this ending.
pub fn is_chosen(ending: &str) -> bool {
    let path = ending_path(&ending.to_ascii_lowercase());
    path.zip(client()).is_some_and(|(path, mut client)| client.get(RegistryScope::User, &path).is_ok())
}

/// The program that the user, or else the administrator, chose for a type.
pub(crate) fn chosen(mime: &str) -> Option<String> {
    let (path, mut client) = mime_path(mime).zip(client())?;
    SCOPES.iter().find_map(|&scope| client.get(scope, &path).ok().and_then(text).filter(|app| exists(app)))
}

/// Stores the choice of the user, or takes it back.
pub(crate) fn choose(mime: &str, app: Option<&str>) -> bool {
    let Some((path, mut client)) = mime_path(mime).zip(client()) else { return false };
    match app {
        Some(app) => client.set(RegistryScope::User, &path, ConfValue::String(app.into())).is_ok(),
        None => client.del(RegistryScope::User, &path).is_ok() || client.get(RegistryScope::User, &path).is_err(),
    }
}

/// Tells confd that a bundle was installed, changed or removed. It reads the
/// bundle itself. An `Applications` folder stands for everything in it.
pub fn refresh(path: &str) -> bool {
    client().is_some_and(|mut client| client.refresh_programs(path).is_ok())
}

/// The same for the programs that only the current user has.
pub fn refresh_own() -> bool {
    user_dirs::home().is_some_and(|home| refresh(&format!("{home}/Applications")))
}

fn client() -> Option<ConfClient> {
    ConfClient::connect("open").ok()
}

fn ending_path(ending: &str) -> Option<String> {
    types::is_ending(ending).then(|| format!("files/defaults/ext/{ending}"))
}

fn mime_path(mime: &str) -> Option<String> {
    types::is_mime(mime).then(|| format!("files/defaults/mime/{mime}"))
}

/// confd fills its defaults from this table. It counts while confd is away.
fn built_in(ending: &str) -> Option<String> {
    let types = icons::MimeDb::load();
    types.app_for_ext(ending).filter(|app| exists(app)).map(String::from)
}

/// Layers stay in the list, so that a missing one is explained to the user.
fn exists(app: &str) -> bool {
    app.starts_with("/System/bin/") || fs::stat(app, &mut [0; 7]) == 0
}

fn text(item: ConfItem) -> Option<String> {
    match item.value? {
        ConfValue::String(text) => Some(text),
        _ => None,
    }
}
