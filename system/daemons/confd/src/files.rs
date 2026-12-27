//! Which program opens which files, see `docs/file-types.md`. confd reads the
//! types from the bundles itself. So a program can only speak for a bundle
//! that it may write, and never for another program.
use crate::{ipc, schema, ConfState, ConfValue, Scope};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, icons, process};
use libdb_client::Database;
use libopen::types;

const SYSTEM: &str = "/Applications";
/// Android apps of the administrator account
const ROOT: &str = "/System/axe/Applications";
const DEFAULTS: &str = "files/defaults/ext";
const WRITER: &str = "confd";
const INFO_MAX: u32 = 32 * 1024;
const BUNDLES_MAX: usize = 4096;
/// Reading a folder keeps all other programs waiting.
const FOLDER_PAUSE_MS: u64 = 5_000;

/// The records of one user or of the system.
struct Records<'a> {
    db: &'a Database,
    state: &'a mut ConfState,
    scope: Scope,
    owner: u16,
    changes: u32,
}

impl Records<'_> {
    fn finish(&self, what: &str, started: u64) {
        if self.changes != 0 {
            let _ = self.db.flush();
        }
        anyos_std::println!("[confd] file types: {} changes to {} in {} ms", self.changes, what, ipc::now_ms() - started);
    }

    fn put(&mut self, path: &str, value: &str) {
        let canonical = ipc::canonical_path(self.scope, self.owner, path);
        let value = ConfValue::String(value.into());
        if self.state.find_entry(&canonical).is_some_and(|entry| entry.value.as_ref() == Some(&value)) {
            return;
        }
        ipc::ensure_parent_dirs(self.db, self.state, self.scope, self.owner, 0, path, WRITER);
        let (entry, _) =
            self.state.upsert_value(self.scope, self.owner, &canonical, path, value, 0, WRITER, ipc::now_ms());
        if let Err(reason) = schema::persist_entry_deferred(self.db, &entry) {
            anyos_std::println!("confd: file types: {}", reason);
        }
        self.changes += 1;
    }

    fn remove(&mut self, path: &str) {
        ipc::delete_registry_subtree(self.db, self.state, self.scope, self.owner, path);
        self.changes += 1;
    }

    /// Stores what a bundle says, or forgets it.
    fn bundle(&mut self, app: &str) {
        let record = format!("{}/{}", types::PROGRAMS, types::key(app));
        let info = read_info(app);
        let opens = info.as_deref().and_then(|text| types::info(text, "opens")).map(types::clean);
        match opens.filter(|opens| !opens.is_empty()) {
            Some(opens) => {
                let file = app.rsplit('/').next().unwrap_or(app);
                let name = info.as_deref().and_then(|text| types::info(text, "name"));
                self.put(&format!("{record}/app"), app);
                self.put(&format!("{record}/name"), name.unwrap_or(file.trim_end_matches(".app")));
                self.put(&format!("{record}/opens"), &opens);
            }
            None if self.knows(&record) => self.remove(&record),
            None => {}
        }
    }

    fn knows(&self, path: &str) -> bool {
        self.state.find_entry(&ipc::canonical_path(self.scope, self.owner, path)).is_some()
    }

    /// Reads all bundles below a folder and forgets those that are gone.
    fn folder(&mut self, folder: &str) {
        let mut bundles = Vec::new();
        if is_real(folder, "") {
            icons::collect_app_bundles_from_dir(folder, &mut bundles);
        }
        bundles.retain(|app| types::is_bundle_in(app, folder) && is_real(app, folder));
        bundles.truncate(BUNDLES_MAX);
        let programs = ipc::canonical_path(self.scope, self.owner, types::PROGRAMS);
        for entry in self.state.list_prefix(&programs) {
            let Some(record) = entry.logical_path.strip_suffix("/app") else { continue };
            if let Some(ConfValue::String(app)) = &entry.value {
                if !bundles.contains(app) {
                    self.remove(record);
                }
            }
        }
        for app in &bundles {
            self.bundle(app);
        }
    }
}

/// Reads a bundle or a whole `Applications` folder again. An error if this
/// path is not the business of this user.
pub fn refresh(db: &Database, state: &mut ConfState, uid: u16, path: &str) -> Result<u32, &'static str> {
    const NO: &str = "invalid_path";
    let within = |folder: &str| path == folder || types::is_bundle_in(path, folder);
    let (scope, folder) = if within(SYSTEM) {
        (Scope::System, String::from(SYSTEM))
    } else {
        // What a user installed counts for this user only.
        (Scope::User, own_folder(uid).filter(|folder| within(folder)).ok_or(NO)?)
    };
    let owner = if scope == Scope::System { 0 } else { uid };
    if path == folder {
        let now = ipc::now_ms();
        state.folder_reads.retain(|(_, at)| now.saturating_sub(*at) < FOLDER_PAUSE_MS);
        if state.folder_reads.iter().any(|(who, _)| *who == uid) {
            return Err("busy");
        }
        state.folder_reads.push((uid, now));
    }
    let mut records = Records { db, state, scope, owner, changes: 0 };
    if path == folder {
        records.folder(&folder);
    } else if is_real(path, &folder) || fs::lstat(path, &mut [0; 7]) != 0 {
        records.bundle(path);
    } else {
        return Err(NO);
    }
    let changes = records.changes;
    if changes != 0 {
        let _ = db.flush();
    }
    Ok(changes)
}

/// Once after the start: the bundles for all.
pub fn read_system(db: &Database, state: &mut ConfState) {
    let started = ipc::now_ms();
    let mut records = Records { db, state, scope: Scope::System, owner: 0, changes: 0 };
    records.folder(SYSTEM);
    records.finish("programs", started);
}

/// Once after the start: the defaults of the system.
pub fn prepare(db: &Database, state: &mut ConfState) {
    let started = ipc::now_ms();
    let table = icons::MimeDb::load();
    let mut records = Records { db, state, scope: Scope::System, owner: 0, changes: 0 };
    let known = records.state.list_prefix(&ipc::canonical_path(Scope::System, 0, DEFAULTS));
    // What an administrator set stays.
    let own = |ending: &str| known.iter().find(|e| e.logical_path.rsplit('/').next() == Some(ending)).is_none_or(|e| e.writer_name == WRITER);
    for entry in table.entries() {
        if !entry.app.is_empty() && types::is_ending(&entry.ext) && own(&entry.ext) {
            records.put(&format!("{DEFAULTS}/{}", entry.ext), &entry.app);
        }
    }
    for entry in &known {
        let ending = entry.logical_path.rsplit('/').next().unwrap_or("");
        if entry.value.is_some() && entry.writer_name == WRITER && table.app_for_ext(ending).is_none() {
            records.remove(&entry.logical_path);
        }
    }
    records.finish("defaults", started);
}

fn own_folder(uid: u16) -> Option<String> {
    if uid == 0 {
        return Some(ROOT.into());
    }
    let mut buf = [0u8; 257];
    let len = process::gethomedir(uid, &mut buf) as usize;
    let home = core::str::from_utf8(buf.get(..len)?).ok()?.trim_end_matches(['/', '\0']);
    let name = home.strip_prefix("/Users/")?;
    (!matches!(name, "" | "." | "..") && !name.contains('/')).then(|| format!("{home}/Applications"))
}

/// Whether every step from `folder` down to `path` is a folder and no link.
/// confd may read everything, so a link must not lead it elsewhere.
fn is_real(path: &str, folder: &str) -> bool {
    let mut stat = [0u32; 7];
    let ends = path.match_indices('/').map(|(at, _)| at).chain([path.len()]);
    ends.filter(|&at| at >= folder.len().max(1))
        .all(|at| fs::lstat(&path[..at], &mut stat) == 0 && stat[0] == 1 && stat[2] & 1 == 0)
}

fn read_info(app: &str) -> Option<String> {
    let path = format!("{app}/Info.conf");
    let mut stat = [0u32; 7];
    if fs::lstat(&path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 || stat[1] > INFO_MAX {
        return None;
    }
    fs::read_to_string(&path).ok()
}
