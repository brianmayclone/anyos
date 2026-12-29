//! The files an app makes in the folders of the user. It only has empty files
//! in their place, see runtime/native/shared.cpp. Everything it does with them
//! arrives here, is checked and done with the real ones. Only files that the
//! app made itself, see `libaxe::files`; for others it has to ask the user.
//!
//! Every process of the app has a connection of its own and a thread here,
//! which sleeps until there is a request.
use crate::folders::info;
use anyos_std::net::LxeStream;
use anyos_std::process::Thread;
use anyos_std::{format, fs, println, process, user_dirs, String, Vec};
use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};
use libaxe::files::{self, Files};
use libuserdirs::{android, Account};

const OPEN: u32 = 1;
const RENAME: u32 = 2;
const REMOVE: u32 = 3;
const LIST: u32 = 4;

/// Flags of `OPEN`, as in shared.cpp.
const WRITE: u32 = 1;
const APPEND: u32 = 2;
const CREATE: u32 = 4;
const TRUNCATE: u32 = 8;
const EXCLUSIVE: u32 = 16;
/// Flag of `RENAME`: everything in a folder.
const TREE: u32 = 1;

/// Numbers of errors in Linux.
const ENOENT: i32 = -2;
const EIO: i32 = -5;
const EACCES: i32 = -13;
const EEXIST: i32 = -17;
const EXDEV: i32 = -18;
const EINVAL: i32 = -22;
const ENOSPC: i32 = -28;
const ENAMETOOLONG: i32 = -36;
/// It was one of the app, but the user has removed or moved it.
const ESTALE: i32 = -116;

/// Operation, flags and the lengths of two names.
const HEAD: usize = 16;
const MAX_NAMES: usize = 8192;
/// Longer paths would be cut off by the system.
const MAX_PATH: usize = 255;
const MAX_PROCESSES: usize = 32;
const STACK: usize = 256 * 1024;

struct Own {
    account: Account,
    files: Files,
    record: String,
    /// The open record, and whether it has lines that a loss of power could take.
    file: u32,
    fresh: bool,
    /// Connections that no thread has taken yet, and how many threads there are.
    waiting: Vec<LxeStream>,
    threads: usize,
}

struct Shared {
    taken: AtomicBool,
    own: UnsafeCell<Option<Own>>,
}

// SAFETY: only reached through a `Guard`, and there is one at a time.
unsafe impl Sync for Shared {}

struct Guard;

static OWN: Shared = Shared { taken: AtomicBool::new(false), own: UnsafeCell::new(None) };

impl Shared {
    fn lock(&self) -> Guard {
        while self.taken.swap(true, Ordering::Acquire) {
            process::yield_cpu();
        }
        Guard
    }
}

impl Deref for Guard {
    type Target = Option<Own>;
    fn deref(&self) -> &Self::Target {
        unsafe { &*OWN.own.get() }
    }
}

impl DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *OWN.own.get() }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        OWN.taken.store(false, Ordering::Release);
    }
}

/// Get ready for an app. Without it nothing of the user is reachable.
pub fn prepare(package: &str) {
    user_dirs::ensure();
    let (Some(account), Some(store)) = (user_dirs::account(), libaxe::store_dir()) else { return };
    for folder in [store.clone(), format!("{store}/apps")] {
        let _ = crate::apps::folder(&folder, crate::apps::PRIVATE);
    }
    let record = files::record(&store, package);
    let old = fs::read_to_string(&record).unwrap_or_default();
    let files = Files::of(&old);
    // Without outdated lines, and never with a last one that was cut off.
    let text = files.text();
    if text != old && fs::write_bytes(&record, text.as_bytes()).is_err() {
        println!("AXE_FILES_NOT_SAVED");
        return;
    }
    fs::chmod(&record, crate::apps::PRIVATE);
    let file = fs::open(&record, fs::O_WRITE | fs::O_APPEND);
    if file != u32::MAX {
        *OWN.lock() = Some(Own { account, files, record, file, fresh: false, waiting: Vec::new(), threads: 0 });
    }
}

/// Whether the file at this place below the folder of the user is one of the app.
pub fn owns(place: &str) -> bool {
    OWN.lock().as_ref().is_some_and(|o| o.files.owns(place))
}

/// Serve one more process of the app. Takes the descriptor in any case.
pub fn connect(fd: u32) {
    let stream = LxeStream::from_raw(fd);
    let mut own = OWN.lock();
    let Some(o) = own.as_mut().filter(|o| o.threads < MAX_PROCESSES) else { return };
    o.waiting.push(stream);
    o.threads += 1;
    drop(own);
    match Thread::spawn_with_stack(serve, STACK, "axe-files") {
        // It ends with the process it serves. Dropping it would wait for that.
        Ok(thread) => thread.detach(),
        Err(_) => {
            if let Some(o) = OWN.lock().as_mut() {
                o.waiting.pop();
                o.threads -= 1;
            }
        }
    }
}

fn serve() {
    let Some(stream) = OWN.lock().as_mut().and_then(|o| o.waiting.pop()) else { return };
    let mut input = Vec::new();
    while take(&stream, &mut input).is_some() {}
    if let Some(o) = OWN.lock().as_mut() {
        o.store();
        o.threads -= 1;
    }
}

/// Wait for one request and answer it. None when the process has gone.
fn take(stream: &LxeStream, input: &mut Vec<u8>) -> Option<()> {
    let need = |input: &Vec<u8>| -> Option<usize> {
        let word = |i: usize| input.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let (Some(a), Some(b)) = (word(2), word(3)) else { return Some(HEAD) };
        (a <= MAX_NAMES && b <= MAX_NAMES).then_some(HEAD + a + b)
    };
    while input.len() < need(input)? {
        if stream.available()? == 0 {
            if !stream.wait_readable(1000) {
                if let Some(o) = OWN.lock().as_mut() {
                    o.store();
                }
            }
            continue;
        }
        let mut part = [0; 4096];
        let size = part.len().min(need(input)? - input.len());
        let n = stream.read(&mut part[..size]);
        if n <= 0 {
            return None;
        }
        input.extend_from_slice(&part[..n as usize]);
    }
    let word = |i: usize| u32::from_le_bytes([input[i * 4], input[i * 4 + 1], input[i * 4 + 2], input[i * 4 + 3]]);
    let (operation, flags, first) = (word(0), word(1), word(2) as usize);
    let (one, two) = input[HEAD..].split_at(first);
    let mut file = None;
    let mut text = String::new();
    let result = match (core::str::from_utf8(one), core::str::from_utf8(two), OWN.lock().as_mut()) {
        (Ok(one), Ok(two), Some(o)) => match operation {
            OPEN => o.open(one, flags).map(|fd| file = Some(fd)),
            RENAME if flags & TREE != 0 => o.rename_all(one, two),
            RENAME => o.rename(one, two),
            REMOVE => o.remove(one),
            LIST => {
                text = o.list();
                Ok(())
            }
            _ => Err(EINVAL),
        },
        _ => Err(EINVAL),
    };
    input.clear();
    let mut answer = Vec::from(result.err().unwrap_or(0).to_le_bytes());
    answer.extend_from_slice(&(text.len() as u32).to_le_bytes());
    answer.extend_from_slice(text.as_bytes());
    let sent = send(stream, &answer, file);
    if let Some(fd) = file {
        fs::close(fd);
    }
    sent
}

fn send(stream: &LxeStream, bytes: &[u8], file: Option<u32>) -> Option<()> {
    let (mut rest, mut file) = (bytes, file);
    while !rest.is_empty() {
        match stream.send(rest, file.as_slice()) {
            n if n > 0 => {
                rest = &rest[(n as usize).min(rest.len())..];
                file = None;
            }
            -11 => process::sleep(1),
            _ => return None,
        }
    }
    Some(())
}

impl Own {
    fn real(&self, place: &str) -> Result<String, i32> {
        let path = format!("{}/{place}", self.account.home());
        if path.len() <= MAX_PATH { Ok(path) } else { Err(ENAMETOOLONG) }
    }

    /// Where a new file with this name belongs. None for names outside of the
    /// folders of the user, the app keeps those files for itself.
    fn target(&self, name: &str) -> Option<String> {
        let path = android::real(&format!("/data/media/{name}"), &self.account)?;
        let place = path.strip_prefix(self.account.home())?.strip_prefix('/')?;
        // Not one of the folders itself
        place.contains('/').then(|| place.into())
    }

    /// Before the file itself is touched.
    fn note(&mut self, line: Option<String>) -> Result<(), i32> {
        let line = line.ok_or(EACCES)?;
        self.fresh = true;
        if fs::write(self.file, line.as_bytes()) as usize == line.len() {
            return Ok(());
        }
        // Part of it may be there. Start again with what is known.
        let whole = fs::write_bytes(&self.record, self.files.text().as_bytes()).is_ok();
        fs::close(self.file);
        self.file = fs::open(&self.record, fs::O_WRITE | fs::O_APPEND);
        if whole { Ok(()) } else { Err(ENOSPC) }
    }

    fn store(&mut self) {
        if core::mem::take(&mut self.fresh) {
            fs::fsync(self.file as i32);
        }
    }

    /// The real path of a file of the app, without a link on the way.
    fn known(&mut self, name: &str) -> Result<String, i32> {
        let place = String::from(self.files.place(name).ok_or(ENOENT)?);
        let path = self.real(&place)?;
        if self.plain(&place, false).is_ok() && info(&path).is_some_and(|(kind, ..)| kind == 0) {
            return Ok(path);
        }
        // Whatever comes to this place later belongs to somebody else.
        let line = self.files.remove(name);
        self.note(line)?;
        Err(ESTALE)
    }

    /// Every folder above has to be a real one. Makes those that are missing.
    fn plain(&self, place: &str, make: bool) -> Result<(), i32> {
        for (slash, _) in place.match_indices('/') {
            let path = self.real(&place[..slash])?;
            let mut stat = [0; 7];
            match info(&path) {
                Some((1, ..)) => {}
                None if make && fs::lstat(&path, &mut stat) != 0 => {
                    if fs::mkdir(&path) != 0 {
                        return Err(EACCES);
                    }
                    self.give(&path);
                }
                _ => return Err(EACCES),
            }
        }
        Ok(())
    }

    /// The Linux programs of an administrator are somebody else.
    fn give(&self, path: &str) {
        if process::getuid() == 0 {
            fs::chown(path, self.account.owner(), self.account.owner());
        }
    }

    /// A place for a file, with a number if something else is there.
    fn free(&self, wanted: &str) -> Result<String, i32> {
        self.plain(wanted, true)?;
        let mut stat = [0; 7];
        for n in 0..1000 {
            let place = files::numbered(wanted, n);
            if !self.files.owns(&place) && fs::lstat(&self.real(&place)?, &mut stat) != 0 {
                return Ok(place);
            }
        }
        Err(EEXIST)
    }

    fn open(&mut self, name: &str, flags: u32) -> Result<u32, i32> {
        let mut mode = if flags & WRITE != 0 { fs::O_WRITE } else { 0 };
        if flags & WRITE != 0 && flags & APPEND != 0 {
            mode |= fs::O_APPEND;
        }
        match self.known(name) {
            Ok(_) if flags & CREATE != 0 && flags & EXCLUSIVE != 0 => return Err(EEXIST),
            Ok(path) => {
                if flags & TRUNCATE != 0 {
                    mode |= fs::O_TRUNC;
                }
                return Some(fs::open(&path, mode)).filter(|fd| *fd != u32::MAX).ok_or(EACCES);
            }
            Err(ENOENT | ESTALE) if flags & CREATE != 0 => {}
            Err(e) => return Err(e),
        }
        let wanted = self.target(name).ok_or(EXDEV)?;
        if !wanted.split('/').all(crate::folders::proper) {
            return Err(EINVAL); // No such name on the drive
        }
        let place = self.free(&wanted)?;
        let path = self.real(&place)?;
        let line = self.files.add(name, &place);
        self.note(line)?;
        let fd = fs::open(&path, mode | fs::O_CREATE);
        if fd == u32::MAX {
            let line = self.files.remove(name);
            self.note(line)?;
            return Err(EACCES);
        }
        self.give(&path);
        Ok(fd)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), i32> {
        let path = self.known(from)?;
        if from == to {
            return Ok(());
        }
        let old = String::from(self.files.place(from).ok_or(ENOENT)?);
        let wanted = self.target(to).ok_or(EXDEV)?;
        let replaced = match self.known(to) {
            Ok(path) => Some(path),
            Err(ENOENT | ESTALE) => None,
            Err(e) => return Err(e),
        };
        // Only the capital letters change, or it takes the place of another
        // file of the app.
        if !wanted.split('/').all(crate::folders::proper) {
            return Err(EINVAL);
        }
        let (place, new_name) = match self.files.place(to) {
            Some(place) => (String::from(place), false),
            None if wanted.to_lowercase() == old.to_lowercase() => (wanted, false),
            None => (self.free(&wanted)?, true),
        };
        let new = self.real(&place)?;
        let line = self.files.rename(from, to, &place);
        self.note(line)?;
        // Somebody else may have taken the name since.
        let done = if new_name { fs::rename_new(&path, &new) } else if fs::rename(&path, &new) == 0 { Ok(()) } else { Err(-EIO) };
        if done.is_ok() {
            return Ok(());
        }
        // Back to what it was.
        let line = self.files.rename(to, from, &old);
        self.note(line)?;
        if replaced.is_some_and(|path| info(&path).is_some()) {
            let line = self.files.add(to, &place);
            self.note(line)?;
        }
        Err(done.map_or_else(|error| -error, |_| EIO))
    }

    fn rename_all(&mut self, from: &str, to: &str) -> Result<(), i32> {
        let start = format!("{from}/");
        let names: Vec<String> = self.files.all().filter_map(|(name, _)| name.strip_prefix(&start)).map(String::from).collect();
        // All or nothing, as far as that is known before.
        if names.iter().any(|name| self.target(&format!("{to}/{name}")).is_none()) {
            return Err(EXDEV);
        }
        for name in names {
            match self.rename(&format!("{start}{name}"), &format!("{to}/{name}")) {
                Ok(()) | Err(ESTALE) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<(), i32> {
        let path = self.known(name)?;
        if fs::unlink(&path) != 0 {
            return Err(EACCES);
        }
        let line = self.files.remove(name);
        self.note(line)
    }

    /// All names, for the empty files of the app: `+` in front of those that
    /// are there and `-` of those that the user has removed meanwhile.
    fn list(&mut self) -> String {
        let names: Vec<String> = self.files.all().map(|(name, _)| name.into()).collect();
        let mut out = String::new();
        for name in names {
            out.push(if self.known(&name).is_ok() { '+' } else { '-' });
            out.push_str(&name);
            out.push('\0');
        }
        out
    }
}
