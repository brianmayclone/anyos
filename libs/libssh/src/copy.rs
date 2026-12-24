//! Copies files and folders between this computer and a server and shows the
//! progress in the terminal.

use crate::sftp::{Error, Kind, Link, Sftp};
use crate::terminal::{show, Session, Target};
use crate::{Client, Event};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::{fs, path, process, shell, sys};

/// The system cuts off longer paths.
const MAX_PATH: usize = 255;

impl Link for Session {
    fn client(&mut self) -> &mut Client {
        &mut self.client
    }

    fn poll(&mut self) -> Result<Option<Event>, String> {
        let event = Session::poll(self)?;
        if event.is_none() {
            process::sleep(1);
        }
        Ok(event)
    }
}

pub struct Copy {
    pub sftp: Sftp<Session>,
    /// Shows the progress of each file.
    pub progress: bool,
    /// Something could not be copied.
    pub failed: bool,
}

fn stat(path: &str) -> Option<(Kind, u64)> {
    let mut stat = [0; 7];
    let kind = match fs::stat(path, &mut stat) {
        0 => stat[0],
        _ => return None,
    };
    Some((
        match kind {
            0 => Kind::File,
            1 => Kind::Folder,
            _ => Kind::Other,
        },
        stat[1] as u64,
    ))
}

/// Entries of a folder, `None` if it cannot be read.
fn list(folder: &str) -> Option<Vec<fs::DirEntry>> {
    let entries = fs::read_dir(folder).ok()?;
    let mut entries: Vec<_> = entries.filter(|entry| !matches!(&entry.name[..], "" | "." | "..")).collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Some(entries)
}

/// Where a source belongs in a target folder. `.` and `/` have no name of
/// their own, so their content goes into the target.
fn inside(folder: &str, source: &str) -> String {
    match path::basename(source) {
        "" | "/" | "." | ".." => folder.into(),
        name => path::join(folder, name),
    }
}

/// The names in a folder that fit the last part of `pattern`.
fn matching<'a>(pattern: &str, names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let (folder, pattern) = pattern.rsplit_once('/').map_or(("", pattern), |(_, name)| (&pattern[..pattern.len() - name.len()], name));
    names
        .filter(|name| shell::glob_match(name, pattern) && (!name.starts_with('.') || pattern.starts_with('.')))
        .map(|name| format!("{folder}{name}"))
        .collect()
}

fn folder_of(pattern: &str) -> &str {
    match pattern.rfind('/') {
        None => ".",
        Some(0) => "/",
        Some(end) => &pattern[..end],
    }
}

impl Copy {
    pub fn open(target: &Target, progress: bool) -> Result<Self, String> {
        let sftp = Sftp::open(Session::open(target)?).map_err(|error| error.to_string())?;
        Ok(Self { sftp, progress: progress && fs::isatty(2) == 1, failed: false })
    }

    /// Reports a problem with one file and goes on. Only a lost connection
    /// ends everything.
    pub fn check(&mut self, name: &str, result: Result<(), Error>) -> Result<(), Error> {
        match result {
            Err(error @ Error::Broken(_)) => Err(error),
            Err(error) => {
                self.report(name, &error.to_string());
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    pub fn report(&mut self, name: &str, problem: &str) {
        self.failed = true;
        show(&format!("{name}: {problem}\n"));
    }

    /// Resolves `*` and `?` in the last part of a path on the server.
    pub fn find_remote(&mut self, pattern: &str) -> Result<Vec<String>, Error> {
        if !shell::has_glob_chars(pattern) || self.sftp.link_attributes(pattern).is_ok() {
            return Ok([pattern.into()].into());
        }
        let found = match self.sftp.list(folder_of(pattern)) {
            Ok((entries, _)) => matching(pattern, entries.iter().map(|entry| &entry.name[..])),
            Err(error @ Error::Broken(_)) => return Err(error),
            Err(_) => Vec::new(),
        };
        if found.is_empty() {
            self.report(pattern, "nothing found");
        }
        Ok(found)
    }

    /// The same for this computer.
    pub fn find_local(&mut self, pattern: &str) -> Vec<String> {
        if !shell::has_glob_chars(pattern) || stat(pattern).is_some() {
            return [pattern.into()].into();
        }
        let found = matching(pattern, list(folder_of(pattern)).unwrap_or_default().iter().map(|entry| &entry.name[..]));
        if found.is_empty() {
            self.report(pattern, "nothing found");
        }
        found
    }

    /// Copies from the server into a folder, or to a new name.
    pub fn get(&mut self, sources: &[String], target: &str, recursive: bool) -> Result<(), Error> {
        let folder = matches!(stat(target), Some((Kind::Folder, _)));
        if !folder && (sources.len() > 1 || target.ends_with('/')) {
            self.report(target, "no such folder");
            return Ok(());
        }
        for source in sources {
            let to = if folder { inside(target, source) } else { target.into() };
            self.download(source, &to, recursive)?;
        }
        Ok(())
    }

    /// Copies to the server into a folder, or to a new name.
    pub fn put(&mut self, sources: &[String], target: &str, recursive: bool) -> Result<(), Error> {
        let folder = match self.sftp.attributes(target) {
            Ok(attributes) => attributes.kind == Kind::Folder,
            Err(error @ Error::Broken(_)) => return Err(error),
            Err(_) => false,
        };
        if !folder && (sources.len() > 1 || target.ends_with('/')) {
            self.report(target, "no such folder on the server");
            return Ok(());
        }
        for source in sources {
            let to = if folder { inside(target, source) } else { target.into() };
            self.upload(source, &to, recursive)?;
        }
        Ok(())
    }

    fn download(&mut self, from: &str, to: &str, recursive: bool) -> Result<(), Error> {
        let attributes = match self.sftp.attributes(from) {
            Ok(attributes) => attributes,
            Err(error) => return self.check(from, Err(error)),
        };
        if to.len() > MAX_PATH {
            self.report(to, "the path is too long");
            return Ok(());
        }
        match attributes.kind {
            Kind::File => {
                let result = self.download_file(from, to, attributes.size);
                self.check(from, result)
            }
            Kind::Folder if recursive => {
                if stat(to).is_none() {
                    fs::mkdir(to);
                }
                if !matches!(stat(to), Some((Kind::Folder, _))) {
                    self.report(to, "the folder cannot be created");
                    return Ok(());
                }
                let (entries, left_out) = match self.sftp.list(from) {
                    Ok(found) => found,
                    Err(error) => return self.check(from, Err(error)),
                };
                if left_out > 0 {
                    self.report(from, &format!("{left_out} entries have names that cannot be used here"));
                }
                for entry in entries {
                    let source = path::join(from, &entry.name);
                    if entry.attributes.kind == Kind::Link && self.leads_to_folder(&source)? {
                        // It may lead back to where it is.
                        self.report(&source, "skipped, it is a link to a folder");
                        continue;
                    }
                    self.download(&source, &path::join(to, &entry.name), true)?;
                }
                Ok(())
            }
            Kind::Folder => {
                self.report(from, "is a folder, use -r");
                Ok(())
            }
            _ => {
                self.report(from, "is no usual file");
                Ok(())
            }
        }
    }

    fn leads_to_folder(&mut self, link: &str) -> Result<bool, Error> {
        match self.sftp.attributes(link) {
            Ok(attributes) => Ok(attributes.kind == Kind::Folder),
            Err(error @ Error::Broken(_)) => Err(error),
            Err(_) => Ok(false),
        }
    }

    fn download_file(&mut self, from: &str, to: &str, size: u64) -> Result<(), Error> {
        let mut progress = Progress::new(self.progress, from, size);
        // Opened with the first bytes, so that a file here stays as it is if
        // the server refuses to send.
        let mut file = None;
        let open = || fs::File::create(to).map_err(|_| format!("cannot write {to}"));
        self.sftp.read(from, |data| {
            let file = match &file {
                Some(file) => file,
                None => file.insert(open()?),
            };
            if !crate::terminal::write_all(fs::File::fd(file), data) {
                return Err(format!("cannot write {to}, the disk may be full"));
            }
            progress.add(data.len());
            Ok(())
        })?;
        if file.is_none() {
            open().map_err(Error::Local)?;
        }
        progress.end();
        Ok(())
    }

    fn upload(&mut self, from: &str, to: &str, recursive: bool) -> Result<(), Error> {
        match stat(from) {
            None => self.report(from, "no such file or folder"),
            Some((Kind::File, size)) => {
                let result = self.upload_file(from, to, size);
                return self.check(from, result);
            }
            Some((Kind::Folder, _)) if recursive => {
                let there = self.leads_to_folder(to)?;
                if !there {
                    if let Err(error) = self.sftp.make_folder(to) {
                        return self.check(to, Err(error));
                    }
                }
                let Some(entries) = list(from) else {
                    self.report(from, "the folder cannot be read");
                    return Ok(());
                };
                for entry in entries {
                    let source = path::join(from, &entry.name);
                    if source.len() > MAX_PATH {
                        self.report(&source, "the path is too long");
                    } else if entry.is_symlink && matches!(stat(&source), Some((Kind::Folder, _))) {
                        self.report(&source, "skipped, it is a link to a folder");
                    } else {
                        self.upload(&source, &path::join(to, &entry.name), true)?;
                    }
                }
            }
            Some((Kind::Folder, _)) => self.report(from, "is a folder, use -r"),
            Some(_) => self.report(from, "is no usual file"),
        }
        Ok(())
    }

    fn upload_file(&mut self, from: &str, to: &str, size: u64) -> Result<(), Error> {
        let file = fs::File::open(from).map_err(|_| Error::Local("cannot be read".into()))?;
        let mut progress = Progress::new(self.progress, from, size);
        self.sftp.write(to, |buf| match fs::read(file.fd(), buf) {
            u32::MAX => Err("cannot be read".into()),
            count => {
                progress.add(count as usize);
                Ok(count as usize)
            }
        })?;
        progress.end();
        Ok(())
    }
}

struct Progress {
    name: String,
    size: u64,
    done: u64,
    start: u32,
    shown: u32,
    on: bool,
    /// Something is in the line.
    visible: bool,
}

impl Progress {
    fn new(on: bool, path: &str, size: u64) -> Self {
        let now = sys::uptime_ms();
        // The path may contain anything, the user or the server chose it.
        let name = path::basename(path).chars().filter(|c| !c.is_control()).collect();
        Self { name, size, done: 0, start: now, shown: now, on, visible: false }
    }

    fn add(&mut self, count: usize) {
        self.done += count as u64;
        let now = sys::uptime_ms();
        if self.on && now.wrapping_sub(self.shown) >= 250 {
            self.shown = now;
            self.show();
        }
    }

    fn show(&mut self) {
        self.visible = true;
        let time = sys::uptime_ms().wrapping_sub(self.start).max(1) as u64;
        let percent = match self.size {
            0 => String::new(),
            size => format!("{:>3}%  ", (self.done * 100 / size).min(100)),
        };
        show(&format!("\r{}  {percent}{}  {}/s\x1b[K", self.name, amount(self.done), amount(self.done * 1000 / time)));
    }

    fn end(&mut self) {
        if self.on {
            self.size = self.done;
            self.show();
        }
    }
}

impl Drop for Progress {
    /// The line stays, also after an error.
    fn drop(&mut self) {
        if self.visible {
            show("\n");
        }
    }
}

/// `1.5 MB`
pub fn amount(bytes: u64) -> String {
    let (mut unit, mut size) = (0, bytes * 10);
    while size >= 10_000 && unit < 4 {
        size /= 1000;
        unit += 1;
    }
    let name = ["B", "KB", "MB", "GB", "TB"][unit];
    match size % 10 {
        0 => format!("{} {name}", size / 10),
        rest => format!("{}.{rest} {name}", size / 10),
    }
}
