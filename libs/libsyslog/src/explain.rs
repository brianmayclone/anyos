//! Common messages in words that everybody understands.
//!
//! A [`Note`] is an English sentence for the translations. `{}` stands for
//! what [`Note::args`] finds in the message. The original text is never
//! replaced, programs show it on request.
use crate::Level;
use alloc::vec::Vec;

macro_rules! notes {
    ($($name:ident = $text:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Note { $($name,)* }
        pub const NOTES: &[Note] = &[$(Note::$name,)*];
        impl Note {
            /// Empty for a message that nobody explained yet.
            pub fn text(self) -> &'static str {
                match self { $(Note::$name => $text,)* }
            }
        }
    };
}

notes! {
    None = "",
    Crash = "{} quit unexpectedly.",
    LogStarted = "The computer started.",
    FileSaved = "{} was saved.",
    ProgramStarted = "{} was started.",
    ServiceStarted = "The service {} is running.",
    LinuxEnded = "A Linux program ended.",
    LinuxFailed = "A Linux program ended with error {}.",
    DataReordered = "Network data arrived in the wrong order and was sorted.",
    FreeSpaceCorrected = "The disk corrected its count of free space. No files are affected.",
    ClockNotSet = "The clock could not be set over the network.",
    DeviceFound = "The computer found a device.",
    PartReady = "A part of the system is ready.",
    PartFailed = "A part of the system could not start.",
    DiskSlow = "The disk took long to answer.",
    KeyboardLayout = "The keyboard layout was changed.",
    WindowsSettings = "The settings of Windows programs were loaded.",
    WindowsNoService = "A Windows service could not start.",
    Statistics = "The system measured its own speed.",
    DriverDetail = "A driver reported details about a device.",
    TaskStarted = "A scheduled task was started.",
}

/// After the first word that `name: ` or `[name] ` left over.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    text.strip_prefix(start)
}

pub fn note(console: bool, program: &str, text: &str) -> Note {
    let text = text.trim_start();
    if program == "logd" && text == "logging daemon started" {
        return Note::LogStarted;
    }
    if !console {
        return Note::None;
    }
    if !program.is_empty() {
        return match program {
            "ntpd" if text.starts_with("sync failed") || text.contains(" failed") || text.starts_with("failed to resolve") => Note::ClockNotSet,
            "crond" if text.starts_with("executing ") => Note::TaskStarted,
            _ if text == "ready" || text.starts_with("ready ") || text.starts_with("started (TID ") => Note::ServiceStarted,
            _ => Note::None,
        };
    }
    if text.starts_with("[exfat-commit] path=") {
        Note::FileSaved
    } else if text.starts_with("[tcp-gap]") || text.starts_with("[tcp-recovered]") {
        Note::DataReordered
    } else if text.starts_with("[OK]") {
        Note::PartReady
    } else if text.starts_with("[FAIL]") {
        Note::PartFailed
    } else if text.starts_with("spawn: '") {
        Note::ProgramStarted
    } else if let Some(rest) = after(text, "lxe exit: tid=").filter(|rest| rest.contains(" code=")) {
        if number_after(rest, " code=") == Some("0") { Note::LinuxEnded } else { Note::LinuxFailed }
    } else if text.starts_with("exFAT: repairing stale free") {
        Note::FreeSpaceCorrected
    } else if text.contains("] slow ") && text.contains(" command=") {
        Note::DiskSlow
    } else if text.starts_with("Keyboard layout changed") {
        Note::KeyboardLayout
    } else if text.starts_with("wxe registry: ") && text.contains(" taken over in ") {
        Note::WindowsSettings
    } else if text.starts_with("wxe: the service ") && text.contains(" does not start") {
        Note::WindowsNoService
    } else if text.starts_with("GPU-STATS") || text.starts_with("MGMT-STATS") {
        Note::Statistics
    } else if text.starts_with("PCI ") && text.contains(" class=") {
        Note::DeviceFound
    } else if text.starts_with("pci") && text.as_bytes().get(3).is_some_and(u8::is_ascii_digit) {
        Note::DriverDetail
    } else {
        Note::None
    }
}

/// The word after `mark`.
fn number_after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    text.split_once(mark)?.1.split([' ', ',', ')']).next()
}

fn file_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

impl Note {
    /// What belongs into the sentence. As many as it has places.
    pub fn args<'a>(self, program: &'a str, text: &'a str) -> Vec<&'a str> {
        let one = match self {
            Note::Crash | Note::ServiceStarted => program,
            Note::FileSaved => {
                let path = text.split_once("path=").map_or("", |(_, rest)| rest.split(" size=").next().unwrap_or(rest));
                file_name(path)
            }
            Note::ProgramStarted => file_name(text.split('\'').nth(1).unwrap_or("")),
            Note::LinuxFailed => number_after(text, " code=").unwrap_or("?"),
            _ => return Vec::new(),
        };
        alloc::vec![one]
    }

    pub(crate) fn from_u8(value: u8) -> Self {
        NOTES.get(value as usize).copied().unwrap_or(Note::None)
    }
}

/// The kernel makes these folders each time it saves what a program may do, and
/// an ordinary account may not. They exist already. If saving really fails,
/// another message says so.
const FALSE_ALARMS: [&str; 2] = [
    "PERM: ensure_perm_dir: mkdir('/System/users') failed: PermissionDenied",
    "PERM: ensure_perm_dir: mkdir('/System/users/perm') failed: PermissionDenied",
];

/// The console has no levels. What only developers need stays out of the way,
/// what clearly failed is a warning.
pub(crate) fn console_level(program: &str, text: &str) -> Level {
    let text = text.trim_start();
    if text.starts_with("[FAIL]") || text.starts_with("FATAL") || text.contains("KERNEL PANIC") || text.starts_with("!!! ") {
        return Level::Error;
    }
    match note(true, program, text) {
        Note::ClockNotSet | Note::PartFailed | Note::WindowsNoService | Note::LinuxFailed => return Level::Warning,
        Note::KeyboardLayout | Note::ServiceStarted | Note::LogStarted | Note::FreeSpaceCorrected | Note::TaskStarted => return Level::Info,
        Note::DiskSlow | Note::FileSaved | Note::DataReordered | Note::PartReady | Note::ProgramStarted | Note::LinuxEnded
        | Note::Statistics | Note::DeviceFound | Note::DriverDetail | Note::WindowsSettings => return Level::Technical,
        Note::None | Note::Crash => {}
    }
    if FALSE_ALARMS.contains(&text) {
        return Level::Technical;
    }
    let warns = ["WARNING", "Warning", "warning:", "[WARN]", "error:", "ERROR"].iter().any(|word| text.starts_with(word));
    if warns || text.contains(" failed") || text.contains("could not ") || text.contains(" cannot ") {
        return Level::Warning;
    }
    // Without an explanation it is something for developers.
    Level::Technical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_messages_have_words() {
        for (text, wanted, args) in [
            ("[exfat-commit] path=/Users/a/My notes.txt size=5 entry_dirty=true", Note::FileSaved, vec!["My notes.txt"]),
            ("lxe exit: tid=22645 parent=22626 code=0 waiter=0", Note::LinuxEnded, vec![]),
            ("lxe exit: tid=22645 parent=22626 code=127 waiter=0", Note::LinuxFailed, vec!["127"]),
            ("spawn: '/System/bin/date' -> T5 (flat, 3 pages)", Note::ProgramStarted, vec!["date"]),
            ("[tcp-gap] port=1 rcv_nxt=2", Note::DataReordered, vec![]),
            ("pci0.2.0: [drm] device info: x", Note::DriverDetail, vec![]),
            ("something new", Note::None, vec![]),
            ("lxe exit: tid=5 no longer waits for its threads", Note::None, vec![]),
        ] {
            let found = note(true, "", text);
            assert_eq!(found, wanted, "{text}");
            assert_eq!(found.args("", text), args, "{text}");
        }
        assert_eq!(note(true, "ntpd", "sync failed — no answer"), Note::ClockNotSet);
        assert_eq!(note(false, "logd", "logging daemon started"), Note::LogStarted);
        // A program cannot make its own message look like one of the kernel.
        assert_eq!(note(false, "Evil", "[exfat-commit] path=/a size=1"), Note::None);
    }

    #[test]
    fn every_sentence_has_as_many_places_as_arguments() {
        for note in NOTES {
            assert_eq!(note.text().matches("{}").count(), note.args("a", "").len(), "{note:?}");
            assert_eq!(Note::from_u8(*note as u8), *note);
        }
        assert_eq!(Note::from_u8(255), Note::None);
    }

    #[test]
    fn levels_of_the_console() {
        assert_eq!(console_level("", "[OK] GDT initialized"), Level::Technical);
        assert_eq!(console_level("ntpd", "failed to resolve pool.ntp.org"), Level::Warning);
        assert_eq!(console_level("", "FATAL: unrecoverable"), Level::Error);
        assert_eq!(console_level("certd", "loaded 3 lists"), Level::Technical);
        assert_eq!(console_level("crond", "executing [12:41] /System/bin/sh"), Level::Info);
        for alarm in FALSE_ALARMS {
            assert_eq!(console_level("", alarm), Level::Technical);
        }
        for real in [
            "PERM: ensure_perm_dir: mkdir('/System/users/perm/1002') failed: PermissionDenied",
            "PERM: ensure_perm_dir: mkdir('/System/users') failed: NotFound",
        ] {
            assert_eq!(console_level("", real), Level::Warning);
        }
        assert_eq!(console_level("", "Keyboard layout changed to DE"), Level::Info);
    }
}
