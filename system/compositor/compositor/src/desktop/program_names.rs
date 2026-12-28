// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Names of the programs behind the windows, for the menu bar.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{i18n, icons, sys};

const RECORD_SIZE: usize = 80;

/// Display names by process name. Programs without a bundle have none.
#[derive(Default)]
pub struct ProgramNames(Vec<(String, Option<String>)>);

impl ProgramNames {
    /// The translated name in the bundle of the program that owns a window.
    pub fn of_owner(&mut self, tid: u32) -> Option<&str> {
        let process = process_name(&sys::threads()?, tid)?;
        let index = match self.0.iter().position(|(known, _)| *known == process) {
            Some(index) => index,
            None => {
                let name = icons::find_app_bundle_by_process_name(&process)
                    .map(|bundle| icons::app_bundle_name(&bundle));
                self.0.push((process, name));
                self.0.len() - 1
            }
        };
        self.0[index].1.as_deref().map(|name| i18n::t(name))
    }
}

/// Name of the process of `tid`. A window can belong to a further thread.
fn process_name(records: &[u8], mut tid: u32) -> Option<String> {
    let word = |record: &[u8], at: usize| u32::from_le_bytes(record[at..at + 4].try_into().unwrap());
    for _ in 0..4 {
        let record = records.chunks_exact(RECORD_SIZE).find(|record| word(record, 0) == tid)?;
        if record[7] & 1 != 0 {
            tid = word(record, 60);
            continue;
        }
        let name = &record[8..32];
        let end = name.iter().position(|&byte| byte == 0).unwrap_or(name.len());
        return core::str::from_utf8(&name[..end]).ok().filter(|name| !name.is_empty()).map(String::from);
    }
    None
}
