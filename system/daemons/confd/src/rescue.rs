//! Opens the settings even if their file is damaged. Without them, no service
//! would start. A copy of the last good state takes the place of the file.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::fs;
use libdb_client::Database;

use crate::{schema, RegistryEntry, DB_PATH};

const COPY: &str = "/System/sysdb/config.db.good";
const NEW_COPY: &str = "/System/sysdb/config.db.good.new";
const DAMAGED: &str = "/System/sysdb/config.db.damaged";
const JOURNAL: &str = "/System/sysdb/config.db-journal";
/// Tells notifyd what to show after each sign-in until the next start.
const NOTICE: &str = "/System/sysdb/restored";
/// The first page of a database. A shorter file holds no settings.
const SMALLEST: u32 = 4096;

pub fn open() -> Result<(Database, Vec<RegistryEntry>), String> {
    fs::unlink(NOTICE);
    let emptied = size(DB_PATH).is_some_and(|n| n < SMALLEST) && size(COPY).is_some();
    let mut reason = String::from("the file is empty");
    if !emptied {
        match attempt() {
            Err(e) if e.starts_with("Corrupt database") => reason = e,
            other => return other,
        }
    }
    anyos_std::println!("[confd] {} is damaged: {}", DB_PATH, reason);
    if !emptied {
        fs::unlink(DAMAGED);
        if fs::rename(DB_PATH, DAMAGED) != 0 {
            return Err(reason);
        }
    }
    fs::unlink(JOURNAL);
    if let Ok(copy) = fs::read_to_vec(COPY) {
        if store(DB_PATH, &copy) {
            if let Ok(opened) = attempt() {
                return Ok(announce(opened, "copy"));
            }
        }
    }
    fs::unlink(DB_PATH);
    attempt().map(|opened| announce(opened, "defaults"))
}

fn announce<T>(opened: T, used: &str) -> T {
    anyos_std::println!("[confd] continuing with: {}", used);
    store(NOTICE, used.as_bytes());
    opened
}

fn attempt() -> Result<(Database, Vec<RegistryEntry>), String> {
    let db = Database::open(DB_PATH).ok_or_else(Database::last_open_error)?;
    schema::init_tables(&db);
    let entries = schema::load_entries(&db)?;
    Ok((db, entries))
}

fn size(path: &str) -> Option<u32> {
    fs::File::open(path).ok()?.metadata().ok().map(|meta| meta[1])
}

fn store(path: &str, data: &[u8]) -> bool {
    use fs::Write;
    let Ok(mut file) = fs::File::create(path) else { return false };
    file.write_all(data).is_ok() && fs::fsync(file.fd() as i32) && file.finish().is_ok()
}

/// Keep the current state for a start with a damaged file.
pub fn keep_copy(db: &Database) {
    if db.flush().is_err() {
        return;
    }
    let Ok(data) = fs::read_to_vec(DB_PATH) else { return };
    if fs::read_to_vec(COPY).is_ok_and(|old| old == data) {
        return;
    }
    if !store(NEW_COPY, &data) || fs::rename(NEW_COPY, COPY) != 0 {
        fs::unlink(NEW_COPY);
    }
}
