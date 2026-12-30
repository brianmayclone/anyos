//! Takes over the files of users that earlier versions kept apart for each kind
//! of program. Runs after an update is complete and before services and login, so
//! nobody uses them. `libusermove` decides what goes where.
use anyos_std::{
    file_ops, format, fs::{self, Read, Write}, posix, println, process, users, vec, String, Vec,
};
use libuserdirs::Account;
use libusermove::{Files, Found, Kind, Person, Places, Refusal};

/// `EXIST` and `XDEV` of `fs::rename_new`
const TAKEN: i32 = 17;
const COPY: i32 = 18;
const PART: usize = 256 * 1024;
const LINK: u32 = 1;

struct System;

fn stat(path: &str) -> Result<Option<[u32; 7]>, ()> {
    let mut stat = [0; 7];
    match fs::lstat_result(path, &mut stat) {
        Ok(_) => Ok(Some(stat)),
        Err(anyos_std::error::Error::NotFound) => Ok(None),
        Err(_) => Err(()),
    }
}

/// Everything is on the disk when this returns.
fn put(path: &str, flags: u32, text: &str, owner: u16) -> bool {
    let write = || -> anyos_std::error::Result<()> {
        let mut file = fs::File::open_with(path, fs::O_WRITE | fs::O_CREATE | flags)?;
        file.write_all(text.as_bytes())?;
        if !fs::fsync(file.fd() as i32) {
            return Err(anyos_std::error::Error::Other(5));
        }
        file.finish()
    };
    write().is_ok() && fs::chmod(path, posix::encode(0o600, false)) == 0 && fs::chown(path, owner, owner) == 0
}

fn same(one: &str, other: &str) -> bool {
    let (Ok(mut one), Ok(mut other)) = (fs::File::open(one), fs::File::open(other)) else { return false };
    let (mut a, mut b) = (vec![0u8; PART], vec![0u8; PART]);
    loop {
        let (Ok(x), Ok(y)) = (fill(&mut one, &mut a), fill(&mut other, &mut b)) else { return false };
        if x != y || a[..x] != b[..y] {
            return false;
        }
        if x == 0 {
            return true;
        }
    }
}

fn fill(file: &mut fs::File, part: &mut [u8]) -> anyos_std::error::Result<usize> {
    let mut len = 0;
    while len < part.len() {
        match file.read(&mut part[len..])? {
            0 => break,
            read => len += read,
        }
    }
    Ok(len)
}

impl Files for System {
    fn look(&self, path: &str) -> Result<Option<Found>, ()> {
        Ok(stat(path)?.map(|stat| Found {
            kind: if stat[2] & LINK != 0 { Kind::Link } else if stat[0] == 1 { Kind::Folder } else { Kind::File },
            owner: stat[3] as u16,
            empty: stat[0] == 0 && stat[1] == 0,
            open: stat[5] & 0xFF != 0,
        }))
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        Some(fs::read_dir(folder).ok()?.map(|entry| entry.name).filter(|name| name != "." && name != "..").collect())
    }

    fn make(&self, folder: &str, owner: u16, mode: u16) -> bool {
        fs::mkdir(folder) == 0 && self.set_mode(folder, mode) && self.set_owner(folder, owner)
    }

    fn set_owner(&self, path: &str, owner: u16) -> bool {
        fs::chown(path, owner, owner) == 0
    }

    fn set_mode(&self, path: &str, mode: u16) -> bool {
        fs::chmod(path, mode) == 0
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), Refusal> {
        fs::rename_new(from, to).map_err(|error| match error {
            TAKEN => Refusal::Taken,
            COPY => Refusal::Copy,
            _ => Refusal::Failed,
        })
    }

    fn copy(&self, from: &str, to: &str) -> bool {
        let Ok(Some(stat)) = stat(from) else { return false };
        if file_ops::copy(from, to, false).is_err() {
            return false;
        }
        let Ok(file) = fs::File::open_with(to, fs::O_WRITE) else { return false };
        let safe = fs::fsync(file.fd() as i32);
        drop(file);
        fs::set_modified(to, stat[6]);
        safe && same(from, to) && fs::chmod(to, stat[5] as u16) == 0 && fs::chown(to, stat[3] as u16, stat[4] as u16) == 0
    }

    fn remove(&self, path: &str) -> bool {
        fs::unlink(path) == 0
    }

    fn link(&self, to: &str, path: &str, owner: u16) -> bool {
        fs::symlink(to, path) == 0 && self.set_owner(path, owner)
    }

    fn read(&self, path: &str) -> Option<String> {
        // Not through a link of the user
        stat(path).ok().flatten().filter(|stat| stat[0] == 0 && stat[2] & LINK == 0)?;
        fs::read_to_string(path).ok()
    }

    fn write(&self, path: &str, text: &str, owner: u16) -> bool {
        // In the folder of the user, so a link there must not lead away.
        let new = format!("{path}.new");
        if stat(&new) != Ok(None) && !self.remove(&new) {
            return false;
        }
        put(&new, fs::O_TRUNC, text, owner) && fs::rename(&new, path) == 0
    }

    fn replace(&self, path: &str, text: &str) -> bool {
        fs::write_bytes(path, text.as_bytes()).is_ok()
    }

    fn append(&self, path: &str, text: &str, owner: u16) -> bool {
        matches!(self.look(path), Ok(Some(found)) if found.kind == Kind::File) && put(path, fs::O_APPEND, text, owner)
    }
}

/// All accounts with a folder of their own. `None` if the list is not complete:
/// files of a missing account would seem to belong to nobody.
fn people() -> Option<Vec<Person>> {
    let mut list = vec![0u8; 256 * 1024];
    let len = users::listusers(&mut list) as usize;
    if len + 1024 > list.len() {
        return None;
    }
    let mut people = Vec::new();
    for line in core::str::from_utf8(&list[..len]).ok()?.lines() {
        let Some(uid) = line.split(':').next().and_then(|uid| uid.parse().ok()) else { continue };
        let mut home = [0u8; 257];
        let len = process::gethomedir(uid, &mut home) as usize;
        let home = core::str::from_utf8(home.get(..len)?).ok()?.trim_end_matches('\0');
        people.extend(Account::new(uid, home).map(|account| Person { account }));
    }
    people.iter().any(|person| person.account.uid() == 0).then_some(people)
}

pub fn take_over(recovering: bool, status: impl Fn(&str)) {
    if recovering {
        return;
    }
    let Some(people) = people() else {
        println!("init: the accounts are not known, files of earlier versions stay where they are");
        return;
    };
    let start = anyos_std::sys::uptime_ms();
    status("Preparing your files…");
    let places = Places { linux: "/System/var/lxe/rootfs", windows: "/System/var/wxe/drive_c", divided: "/System/var/windows-profiles-divided" };
    let _ = fs::mkdir("/System/var");
    let outcome = libusermove::run(&System, &places, &people);
    if outcome.moved == 0 && outcome.left.is_empty() {
        return;
    }
    let took = anyos_std::sys::uptime_ms().wrapping_sub(start);
    println!("init: files of users: {} moved, {} left, {} ms", outcome.moved, outcome.left.len(), took);
    report(&outcome, took);
    fs::sync();
}

/// Where the last run left something, for the administrator only.
const REPORT: &str = "/System/logs/user-files.log";

fn report(outcome: &libusermove::Outcome, took: u32) {
    let mut text = format!("moved {}\nleft {}\nmilliseconds {}\n", outcome.moved, outcome.left.len(), took);
    for (what, paths) in [("still at", &outcome.left), ("unknown owner", &outcome.aside)] {
        // One broken folder can have very many files.
        paths.iter().take(1000).for_each(|path| text.push_str(&format!("{what}: {path}\n")));
    }
    let _ = fs::mkdir("/System/logs");
    if !System.write(REPORT, &text, 0) {
        println!("init: cannot write {}", REPORT);
        return;
    }
    // The desktop of every administrator tells about it.
    fs::chmod(REPORT, posix::encode(0o640, false));
}
