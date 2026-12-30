//! The places where earlier versions kept the files of users.
use crate::{Files, Found, Kind, Mover, Outcome, Owners, Person, Source, MINE, PASS};
use alloc::{format, string::String, vec::Vec};
use libuserdirs::{windows, FOLDERS, LINUX_ADMIN, ROOT_HOME};

pub struct Places<'a> {
    /// The root of the Linux base
    pub linux: &'a str,
    /// Drive C
    pub windows: &'a str,
    /// This file is there when the one Windows profile of all accounts has been
    /// divided. What setup programs and services write there later stays.
    pub divided: &'a str,
}

/// Everything, for all accounts. Costs a few looks into empty folders if there
/// is nothing to do.
pub fn run(files: &impl Files, places: &Places, people: &[Person]) -> Outcome {
    let mut mover = Mover::new(files);
    mover.administrator();
    mover.shell();
    for person in people {
        mover.linux(places.linux, person);
        mover.mac(person);
        mover.android(places.linux, person);
    }
    let all = Owners::Each(people);
    // First, because it knows what to do with shortcuts on the desktop.
    let strangers = matches!(files.look(places.divided), Ok(None));
    let before = mover.outcome.left.len();
    mover.profile(places.windows, people, strangers);
    let profiles = people.iter().map(|person| person.account.home()).chain([windows::FORMER]);
    for profile in profiles {
        for to in FOLDERS {
            let path = format!("{}{profile}/{to}", places.windows);
            mover.take(&Source { path: &path, to, tag: "Windows", owners: all, strangers });
        }
    }
    if strangers && mover.outcome.left.len() == before && !files.write(places.divided, "", 0) {
        mover.leave(places.divided);
    }
    mover.root(all);
    mover.close();
    mover.outcome
}

impl<'a, F: Files> Mover<'a, F> {
    fn folder_at(&self, path: &str) -> Option<Found> {
        self.files.look(path).ok().flatten().filter(|found| found.kind == Kind::Folder)
    }

    /// The administrator worked in the root of the volume. The kernel leads the
    /// names of its folders to the new place as soon as they are gone, so only
    /// the list of the root tells whether they are there.
    fn root(&mut self, all: Owners) {
        let Some(names) = self.files.list("/") else { return self.leave("/") };
        for (name, to) in FOLDERS.map(|name| (name, name)).into_iter().chain([("Movies", "Videos")]) {
            if !names.iter().any(|there| there.eq_ignore_ascii_case(name)) {
                continue;
            }
            let path = format!("/{name}");
            self.take(&Source { path: &path, to, tag: "System", owners: all, strangers: true });
            if self.folder_at(&path).is_some() && self.files.list(&path).is_some_and(|names| names.is_empty()) {
                self.files.remove(&path);
            }
        }
        // Settings of its programs. Those that begin with this belong to updates.
        for name in names.iter().filter(|name| name.starts_with('.') && !name.starts_with(".anyos-")) {
            self.setting("System", name);
        }
    }

    /// Everybody passes through the folder of the administrator. What programs
    /// of earlier versions created there was open to all.
    fn close(&mut self) {
        for name in self.files.list(ROOT_HOME).unwrap_or_default() {
            let path = format!("{ROOT_HOME}/{name}");
            let open = matches!(self.files.look(&path), Ok(Some(found)) if found.kind != Kind::Link && found.owner == 0 && found.open);
            if open && !self.files.set_mode(&path, MINE) {
                self.leave(&path);
            }
        }
    }

    /// The first settings of the shell said that the root is the home folder.
    fn shell(&mut self) {
        const SETTINGS: &str = "/System/env";
        let is_file = matches!(self.files.look(SETTINGS), Ok(Some(found)) if found.kind == Kind::File && found.owner == 0);
        let Some(text) = is_file.then(|| self.files.read(SETTINGS)).flatten() else { return };
        let mut new = String::new();
        text.split_inclusive('\n').filter(|line| line.trim() != "export HOME=/").for_each(|line| new.push_str(line));
        if new != text && !self.files.replace(SETTINGS, &new) {
            self.leave(SETTINGS);
        }
    }

    /// macOS programs of the administrator used this folder before, with the
    /// rights of root. Now it is also for its Linux programs.
    fn administrator(&mut self) {
        match self.files.look(ROOT_HOME) {
            Ok(None) => drop(self.files.make(ROOT_HOME, 0, PASS)),
            Ok(Some(found)) if found.kind == Kind::Folder && found.owner == 0 => {
                // Earlier versions let everybody in, or nobody.
                if !self.files.set_mode(ROOT_HOME, PASS) {
                    return self.leave(ROOT_HOME);
                }
            }
            _ => return self.leave(ROOT_HOME),
        }
        for name in FOLDERS {
            let folder = format!("{ROOT_HOME}/{name}");
            // The owner of the folder says that everything in it is done.
            if !matches!(self.folder_at(&folder), Some(found) if found.owner == 0) {
                continue;
            }
            if self.files.set_mode(&folder, MINE) && self.sort_out(&folder, name) && self.files.set_owner(&folder, LINUX_ADMIN) {
                continue;
            }
            self.leave(&folder);
        }
    }

    /// Others could put something there. It is not for the administrator.
    fn sort_out(&mut self, top: &str, to: &str) -> bool {
        let mut done = true;
        let mut folders = Vec::from([(String::from(top), String::new())]);
        while let Some((folder, inside)) = folders.pop() {
            let Some(names) = self.files.list(&folder) else { return false };
            for name in names {
                let path = format!("{folder}/{name}");
                let Ok(Some(found)) = self.files.look(&path) else { return false };
                if found.owner == 0 || found.owner == LINUX_ADMIN {
                    if found.kind == Kind::Folder {
                        folders.push((path.clone(), format!("{inside}/{name}")));
                    }
                    done &= found.owner == LINUX_ADMIN || self.files.set_owner(&path, LINUX_ADMIN);
                    continue;
                }
                match self.folder(to, "Mac", None, &inside) {
                    Some(aside) => {
                        let left = self.outcome.left.len();
                        self.file("Mac", &path, &aside, &name);
                        done &= left == self.outcome.left.len();
                    }
                    None => done = false,
                }
            }
        }
        done
    }

    fn mac(&mut self, person: &Person) {
        let path = format!("{}/Movies", person.account.home());
        if self.folder_at(&path).is_none() {
            return;
        }
        // Files of root in the folder of an account are its own, too: programs
        // make them with the rights of the administrator.
        self.take(&Source { path: &path, to: "Videos", tag: "Mac", owners: Owners::One(person), strangers: true });
        if self.files.list(&path).is_some_and(|names| names.is_empty()) {
            self.files.remove(&path);
        }
    }

    fn linux(&mut self, root: &str, person: &Person) {
        let known_as = person.account.linux_home();
        let home = format!("{root}{known_as}");
        if self.folder_at(&home).is_none() {
            return;
        }
        let owners = Owners::One(person);
        for to in FOLDERS {
            self.take(&Source { path: &format!("{home}/{to}"), to, tag: "Linux", owners, strangers: true });
        }
        // Desktops name the folders in the language of the user.
        // A link instead of the folder may lead anywhere.
        let config = format!("{home}/.config");
        if self.folder_at(&config).is_none() {
            return;
        }
        let settings = format!("{config}/user-dirs.dirs");
        let is_file = matches!(self.files.look(&settings), Ok(Some(found)) if found.kind == Kind::File);
        let Some(text) = is_file.then(|| self.files.read(&settings)).flatten() else { return };
        let mut done = true;
        for (to, name) in translated(&text) {
            let path = format!("{home}/{name}");
            if self.folder_at(&path).is_some() {
                self.take(&Source { path: &path, to, tag: "Linux", owners, strangers: true });
                let empty = self.files.list(&path).is_some_and(|names| names.is_empty());
                done &= empty && self.files.remove(&path);
            }
            // Programs remember the old name.
            if matches!(self.files.look(&path), Ok(None)) {
                done &= self.files.link(to, &path, person.account.owner());
            }
        }
        // A place that the user has chosen stays.
        let wanted = with_ours(&text);
        if done && text != wanted && !self.files.write(&settings, &wanted, person.account.owner()) {
            self.leave(&settings);
        }
    }
}

const KEYS: [(&str, &str); 6] = [
    ("DESKTOP", "Desktop"), ("DOCUMENTS", "Documents"), ("DOWNLOAD", "Downloads"),
    ("MUSIC", "Music"), ("PICTURES", "Pictures"), ("VIDEOS", "Videos"),
];

/// Which of our folders a line is about, and the name of it there.
fn setting(line: &str) -> Option<(&'static str, &str)> {
    let (key, value) = line.trim().split_once('=')?;
    let name = key.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
    let to = KEYS.iter().find(|(key, _)| *key == name)?.1;
    Some((to, value.trim().trim_matches('"').strip_prefix("$HOME/")?.trim_end_matches('/')))
}

/// The settings with our names in place of translated ones.
fn with_ours(text: &str) -> String {
    let translated = translated(text);
    let mut new = String::new();
    for line in text.lines() {
        match setting(line).filter(|(to, name)| translated.iter().any(|(t, n)| t == to && n == name)) {
            Some((to, _)) => {
                let key = line.trim().split_once('=').map_or("", |(key, _)| key);
                new.push_str(&format!("{key}=\"$HOME/{to}\"\n"));
            }
            None => new.push_str(&format!("{line}\n")),
        }
    }
    new
}

/// Folders directly in the home folder with another name than ours.
fn translated(text: &str) -> Vec<(&'static str, String)> {
    let mut found: Vec<(&'static str, String)> = Vec::new();
    for (to, name) in text.lines().filter_map(setting) {
        // Another place is a choice of the user. It stays, programs find it there.
        let plain = !name.is_empty() && !name.contains('/') && !name.starts_with('.') && !name.contains('\\');
        let known = FOLDERS.iter().any(|folder| folder.eq_ignore_ascii_case(name)) || found.iter().any(|(_, other)| other == name);
        if plain && !known {
            found.push((to, name.into()));
        }
    }
    found
}

#[cfg(test)]
#[test]
fn only_simple_names_are_translations() {
    let text = "# x\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_MUSIC_DIR=\"$HOME/\"\nXDG_VIDEOS_DIR=\"/data/films\"\n\
        XDG_DOCUMENTS_DIR=\"$HOME/work/papers\"\nXDG_DOWNLOAD_DIR=\"$HOME/Desktop\"\nXDG_DESKTOP_DIR=\"$HOME/Bilder\"\nXDG_TEMPLATES_DIR=\"$HOME/Vorlagen\"";
    assert_eq!(translated(text), [("Pictures", "Bilder".into())]);
    assert_eq!(with_ours(text), text.replacen("Bilder", "Pictures", 1) + "\n");
    assert!(translated(&libuserdirs::linux::user_dirs()).is_empty());
    assert_eq!(with_ours(&libuserdirs::linux::user_dirs()), libuserdirs::linux::user_dirs());
}
