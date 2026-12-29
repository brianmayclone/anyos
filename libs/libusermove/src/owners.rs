//! Who gets a file that lies in a folder of several accounts.
use crate::{Files, Kind};
use alloc::{format, string::String, vec::Vec};
use libuserdirs::{Account, ROOT_HOME};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub account: Account,
}

impl Person {
    /// Whether files of this user belong to the account.
    fn is(&self, uid: u16) -> bool {
        uid == self.account.uid() || uid == self.account.owner()
    }

    pub(crate) fn heir(&self) -> Heir<'_> {
        Heir { home: self.account.home(), owner: self.account.owner() }
    }
}

/// Who gets something: the home folder, and the owner it has there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Heir<'a> {
    pub home: &'a str,
    pub owner: u16,
}

/// Whose files are in an old folder.
#[derive(Clone, Copy)]
pub enum Owners<'a> {
    /// All of one account, whatever the owner of a single file is.
    One(&'a Person),
    /// The owner of each file decides.
    Each(&'a [Person]),
    /// Settings of the administrator, which stay with root.
    Root,
}

/// `None` is nobody with an account: setup programs, services, deleted accounts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Belongs<'a> {
    To(Option<Heir<'a>>),
    /// To several, so each part has to be looked at.
    Several,
}

impl<'a> Owners<'a> {
    pub(crate) fn of(self, uid: u16) -> Option<Heir<'a>> {
        match self {
            Owners::One(person) => Some(person.heir()),
            Owners::Each(all) => all.iter().find(|person| person.is(uid)).map(Person::heir),
            Owners::Root => (uid == 0).then_some(Heir { home: ROOT_HOME, owner: 0 }),
        }
    }

    /// Everything below `path`, which is a folder. A folder with something in
    /// it belongs to whom the content belongs. `Err` if a part cannot be read.
    pub(crate) fn of_tree(self, files: &impl Files, path: &str) -> Result<Belongs<'a>, String> {
        if let Owners::One(person) = self {
            return Ok(Belongs::To(Some(person.heir())));
        }
        let mut found: Option<Option<Heir>> = None;
        let mut folders = Vec::from([String::from(path)]);
        while let Some(folder) = folders.pop() {
            let names = files.list(&folder).ok_or_else(|| folder.clone())?;
            let empty = names.is_empty().then(|| folder.clone());
            for path in names.iter().map(|name| format!("{folder}/{name}")).chain(empty) {
                let entry = files.look(&path).ok().flatten().ok_or_else(|| path.clone())?;
                if entry.kind == Kind::Folder && path != folder {
                    folders.push(path);
                    continue;
                }
                let heir = self.of(entry.owner);
                if *found.get_or_insert(heir) != heir {
                    return Ok(Belongs::Several);
                }
            }
        }
        Ok(Belongs::To(found.flatten()))
    }
}
