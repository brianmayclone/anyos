//! Closes the folders of a user and sets aside what other accounts have put there.
//!
//! The system creates folders that are open to all. Earlier versions left them
//! so, which matters for the administrator: other accounts could reach
//! [`ROOT_HOME`].
//!
//! The rights of a path are set without following a link at its end, but links
//! before that are followed. So everything goes from the outside to the inside:
//! a folder is only touched when nobody else can replace a part of the way to it.
use super::{judge, replaceable, stick, Found, Judgement, MINE, PASS, UNCHECKED};
use alloc::{format, string::String, vec::Vec};

/// Every home folder of macOS has these. Many programs make only their own
/// folder in them and give up when that fails.
const FOLDERS: [&str; 6] =
    ["Library", "Library/Application Support", "Library/Caches", "Library/Preferences", "Library/Logs", OWN];
/// What MXE itself keeps.
pub const OWN: &str = "Library/Caches/org.anyos.mxe";
/// The home folder of the administrator is `/`, MXE uses this one instead.
pub const ROOT_HOME: &str = "/Users/root";
const ASIDE: &str = "From other accounts";
/// The system takes no path that is much longer.
const DEEPEST: usize = 1000;
/// So that a number fits before it.
const LONGEST_NAME: usize = 200;

/// Texts of the window, too. The path follows after a colon.
const UNPROTECTED: &str = "other accounts can change this folder and it cannot be protected";
const IMMOVABLE: &str = "this belongs to another account and cannot be moved away";

/// None of them follows a link at the end of a path.
pub trait Files {
    fn look(&self, path: &str) -> Option<Found>;
    /// The names in a folder, `None` if it cannot be read. Names that are too
    /// long can be cut or empty.
    fn list(&self, folder: &str) -> Option<Vec<String>>;
    fn make(&self, folder: &str) -> bool;
    fn set_mode(&self, path: &str, mode: u16) -> bool;
    fn rename(&self, from: &str, to: &str) -> bool;
}

#[derive(Default)]
pub struct Outcome {
    /// Other accounts could reach the folders until now.
    pub exposed: bool,
    /// What belonged to others, and where it is now.
    pub moved: Vec<(String, String)>,
    /// What could not be looked at. The next start tries it again.
    pub unchecked: Vec<String>,
}

/// Whether nobody else can replace a part of the way to `path`.
fn safe_way(files: &impl Files, path: &str, user: u16) -> bool {
    let Some(rest) = path.strip_prefix('/') else { return false };
    if rest.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return false;
    }
    path.match_indices('/').skip(1).all(|(at, _)| {
        files.look(&path[..at]).is_some_and(|f| f.folder && (f.owner == user || f.owner == 0) && !replaceable(f.mode))
    })
}

pub struct Keeper<'a, F> {
    files: &'a F,
    home: &'a str,
    user: u16,
    outcome: Outcome,
    /// Number for the next thing that is set aside.
    next: u32,
}

impl<'a, F: Files> Keeper<'a, F> {
    pub fn new(files: &'a F, home: &'a str, user: u16) -> Self {
        Keeper { files, home, user, outcome: Outcome::default(), next: 1 }
    }

    /// The folder exists afterwards and nobody else can change it.
    pub fn close(&mut self, path: &str) -> Result<(), String> {
        self.close_as(path, MINE)
    }

    fn close_as(&mut self, path: &str, goal: u16) -> Result<(), String> {
        // It is looked at after each change: a new folder is open to all until
        // its rights are set, and another start may do the same at this moment.
        for _ in 0..8 {
            let Some(found) = self.files.look(path) else {
                if self.files.make(path) {
                    // Whatever rights the system gives: others need not even read it.
                    self.files.set_mode(path, goal);
                } else if self.files.look(path).is_none() {
                    // No space, or a medium that cannot be written. The program will tell.
                    return Ok(());
                }
                continue;
            };
            let judgement = judge(found, self.user);
            if judgement == Judgement::Foreign {
                self.set_aside(path)?;
                continue;
            }
            let mark = found.folder && found.owner == self.user && (goal == UNCHECKED || found.mode == UNCHECKED);
            if found.mode == goal || judgement == Judgement::Fine && !mark {
                return Ok(());
            }
            if !self.files.set_mode(path, goal) {
                break;
            }
        }
        Err(format!("{UNPROTECTED}: {path}"))
    }

    /// A folder for things of other accounts, where no program looks.
    fn aside(&self, path: &str) -> Option<String> {
        // The home folder itself can only be moved beside its place.
        let start = if path == self.home { format!("{} - {ASIDE}", self.home) } else { format!("{}/{ASIDE}", self.home) };
        (1..100).map(|n| if n == 1 { start.clone() } else { format!("{start} {n}") }).find(|folder| {
            if self.files.look(folder).is_none() {
                self.files.make(folder);
                self.files.set_mode(folder, MINE);
            }
            // Somebody else could have made one with this name.
            self.files.look(folder).is_some_and(|f| f.folder && f.owner == self.user && f.mode == MINE)
        })
    }

    fn set_aside(&mut self, path: &str) -> Result<(), String> {
        let failed = || format!("{IMMOVABLE}: {path}");
        let folder = self.aside(path).ok_or_else(failed)?;
        let name = path.rsplit('/').next().unwrap_or("");
        let end = (0..=name.len().min(LONGEST_NAME)).rev().find(|&at| name.is_char_boundary(at)).unwrap_or(0);
        let target = loop {
            let target = format!("{folder}/{} {}", self.next, &name[..end]);
            self.next += 1;
            if self.files.look(&target).is_none() {
                break target;
            }
        };
        if self.files.rename(path, &target) {
            self.outcome.moved.push((path.into(), target));
        } else if self.files.look(path).is_some() {
            return Err(failed());
        }
        Ok(())
    }

    /// Everything below a folder that others could change. It is closed already,
    /// so nothing new can appear. Links are looked at themselves, never followed.
    fn sweep(&mut self, top: &str) -> Result<(), String> {
        let mut folders = Vec::from([String::from(top)]);
        while let Some(folder) = folders.pop() {
            let Some(names) = self.files.list(&folder) else {
                if self.files.look(&folder).is_some() {
                    self.outcome.unchecked.push(folder);
                }
                continue;
            };
            let mut unclear = false;
            for (at, name) in names.iter().enumerate() {
                if matches!(name.as_str(), "." | "..") {
                    continue;
                }
                // Two long names can be the same when their ends are cut.
                if name.is_empty() || name.len() > LONGEST_NAME && names[..at].contains(name) {
                    unclear = true;
                    continue;
                }
                let path = format!("{folder}/{name}");
                let Some(found) = self.files.look(&path) else {
                    // Gone in the meantime, or a name that did not fit.
                    unclear |= self.files.list(&folder).is_none_or(|now| now.contains(name));
                    continue;
                };
                // The files of the administrator, which Linux programs share.
                if folder == ROOT_HOME && found.owner == libuserdirs::LINUX_ADMIN && libuserdirs::FOLDERS.contains(&name.as_str()) {
                    continue;
                }
                let judgement = judge(found, self.user);
                if judgement == Judgement::Foreign {
                    self.set_aside(&path)?;
                    continue;
                }
                if judgement == Judgement::Open {
                    self.close(&path)?;
                }
                if !found.folder || folder == self.home && name.starts_with(ASIDE) {
                    continue;
                }
                if path.len() < DEEPEST {
                    folders.push(path);
                } else {
                    self.outcome.unchecked.push(path);
                }
            }
            if unclear {
                self.outcome.unchecked.push(folder);
            }
        }
        Ok(())
    }
}

/// The folder for the settings of the user, from what `HOME` says. The
/// administrator does not use a folder that somebody else could replace or owns:
/// that account could give programs settings that then work with all rights.
pub fn home(files: &impl Files, wanted: Option<String>, user_name: &str, user: u16) -> String {
    let own = || format!("/Users/{user_name}");
    // The home folder of root is `/`. macOS programs need another one: settings of
    // a user and those of all users would be the same files in `/Library`.
    let Some(home) = wanted.filter(|h| h != "/") else { return own() };
    let foreign = || files.look(&home).is_some_and(|f| !f.folder || judge(f, user) == Judgement::Foreign);
    if user == 0 && (!safe_way(files, &home, user) || foreign()) { own() } else { home }
}

/// Creates what is missing and closes what others could change.
pub fn prepare(files: &impl Files, home: &str, user: u16) -> Result<Outcome, String> {
    let mut keeper = Keeper::new(files, home, user);
    let folders = FOLDERS.map(|f| format!("{home}/{f}"));
    let before = files.look(home);
    let changeable = |f: Found| f.folder && replaceable(f.mode);
    if user != 0 && (before.is_some_and(|f| f.owner != user) || !safe_way(files, home, user)) {
        // Not a folder of this account alone. Its rights are not for MXE to change.
        for folder in &folders {
            if files.look(folder).is_none() && files.make(folder) {
                files.set_mode(folder, MINE);
            }
        }
        return Ok(keeper.outcome);
    }
    // The system looks after the folders of accounts, but not after this one of
    // the administrator, which only MXE uses. `HOME` can also name a folder that
    // is open on purpose. That one stays open, but `Library` in it must not be
    // replaced.
    let whole = home == ROOT_HOME || before.is_none();
    let top = if whole { home } else { &folders[0] };
    let goal = if top == ROOT_HOME { PASS } else { MINE };
    let suspect = [top].into_iter().chain(folders.iter().map(|f| f.as_str())).filter_map(|path| files.look(path))
        .any(|f| judge(f, user) != Judgement::Fine || f.mode == UNCHECKED);
    let unfinished = files.look(top).is_some_and(|f| f.mode == UNCHECKED);
    let reachable = home == ROOT_HOME || unfinished || before.is_some_and(|f| f.mode & 0x0FF != 0);
    if let Some(found) = before.filter(|f| !whole && changeable(*f)) {
        files.set_mode(home, stick(found.mode));
        if files.look(home).is_none_or(changeable) {
            return Err(format!("{UNPROTECTED}: {home}"));
        }
    }
    if suspect && reachable {
        keeper.outcome.exposed = !unfinished;
        // From here on nobody else gets in.
        keeper.close_as(top, UNCHECKED)?;
        if files.look(top).is_some_and(|f| f.folder) {
            keeper.sweep(top)?;
        }
    } else {
        keeper.close_as(top, goal)?;
    }
    for folder in folders.iter().filter(|f| *f != top) {
        keeper.close(folder)?;
    }
    if keeper.outcome.unchecked.is_empty() {
        keeper.close_as(top, goal)?;
    }
    Ok(keeper.outcome)
}
