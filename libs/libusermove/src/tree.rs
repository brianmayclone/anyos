//! Moves what is in one folder into another one.
use crate::{names, owners::{Belongs, Heir}, Files, Kind, Outcome, Owners, Refusal, ASIDE, MINE};
use alloc::{format, string::String, vec::Vec};
use libuserdirs::ROOT_HOME;

/// End of the name of a copy that takes the place of a file with two names.
const COPY: &str = ".anyos-copy";
/// Tries for a free name.
const TRIES: u32 = 10_000;

/// An old folder and what becomes of it.
pub struct Source<'a> {
    pub path: &'a str,
    /// One of `libuserdirs::FOLDERS`, or empty for the home folder itself.
    pub to: &'a str,
    /// For a second file with the same name.
    pub tag: &'a str,
    pub owners: Owners<'a>,
    /// What the programs that made the files call the folder above `path`, for
    /// links that lead there.
    pub known_as: Option<&'a str>,
}

pub struct Mover<'a, F> {
    pub files: &'a F,
    pub outcome: Outcome,
}

enum Step {
    /// Everything in `from` goes into `to`.
    Content { from: String, to: Option<String>, inside: String },
    /// The folder goes if it is empty.
    Clear(String),
}

impl<'a, F: Files> Mover<'a, F> {
    pub fn new(files: &'a F) -> Self {
        Self { files, outcome: Outcome::default() }
    }

    pub(crate) fn leave(&mut self, path: &str) {
        self.outcome.left.push(path.into());
    }

    /// The old folder itself stays, empty.
    pub fn take(&mut self, source: &Source) {
        // Something else than a folder was never used by a program.
        if !matches!(self.files.look(source.path), Ok(Some(found)) if found.kind == Kind::Folder) {
            return;
        }
        if let Some(known_as) = source.known_as {
            self.redirect(source, known_as);
        }
        self.go(source, Vec::from([Step::Content { from: source.path.into(), to: None, inside: String::new() }]));
    }

    /// Something of the administrator goes from the root into its home folder and
    /// still belongs to root. What others have put there does not become its own.
    pub(crate) fn setting(&mut self, tag: &str, name: &str) {
        self.single(&Source { path: "/", to: "", tag, owners: Owners::Root, known_as: None }, "", "", name);
    }

    /// Only `name` in the folder `from`.
    pub(crate) fn single(&mut self, source: &Source, from: &str, inside: &str, name: &str) {
        let mut steps = Vec::new();
        self.entry(source, from, None, inside, name, &mut steps);
        self.go(source, steps);
    }

    fn go(&mut self, source: &Source, mut steps: Vec<Step>) {
        while let Some(step) = steps.pop() {
            match step {
                // Not empty: something was left and is reported already.
                Step::Clear(folder) => {
                    if self.files.list(&folder).is_some_and(|names| names.is_empty()) && !self.files.remove(&folder) {
                        self.leave(&folder);
                    }
                }
                Step::Content { from, to, inside } => {
                    self.complete_copies(&from);
                    let Some(names) = self.files.list(&from) else {
                        self.leave(&from);
                        continue;
                    };
                    for name in names {
                        self.entry(source, &from, to.as_deref(), &inside, &name, &mut steps);
                    }
                }
            }
        }
    }

    /// `to` is known if the whole folder belongs to one account.
    fn entry(&mut self, source: &Source, from: &str, to: Option<&str>, inside: &str, name: &str, steps: &mut Vec<Step>) {
        let path = format!("{from}/{name}");
        let found = match self.files.look(&path) {
            Ok(Some(found)) => found,
            // In the list, but its name cannot be used.
            Ok(None) | Err(()) => return self.leave(&path),
        };
        let belongs = if found.kind == Kind::Folder {
            match source.owners.of_tree(self.files, &path) {
                Ok(belongs) => belongs,
                Err(part) => return self.leave(&part),
            }
        } else {
            Belongs::To(source.owners.of(found.owner))
        };
        let Belongs::To(heir) = belongs else {
            steps.push(Step::Clear(path.clone()));
            steps.push(Step::Content { from: path, to: None, inside: format!("{inside}/{name}") });
            return;
        };
        let folder = match to {
            Some(to) => Some(to.into()),
            None => self.folder(source.to, source.tag, heir, inside),
        };
        let Some(folder) = folder else { return self.leave(&path) };
        if heir.is_some_and(|heir| !self.give(&path, heir)) {
            return self.leave(&path);
        }
        if found.kind != Kind::Folder {
            return self.file(source.tag, &path, &folder, name);
        }
        let target = format!("{folder}/{name}");
        let ready = match self.files.rename(&path, &target) {
            Ok(()) => {
                self.outcome.moved += 1;
                return;
            }
            Err(Refusal::Taken) => match self.files.look(&target) {
                Ok(Some(there)) if there.kind == Kind::Folder => true,
                Ok(_) => return self.file(source.tag, &path, &folder, name),
                Err(()) => false,
            },
            // Files with two names are in it.
            Err(Refusal::Copy) => self.files.make(&target, heir.map_or(0, |heir| heir.owner), MINE),
            Err(Refusal::Failed) => false,
        };
        if !ready {
            return self.leave(&path);
        }
        steps.push(Step::Clear(path.clone()));
        steps.push(Step::Content { from: path, to: Some(target), inside: format!("{inside}/{name}") });
    }

    /// Moves a file or a link, under another name if this one is taken. All names
    /// are tried in the same order each time: a power failure can have left a
    /// file with both names, and only `rename` sees that.
    pub(crate) fn file(&mut self, tag: &str, path: &str, folder: &str, name: &str) {
        let mut own_content = false;
        let mut number = 0;
        while number < TRIES {
            let new = if number == 0 { String::from(name) } else { names::other(name, tag, number) };
            match self.files.rename(path, &format!("{folder}/{new}")) {
                Ok(()) => {
                    self.outcome.moved += 1;
                    return;
                }
                Err(Refusal::Taken) => number += 1,
                Err(Refusal::Copy) if !own_content => {
                    own_content = true;
                    if !self.separate(path) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        self.leave(path);
    }

    /// Where the files of an account go. All folders on the way exist then.
    pub(crate) fn folder(&mut self, to: &str, tag: &str, heir: Option<Heir>, inside: &str) -> Option<String> {
        let (home, start, owner) = match heir {
            Some(heir) => (heir.home, String::from(to), heir.owner),
            None => (ROOT_HOME, format!("{ASIDE}/{tag}/{to}"), 0),
        };
        if !matches!(self.files.look(home), Ok(Some(found)) if found.kind == Kind::Folder) {
            return None;
        }
        let mut path = String::from(home);
        for part in start.split('/').chain(inside.split('/')).filter(|part| !part.is_empty()) {
            path = format!("{path}/{part}");
            match self.files.look(&path) {
                Ok(Some(found)) if found.kind == Kind::Folder => {}
                Ok(None) if self.files.make(&path, owner, MINE) => {}
                _ => return None,
            }
        }
        if heir.is_none() {
            let aside = format!("{ROOT_HOME}/{}", start.trim_end_matches('/'));
            if !self.outcome.aside.contains(&aside) {
                self.outcome.aside.push(aside);
            }
        }
        Some(path)
    }

    /// Everything at `path` belongs to the account afterwards. At the old place,
    /// so that a file in the new one always has the right owner.
    pub(crate) fn give(&self, path: &str, heir: Heir) -> bool {
        let owner = heir.owner;
        let mut paths = Vec::from([String::from(path)]);
        while let Some(path) = paths.pop() {
            let Ok(Some(found)) = self.files.look(&path) else { return false };
            if found.owner != owner && !self.files.set_owner(&path, owner) {
                return false;
            }
            // Folders that the account owns hold only its own files, except for
            // the administrator, whose Linux programs have a user of their own.
            if found.kind == Kind::Folder {
                let Some(names) = self.files.list(&path) else { return false };
                paths.extend(names.iter().map(|name| format!("{path}/{name}")));
            }
        }
        true
    }

    /// Links out of the folder, such as `../.config/x`, would lead to another
    /// place from the new one. They get the full path, before anything moves.
    fn redirect(&mut self, source: &Source, known_as: &str) {
        let mut folders = Vec::from([String::from(source.path)]);
        while let Some(folder) = folders.pop() {
            self.complete_copies(&folder);
            for name in self.files.list(&folder).unwrap_or_default() {
                let path = format!("{folder}/{name}");
                match self.files.look(&path) {
                    Ok(Some(found)) if found.kind == Kind::Folder => folders.push(path),
                    Ok(Some(found)) if found.kind == Kind::Link => {
                        let Some(rest) = self.files.target(&path).and_then(|to| names::leaves(&to, &folder, source.path)) else { continue };
                        let copy = format!("{path}{COPY}");
                        // Without it the old link stays, which is not worth a message.
                        if self.files.link(&format!("{known_as}{rest}"), &copy, found.owner) && self.files.remove(&path) {
                            let _ = self.files.rename(&copy, &path);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Gives a file with two names a content of its own, at its old place.
    pub(crate) fn separate(&self, path: &str) -> bool {
        let copy = format!("{path}{COPY}");
        if matches!(self.files.look(&copy), Ok(Some(_))) && !self.files.remove(&copy) {
            return false;
        }
        if !self.files.copy(path, &copy) {
            self.files.remove(&copy);
            return false;
        }
        self.files.remove(path) && self.files.rename(&copy, path).is_ok()
    }

    /// Goes on with what `separate` had begun. The file goes only after its
    /// copy is complete: without the file, the copy is the file.
    pub(crate) fn complete_copies(&self, folder: &str) {
        for name in self.files.list(folder).unwrap_or_default() {
            let Some(plain) = name.strip_suffix(COPY).filter(|plain| !plain.is_empty()) else { continue };
            let (copy, path) = (format!("{folder}/{name}"), format!("{folder}/{plain}"));
            match self.files.look(&path) {
                Ok(None) => drop(self.files.rename(&copy, &path)),
                Ok(Some(_)) => drop(self.files.remove(&copy)),
                Err(()) => {}
            }
        }
    }
}
