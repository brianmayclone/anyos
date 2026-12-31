//! Reports of crashed programs: finds them in the messages of the kernel and
//! makes a text that people can read and send to a developer.
use crate::{origin, Origin};
use alloc::{string::String, vec::Vec};

pub const BEGIN: &str = "--- Thread Crash Report ---";
pub const END: &str = "--- End Crash Report ---";
/// A damaged log must not collect lines without an end.
pub const MOST_BYTES: usize = 32 * 1024;

/// Lines of a report are indented. Others can come in between from another processor.
pub fn belongs(text: &str) -> bool {
    text.starts_with("  ") && !text.starts_with("  FATAL")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It used memory that does not belong to it.
    Memory,
    Aborted,
    Calculation,
    Instruction,
    MissingPart,
    Unknown,
}

impl Reason {
    /// English, for the translations.
    pub fn text(self) -> &'static str {
        match self {
            Reason::Memory => "The program used memory that does not belong to it. This is an error in the program.",
            Reason::Aborted => "The program noticed an error and ended itself.",
            Reason::Calculation => "The program made a calculation that is not possible, such as a division by zero.",
            Reason::Instruction => "The program contains a command that this processor does not know.",
            Reason::MissingPart => "It needs a part of its system that anyOS does not have yet.",
            Reason::Unknown => "The reason is not known.",
        }
    }
}

fn field<'a>(report: &'a str, name: &str) -> Option<&'a str> {
    report.lines().find_map(|line| line.trim_start().strip_prefix(name)).map(str::trim)
}

pub fn name(report: &str) -> &str {
    field(report, "Name:").map_or("", |name| name.trim_matches('"'))
}

/// The file that failed, which can be a library of the program.
pub fn image(report: &str) -> Option<&str> {
    let image = field(report, "Image:")?;
    Some(image.split(" (file offset").next().unwrap_or(image))
}

pub fn origin(report: &str) -> Origin {
    image(report).map_or(Origin::Programs, origin::of_image)
}

pub fn reason(report: &str) -> Reason {
    if report.contains("needs a function that is not available") || report.contains("needs a class that is not available") {
        return Reason::MissingPart;
    }
    let signal = field(report, "Signal:").and_then(|s| s.split(' ').next()).unwrap_or("");
    match signal {
        "139" | "135" => Reason::Memory,
        "134" => Reason::Aborted,
        "136" => Reason::Calculation,
        "132" => Reason::Instruction,
        _ => Reason::Unknown,
    }
}

/// `NAME-YYYY-MM-DD-HHMMSS.txt`, as MXE names the reports of Mac programs.
pub fn from_file_name(file: &str) -> Option<(&str, crate::Stamp)> {
    let stem = file.strip_suffix(".txt")?;
    let at = stem.len().checked_sub(17)?;
    let time = crate::Stamp::parse(stem.get(at..)?)?;
    let name = stem.get(..at)?.strip_suffix('-')?;
    (!name.is_empty()).then_some((name, time))
}

/// The sentence for a crash. A damaged report may not name its program.
pub fn sentence(program: &str) -> &'static str {
    if program.is_empty() { "A program quit unexpectedly." } else { "{} quit unexpectedly." }
}

/// The text for the clipboard. `t` translates. The original follows unchanged.
pub fn readable(program: &str, time: &str, report: &str, t: &dyn Fn(&str) -> String) -> String {
    let mut out = t(sentence(program)).replacen("{}", program, 1);
    out.push_str("\n\n");
    let mut rows: Vec<(String, String)> = Vec::new();
    rows.push((t("Time"), time.into()));
    rows.push((t("What happened"), t(reason(report).text())));
    if let Some(image) = image(report) {
        rows.push((t("File"), image.into()));
    }
    for (name, value) in rows {
        out.extend([name.as_str(), ": ", value.as_str(), "\n"]);
    }
    out.extend(["\n", t("Technical details").as_str(), "\n", report.trim_end(), "\n"]);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const REPORT: &str = "  TID:    77\n  Name:   \"Notepad\"\n  Signal: 139 (SIGSEGV)\n  RIP:    0x0000000000401000\n  Image:  /Applications/Notepad.app/Notepad (file offset 0x1000)\n  CR2:    0x0000000000000000 (read non-present page, user)\n  Stack trace:\n    #0: 0x0000000000401000";

    #[test]
    fn a_report_says_who_and_why() {
        assert_eq!(name(REPORT), "Notepad");
        assert_eq!(image(REPORT), Some("/Applications/Notepad.app/Notepad"));
        assert_eq!(reason(REPORT), Reason::Memory);
        assert_eq!(origin(REPORT), Origin::Programs);
        assert_eq!(reason(""), Reason::Unknown);
        assert_eq!(name("  Name:"), "");
    }

    #[test]
    fn the_copied_text_has_words_first() {
        let text = readable("Notepad", "today", REPORT, &|s| s.into());
        assert!(text.starts_with("Notepad quit unexpectedly.\n\nTime: today\nWhat happened: The program used memory"));
        assert!(text.find("Technical details").unwrap() < text.find("RIP:").unwrap());
        assert!(text.contains("#0: 0x0000000000401000"));
    }

    #[test]
    fn a_report_without_a_name_is_still_a_sentence() {
        assert!(readable("", "today", "  TID: 1", &|s| s.into()).starts_with("A program quit unexpectedly.\n"));
    }

    #[test]
    fn names_of_report_files() {
        assert_eq!(from_file_name("DBeaver-2026-12-31-094501.txt").unwrap().0, "DBeaver");
        assert_eq!(from_file_name("A-B-2026-12-31-094501.txt").unwrap().0, "A-B");
        for bad in ["", ".txt", "-2026-12-31-094501.txt", "x.txt", "DBeaver-2026-12-31.txt", "Ärger.txt", "ÄÄÄÄÄÄÄÄÄÄ.txt"] {
            assert_eq!(from_file_name(bad), None, "{bad}");
        }
    }
}
