//! Per-process environment variables.
//!
//! Environment variables are stored in a global table keyed by page directory
//! physical address (so all threads in the same process share the same env).
//! Accessed via SYS_SETENV / SYS_GETENV syscalls.

use crate::sync::spinlock::Spinlock;
use alloc::string::String;
use alloc::vec::Vec;

struct EnvEntry {
    key: String,
    value: String,
}

struct ProcessEnv {
    /// Page directory physical address (identifies the process).
    pd: u64,
    entries: Vec<EnvEntry>,
}

static ENV_TABLE: Spinlock<Vec<ProcessEnv>> = Spinlock::new(Vec::new());

/// Set an environment variable for the process identified by `pd`.
/// If the key already exists, its value is updated.
pub fn set(pd: u64, key: &str, value: &str) {
    let mut table = ENV_TABLE.lock();
    // Find or create the process env
    let proc_env = if let Some(pe) = table.iter_mut().find(|pe| pe.pd == pd) {
        pe
    } else {
        table.push(ProcessEnv {
            pd,
            entries: Vec::new(),
        });
        table.last_mut().unwrap()
    };
    // Update existing or insert new
    if let Some(entry) = proc_env.entries.iter_mut().find(|e| e.key == key) {
        entry.value = String::from(value);
    } else {
        proc_env.entries.push(EnvEntry {
            key: String::from(key),
            value: String::from(value),
        });
    }
}

/// Get an environment variable for the process identified by `pd`.
/// Returns the value as a String, or None if not found.
pub fn get(pd: u64, key: &str) -> Option<String> {
    let table = ENV_TABLE.lock();
    if let Some(pe) = table.iter().find(|pe| pe.pd == pd) {
        if let Some(entry) = pe.entries.iter().find(|e| e.key == key) {
            return Some(entry.value.clone());
        }
    }
    None
}

/// Remove an environment variable.
pub fn unset(pd: u64, key: &str) {
    let mut table = ENV_TABLE.lock();
    if let Some(pe) = table.iter_mut().find(|pe| pe.pd == pd) {
        pe.entries.retain(|e| e.key != key);
    }
}

/// List all environment variables for a process.
/// Returns list of "KEY=VALUE\0" entries packed into a buffer.
/// Returns total bytes needed (even if buffer is too small).
pub fn list(pd: u64, buf: &mut [u8]) -> usize {
    let table = ENV_TABLE.lock();
    let mut offset = 0usize;
    if let Some(pe) = table.iter().find(|pe| pe.pd == pd) {
        for entry in &pe.entries {
            let needed = entry.key.len() + 1 + entry.value.len() + 1; // "KEY=VALUE\0"
            if offset + needed <= buf.len() {
                buf[offset..offset + entry.key.len()].copy_from_slice(entry.key.as_bytes());
                buf[offset + entry.key.len()] = b'=';
                let val_start = offset + entry.key.len() + 1;
                buf[val_start..val_start + entry.value.len()]
                    .copy_from_slice(entry.value.as_bytes());
                buf[val_start + entry.value.len()] = 0;
            }
            offset += needed;
        }
    }
    offset
}

/// All variables of a process
pub fn entries(pd: u64) -> Vec<(String, String)> {
    let table = ENV_TABLE.lock();
    table.iter().find(|pe| pe.pd == pd).map_or_else(Vec::new, |pe| {
        pe.entries.iter().map(|e| (e.key.clone(), e.value.clone())).collect()
    })
}

/// Clone all environment variables from one process to another (for fork).
pub fn clone_env(src_pd: u64, dst_pd: u64) {
    clone_selected(src_pd, dst_pd, |_| true);
}

/// Copy the variables whose names are wanted from one process to another.
pub fn clone_selected(src_pd: u64, dst_pd: u64, wanted: impl Fn(&str) -> bool) {
    // Collect entries under lock, then set them outside the lock
    let entries: Vec<(String, String)> = {
        let table = ENV_TABLE.lock();
        if let Some(pe) = table.iter().find(|pe| pe.pd == src_pd) {
            pe.entries
                .iter()
                .filter(|e| wanted(&e.key))
                .map(|e| (e.key.clone(), e.value.clone()))
                .collect()
        } else {
            Vec::new()
        }
    };
    for (key, value) in entries {
        set(dst_pd, &key, &value);
    }
}

/// Rekey environment variables from old PD to new PD (for exec).
/// Moves all entries in-place without cloning.
pub fn rekey_env(old_pd: u64, new_pd: u64) {
    let mut table = ENV_TABLE.lock();
    if let Some(pe) = table.iter_mut().find(|pe| pe.pd == old_pd) {
        pe.pd = new_pd;
    }
}

/// Clean up all environment variables for a process (on process exit).
pub fn cleanup(pd: u64) {
    let mut table = ENV_TABLE.lock();
    table.retain(|pe| pe.pd != pd);
}
