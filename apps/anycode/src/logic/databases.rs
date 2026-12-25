//! Starts the program that reads a database.
use alloc::{format, string::String};

use super::{extensions, linux_tool::{self, LinuxTool}, python, workloads, workspace};
use crate::util::path;

/// Rows that are shown at once.
pub const PAGE: i64 = 200;

pub enum Start {
    /// The program and the file, as Linux names it.
    Runs(LinuxTool, String),
    /// The tools have to be installed first.
    Missing,
    /// The Linux environment cannot see the file.
    Outside,
    Failed,
}

/// Looks only at the beginning: a database can be larger than the memory.
pub fn is_database(file: &str) -> bool {
    use anyos_std::fs::{File, Read};
    let mut begin = [0u8; 16];
    let Ok(length) = File::open(file).and_then(|mut file| file.read(&mut begin)) else { return false };
    super::database::is_database(path::basename(file), &begin[..length.min(16)])
}

pub fn installed() -> bool {
    workloads::ALL[workloads::DATABASE].installed()
}

pub fn start(id: u32, file: &str) -> Start {
    let Some(place) = workspace::relative(file, workspace::LINUX) else { return Start::Outside };
    if !installed() {
        crate::ui::workloads_dialog::offer(workloads::DATABASE);
        return Start::Missing;
    }
    if !linux_tool::home_ready() {
        return Start::Failed;
    }
    let Some(script) = extensions::script("anycode_database.py") else { return Start::Failed };
    let command = format!("run --user {} -u {script}", python::SYSTEM);
    LinuxTool::start(&format!("database{id}"), &command).map_or(Start::Failed, |tool| Start::Runs(tool, place.into()))
}
