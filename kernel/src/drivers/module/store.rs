//! Drivers on the disk that did not come with anyOS, with a list of what became
//! of them: those of the owner (`own`) and those that stay after a visit
//! (`stay`). They start after all others.
//!
//! Each start writes which drivers are on trial before it loads one. The kernel
//! writes the files itself, see `kept`.
use super::{kept, live, services};
use crate::{crypto::sha256::sha256_hex, fs::vfs, sync::mutex::Mutex};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[path = "../../../../drivers/module/stay.rs"]
pub(super) mod stay;
#[path = "../../../../drivers/module/trial.rs"]
pub(super) mod trial;
pub(super) use stay::Kept;
pub(super) use trial::{Entry, State};
use trial::Outcome;

const MOST: usize = 32;
/// The system has to run this long after somebody has signed in, or without.
const PROVED_MS: u32 = 60_000;
const PROVED_ALONE_MS: u32 = 600_000;
/// When somebody signed in, 0 for not yet.
static SIGNED_IN: AtomicU32 = AtomicU32::new(0);

pub(super) fn now() -> u32 {
    (services::ak_time_ns() / 1_000_000) as u32
}
pub(super) fn signed_in() {
    let _ = SIGNED_IN.compare_exchange(0, now().max(1), Relaxed, Relaxed);
}

/// What differs between the two.
pub(super) struct Rules {
    pub folder: &'static str,
    pub list: &'static str,
    pub parse: fn(&str) -> Kept,
    pub text: fn(&Kept) -> String,
    /// Judges the last start. True if something changed.
    pub judge: fn(&mut Kept) -> bool,
    /// Every reason not to load this file.
    pub check: fn(&str, &[u8]) -> Result<(), String>,
    pub begin: fn(&str, &[u8]),
    /// For messages: "installed by …", and once the start has proved itself
    pub from: &'static str,
    pub proved: &'static str,
}

/// What this start knows about a driver.
#[derive(Clone, Default)]
struct Note {
    name: String,
    /// This very file was started with the system.
    started: bool,
    /// Why it was not started, although it is on.
    skipped: String,
    /// The computer cannot sleep while it runs.
    awake: bool,
}
pub(super) struct Known {
    pub kept: Kept,
    notes: Vec<Note>,
    /// The list is there but cannot be read. Nothing loads in this start, and
    /// nothing is written, because that would replace the real list.
    unreadable: bool,
}
impl Known {
    fn note(&mut self, name: &str) -> &mut Note {
        let at = self.notes.iter().position(|n| n.name == name).unwrap_or_else(|| {
            self.notes.push(Note { name: name.into(), ..Note::default() });
            self.notes.len() - 1
        });
        &mut self.notes[at]
    }
}

/// Name, state, reason, and whether the computer cannot sleep.
pub(super) type Line = (String, &'static str, String, bool);

pub(super) struct Store {
    rules: Rules,
    /// None until the list was read.
    known: Mutex<Option<Known>>,
}

pub(super) enum Refused {
    Full,
    Disk,
    Unreadable,
}

impl Store {
    pub const fn new(rules: Rules) -> Self {
        Self { rules, known: Mutex::new(None) }
    }

    pub fn path(&self, name: &str) -> String {
        format!("{}/{name}.mod", self.rules.folder)
    }
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        kept::read(self.rules.folder, &self.path(name))
    }
    /// True once it is on the disk.
    pub fn write(&self, name: &str, file: &[u8]) -> bool {
        kept::write(self.rules.folder, &self.path(name), file)
    }
    pub fn save(&self, known: &Known) -> bool {
        !known.unreadable && kept::write(self.rules.folder, self.rules.list, (self.rules.text)(&known.kept).as_bytes())
    }
    pub fn delete(&self, name: &str) {
        let _internal = vfs::enter::Internal::begin();
        let _ = vfs::delete(&self.path(name));
        vfs::sync_all();
    }

    pub fn with<T>(&self, run: impl FnOnce(&mut Known) -> T) -> T {
        let mut known = self.known.lock();
        let known = known.get_or_insert_with(|| {
            let list = kept::find(self.rules.folder, self.rules.list);
            let unreadable = list.is_err();
            if unreadable {
                crate::serial_println!("Module: the list {} cannot be read, none of its drivers loads", self.rules.list);
            }
            let kept = list.ok().flatten().map_or(Kept::default(), |data| (self.rules.parse)(&String::from_utf8_lossy(&data)));
            let mut known = Known { kept, notes: Vec::new(), unreadable };
            if (self.rules.judge)(&mut known.kept) {
                self.save(&known);
            }
            known
        });
        run(known)
    }

    /// Whether there is something to start.
    pub fn any(&self) -> bool {
        vfs::lstat(self.rules.list).is_ok() && self.with(|k| k.kept.list.iter().any(|e| e.state == State::On))
    }

    /// `taken`: a driver of anyOS has this name.
    pub fn start(&'static self, taken: impl Fn(&str) -> bool) {
        let trying = self.with(|known| {
            let mut files = Vec::new();
            for at in 0..known.kept.list.len() {
                let entry = known.kept.list[at].clone();
                let name = &entry.name;
                let content = self.read(name);
                known.note(name).awake = content.as_ref().is_some_and(|f| !sleeps(f));
                if entry.state != State::On {
                    continue;
                }
                let file = content.filter(|f| sha256_hex(f)[..] == *entry.sum.as_bytes());
                let why = match file {
                    _ if taken(name) => "A driver of anyOS has the same name".into(),
                    None => "Its file was changed or is missing. Install it again".into(),
                    Some(file) => match (self.rules.check)(name, &file) {
                        Ok(()) => {
                            files.push((name.clone(), file));
                            known.kept.list[at].state = State::Trial;
                            continue;
                        }
                        Err(why) => why,
                    },
                };
                crate::serial_println!("Module {}: not loaded, {}", name, why);
                known.note(name).skipped = why;
            }
            // Without the mark on the disk a crash would repeat at every start.
            if !files.is_empty() && !self.save(known) {
                crate::serial_println!("Module: drivers {} are not loaded, the disk cannot be written", self.rules.from);
                for (name, _) in &files {
                    known.kept.list.iter_mut().filter(|e| e.name == *name).for_each(|e| e.state = State::On);
                    known.note(name).skipped = "The disk could not be written".into();
                }
                files.clear();
            }
            for (name, _) in &files {
                known.note(name).started = true;
            }
            files
        });
        if trying.is_empty() {
            return;
        }
        for (name, file) in &trying {
            crate::serial_println!("Module {}: starting, {}", name, self.rules.from);
            (self.rules.begin)(name, file);
        }
        if !services::thread(watch, self) {
            crate::serial_println!("Module: no thread to watch drivers {}", self.rules.from);
        }
    }

    fn finish(&self, known: &mut Known, leaving: bool) {
        let mut changed = false;
        for entry in known.kept.list.iter_mut().filter(|e| e.state == State::Trial) {
            trial::finish(entry, outcome(&entry.name), leaving);
            changed = true;
            if entry.state == State::Blocked {
                crate::serial_println!("Module {}: blocked, {}", entry.name, entry.why);
            }
        }
        if changed {
            // An early shutdown proves nothing.
            known.kept.stops *= leaving as u32;
            self.save(known);
        }
    }

    /// An orderly shutdown is no crash. Runs while the other processors do.
    pub fn leaving(&self) {
        if let Some(Some(known)) = self.known.try_lock().as_deref_mut() {
            self.finish(known, true);
        }
    }

    /// None of those that were started has failed.
    pub fn sound(&self) -> bool {
        self.with(|k| k.notes.iter().filter(|n| n.started).all(|n| !matches!(outcome(&n.name), Outcome::Failed(_))))
    }

    pub fn has(&self, name: &str) -> bool {
        self.with(|k| k.kept.list.iter().any(|e| e.name == name))
    }

    /// Replaces one with the same name.
    pub fn add(&self, name: &str, file: &[u8], state: State) -> Result<(), Refused> {
        let sum = String::from_utf8_lossy(&sha256_hex(file)).into_owned();
        self.with(|known| {
            if known.unreadable {
                return Err(Refused::Unreadable);
            }
            let before = known.kept.list.iter().position(|e| e.name == name);
            if before.is_none() && known.kept.list.len() >= MOST {
                return Err(Refused::Full);
            }
            if !self.write(name, file) {
                return Err(Refused::Disk);
            }
            let before = before.map(|at| known.kept.list.remove(at));
            known.kept.list.push(Entry { name: name.into(), sum, state, why: String::new() });
            if self.save(known) {
                *known.note(name) = Note { name: name.into(), awake: !sleeps(file), ..Note::default() };
                return Ok(());
            }
            // As on the disk. The start notices that the file is another one.
            known.kept.list.pop();
            known.kept.list.extend(before);
            Err(Refused::Disk)
        })
    }

    /// One that runs stays until the next start of the system.
    pub fn remove(&self, name: &str) -> i32 {
        self.with(|known| {
            if known.unreadable {
                return live::EIO;
            }
            let Some(at) = known.kept.list.iter().position(|e| e.name == name) else { return live::ENOENT };
            let entry = known.kept.list.remove(at);
            if !self.save(known) {
                known.kept.list.insert(at, entry);
                return live::EIO;
            }
            known.notes.retain(|n| n.name != name);
            self.delete(name);
            0
        })
    }

    pub fn lines(&self) -> Vec<Line> {
        self.with(|known| {
            let notes = &known.notes;
            let line = |e: &Entry| {
                let note = notes.iter().find(|n| n.name == e.name).cloned().unwrap_or_default();
                let (state, why) = match e.state {
                    State::Blocked => ("blocked", e.why.clone()),
                    State::Offered => ("offered", String::new()),
                    _ if note.started => live::outcome(&e.name).unwrap_or(("waiting", String::new())),
                    _ if !note.skipped.is_empty() => ("skipped", note.skipped),
                    _ => ("waiting", String::new()),
                };
                (e.name.clone(), state, why, note.awake)
            };
            known.kept.list.iter().map(line).collect()
        })
    }
}

/// A module names every service that it uses.
fn sleeps(file: &[u8]) -> bool {
    file.windows(10).any(|w| w == b"\0ak_power\0")
}

fn outcome(name: &str) -> Outcome {
    match live::outcome(name) {
        Some(("running", _)) => Outcome::Running,
        Some(("starting", _)) => Outcome::Starting,
        Some((_, why)) => Outcome::Failed(why),
        None => Outcome::Failed("It could not be loaded".into()),
    }
}

/// Ends the trial once the system has proved to work.
fn watch(store: usize) {
    // SAFETY: `start` passes a static.
    let store = unsafe { &*(store as *const Store) };
    loop {
        services::ak_sleep_us(1_000_000);
        let since = SIGNED_IN.load(Relaxed);
        let proved = since != 0 && now().wrapping_sub(since) >= PROVED_MS;
        if proved || now() >= PROVED_ALONE_MS {
            break;
        }
    }
    store.with(|known| store.finish(known, false));
    crate::serial_println!("Module: the system runs with {}", store.rules.proved);
}
