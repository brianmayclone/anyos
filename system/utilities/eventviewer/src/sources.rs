//! The files of the log, opened with the rights of the user and nothing more.
use alloc::format;
use anyos_std::{fs, String, Vec};
use libsyslog::follow::{Files, Follower, Outcome};
use libsyslog::{crash, Origin, Store};

const LOG: &str = "/System/logs/system.log";
/// Where MXE keeps the reports of Mac programs of this user.
const REPORTS: &str = "Library/Logs/DiagnosticReports";
/// More than this many at once would only slow down the start.
const MOST_REPORTS: usize = 100;

struct Disk;

fn path(number: u32) -> String {
    if number == 0 { LOG.into() } else { format!("{LOG}.{number}") }
}

impl Files for Disk {
    fn size(&mut self, number: u32) -> Option<u32> {
        let mut info = [0u32; 7];
        (fs::stat(&path(number), &mut info) == 0 && info[0] == 0).then_some(info[1])
    }

    fn read(&mut self, number: u32, offset: u32, most: usize, out: &mut Vec<u8>) -> bool {
        let file = fs::open(&path(number), 0);
        if file == u32::MAX {
            return false;
        }
        let start = out.len();
        if fs::lseek(file, offset as i32, 0) == offset {
            out.resize(start + most, 0);
            let mut filled = start;
            while filled < out.len() {
                let n = fs::read(file, &mut out[filled..]) as usize;
                if n == 0 || n > out.len() - filled {
                    break;
                }
                filled += n;
            }
            out.truncate(filled);
        }
        fs::close(file);
        out.len() > start
    }
}

#[derive(Default)]
pub struct Reader {
    follower: Follower,
    /// Names of the reports that are in the store.
    reports: Vec<String>,
}

impl Reader {
    pub fn start(&mut self, store: &mut Store) -> Outcome {
        self.reports.clear();
        let outcome = self.follower.start(&mut Disk, store);
        self.mac_reports(store);
        outcome
    }

    pub fn poll(&mut self, store: &mut Store) -> Outcome {
        let outcome = self.follower.poll(&mut Disk, store);
        // A program that crashes always leaves messages as well, so the
        // folder needs no look of its own.
        if outcome == Outcome::New {
            self.mac_reports(store);
        }
        outcome
    }

    fn mac_reports(&mut self, store: &mut Store) {
        let Some(home) = anyos_std::user_dirs::home() else { return };
        let folder = format!("{home}/{REPORTS}");
        let Ok(entries) = fs::read_dir(&folder) else { return };
        let mut new: Vec<String> = entries.filter(|e| e.is_file()).map(|e| e.name.clone())
            .filter(|name| crash::from_file_name(name).is_some() && !self.reports.contains(name)).collect();
        new.sort_by_key(|name| core::cmp::Reverse(crash::from_file_name(name).map(|(_, time)| time)));
        // Older ones count as seen, so that later ones always have room.
        for name in new.iter().skip(MOST_REPORTS) {
            self.reports.push(name.clone());
        }
        new.truncate(MOST_REPORTS);
        for name in new {
            let Some((program, time)) = crash::from_file_name(&name) else { continue };
            let mut info = [0u32; 7];
            let file = format!("{folder}/{name}");
            if fs::stat(&file, &mut info) == 0 && info[1] < 1024 * 1024 {
                if let Ok(data) = fs::read_to_vec(&file) {
                    store.add_report(time, program, Origin::Mac, &String::from_utf8_lossy(&data));
                }
            }
            self.reports.push(name);
        }
    }
}
