//! All accounts shared one Windows profile. What programs keep there besides
//! the six folders, above all in `AppData`, goes to the account that uses them.
use crate::{owners::{Belongs, Heir}, Files, Kind, Mover, Owners, Person, Source, MINE};
use alloc::{format, string::String, vec::Vec};
use libuserdirs::{windows, FOLDERS};

/// These only sort others and are part of every profile. What is directly in
/// one of them belongs together, usually as the folder of one program.
const SORTING: [&str; 17] = [
    "", "/AppData", "/AppData/Local", "/AppData/LocalLow", "/AppData/Roaming", "/AppData/Local/Microsoft",
    "/AppData/Local/Microsoft/Windows", "/AppData/Local/Packages", "/AppData/Local/Programs", "/AppData/LocalLow/Microsoft",
    "/AppData/Roaming/Microsoft", "/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch", "/AppData/Roaming/Microsoft/Windows",
    "/AppData/Roaming/Microsoft/Windows/SendTo", "/AppData/Roaming/Microsoft/Windows/Start Menu",
    "/AppData/Roaming/Microsoft/Windows/Start Menu/Programs", "/Saved Games",
];
/// Shortcuts that setup programs put on the desktop, see `libwxecore::profile`.
/// The desktop itself is the one of anyOS and shows them as applications.
const SHORTCUTS: &str = "/AppData/Roaming/Microsoft/Windows/Desktop";
/// Of the account for setup programs and services, which goes on using it.
const STAYS: &str = "/AppData/Local/Temp";

fn sorting(inside: &str) -> bool {
    SORTING.iter().any(|name| name.eq_ignore_ascii_case(inside))
}

impl<F: Files> Mover<'_, F> {
    pub(crate) fn profile(&mut self, drive: &str, people: &[Person], strangers: bool) {
        let old = format!("{drive}{}", windows::FORMER);
        if !matches!(self.files.look(&old), Ok(Some(found)) if found.kind == Kind::Folder) {
            return;
        }
        let homes: Vec<(u16, String)> = people.iter().map(|person| (person.account.uid(), format!("{drive}{}", person.account.home()))).collect();
        let heirs: Vec<Heir> = homes.iter().map(|(owner, home)| Heir { home, owner: *owner }).collect();
        // Setup programs ran as a user of their own. What only they have made
        // belongs to the one who uses the computer, or to the administrator.
        let normal: Vec<&Heir> = heirs.iter().filter(|heir| heir.owner != 0).collect();
        let Some(rest) = (if let [one] = normal[..] { Some(one) } else { heirs.iter().find(|heir| heir.owner == 0) }) else { return };
        let owners = Owners::Programs { heirs: &heirs, rest: *rest };

        let source = Source { path: &old, to: "", tag: "Windows", owners, strangers };
        let desktop = format!("{old}/Desktop");
        for name in self.files.list(&desktop).unwrap_or_default() {
            let ending = name.len().checked_sub(4).and_then(|at| name.get(at..));
            if ending.is_some_and(|ending| ending.eq_ignore_ascii_case(".lnk")) {
                self.program(&source, &desktop, SHORTCUTS, &name);
            }
        }
        let mut folders = Vec::from([String::new()]);
        while let Some(inside) = folders.pop() {
            let folder = format!("{old}{inside}");
            let Some(names) = self.files.list(&folder) else {
                self.leave(&folder);
                continue;
            };
            self.complete_copies(&folder);
            for name in names {
                let path = format!("{inside}/{name}");
                let ours = inside.is_empty() && FOLDERS.iter().any(|folder| folder.eq_ignore_ascii_case(&name));
                if ours || name.eq_ignore_ascii_case("desktop.ini") || path.eq_ignore_ascii_case(STAYS) {
                    continue;
                }
                let full = format!("{old}{path}");
                match self.files.look(&full) {
                    Ok(Some(found)) if found.kind == Kind::Folder && sorting(&path) => folders.push(path),
                    // Part of every profile as well, and nobody misses it.
                    Ok(Some(found)) if found.kind == Kind::Folder && self.unused(&full) => {}
                    Ok(Some(_)) => self.program(&source, &folder, &inside, &name),
                    _ => self.leave(&full),
                }
            }
        }
    }

    /// Only empty folders, which no user has made.
    fn unused(&self, path: &str) -> bool {
        let mut folders = Vec::from([String::from(path)]);
        while let Some(folder) = folders.pop() {
            let Some(names) = self.files.list(&folder) else { return false };
            for path in names.iter().map(|name| format!("{folder}/{name}")).chain([folder.clone()]) {
                match self.files.look(&path) {
                    Ok(Some(found)) if found.kind == Kind::Folder && matches!(found.owner, 0 | SETUP) => {
                        if path != folder {
                            folders.push(path);
                        }
                    }
                    _ => return false,
                }
            }
        }
        true
    }

    fn program(&mut self, source: &Source, from: &str, inside: &str, name: &str) {
        if let Owners::Programs { heirs, .. } = source.owners {
            for heir in heirs {
                // A folder that somebody else has made is refused later on.
                if matches!(self.files.look(heir.home), Ok(None)) {
                    self.files.make(heir.home, heir.owner, MINE);
                }
            }
        }
        let path = format!("{from}/{name}");
        if !source.strangers && !self.used(source.owners, &path) {
            return;
        }
        if source.owners.of_tree(self.files, &path) == Ok(Belongs::Several) && !self.settle(source.owners, &path) {
            return self.leave(&path);
        }
        self.single(source, from, inside, name);
    }

    /// Whether an account has a file in it.
    fn used(&self, owners: Owners, path: &str) -> bool {
        let Owners::Programs { heirs, .. } = owners else { return true };
        let mut paths = Vec::from([String::from(path)]);
        while let Some(path) = paths.pop() {
            match self.files.look(&path) {
                // The system makes the folders of every profile.
                Ok(Some(found)) if found.kind == Kind::Folder =>
                    paths.extend(self.files.list(&path).unwrap_or_default().iter().map(|name| format!("{path}/{name}"))),
                Ok(Some(found)) if heirs.iter().any(|heir| heir.owner == found.owner) => return true,
                _ => {}
            }
        }
        false
    }

    /// Several accounts share the folder. What belongs to nobody gets its owner
    /// before the first file moves: afterwards, fewer accounts would be there
    /// and the answer another one.
    fn settle(&self, owners: Owners, path: &str) -> bool {
        let mut folders = Vec::from([String::from(path)]);
        while let Some(folder) = folders.pop() {
            let Some(names) = self.files.list(&folder) else { return false };
            for path in names.iter().map(|name| format!("{folder}/{name}")) {
                let Ok(Some(found)) = self.files.look(&path) else { return false };
                let owner = owners.of(found.owner).map_or(found.owner, |heir| heir.owner);
                if owner != found.owner && !self.files.set_owner(&path, owner) {
                    return false;
                }
                if found.kind == Kind::Folder {
                    folders.push(path);
                }
            }
        }
        true
    }
}

/// The user as whom setup programs run.
const SETUP: u16 = 900;
