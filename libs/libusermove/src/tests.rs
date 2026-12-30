use super::*;
use alloc::{borrow::ToOwned, collections::{BTreeMap, BTreeSet}, format, string::ToString, vec};
use core::cell::{Cell, RefCell};
use libuserdirs::Account;

const LINUX: &str = "/lxe/home/lxe-1000";
const WINDOWS: &str = "/wxe/Users/Default";

#[derive(Clone, Default)]
struct Node {
    folder: Option<BTreeMap<String, (String, usize)>>,
    link: Option<String>,
    text: String,
    owner: u16,
    mode: u16,
    /// Its content is shared with another file of Linux programs.
    second_name: bool,
}

/// A volume that folds case. It can lose power at every change.
struct Disk {
    nodes: RefCell<Vec<Node>>,
    /// Changes until the power fails
    power: Cell<Option<u32>>,
    refused: RefCell<Vec<String>>,
    /// Old names of the administrator lead to the new place.
    leads: Cell<bool>,
}

impl Disk {
    fn new() -> Self {
        let root = Node { folder: Some(BTreeMap::new()), ..Node::default() };
        let disk = Self { nodes: RefCell::new(vec![root]), power: Cell::new(None), refused: RefCell::default(), leads: Cell::new(false) };
        for (home, owner) in [("/Users/anna", 1000), ("/Users/bernd", 1001), ("/Users/root", 0)] {
            disk.folder(home, owner);
        }
        disk
    }

    fn dead(&self) -> bool {
        self.power.get() == Some(0)
    }

    /// False if the power is off after this change.
    fn change(&self) -> bool {
        self.power.set(self.power.get().map(|left| left - 1));
        !self.dead()
    }

    /// As the kernel does it for programs of the administrator.
    fn way(&self, path: &str) -> String {
        let nodes = self.nodes.borrow();
        let top = path.split('/').nth(1).unwrap_or("").to_lowercase();
        let there = nodes[0].folder.as_ref().unwrap().contains_key(&top);
        libuserdirs::former(path).filter(|_| !there && self.leads.get()).unwrap_or_else(|| path.into())
    }

    fn id(&self, path: &str) -> Option<usize> {
        let path = self.way(path);
        let nodes = self.nodes.borrow();
        path.split('/').skip(1).try_fold(0, |at: usize, part| {
            // Like the kernel, a link on the way is followed.
            let at = nodes[at].link.as_ref().filter(|to| to.starts_with('/')).map_or(Some(at), |to| self.id(to))?;
            Some(nodes[at].folder.as_ref()?.get(&part.to_lowercase())?.1)
        })
    }

    fn parent(&self, path: &str) -> Option<(usize, String)> {
        let path = self.way(path);
        let (parent, name) = path.rsplit_once('/')?;
        Some((if parent.is_empty() { 0 } else { self.id(parent)? }, name.into()))
    }

    fn enter(&self, path: &str, id: usize) {
        let (parent, name) = self.parent(path).unwrap();
        self.nodes.borrow_mut()[parent].folder.as_mut().unwrap().insert(name.to_lowercase(), (name, id));
    }

    fn drop_name(&self, path: &str) {
        let (parent, name) = self.parent(path).unwrap();
        self.nodes.borrow_mut()[parent].folder.as_mut().unwrap().remove(&name.to_lowercase()).unwrap();
    }

    fn add(&self, path: &str, node: Node) {
        let (parent, _) = path.rsplit_once('/').unwrap();
        if !parent.is_empty() && self.id(parent).is_none() {
            self.folder(parent, node.owner);
        }
        self.nodes.borrow_mut().push(node);
        let id = self.nodes.borrow().len() - 1;
        self.enter(path, id);
    }

    fn folder(&self, path: &str, owner: u16) {
        self.add(path, Node { folder: Some(BTreeMap::new()), owner, ..Node::default() });
    }

    /// The content is the path, so that a file can be found again.
    fn file(&self, path: &str, owner: u16) {
        self.add(path, Node { text: path.into(), owner, ..Node::default() });
    }

    /// `path: content owner` for files, `path -> target` for links and `path/` for empty folders.
    fn all(&self) -> BTreeSet<String> {
        let nodes = self.nodes.borrow();
        let mut found = BTreeSet::new();
        let mut open = vec![(String::new(), 0)];
        while let Some((path, id)) = open.pop() {
            let node = &nodes[id];
            match (&node.folder, &node.link) {
                (Some(inside), _) if inside.is_empty() => drop(found.insert(format!("{path}/"))),
                (Some(inside), _) => open.extend(inside.values().map(|(name, id)| (format!("{path}/{name}"), *id))),
                (_, Some(to)) => drop(found.insert(format!("{path} -> {to}"))),
                _ => drop(found.insert(format!("{path}: {} {}", node.text, node.owner))),
            }
        }
        found
    }

    fn contents(&self) -> Vec<String> {
        let mut all: Vec<_> = self.all().iter().filter_map(|line| Some(line.split_once(": ")?.1.to_owned())).collect();
        all.sort();
        all
    }
}

impl Files for Disk {
    fn look(&self, path: &str) -> Result<Option<Found>, ()> {
        if self.dead() {
            return Err(());
        }
        Ok(self.id(path).map(|id| {
            let node = &self.nodes.borrow()[id];
            let kind = if node.folder.is_some() { Kind::Folder } else if node.link.is_some() { Kind::Link } else { Kind::File };
            Found { kind, owner: node.owner, empty: kind == Kind::File && node.text.is_empty(), open: node.mode == 0xFFF }
        }))
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        if self.dead() {
            return None;
        }
        let folder = if folder == "/" { "" } else { folder };
        let id = if folder.is_empty() { 0 } else { self.id(folder)? };
        Some(self.nodes.borrow()[id].folder.as_ref()?.values().map(|(name, _)| name.clone()).collect())
    }

    fn make(&self, folder: &str, owner: u16, _: u16) -> bool {
        if self.dead() || self.id(folder).is_some() {
            return false;
        }
        self.folder(folder, owner);
        self.change()
    }

    fn set_owner(&self, path: &str, owner: u16) -> bool {
        if self.dead() {
            return false;
        }
        let id = self.id(path).unwrap();
        self.nodes.borrow_mut()[id].owner = owner;
        self.change()
    }

    fn set_mode(&self, path: &str, mode: u16) -> bool {
        if self.dead() {
            return false;
        }
        let id = self.id(path).unwrap();
        self.nodes.borrow_mut()[id].mode = mode;
        self.change()
    }

    fn read(&self, path: &str) -> Option<String> {
        let id = self.id(path).filter(|_| !self.dead())?;
        let node = &self.nodes.borrow()[id];
        (node.folder.is_none() && node.link.is_none()).then(|| node.text.clone())
    }

    fn write(&self, path: &str, text: &str, owner: u16) -> bool {
        if self.dead() {
            return false;
        }
        match self.id(path) {
            Some(id) => self.nodes.borrow_mut()[id].text = text.into(),
            None => self.add(path, Node { text: text.into(), owner, ..Node::default() }),
        }
        self.change()
    }

    fn replace(&self, path: &str, text: &str) -> bool {
        self.write(path, text, 0)
    }

    fn append(&self, path: &str, text: &str, _: u16) -> bool {
        let Some(id) = self.id(path).filter(|_| !self.dead()) else { return false };
        // The power can fail in the middle of a line.
        self.nodes.borrow_mut()[id].text += &text[..text.len() / 2];
        if !self.change() {
            return false;
        }
        self.nodes.borrow_mut()[id].text += &text[text.len() / 2..];
        self.change()
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), Refusal> {
        if self.dead() || self.refused.borrow().iter().any(|path| path == from) {
            return Err(Refusal::Failed);
        }
        let id = self.id(from).ok_or(Refusal::Failed)?;
        assert!(self.parent(to).is_some(), "no folder for {to}");
        assert_ne!(self.way(from).to_lowercase(), self.way(to).to_lowercase());
        match self.id(to) {
            Some(there) if there != id => return Err(Refusal::Taken),
            Some(_) => {}
            None if self.nodes.borrow()[id].second_name => return Err(Refusal::Copy),
            None => {
                self.enter(to, id);
                if !self.change() {
                    return Err(Refusal::Failed);
                }
            }
        }
        self.drop_name(from);
        self.change().then_some(()).ok_or(Refusal::Failed)
    }

    fn copy(&self, from: &str, to: &str) -> bool {
        if self.dead() {
            return false;
        }
        let node = self.nodes.borrow()[self.id(from).unwrap()].clone();
        self.add(to, Node { text: "half".into(), second_name: false, ..node.clone() });
        if !self.change() {
            return false;
        }
        let id = self.id(to).unwrap();
        self.nodes.borrow_mut()[id].text = node.text;
        self.change()
    }

    fn remove(&self, path: &str) -> bool {
        if self.dead() || self.list(path).is_some_and(|names| !names.is_empty()) {
            return false;
        }
        self.drop_name(path);
        self.change()
    }

    fn link(&self, to: &str, path: &str, owner: u16) -> bool {
        if self.dead() || self.id(path).is_some() {
            return false;
        }
        self.add(path, Node { link: Some(to.into()), owner, ..Node::default() });
        self.change()
    }
}

fn person(uid: u16, name: &str) -> Person {
    Person { account: Account::new(uid, &format!("/Users/{name}")).unwrap() }
}

fn people() -> [Person; 3] {
    [person(0, "root"), person(1000, "anna"), person(1001, "bernd")]
}

fn run(disk: &Disk) -> Outcome {
    let people = people();
    let mut mover = Mover::new(disk);
    for to in libuserdirs::FOLDERS {
        let path = format!("{LINUX}/{to}");
        mover.take(&Source { path: &path, to, tag: "Linux", owners: Owners::One(&people[1]), strangers: true });
        let path = format!("{WINDOWS}/{to}");
        mover.take(&Source { path: &path, to, tag: "Windows", owners: Owners::Each(&people), strangers: true });
    }
    mover.outcome
}

/// A bit of everything.
fn full() -> Disk {
    let disk = Disk::new();
    for (path, owner) in [
        ("/Users/anna/Documents/same.txt", 1000), ("/Users/anna/Documents/both/a.txt", 1000),
        ("/lxe/home/lxe-1000/Documents/Same.txt", 1000), ("/lxe/home/lxe-1000/Documents/both/a.txt", 1000),
        ("/lxe/home/lxe-1000/Documents/both/b.txt", 1000), ("/lxe/home/lxe-1000/Documents/deep/er/c.txt", 1000),
        ("/lxe/home/lxe-1000/Pictures/one.jpg", 1000), ("/lxe/home/lxe-1000/Pictures/two.jpg", 1000),
        ("/lxe/home/lxe-1000/.config/x", 1000),
        ("/wxe/Users/Default/Documents/same.txt", 1000), ("/wxe/Users/Default/Documents/of bernd.txt", 1001),
        ("/wxe/Users/Default/Documents/of root.txt", 0), ("/wxe/Users/Default/Documents/of setup.txt", 900),
        ("/wxe/Users/Default/Documents/of gone.txt", 1002), ("/wxe/Users/Default/Documents/mixed/anna.txt", 1000),
        ("/wxe/Users/Default/Documents/mixed/bernd.txt", 1001), ("/wxe/Users/Default/Documents/mixed/setup.txt", 900),
        ("/wxe/Users/Default/Documents/alone/bernd.txt", 1001),
    ] {
        disk.file(path, owner);
    }
    disk.folder("/lxe/home/lxe-1000/Documents/empty", 1000);
    for two in ["/lxe/home/lxe-1000/Pictures/one.jpg", "/lxe/home/lxe-1000/Documents/both/b.txt"] {
        let id = disk.id(two).unwrap();
        disk.nodes.borrow_mut()[id].second_name = true;
    }
    for (path, to) in [("deep/out", "../../.config/x"), ("deep/near", "../same.txt"), ("other", "../Pictures/two.jpg"), ("system", "/etc/passwd")] {
        disk.add(&format!("{LINUX}/Documents/{path}"), Node { link: Some(to.into()), owner: 1000, ..Node::default() });
    }
    disk
}

/// Every file is where it belongs, and nothing else is there.
fn check(disk: &Disk, when: &str) {
    let all = disk.all();
    let mut want: BTreeSet<String> = [
        "/Users/anna/Documents/same.txt: /Users/anna/Documents/same.txt 1000",
        "/Users/anna/Documents/Same (Linux).txt: /lxe/home/lxe-1000/Documents/Same.txt 1000",
        "/Users/anna/Documents/same (Windows).txt: /wxe/Users/Default/Documents/same.txt 1000",
        "/Users/anna/Documents/both/a.txt: /Users/anna/Documents/both/a.txt 1000",
        "/Users/anna/Documents/both/a (Linux).txt: /lxe/home/lxe-1000/Documents/both/a.txt 1000",
        "/Users/anna/Documents/both/b.txt: /lxe/home/lxe-1000/Documents/both/b.txt 1000",
        "/Users/anna/Documents/deep/er/c.txt: /lxe/home/lxe-1000/Documents/deep/er/c.txt 1000",
        "/Users/anna/Documents/deep/out -> ../../.config/x",
        "/Users/anna/Documents/deep/near -> ../same.txt",
        "/Users/anna/Documents/other -> ../Pictures/two.jpg",
        "/Users/anna/Documents/system -> /etc/passwd",
        "/Users/anna/Documents/empty/",
        "/Users/anna/Pictures/one.jpg: /lxe/home/lxe-1000/Pictures/one.jpg 1000",
        "/Users/anna/Pictures/two.jpg: /lxe/home/lxe-1000/Pictures/two.jpg 1000",
        "/Users/anna/Documents/mixed/anna.txt: /wxe/Users/Default/Documents/mixed/anna.txt 1000",
        "/Users/bernd/Documents/of bernd.txt: /wxe/Users/Default/Documents/of bernd.txt 1001",
        "/Users/bernd/Documents/mixed/bernd.txt: /wxe/Users/Default/Documents/mixed/bernd.txt 1001",
        "/Users/bernd/Documents/alone/bernd.txt: /wxe/Users/Default/Documents/alone/bernd.txt 1001",
        "/Users/root/Documents/of root.txt: /wxe/Users/Default/Documents/of root.txt 59999",
        "/Users/root/From other accounts/Windows/Documents/of setup.txt: /wxe/Users/Default/Documents/of setup.txt 900",
        "/Users/root/From other accounts/Windows/Documents/of gone.txt: /wxe/Users/Default/Documents/of gone.txt 1002",
        "/Users/root/From other accounts/Windows/Documents/mixed/setup.txt: /wxe/Users/Default/Documents/mixed/setup.txt 900",
        "/lxe/home/lxe-1000/.config/x: /lxe/home/lxe-1000/.config/x 1000",
        "/lxe/home/lxe-1000/Documents/", "/lxe/home/lxe-1000/Pictures/", "/wxe/Users/Default/Documents/",
    ].map(ToString::to_string).into();
    let missing: Vec<_> = want.difference(&all).cloned().collect();
    let more: Vec<_> = all.difference(&want).cloned().collect();
    want.clear();
    assert!(missing.is_empty() && more.is_empty(), "{when}\nmissing {missing:#?}\nmore {more:#?}");
}

#[test]
fn every_file_gets_to_its_owner() {
    let disk = full();
    let outcome = run(&disk);
    assert!(outcome.left.is_empty(), "{:?}", outcome.left);
    assert_eq!(outcome.aside, ["/Users/root/From other accounts/Windows/Documents"]);
    check(&disk, "at once");
    let before = disk.all();
    let again = run(&disk);
    assert_eq!((again.moved, again.left.len(), disk.all()), (0, 0, before));
}

#[test]
fn it_goes_on_after_a_power_failure_at_every_step() {
    let want = full().contents();
    let mut step = 0;
    loop {
        step += 1;
        let disk = full();
        disk.power.set(Some(step));
        run(&disk);
        let finished = !disk.dead();
        // The complete content of every file is somewhere at any time.
        let now: BTreeSet<_> = disk.contents().into_iter().map(|line| line.rsplit_once(' ').unwrap().0.to_owned()).collect();
        for line in &want {
            assert!(now.contains(line.rsplit_once(' ').unwrap().0), "step {step}: {line} is gone");
        }
        // And once more soon after it.
        for second in [1, 2, 3, 7] {
            disk.power.set(Some(second));
            run(&disk);
        }
        disk.power.set(None);
        assert!(run(&disk).left.is_empty());
        check(&disk, &format!("step {step}"));
        if finished {
            break;
        }
    }
    assert!(step > 50, "{step}");
}

#[test]
fn what_cannot_move_stays_and_is_named() {
    let disk = full();
    let stuck = format!("{LINUX}/Pictures/two.jpg");
    disk.refused.borrow_mut().push(stuck.clone());
    let outcome = run(&disk);
    assert_eq!(outcome.left, [stuck.clone()]);
    assert!(disk.id(&stuck).is_some() && disk.id("/Users/anna/Pictures/one.jpg").is_some());
    disk.refused.borrow_mut().clear();
    assert!(run(&disk).left.is_empty());
    check(&disk, "second start");
}

#[test]
fn a_link_as_old_or_new_folder_is_not_followed() {
    let disk = Disk::new();
    disk.file("/secret/a.txt", 0);
    disk.file(&format!("{LINUX}/Music/song"), 1000);
    let link = |path: &str| disk.add(path, Node { link: Some("/secret".into()), owner: 1000, ..Node::default() });
    link(&format!("{LINUX}/Documents"));
    link("/Users/anna/Music");
    let before = disk.all();
    assert_eq!(run(&disk).left, [format!("{LINUX}/Music/song")]);
    assert_eq!(disk.all(), before);
}

#[test]
fn an_account_without_a_folder_keeps_its_files_at_the_old_place() {
    let disk = Disk::new();
    disk.drop_name("/Users/anna");
    disk.file(&format!("{LINUX}/Documents/a"), 1000);
    let before = disk.all();
    assert_eq!(run(&disk).left.len(), 1);
    assert_eq!(disk.all(), before);
}

#[test]
fn other_names_keep_their_ending_and_fit() {
    for (name, first, third) in [
        ("a.txt", "a (Linux).txt", "a (Linux 3).txt"),
        (".hidden", ".hidden (Linux)", ".hidden (Linux 3)"),
        ("Dr. No and more", "Dr. No and more (Linux)", "Dr. No and more (Linux 3)"),
        ("plain", "plain (Linux)", "plain (Linux 3)"),
    ] {
        assert_eq!((names::other(name, "Linux", 1).as_str(), names::other(name, "Linux", 3).as_str()), (first, third));
    }
    for long in ["x".repeat(251) + ".txt", "\u{1f600}".repeat(127), "\u{1f600}".repeat(125) + "a.txt"] {
        let other = names::other(&long, "Windows", 12);
        assert!(other.encode_utf16().count() <= 255 && other.contains(" (Windows 12)"), "{other}");
    }
}

mod everywhere;

/// Since the update an app has an empty file for each of its files here, and
/// empty folders. This runs at every start, and they are no files to move.
#[test]
fn what_stands_for_the_files_of_an_app_stays() {
    let disk = Disk::new();
    let media = "/lxe/home/axe-1000/org.app/media";
    let text = |path: &str, text: &str| disk.add(path, Node { text: text.into(), owner: 1000, ..Node::default() });
    text("/Users/anna/.axe-store/apps/org.app.conf", "title=App\n");
    text("/Users/anna/.axe-store/apps/org.app.files", "AXE-FILES-1\n0/Pictures/a.jpg\tPictures/App/a.jpg\ndownloads/7-b\tDownloads/App/7-b\n");
    text("/Users/anna/Pictures/App/a.jpg", "photo");
    text("/Users/anna/Downloads/App/7-b", "file");
    text(&format!("{media}/0/Pictures/a.jpg"), "");
    text(&format!("{media}/downloads/7-b"), "");
    disk.folder(&format!("{media}/0/Pictures/Camera"), 1000);
    let before = disk.all();
    let mut mover = Mover::new(&disk);
    mover.android("/lxe", &person(1000, "anna"));
    assert_eq!((mover.outcome.moved, mover.outcome.left, disk.all()), (0, vec![], before));
}
