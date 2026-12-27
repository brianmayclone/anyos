//! Folders and files the user has opened for an Android app. The app never sees
//! where they are: it names them by number and an entry by its path below.
//! Every request is checked here, links are never followed.
use anyos_std::{format, fs, println, String, Vec};

const LIST: u32 = 1;
const OPEN: u32 = 2;
const CREATE: u32 = 3;
const MKDIR: u32 = 4;
const DELETE: u32 = 5;
const RENAME: u32 = 6;
const STAT: u32 = 7;
const KEEP: u32 = 8;
const RELEASE: u32 = 9;
const KEPT: u32 = 10;
/// These two are about the files of the user in library.rs.
pub const LIBRARY: u32 = 11;
pub const READ: u32 = 12;

/// Longer paths would be cut off by the system.
const MAX_PATH: usize = 255;
/// One answer has to fit into one record.
const MAX_ANSWER: usize = 900_000;

struct Folder {
    id: u32,
    path: String,
    /// Still open to the app after it was started again.
    kept: bool,
    /// For a single file: whether the app may change it.
    file: Option<bool>,
}

/// Number, operation and folder, then a path, 0x1f and an argument.
pub struct Request<'a> {
    pub request: i32,
    pub operation: u32,
    folder: u32,
    pub below: &'a str,
    pub argument: &'a str,
}

impl<'a> Request<'a> {
    pub fn from(data: &'a [u8]) -> Option<Self> {
        let word = |i: usize| data.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let (request, operation, folder) = (word(0)? as i32, word(1)?, word(2)?);
        let (below, argument) = core::str::from_utf8(&data[12..]).ok()?.split_once('\x1f')?;
        Some(Self { request, operation, folder, below, argument })
    }
}

/// The answer to one request, with an opened file for `OPEN`.
pub struct Answer {
    pub request: i32,
    pub ok: bool,
    pub text: String,
    pub file: Option<u32>,
}

pub struct Folders {
    record: Option<String>,
    all: Vec<Folder>,
}

pub fn proper(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

/// Type (1 is a folder), size and time. None for links and missing entries.
pub fn info(path: &str) -> Option<(u32, u32, u32)> {
    let mut stat = [0; 7];
    (path.len() <= MAX_PATH && fs::lstat(path, &mut stat) == 0 && stat[2] & 1 == 0 && stat[0] <= 1)
        .then_some((stat[0], stat[1], stat[6]))
}

pub fn row(name: &str, (kind, size, time): (u32, u32, u32)) -> String {
    format!("{name}\x1f{kind}\x1f{size}\x1f{time}\x1e")
}

/// A name that is still free in this folder: "Note.txt", "Note (1).txt".
fn free(folder: &str, name: &str) -> Option<String> {
    let (stem, end) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut stat = [0; 7];
    (0..100)
        .map(|n| if n == 0 { String::from(name) } else { format!("{stem} ({n}){end}") })
        .find(|name| fs::lstat(&format!("{folder}/{name}"), &mut stat) != 0)
}

impl Folders {
    /// The folders that this app was allowed to keep.
    pub fn of(package: &str) -> Self {
        let record = libaxe::store_dir().map(|store| format!("{store}/apps/{package}.folders"));
        let text = record.as_deref().and_then(|path| fs::read_to_string(path).ok()).unwrap_or_default();
        let all = text
            .lines()
            .filter_map(|line| {
                let (id, path) = line.split_once('\t')?;
                let (file, path) = match (path.strip_prefix("r\t"), path.strip_prefix("w\t")) {
                    (Some(path), _) => (Some(false), path),
                    (_, Some(path)) => (Some(true), path),
                    _ => (None, path),
                };
                Some(Folder { id: id.parse().ok()?, path: path.into(), kept: true, file })
            })
            .collect();
        Self { record, all }
    }

    /// Open a folder to the app. Returns its number.
    pub fn add(&mut self, path: &str) -> u32 {
        let path = path.trim_end_matches('/');
        self.enter(path, None)
    }

    /// Open a single file to the app. Returns its number.
    pub fn add_file(&mut self, path: &str, change: bool) -> u32 {
        self.enter(path, Some(change))
    }

    fn enter(&mut self, path: &str, file: Option<bool>) -> u32 {
        if let Some(known) = self.all.iter_mut().find(|f| f.path == path && f.file.is_some() == file.is_some()) {
            // A file opened once more for reading stays open for changes.
            known.file = known.file.max(file);
            return known.id;
        }
        let id = self.all.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        self.all.push(Folder { id, path: path.into(), kept: false, file });
        id
    }

    fn save(&self) -> bool {
        let Some(path) = &self.record else { return false };
        // Only the installer makes these folders otherwise.
        for depth in [2, 1] {
            if let Some(folder) = path.rsplitn(depth + 1, '/').last() {
                let _ = crate::apps::folder(folder, crate::apps::PRIVATE);
            }
        }
        // One line each, so a name with a line break must not get in.
        let text: String = self.all.iter().filter(|f| f.kept && !f.path.chars().any(char::is_control)).map(|f| {
            format!("{}\t{}{}\n", f.id, match f.file { None => "", Some(false) => "r\t", Some(true) => "w\t" }, f.path)
        }).collect();
        fs::write_bytes(path, text.as_bytes()).is_ok()
    }

    /// The real path of an entry. Every folder on the way must be a real one.
    fn resolve(&self, id: u32, below: &str) -> Option<String> {
        let known = self.all.iter().find(|f| f.id == id)?;
        let mut path = known.path.clone();
        if known.file.is_some() {
            return (below.is_empty() && info(&path)?.0 == 0).then_some(path);
        }
        if info(&path)?.0 != 1 {
            return None;
        }
        for name in below.split('/').filter(|_| !below.is_empty()) {
            if !proper(name) || info(&path)?.0 != 1 {
                return None;
            }
            path = format!("{path}/{name}");
        }
        (path.len() <= MAX_PATH).then_some(path)
    }

    pub fn answer(&mut self, asked: &Request) -> Answer {
        let mut file = None;
        let text = self.perform(asked.operation, asked.folder, asked.below, asked.argument, &mut file);
        Answer { request: asked.request, ok: text.is_some(), text: text.unwrap_or_default(), file }
    }

    fn perform(&mut self, operation: u32, id: u32, below: &str, argument: &str, file: &mut Option<u32>) -> Option<String> {
        match operation {
            KEPT => return Some(self.all.iter().filter(|f| f.kept).map(|f| {
                let name = f.path.rsplit('/').next().unwrap_or("");
                match f.file {
                    None => format!("{}\x1f{name}\x1e", f.id),
                    Some(change) => format!("{}\x1f{name}\x1f{}\x1e", f.id, change as u32),
                }
            }).collect()),
            KEEP | RELEASE => {
                self.all.iter_mut().find(|f| f.id == id)?.kept = operation == KEEP;
                if !self.save() {
                    println!("AXE_FOLDERS_NOT_SAVED");
                }
                return Some(String::new());
            }
            _ => {}
        }
        let path = self.resolve(id, below)?;
        let title = path.rsplit('/').next()?;
        match operation {
            STAT => Some(row(title, info(&path)?)),
            LIST => {
                let mut out = String::new();
                for entry in fs::read_dir(&path).ok()? {
                    if !proper(&entry.name) {
                        continue;
                    }
                    if let Some(found) = info(&format!("{path}/{}", entry.name)) {
                        out.push_str(&row(&entry.name, found));
                    }
                    if out.len() > MAX_ANSWER {
                        break;
                    }
                }
                Some(out)
            }
            OPEN => {
                if info(&path)?.0 != 0 || argument == "w" && self.all.iter().any(|f| f.id == id && f.file == Some(false)) {
                    return None;
                }
                let fd = fs::open(&path, if argument == "w" { fs::O_WRITE } else { 0 });
                *file = (fd != u32::MAX).then_some(fd);
                file.map(|_| title.into())
            }
            CREATE | MKDIR => {
                if !proper(argument) || info(&path)?.0 != 1 {
                    return None;
                }
                let name = free(&path, argument)?;
                let new = format!("{path}/{name}");
                if new.len() > MAX_PATH {
                    return None;
                }
                if operation == MKDIR {
                    return (fs::mkdir(&new) == 0).then_some(name);
                }
                let fd = fs::open(&new, fs::O_WRITE | fs::O_CREATE);
                if fd == u32::MAX {
                    return None;
                }
                fs::close(fd);
                Some(name)
            }
            // The folder itself stays, whatever the app wants.
            DELETE if !below.is_empty() => {
                info(&path)?;
                fs::remove_tree(&path).then(String::new)
            }
            RENAME if !below.is_empty() && proper(argument) => {
                info(&path)?;
                let folder = path.rsplit_once('/')?.0;
                let name = if argument.eq_ignore_ascii_case(title) { argument.into() } else { free(folder, argument)? };
                let new = format!("{folder}/{name}");
                (new.len() <= MAX_PATH && fs::rename(&path, &new) == 0).then_some(name)
            }
            _ => None,
        }
    }
}
