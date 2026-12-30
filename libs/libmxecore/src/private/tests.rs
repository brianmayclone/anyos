use super::*;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use core::cell::RefCell;

fn folder(owner: u16, mode: u16) -> Found {
    Found { folder: true, owner, mode }
}

#[test]
fn open_folders_of_the_user_are_closed() {
    // What the kernel gives a new folder, and 0775 and 0777 of a Mac program.
    for mode in [0xFFF, 0xF33, 0xF0F, 0xF02, 0xFBB] {
        assert_eq!(judge(folder(0, mode), 0), Judgement::Open, "{mode:x}");
        assert_eq!(judge(folder(1000, mode), 1000), Judgement::Open, "{mode:x}");
    }
    for mode in [MINE, 0xF11, 0xF01] {
        assert_eq!(judge(folder(1000, mode), 1000), Judgement::Fine, "{mode:x}");
    }
}

#[test]
fn nothing_of_another_account_is_taken_over() {
    for mode in [0xFFF, MINE] {
        assert_eq!(judge(folder(1001, mode), 1000), Judgement::Foreign);
        assert_eq!(judge(folder(1000, mode), 0), Judgement::Foreign);
        assert_eq!(judge(Found { folder: false, owner: 1000, mode }, 0), Judgement::Foreign);
    }
    assert_eq!(judge(folder(0, 0xFFF), 1000), Judgement::Fine);
    assert_eq!(judge(Found { folder: false, owner: 0, mode: 0xFFF }, 0), Judgement::Fine);
}

#[test]
fn a_sticky_folder_keeps_its_other_rights() {
    assert_eq!(stick(0xFFF), 0xFFBB);
    assert_eq!(stick(0xF11), 0xFC00 | 0x311);
    assert_eq!(stick(0xFBBB), 0xFFBB);
    assert!(replaceable(0xFFF) && replaceable(0xFBBB));
    assert!(!replaceable(0xFFBB) && !replaceable(0xF11) && !replaceable(UNCHECKED));
}

const ROOT: u16 = 0;
const OTHER: u16 = 1000;

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Folder,
    File,
    Link(&'static str),
}

/// A volume in memory. Links on the way are followed, one at the end is not, as
/// the system does it.
struct Disk {
    all: RefCell<BTreeMap<String, (Kind, u16, u16)>>,
    user: u16,
    /// Folders that cannot be read, and the longest path that works.
    broken: Vec<&'static str>,
    longest: usize,
    /// Before each step the other account puts links where its rights allow it.
    attacked: Vec<&'static str>,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

impl Disk {
    fn new(user: u16, list: &[(&str, u16, u16)]) -> Disk {
        let disk = Disk { all: Default::default(), user, broken: Vec::new(), longest: 1023, attacked: Vec::new() };
        for (path, owner, mode) in [("/Users", ROOT, 0xF11), ("/System", ROOT, 0xF11), ("/System/Caches", ROOT, 0xF11)].iter().chain(list) {
            let kind = if path.contains('.') { Kind::File } else { Kind::Folder };
            disk.all.borrow_mut().insert((*path).into(), (kind, *owner, *mode));
        }
        disk
    }

    fn real(&self, path: &str) -> String {
        let mut done = String::new();
        let mut parts = path.split('/').skip(1).peekable();
        while let Some(part) = parts.next() {
            done = format!("{done}/{part}");
            if parts.peek().is_some() {
                if let Some((Kind::Link(to), ..)) = self.all.borrow().get(&done) {
                    done = (*to).into();
                }
            }
        }
        done
    }

    fn get(&self, path: &str) -> Option<(Kind, u16, u16)> {
        self.all.borrow().get(path).cloned()
    }

    /// Whether the other account gets as far as this folder and may change it.
    fn lets_in(&self, folder: &str, owner: u16) -> bool {
        let mut at = folder;
        while !at.is_empty() {
            match self.get(at) {
                Some((Kind::Folder, uid, mode)) if uid == OTHER || mode & 0xF != 0 => at = parent(at),
                _ => return false,
            }
        }
        self.get(folder).is_some_and(|(_, uid, mode)| uid == OTHER || mode & 0xE != 0 && (owner == OTHER || replaceable(mode)))
    }

    fn attack(&self) {
        for path in &self.attacked {
            let owner = self.get(path).map_or(OTHER, |(_, owner, _)| owner);
            if self.lets_in(parent(path), owner) {
                let below = format!("{path}/");
                let mut all = self.all.borrow_mut();
                all.retain(|p, _| !p.starts_with(&below));
                all.insert((*path).into(), (Kind::Link("/System"), OTHER, 0xFFF));
            }
        }
    }
}

impl Files for Disk {
    fn look(&self, path: &str) -> Option<Found> {
        self.attack();
        if path.len() > self.longest {
            return None;
        }
        self.get(&self.real(path)).map(|(kind, owner, mode)| Found { folder: kind == Kind::Folder, owner, mode })
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        self.attack();
        if self.broken.contains(&folder) {
            return None;
        }
        let below = format!("{}/", self.real(folder));
        // Like the system, which cuts long names.
        Some(self.all.borrow().keys().filter_map(|p| p.strip_prefix(&below)).filter(|p| !p.contains('/'))
            .map(|p| p.chars().take(255).collect()).collect())
    }

    fn make(&self, folder: &str) -> bool {
        self.attack();
        let path = self.real(folder);
        let new = self.get(&path).is_none();
        if new {
            // Where only the owner may delete something, others may only read it.
            let open = self.get(parent(&path)).is_none_or(|(_, _, mode)| replaceable(mode) || mode == MINE);
            self.all.borrow_mut().insert(path, (Kind::Folder, self.user, if open { 0xFFF } else { 0xF11 }));
        }
        new
    }

    fn set_mode(&self, path: &str, mode: u16) -> bool {
        self.attack();
        let path = self.real(path);
        match self.all.borrow_mut().get_mut(&path) {
            Some(entry) if self.user == ROOT || entry.1 == self.user => {
                entry.2 = mode;
                true
            }
            _ => false,
        }
    }

    fn rename(&self, from: &str, to: &str) -> bool {
        self.attack();
        let (from, to) = (self.real(from), self.real(to));
        if to.rsplit('/').next().unwrap().chars().count() > 255 {
            return false;
        }
        let mut all = self.all.borrow_mut();
        let Some(entry) = all.remove(&from) else { return false };
        all.insert(to.clone(), entry);
        let below = format!("{from}/");
        let inside: Vec<String> = all.keys().filter(|p| p.starts_with(&below)).cloned().collect();
        for path in inside {
            let entry = all.remove(&path).unwrap();
            all.insert(format!("{to}/{}", &path[below.len()..]), entry);
        }
        true
    }
}

const OLD: [(&str, u16, u16); 4] = [
    ("/Users/root", ROOT, 0xFFF), ("/Users/root/Library", ROOT, 0xFFF), ("/Users/root/Library/Caches", ROOT, 0xFFF),
    ("/Users/root/Library/Preferences", ROOT, 0xFFF),
];

fn mode(disk: &Disk, path: &str) -> u16 {
    disk.get(path).unwrap_or_else(|| panic!("{path} is missing")).2
}

#[test]
fn the_documents_of_the_administrator_stay() {
    let disk = Disk::new(ROOT, &OLD);
    for (path, owner) in [("/Users/root/Documents", 59999), ("/Users/root/Documents/a", 59999), ("/Users/root/Other", 59999), ("/Users/root/Music", OTHER)] {
        disk.all.borrow_mut().insert(path.into(), (Kind::Folder, owner, MINE));
    }
    let moved = prepare(&disk, ROOT_HOME, ROOT).unwrap().moved;
    let mut moved: Vec<_> = moved.iter().map(|(from, _)| from.as_str()).collect();
    moved.sort();
    assert_eq!(moved, ["/Users/root/Music", "/Users/root/Other"]);
    assert!(disk.all.borrow().contains_key("/Users/root/Documents/a"));
}

#[test]
fn an_old_folder_of_the_administrator_is_closed_and_cleaned() {
    let disk = Disk::new(ROOT, &OLD);
    for (path, kind) in [("/Users/root/Library/Agents", Kind::Folder), ("/Users/root/Library/Agents/a.plist", Kind::File),
                         ("/Users/root/Library/Fonts", Kind::Link("/System")), ("/Users/root/From other accounts", Kind::Folder)] {
        disk.all.borrow_mut().insert(path.into(), (kind, OTHER, 0xFFF));
    }
    let long = format!("/Users/root/Library/{}", "x".repeat(255));
    disk.all.borrow_mut().insert(long.clone(), (Kind::File, OTHER, 0xFFF));
    let found = prepare(&disk, ROOT_HOME, ROOT).unwrap();
    assert!(found.exposed && found.unchecked.is_empty());
    assert_eq!(found.moved.len(), 4, "{:?}", found.moved);
    for (path, ..) in OLD {
        assert_eq!(mode(&disk, path), if path == ROOT_HOME { PASS } else { MINE });
    }
    // Nothing of the other account is left where programs look, and nothing is lost.
    let all = disk.all.borrow();
    let theirs: Vec<_> = all.iter().filter(|(_, v)| v.1 == OTHER).map(|(p, _)| p.clone()).collect();
    assert_eq!(theirs.len(), 5);
    assert!(theirs.iter().all(|p| p.starts_with("/Users/root/From other accounts")), "{theirs:?}");
    assert_eq!(all["/Users/root/From other accounts"].1, ROOT);
    drop(all);
    let again = prepare(&disk, ROOT_HOME, ROOT).unwrap();
    assert!(!again.exposed && again.moved.is_empty());
}

#[test]
fn what_cannot_be_looked_at_is_told_at_every_start() {
    let deep = format!("/Users/root/Library/{}", "d".repeat(200));
    let long = format!("/Users/root/Library/Caches/{}", "\u{6f22}".repeat(300));
    for case in 0..3 {
        let mut disk = Disk::new(ROOT, &OLD);
        let wanted = match case {
            0 => {
                disk.broken.push("/Users/root/Library/Preferences");
                "/Users/root/Library/Preferences"
            }
            1 => {
                let mut path = deep.clone();
                for _ in 0..5 {
                    disk.all.borrow_mut().insert(path.clone(), (Kind::Folder, ROOT, 0xFFF));
                    path = format!("{path}/{}", "e".repeat(200));
                }
                "/Users/root/Library/ddd"
            }
            _ => {
                disk.all.borrow_mut().insert(long.clone(), (Kind::File, OTHER, 0xFFF));
                "/Users/root/Library/Caches"
            }
        };
        for _ in 0..2 {
            let found = prepare(&disk, ROOT_HOME, ROOT).unwrap();
            assert_eq!(found.unchecked.len(), 1, "case {case}");
            assert!(found.unchecked[0].starts_with(wanted), "case {case}: {:?}", found.unchecked);
            // Closed, but not done.
            assert_eq!(mode(&disk, ROOT_HOME), UNCHECKED);
        }
        // As soon as it works, the rest is done.
        disk.broken.clear();
        disk.all.borrow_mut().retain(|p, _| p.len() < 200);
        assert!(prepare(&disk, ROOT_HOME, ROOT).unwrap().unchecked.is_empty());
        assert_eq!(mode(&disk, ROOT_HOME), PASS);
    }
}

#[test]
fn a_start_that_was_interrupted_is_finished_by_the_next_one() {
    let disk = Disk::new(ROOT, &[("/Users/root", ROOT, UNCHECKED), ("/Users/root/Library", ROOT, MINE), ("/Users/root/Library/a.plist", OTHER, 0xFFF)]);
    assert_eq!(prepare(&disk, ROOT_HOME, ROOT).unwrap().moved.len(), 1);
    assert_eq!(mode(&disk, ROOT_HOME), PASS);
}

#[test]
fn links_that_appear_in_between_lead_nowhere() {
    let attacked = ["/Users/root", "/Users/root/Library", "/Users/root/Library/Caches", "/Users/root/Library/Preferences",
                    "/Users/root/Library/Logs", "/Users/root/From other accounts", "/Users/Shared/Library", "/Users/Shared/Library/Caches",
                    "/Users/Shared/From other accounts", "/Users/open/home", "/Users/open/home/Library"];
    for shared in [0xFFF, 0xFFBB] {
        for wanted in [None, Some("/Users/Shared"), Some("/Users/open/home"), Some("/Users/open/../root")] {
            let mut disk = Disk::new(ROOT, &OLD);
            for (path, mode) in [("/Users/Shared", shared), ("/Users/open", 0xFFF), ("/Users/open/home", 0xFFF)] {
                disk.all.borrow_mut().insert(path.into(), (Kind::Folder, ROOT, mode));
            }
            disk.attacked = attacked.to_vec();
            let home = home(&disk, wanted.map(String::from), "root", ROOT);
            assert_eq!(home == "/Users/Shared", wanted == Some("/Users/Shared"), "{home}");
            assert!(home == "/Users/Shared" || home == ROOT_HOME, "{home}");
            // Who is always faster can keep a program from starting there, but no more.
            let done = prepare(&disk, &home, ROOT).map(|_| ());
            assert!(done.is_ok() || home != ROOT_HOME, "{done:?}");
            assert_eq!((mode(&disk, "/System"), mode(&disk, "/System/Caches")), (0xF11, 0xF11), "{wanted:?}");
            assert_eq!(disk.get("/System/Preferences"), None);
            if done.is_ok() {
                assert_eq!(disk.get(&format!("{home}/Library")), Some((Kind::Folder, ROOT, MINE)), "{wanted:?}");
            }
        }
    }
}

#[test]
fn a_user_keeps_what_others_may_read_and_a_foreign_folder_as_it_is() {
    let disk = Disk::new(OTHER, &[("/Users/a", OTHER, MINE), ("/Users/a/Library", OTHER, 0xF11), ("/Users/b", 1001, 0xFFF)]);
    assert!(!prepare(&disk, "/Users/a", OTHER).unwrap().exposed);
    assert_eq!(mode(&disk, "/Users/a/Library"), 0xF11);
    assert_eq!(mode(&disk, "/Users/a/Library/Caches/org.anyos.mxe"), MINE);
    prepare(&disk, "/Users/b", OTHER).unwrap();
    assert_eq!(mode(&disk, "/Users/b"), 0xFFF);
}

#[test]
fn new_folders_are_private_also_where_all_accounts_meet() {
    let disk = Disk::new(OTHER, &[("/Users/Shared", ROOT, 0xFFBB), ("/Users/Shared/me", OTHER, 0xF11)]);
    prepare(&disk, "/Users/Shared/me", OTHER).unwrap();
    assert_eq!(mode(&disk, "/Users/Shared/me/Library"), MINE);
    let disk = Disk::new(ROOT, &[("/Users/Shared", ROOT, 0xFFBB)]);
    prepare(&disk, "/Users/Shared", ROOT).unwrap();
    assert_eq!(mode(&disk, "/Users/Shared/Library"), MINE);
    assert_eq!(mode(&disk, "/Users/Shared"), 0xFFBB);
}
