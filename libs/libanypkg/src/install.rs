//! Puts a package into a folder for applications.
//!
//! The new application is written beside the others under a hidden name and
//! read back. Then the old one steps aside and the new one takes its name.
//! The hidden names tell `recover` after a power failure what was going on:
//! `.anypkg-PID-NAME.new` is not complete, `.anypkg-PID-NAME.old` is the
//! version before, and `.anypkg-PID-NAME.gone` was removed.
use crate::manifest::{compare, KEPT};
use crate::publishers::{Computer, List};
use crate::{unpack, Item, Package, Result, Source, DAMAGED};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, process};
use core::cmp::Ordering;
use libtls::crypto::sha256::Sha256;

pub const APPLICATIONS: &str = "/Applications";
/// Keys that may sign the list of publishers, one per line. Only
/// administrators can change these two files. Without them nobody is trusted.
const ROOTS: &str = "/System/etc/packages/roots";
const PUBLISHERS: &str = "/System/etc/packages/publishers";

const CANCELLED: &str = "The installation was cancelled.";
const UNWRITTEN: &str = "The application could not be written. The disk may be full or damaged.";
const MARK: &str = ".anypkg-";
/// Mode 0755 as the kernel stores it, see `anyos_std::posix`
const PROGRAM: u16 = 0xF311;
/// A picture above this size is no icon.
const ICON_MAX: u64 = 4 << 20;

struct File {
    fd: u32,
    len: u64,
}
impl File {
    fn open(path: &str) -> Option<File> {
        let fd = fs::open(path, 0);
        (fd != u32::MAX).then(|| File { fd, len: fs::lseek64(fd, 0, fs::SEEK_END).unwrap_or(0) })
    }
}
impl Drop for File {
    fn drop(&mut self) {
        fs::close(self.fd);
    }
}
impl Source for File {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        if fs::lseek64(self.fd, at as i64, fs::SEEK_SET) != Some(at) {
            return false;
        }
        let mut done = 0;
        while done < buf.len() {
            match fs::read(self.fd, &mut buf[done..]) {
                0 | u32::MAX => return false,
                n => done += n as usize,
            }
        }
        true
    }
}

/// The publishers this computer trusts.
pub fn trusted() -> Result<List> {
    let roots = fs::read_to_string(ROOTS).unwrap_or_default();
    let roots: Vec<_> = roots.lines().filter_map(crate::manifest::unhex).collect();
    match fs::read_to_vec(PUBLISHERS) {
        Ok(file) => List::open(&file, &roots),
        // An empty list allows nothing, and a damaged file is still called damaged.
        Err(_) => Ok(List::default()),
    }
}

/// A package that was read completely and may be installed.
pub struct Ready {
    file: File,
    pub package: Package,
    pub icon: Option<Vec<u8>>,
    /// The installed version, if there is one
    pub installed: Option<String>,
    folder: String,
}

/// Hears how many bytes are done. False stops the work.
pub type Progress<'a> = &'a mut dyn FnMut(u64) -> bool;

/// Checks everything before anybody is asked and anything is written.
pub fn check(path: &str, folder: &str, list: &List, computer: &Computer, progress: Progress) -> Result<Ready> {
    let file = File::open(path).ok_or("The package cannot be opened.")?;
    let package = Package::open(&file)?;
    let installed = present(&package, folder)?;
    list.allow(&package, installed.as_ref(), computer)?;
    let (mut info, mut icon, mut done) = (Vec::new(), Vec::new(), 0);
    unpack(&file, &package, &mut |item, part, _| {
        match item {
            Item::File { path, .. } if path == "Info.conf" => info.extend_from_slice(part),
            Item::File { path, size, .. } if path == "Icon.ico" && *size <= ICON_MAX => icon.extend_from_slice(part),
            _ => {}
        }
        done += part.len() as u64;
        if progress(done) { Ok(()) } else { Err(CANCELLED) }
    })?;
    package.manifest.agrees_with(core::str::from_utf8(&info).map_err(|_| DAMAGED)?)?;
    let installed = installed.map(|p| p.manifest.version);
    Ok(Ready { file, package, icon: (!icon.is_empty()).then_some(icon), installed, folder: folder.into() })
}

/// The installed version of the same application. Any other application with
/// its name or its ID is in the way.
fn present(new: &Package, folder: &str) -> Result<Option<Package>> {
    let own = format!("{}.app", new.manifest.name);
    let mut found = None;
    for entry in fs::read_dir(folder).map_err(|_| "The folder for applications cannot be read.")? {
        let path = format!("{folder}/{}", entry.name);
        let mut taken = false;
        if entry.name.to_lowercase() == own.to_lowercase() {
            let old = package_of(&path).filter(|old| old.manifest.id == new.manifest.id);
            found = Some(old.ok_or("Another application with this name is installed.")?);
        } else if entry.name.ends_with(".app") && !entry.name.starts_with('.') {
            taken = claims(&path, &new.manifest.id);
        } else if !entry.name.starts_with('.') {
            // A folder with applications, such as Management
            let mut inside = fs::read_dir(&path).into_iter().flatten();
            taken = inside.any(|e| e.name.ends_with(".app") && claims(&format!("{path}/{}", e.name), &new.manifest.id));
        }
        // Granted rights belong to the ID, so there is one of each.
        if taken {
            return Err("The application is installed under another name. Remove it first.");
        }
    }
    Ok(found)
}
/// Whether the application says that this is its ID. Capital letters make no
/// difference, as in the names of files.
fn claims(app: &str, id: &str) -> bool {
    let info = fs::read_to_string(&format!("{app}/Info.conf")).unwrap_or_default();
    info.lines().filter_map(|l| l.split_once('=')).any(|(k, v)| k.trim() == "id" && v.trim().eq_ignore_ascii_case(id))
}
/// The package that an installed application came from.
pub fn package_of(app: &str) -> Option<Package> {
    Package::from_head(fs::read_to_vec(&format!("{app}/{KEPT}")).ok()?).ok()
}

impl Ready {
    /// Below 0 for an update, 0 for the version that is there already.
    pub fn change(&self) -> Option<Ordering> {
        self.installed.as_ref().map(|old| compare(old, &self.package.manifest.version))
    }
    /// Returns the folder of the application. The caller holds the approval
    /// for the folder. Without success everything is as before.
    pub fn install(&self, progress: Progress) -> Result<String> {
        let m = &self.package.manifest;
        // Every file also needs a cluster and a directory entry.
        let need = m.bytes() + m.items.len() as u64 * 8192;
        if fs::statfs(&self.folder).is_some_and(|s| s.free_bytes < need) {
            return Err("There is not enough free space.");
        }
        // Somebody may have installed it in the meantime.
        if present(&self.package, &self.folder)?.map(|p| p.manifest.version) != self.installed {
            return Err("The installed application has changed. Open the package again.");
        }
        let target = format!("{}/{}.app", self.folder, m.name);
        let hidden = format!("{}/{MARK}{}-{}", self.folder, process::getpid(), m.name);
        let (new, old) = (format!("{hidden}.new"), format!("{hidden}.old"));
        if fs::mkdir(&new) != 0 {
            return Err("There is no permission to install applications.");
        }
        let result = self.write(&new, progress).and_then(|()| exchange(&new, &target, &old, self.installed.is_some()));
        // What cannot be deleted now is deleted at the next start.
        fs::remove_tree(if result.is_ok() { &old } else { &new });
        fs::sync();
        result.map(|()| target)
    }
    fn write(&self, folder: &str, progress: Progress) -> Result<()> {
        let mut open = None;
        let mut done = 0;
        let result = unpack(&self.file, &self.package, &mut |item, part, last| {
            let path = format!("{folder}/{}", item.path());
            let Item::File { program, .. } = item else {
                return if fs::mkdir(&path) == 0 { Ok(()) } else { Err(UNWRITTEN) };
            };
            let fd = match open {
                Some(fd) => fd,
                None => fs::open(&path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC),
            };
            if fd == u32::MAX {
                return Err(UNWRITTEN);
            }
            open = Some(fd);
            write_all(fd, part)?;
            if last {
                open = None;
                let saved = fs::fsync(fd as i32);
                if fs::close(fd) != 0 || !saved || (*program && fs::chmod(&path, PROGRAM) != 0) {
                    return Err(UNWRITTEN);
                }
            }
            done += part.len() as u64;
            if progress(done) { Ok(()) } else { Err(CANCELLED) }
        });
        if let Some(fd) = open {
            fs::close(fd);
        }
        result?;
        fs::write_bytes(&format!("{folder}/{KEPT}"), &self.package.head).map_err(|_| UNWRITTEN)?;
        fs::sync();
        if self.package.manifest.items.iter().all(|item| arrived(folder, item)) { Ok(()) } else { Err(UNWRITTEN) }
    }
}
fn write_all(fd: u32, mut data: &[u8]) -> Result<()> {
    while !data.is_empty() {
        match fs::write(fd, data) {
            0 | u32::MAX => return Err(UNWRITTEN),
            n => data = &data[n as usize..],
        }
    }
    Ok(())
}
fn arrived(folder: &str, item: &Item) -> bool {
    let Item::File { path, size, sha256, .. } = item else { return true };
    let Some(file) = File::open(&format!("{folder}/{path}")).filter(|f| f.len == *size) else { return false };
    let mut buf = vec![0; (*size).min(1 << 20) as usize];
    let (mut at, mut sum) = (0, Sha256::new());
    while at < *size {
        let part = (*size - at).min(1 << 20) as usize;
        if !file.read_at(at, &mut buf[..part]) {
            return false;
        }
        sum.update(&buf[..part]);
        at += part as u64;
    }
    sum.finalize() == *sha256
}
fn exchange(new: &str, target: &str, old: &str, replace: bool) -> Result<()> {
    if replace && fs::rename(target, old) != 0 {
        return Err("The installed application cannot be replaced. Close it and try again.");
    }
    if fs::rename(new, target) != 0 {
        if replace {
            fs::rename(old, target);
        }
        return Err(UNWRITTEN);
    }
    Ok(())
}

/// Removes an application that came from a package.
pub fn remove(app: &str) -> Result<()> {
    package_of(app).ok_or("The application was not installed from a package.")?;
    let (folder, name) = app.rsplit_once('/').ok_or(DAMAGED)?;
    // Out of sight first: an interruption leaves no broken application.
    let gone = format!("{folder}/{MARK}{}-{}.gone", process::getpid(), name.trim_end_matches(".app"));
    if fs::rename(app, &gone) != 0 {
        return Err("The application cannot be removed. Close it and try again.");
    }
    fs::remove_tree(&gone);
    fs::sync();
    Ok(())
}

/// Tidies up after an interruption. Only for the start of the system, when
/// nothing is being installed. Returns whether there was something to do.
pub fn recover(folder: &str) -> bool {
    let mut any = false;
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let Some((_, rest)) = entry.name.strip_prefix(MARK).and_then(|n| n.split_once('-')) else { continue };
        let path = format!("{folder}/{}", entry.name);
        let back = rest.strip_suffix(".old").map(|name| format!("{folder}/{name}.app"));
        match back {
            // The new version did not get its name, so the old one returns.
            Some(target) if fs::lstat(&target, &mut [0; 7]) != 0 => {
                fs::rename(&path, &target);
            }
            _ => {
                fs::remove_tree(&path);
            }
        }
        any = true;
    }
    if any {
        fs::sync();
    }
    any
}
