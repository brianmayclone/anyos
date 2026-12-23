//! Finds function and source line of addresses in Linux programs, anyOS
//! programs, drivers and the kernel. Every compiler brings the tool along.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, process};

use super::linux_tool::LinuxTool;
use super::profile::{self, Places};
use super::{file_manager, workspace};

pub const FINDER: &str = "/usr/bin/addr2line";

/// Addresses of one file that wait for their names.
pub struct Search {
    pub file: String,
    /// For drivers, whose sections all begin at zero.
    pub section: Option<String>,
    /// The address in the file and in memory.
    pub addresses: Vec<(u64, u64)>,
}

/// Asks for one file after the other, without waiting.
pub struct Finder {
    /// Two at the same time must not share a file.
    name: &'static str,
    searches: Vec<Search>,
    pub places: Places,
    /// Files are named as Linux sees them.
    linux: bool,
    tool: Option<LinuxTool>,
    answer: Vec<u8>,
}

impl Finder {
    pub fn new(name: &'static str, searches: Vec<Search>, places: Places, linux: bool) -> Self {
        Self { name, searches, places, linux, tool: None, answer: Vec::new() }
    }

    fn list(&self) -> String {
        format!("/home/lxe-{}/.anycode-{}-{}.addresses", process::getuid(), process::getpid(), self.name)
    }

    /// To be called from time to time. True when all have been asked for.
    pub fn poll(&mut self) -> bool {
        if let Some(tool) = &self.tool {
            let ended = tool.ended();
            let mut data = tool.read();
            while ended && !data.is_empty() {
                self.answer.append(&mut data);
                data = tool.read();
            }
            self.answer.append(&mut data);
            if !ended {
                return false;
            }
            self.tool = None;
            let found = profile::places(&String::from_utf8_lossy(&core::mem::take(&mut self.answer)));
            if let Some(search) = self.searches.pop() {
                for (inside, address) in search.addresses {
                    if let Some(place) = found.get(&inside) {
                        self.places.insert(address, place.clone());
                    }
                }
            }
        }
        let list = self.list();
        while let Some(search) = self.searches.last() {
            let section = search.section.as_ref().map_or(String::new(), |s| format!("-j {s} "));
            let file = if self.linux {
                Some(search.file.clone())
            } else {
                workspace::relative(&search.file, workspace::LINUX).map(String::from)
            };
            let text: Vec<String> = search.addresses.iter().map(|a| format!("{:x}", a.0)).collect();
            let written = file_manager::write_file(&format!("{}{list}", workspace::LINUX), text.join("\n").as_bytes());
            self.tool = file.filter(|_| written).and_then(|file| {
                LinuxTool::start(self.name, &format!("run --user {FINDER} -a -i -f -C {section}-e {file} @{list}"))
            });
            if self.tool.is_some() {
                return false;
            }
            self.searches.pop();
        }
        fs::unlink(&format!("{}{list}", workspace::LINUX));
        true
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        if let Some(tool) = &self.tool {
            tool.kill();
        }
    }
}

/// Name, start and size of the parts of a driver file in memory. `loads` has
/// the addresses of its sections, for each time it was loaded.
pub fn parts(module: &str, loads: &[Vec<u64>]) -> Vec<(String, u64, u64)> {
    let sections = file_manager::read_file(module).and_then(|f| profile::sections(&f)).unwrap_or_default();
    let mut out = Vec::new();
    for ((name, size), start) in loads.iter().flat_map(|starts| sections.iter().zip(starts)) {
        // It becomes part of a command.
        if name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
            out.push((name.clone(), *start, *size));
        }
    }
    out
}
