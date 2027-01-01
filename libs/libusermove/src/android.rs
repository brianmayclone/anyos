//! Every Android app had a storage of its own. Its files go into a folder with
//! the name of the app, and a record tells where they are now, because the app
//! goes on using the old names.
//!
//! Since then `axe` keeps an empty file under each old name, so that the app
//! sees its folders as before. This runs again at every start and must not take
//! them for files. The record tells: they are in it, and have no content.
use crate::{names, Files, Kind, Mover, Person, Refusal};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libaxe::files as record;
use libuserdirs::{android, Account};

/// Below `/data/media`, and the name of such a folder on Android.
const FOLDERS: [(&str, &str); 7] = [
    ("0/DCIM", "DCIM"), ("0/Documents", "Documents"), ("0/Download", "Download"), ("0/Movies", "Movies"),
    ("0/Music", "Music"), ("0/Pictures", "Pictures"), ("downloads", "Download"),
];
const TAG: &str = "Android";

/// Where the apps of the account are.
fn store(account: &Account) -> String {
    if account.uid() == 0 { "/System/axe/store".into() } else { format!("{}/.axe-store", account.home()) }
}

/// The title of the app as the name of a folder.
fn folder_name(settings: Option<&str>, package: &str) -> String {
    let title = settings.and_then(|text| text.lines().find_map(|line| line.strip_prefix("title="))).unwrap_or("");
    let name: String = title.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).take(80).collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() { package.into() } else { name.into() }
}

struct App<'a> {
    person: &'a Person,
    /// Of the app, without the store if it is not installed any more
    record: Option<String>,
    known: BTreeMap<String, String>,
    began: bool,
}

impl<F: Files> Mover<'_, F> {
    pub(crate) fn android(&mut self, root: &str, person: &Person) {
        let account = &person.account;
        let base = format!("{root}/home/axe-{}", account.uid());
        if !self.is_folder(&base) {
            return;
        }
        let store = store(account);
        for package in self.files.list(&base).unwrap_or_default() {
            let media = format!("{base}/{package}/media");
            // Only names that can be an app
            let plain = package.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'));
            if !plain || !self.is_folder(&format!("{base}/{package}")) || !self.is_folder(&media) {
                continue;
            }
            let settings = self.files.read(&format!("{store}/apps/{package}.conf"));
            let name = folder_name(settings.as_deref(), &package);
            let mut app = App { person, record: settings.map(|_| record::record(&store, &package)), known: BTreeMap::new(), began: false };
            for (old, shown) in FOLDERS {
                let Some(to) = android::real(&format!("/sdcard/{shown}"), account) else { continue };
                let to = &to[account.home().len() + 1..];
                self.app_folder(&mut app, &media, old, &format!("{to}/{name}"));
            }
        }
    }

    fn is_folder(&self, path: &str) -> bool {
        matches!(self.files.look(path), Ok(Some(found)) if found.kind == Kind::Folder)
    }

    fn app_folder(&mut self, app: &mut App, media: &str, old: &str, to: &str) {
        if !old.split('/').scan(String::from(media), |path, part| {
            *path = format!("{path}/{part}");
            Some(self.is_folder(path))
        }).all(|there| there) {
            return;
        }
        // Emptied folders go after their content, from the inside to the outside.
        let mut empty = Vec::new();
        let mut folders = Vec::from([String::new()]);
        while let Some(inside) = folders.pop() {
            let from = format!("{media}/{old}{inside}");
            self.complete_copies(&from);
            let Some(names) = self.files.list(&from) else {
                self.leave(&from);
                continue;
            };
            // The app made it so. It may count on it.
            let bare = names.is_empty();
            let mut files = Vec::new();
            for name in names {
                match self.files.look(&format!("{from}/{name}")) {
                    Ok(Some(found)) if found.kind == Kind::Folder => folders.push(format!("{inside}/{name}")),
                    Ok(Some(found)) if found.kind == Kind::File => files.push((name, found.empty)),
                    // A link could lead out of the storage of the app.
                    Ok(_) => {}
                    Err(()) => self.leave(&format!("{from}/{name}")),
                }
            }
            if !files.is_empty() {
                self.app_files(app, &from, &format!("{old}{inside}"), to, &inside, files);
            }
            if !inside.is_empty() && !bare {
                empty.push(from);
            }
        }
        for folder in empty.iter().rev() {
            if self.files.list(folder).is_some_and(|names| names.is_empty()) {
                self.files.remove(folder);
            }
        }
    }

    /// What the record says, read once. One that was cut off in the first line
    /// says nothing, and nothing had moved yet.
    fn known(&self, app: &mut App) {
        if !app.began {
            app.began = true;
            app.known = app.record.as_ref().and_then(|path| self.files.read(path)).map(|text| record::read(&text)).unwrap_or_default();
        }
    }

    /// First all names in one folder are recorded, then the files move.
    fn app_files(&mut self, app: &mut App, from: &str, old: &str, to: &str, inside: &str, files: Vec<(String, bool)>) {
        let account = &app.person.account;
        self.known(app);
        let files: Vec<_> = files.into_iter().filter(|(name, empty)| !empty || !app.known.contains_key(&format!("{old}/{name}"))).map(|(name, _)| name).collect();
        if files.is_empty() {
            return;
        }
        let Some(folder) = self.folder(to, TAG, Some(app.person.heir()), inside) else {
            files.iter().for_each(|name| self.leave(&format!("{from}/{name}")));
            return;
        };
        let place = |target: &str| String::from(&target[account.home().len() + 1..]);
        if app.record.is_none() {
            // Nobody asks for the old names. Without a record only the refusal of
            // a name tells whether it means another file.
            for name in files {
                let path = format!("{from}/{name}");
                if self.give(&path, app.person.heir()) {
                    self.file(TAG, &path, &folder, &name);
                } else {
                    self.leave(&path);
                }
            }
            return;
        }
        let mut lines = String::new();
        let mut plan = Vec::new();
        for name in files {
            let key = format!("{old}/{name}");
            // From an interrupted run: `rename` may find both names there.
            let target = match app.known.get(&key) {
                Some(known) if known.rsplit_once('/').is_some_and(|(dir, _)| format!("{}/{dir}", account.home()) == folder) =>
                    format!("{}/{known}", account.home()),
                _ => {
                    let target = self.free(&folder, &name);
                    lines.push_str(&record::line(&key, &place(&target)).unwrap_or_default());
                    target
                }
            };
            plan.push((name, key, target));
        }
        if !lines.is_empty() && !self.note(app, &lines) {
            plan.iter().for_each(|(name, ..)| self.leave(&format!("{from}/{name}")));
            return;
        }
        for (name, key, mut target) in plan {
            let path = format!("{from}/{name}");
            let mut separated = false;
            let done = self.give(&path, app.person.heir()) && loop {
                match self.files.rename(&path, &target) {
                    Ok(()) => break true,
                    Err(Refusal::Taken) => {
                        target = self.free(&folder, &name);
                        let line = record::line(&key, &place(&target)).unwrap_or_default();
                        if !self.note(app, &line) {
                            break false;
                        }
                    }
                    Err(Refusal::Copy) if !separated && self.separate(&path) => separated = true,
                    Err(_) => break false,
                }
            };
            if done {
                self.outcome.moved += 1;
            } else {
                self.leave(&path);
            }
        }
    }

    fn free(&self, folder: &str, name: &str) -> String {
        let plain = format!("{folder}/{name}");
        let taken = |path: &String| !matches!(self.files.look(path), Ok(None));
        if !taken(&plain) {
            return plain;
        }
        (1..1000).map(|number| format!("{folder}/{}", names::other(name, TAG, number))).find(|path| !taken(path)).unwrap_or(plain)
    }

    fn note(&self, app: &App, lines: &str) -> bool {
        let Some(path) = &app.record else { return true };
        // The last line can have been cut off, so a new one begins first.
        let start = if self.files.read(path).is_some_and(|text| text.starts_with(record::HEAD)) { "\n" } else { "" };
        if start.is_empty() && !self.files.write(path, record::HEAD, app.person.account.uid()) {
            return false;
        }
        self.files.append(path, &format!("{start}{lines}"), app.person.account.uid())
    }
}

#[cfg(test)]
#[test]
fn the_folder_has_the_title_of_the_app() {
    for (settings, name) in [
        (Some("id=a.b\ntitle=WhatsApp\n"), "WhatsApp"), (Some("title= AC/DC: Live? \n"), "ACDC Live"),
        (Some("title=..\n"), "a.b"), (Some("id=a.b\n"), "a.b"), (None, "a.b"),
    ] {
        assert_eq!(folder_name(settings, "a.b"), name);
    }
}
