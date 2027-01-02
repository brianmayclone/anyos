//! The list of Windows drivers that did not lead to a running one, so that
//! nobody is offered them again. A line is `anyos vendor:device version reason`.
//! It counts for that anyOS only: a new one may be able to run the driver.
use alloc::{format, string::String};

/// In place of the version of anyOS: a Wi-Fi driver that joined no network is
/// not offered by a later anyOS either.
pub const LASTING: &str = "*";
/// The driver was there and did not run. Other reasons are those of
/// `DRIVER NONE`.
pub const STOPPED: &str = "stopped";

fn mark(anyos: &str, id: [u16; 2], version: &str) -> String {
    let version = if version.is_empty() { "-" } else { version };
    format!("{anyos} {:04X}:{:04X} {version}", id[0], id[1])
}
/// Why this version is not offered. Empty if the list does not say.
pub fn reason<'a>(list: &'a str, anyos: &str, id: [u16; 2], version: &str) -> Option<&'a str> {
    let marks = [anyos, LASTING].map(|anyos| mark(anyos, id, version));
    let rest = |line: &'a str| marks.iter().find_map(|m| line.strip_prefix(m.as_str()));
    list.lines().filter_map(rest).find(|r| r.is_empty() || r.starts_with(' ')).map(str::trim)
}
/// The list with one more. Lines of another anyOS no longer count and go.
pub fn add(list: &str, now: &str, lasting: bool, id: [u16; 2], version: &str, reason: &str) -> String {
    let ours = format!("{now} ");
    let mut kept = String::new();
    for line in list.lines().filter(|l| l.starts_with(&ours) || l.starts_with("* ")) {
        kept.push_str(line);
        kept.push('\n');
    }
    kept.push_str(&mark(if lasting { LASTING } else { now }, id, version));
    if !reason.is_empty() {
        kept.push(' ');
        kept.push_str(reason);
    }
    kept.push('\n');
    kept
}
