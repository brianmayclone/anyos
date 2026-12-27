//! A program that ends by a fault: the host writes what it knows to a file, and
//! the user gets the same dialog as for a program of anyOS.

use anyos_std::{format, fs, process, timezone, String};

/// Where macOS keeps such reports as well.
const FOLDER: &str = "Library/Logs/DiagnosticReports";

pub struct Report {
    name: String,
    path: String,
}

impl Report {
    /// Only for applications. What runs in the terminal says there why it ends.
    pub fn of(program: &str, home: &str) -> Option<Report> {
        let bundle = &program[..program.find(".app/Contents/MacOS/")?];
        let name = String::from(bundle.rsplit('/').next()?);
        let t = timezone::now();
        let path = format!("{}/{}/{}-{:04}-{:02}-{:02}-{:02}{:02}{:02}.txt", home, FOLDER, name, t.year, t.month, t.day, t.hour, t.minute, t.second);
        Some(Report { name, path })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Shows the report, if the program left one and did not end well.
    pub fn show(&self, status: u32) {
        if fs::stat(&self.path, &mut [0u32; 7]) != 0 {
            return;
        }
        if status == 0 {
            // One of its helpers, or it recovered by itself.
            fs::unlink(&self.path);
            return;
        }
        // It stays open after the end of this process.
        process::detach(process::spawn("/System/CrashDialog.app", &format!("CrashDialog --text {} {}|{}", status, self.name, self.path)));
    }
}
