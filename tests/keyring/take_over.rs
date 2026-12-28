//! rustc --edition 2021 --test tests/keyring/take_over.rs
//! The records of an app move to its new identifier, whenever the power fails
//! and whichever step the disk refuses.
extern crate alloc;
#[path = "../../system/daemons/keyringd/src/take_over.rs"]
mod take_over;
use std::collections::BTreeMap;
use take_over::{take_over, Folders};

const OLD: &str = "/k/My_App";
const NEW: &str = "/k/My_App~1";

#[derive(Clone, Default)]
struct Disk {
    /// Files by path, folders end with `/`
    all: BTreeMap<String, String>,
    /// Steps until the first one that fails, and whether the power is gone then
    left: Option<u32>,
    dead: bool,
    power: bool,
}

impl Disk {
    fn new() -> Self {
        let mut disk = Disk::default();
        disk.all.insert(format!("{OLD}/"), String::new());
        for (record, secret) in [("61", "one"), ("62", "two"), ("63", "damaged"), ("64", "four")] {
            disk.all.insert(format!("{OLD}/{record}"), secret.into());
        }
        disk
    }
    fn works(&mut self) -> bool {
        if self.dead {
            return false;
        }
        match &mut self.left {
            Some(0) => {
                self.left = None;
                self.dead = self.power;
                false
            }
            Some(n) => {
                *n -= 1;
                true
            }
            None => true,
        }
    }
    fn healthy(mut self) -> Self {
        (self.left, self.dead) = (None, false);
        self
    }
    fn secrets(&self, folder: &str) -> Vec<&str> {
        let start = format!("{folder}/");
        let inside = self.all.iter().filter(|(path, _)| path.starts_with(&start) && !path.ends_with('/') && !path.contains("/."));
        inside.map(|(_, secret)| secret.as_str()).collect()
    }
}

impl Folders for Disk {
    fn there(&mut self, path: &str) -> Option<bool> {
        self.works().then(|| self.all.contains_key(path) || self.all.contains_key(&format!("{path}/")))
    }
    fn records(&mut self, folder: &str) -> Option<Vec<String>> {
        if !self.works() {
            return None;
        }
        let start = format!("{folder}/");
        let names = self.all.keys().filter_map(|path| path.strip_prefix(&start));
        Some(names.filter(|name| !name.is_empty() && !name.starts_with('.')).map(String::from).collect())
    }
    fn make(&mut self, folder: &str) -> bool {
        self.works() && self.all.insert(format!("{folder}/"), String::new()).is_none()
    }
    fn copy(&mut self, from: &str, to: &str, record: &str) -> Option<bool> {
        if !self.works() {
            return None;
        }
        let secret = self.all[&format!("{from}/{record}")].clone();
        if secret == "damaged" {
            return Some(false);
        }
        self.all.insert(format!("{to}/{record}"), secret);
        Some(true)
    }
    fn mark(&mut self, file: &str) -> bool {
        self.works() && self.all.insert(file.into(), String::new()).is_none()
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        if !self.works() {
            return false;
        }
        let start = format!("{from}/");
        let moved: Vec<_> = self.all.keys().filter(|path| path.starts_with(&start)).cloned().collect();
        for path in moved {
            let secret = self.all.remove(&path).unwrap();
            self.all.insert(format!("{to}/{}", &path[start.len()..]), secret);
        }
        true
    }
    fn remove(&mut self, path: &str) -> bool {
        self.works() && self.all.remove(path).is_some()
    }
    fn remove_folder(&mut self, folder: &str) -> bool {
        // One file after the other, so it can stop in the middle.
        let start = format!("{folder}/");
        let inside: Vec<_> = self.all.keys().filter(|path| path.starts_with(&start)).rev().cloned().collect();
        inside.iter().all(|path| self.works() && self.all.remove(path).is_some())
    }
}

/// The app with the same former name keeps all of it, the new one gets nothing.
fn untouched(disk: &Disk) {
    assert_eq!(disk.secrets(OLD), ["one", "two", "damaged", "four"]);
    assert!(disk.secrets(NEW).is_empty());
}

fn complete(disk: &Disk) {
    assert_eq!(disk.secrets(NEW), ["one", "two", "four"]);
    assert_eq!(disk.secrets(OLD), ["damaged"]);
    assert!(disk.all.keys().all(|path| !path.contains("/.") && !path.contains(".new")), "nothing is left over: {:?}", disk.all);
}

#[test]
fn moves_everything_that_can_be_read() {
    let mut disk = Disk::new();
    assert!(take_over(&mut disk, OLD, NEW, || Some(true)));
    complete(&disk);
}

#[test]
fn leaves_the_records_of_another_app() {
    let mut disk = Disk::new();
    assert!(take_over(&mut disk, OLD, NEW, || Some(false)));
    untouched(&disk);
    // It is asked only once, also if the other app is gone later.
    assert!(take_over(&mut disk, OLD, NEW, || panic!()));
    untouched(&disk);
}

#[test]
fn waits_until_the_disk_tells_which_apps_there_are() {
    let mut disk = Disk::new();
    assert!(!take_over(&mut disk, OLD, NEW, || None));
    untouched(&disk);
    assert!(take_over(&mut disk, OLD, NEW, || Some(true)));
    complete(&disk);
}

#[test]
fn every_step_can_be_the_last() {
    for power in [true, false] {
        for only_one in [true, false] {
            let mut steps = 0;
            loop {
                let mut disk = Disk { left: Some(steps), power, ..Disk::new() };
                let done = take_over(&mut disk, OLD, NEW, || Some(only_one));
                let reached = disk.left.is_none();
                let mut disk = disk.healthy();
                if !only_one {
                    untouched(&disk);
                    assert!(take_over(&mut disk, OLD, NEW, || Some(false)));
                    untouched(&disk);
                    if !reached {
                        break;
                    }
                    steps += 1;
                    continue;
                }
                for secret in ["one", "two", "four"] {
                    assert!(disk.secrets(OLD).contains(&secret) || disk.secrets(NEW).contains(&secret), "step {steps} loses {secret}");
                }
                assert!(disk.secrets(NEW).is_empty() || disk.secrets(NEW).len() == 3, "step {steps} shows a part");
                assert!(!done || disk.secrets(NEW).len() == 3, "step {steps} is no success");
                assert!(take_over(&mut disk, OLD, NEW, || Some(only_one)));
                complete(&disk);
                if !reached {
                    break;
                }
                steps += 1;
            }
            assert!(steps > if only_one { 10 } else { 2 });
        }
    }
}

/// The power fails again while the half folder of the first time is removed.
#[test]
fn a_half_folder_is_thrown_away() {
    for first in 4..9 {
        for second in 0..12 {
            let mut disk = Disk { left: Some(first), power: true, ..Disk::new() };
            take_over(&mut disk, OLD, NEW, || Some(true));
            let mut disk = Disk { left: Some(second), ..disk.healthy() };
            take_over(&mut disk, OLD, NEW, || Some(true));
            let mut disk = disk.healthy();
            assert!(take_over(&mut disk, OLD, NEW, || Some(true)));
            complete(&disk);
        }
    }
}

#[test]
fn nothing_to_move() {
    let mut disk = Disk::default();
    assert!(take_over(&mut disk, OLD, NEW, || Some(true)) && disk.all.is_empty());
    disk.all.insert(format!("{OLD}/"), String::new());
    disk.all.insert(format!("{OLD}/63"), "damaged".into());
    assert!(take_over(&mut disk, OLD, NEW, || Some(true)));
    assert_eq!(disk.secrets(NEW).len(), 0);
    assert!(!disk.all.contains_key(&format!("{NEW}/")) && disk.all.len() == 2);
}
