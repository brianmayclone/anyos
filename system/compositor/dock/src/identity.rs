//! Window ownership is separate from application identity. LXE's X11
//! bridge owns the native windows, while the launcher owns the bundle.
use alloc::string::String;

pub const RECORD_SIZE: usize = 80;

#[derive(Default)]
pub struct LinuxLaunch {
    pub launcher: u32,
    pub bundle: String,
    pub program: String,
}

struct Process<'a>(&'a [u8]);

impl<'a> Process<'a> {
    fn tid(&self) -> u32 {
        u32::from_le_bytes(self.0[..4].try_into().unwrap())
    }

    fn parent(&self) -> u32 {
        u32::from_le_bytes(self.0[60..64].try_into().unwrap())
    }

    fn name(&self) -> &'a str {
        let bytes = &self.0[8..32];
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        core::str::from_utf8(&bytes[..end]).unwrap_or("")
    }
}

/// Read one consistent sysinfo(1) snapshot. A GUI started from a bundle
/// has the chain Bundle → lxe → lxegui → Linux executable. A terminal
/// invocation can lack the outer bundle.
pub fn owner(records: &[u8], tid: u32) -> Option<(String, Option<LinuxLaunch>)> {
    let processes = || records.chunks_exact(RECORD_SIZE).map(Process);
    let find = |tid| processes().find(|p| p.tid() == tid);
    let window = find(tid)?;
    let name = window.name();
    if name.is_empty() {
        return None;
    }
    if name != "lxegui" {
        return Some((name.into(), None));
    }
    let mut launch = LinuxLaunch::default();
    if let Some(lxe) = find(window.parent()).filter(|p| p.name() == "lxe") {
        if let Some(launcher) = find(lxe.parent()) {
            launch.launcher = launcher.tid();
            launch.bundle = launcher.name().into();
        }
    }
    // Ignore pthreads and native helper threads.
    if let Some(child) = processes().find(|p| p.parent() == tid && p.0[7] & 1 == 0) {
        // dbus-run-session owns both the private bus and the application.
        // Match only the direct program, never an editor's helpers or a
        // terminal's running shell. Refuse ambiguous process snapshots.
        let program = if child.name() == "dbus-run-session" {
            let mut candidates = processes().filter(|p| {
                p.parent() == child.tid() && p.0[7] & 1 == 0
                    && !matches!(p.name(), "dbus-daemon" | "lxe-tray")
            });
            match (candidates.next(), candidates.next()) {
                (Some(p), None) => Some(p),
                _ => None,
            }
        } else {
            Some(child)
        };
        if let Some(program) = program {
            launch.program = program.name().into();
        }
    }
    Some((name.into(), Some(launch)))
}

/// Name of the Windows program whose windows this host shows, for programs
/// that were not started from the desktop: their file without its ending.
pub fn windows_program(records: &[u8], host: u32) -> Option<String> {
    let find = |tid| records.chunks_exact(RECORD_SIZE).map(Process).find(|p| p.tid() == tid);
    let program = find(find(host)?.parent())?;
    let (stem, ending) = program.name().rsplit_once('.')?;
    (!stem.is_empty() && ending.eq_ignore_ascii_case("exe")).then(|| stem.into())
}

/// Whether the parent of a window host is this program. Names are cut off.
pub fn hosted_by(records: &[u8], host: u32, file: &str) -> bool {
    let find = |tid| records.chunks_exact(RECORD_SIZE).map(Process).find(|p| p.tid() == tid);
    let Some(name) = find(host).and_then(|p| find(p.parent())).map(|p| p.name()) else { return false };
    !name.is_empty() && file.get(..name.len()).is_some_and(|f| f.eq_ignore_ascii_case(name))
        && (name.len() == file.len() || name.len() >= 20)
}

/// Whether a window owner was started by this program, directly or through
/// the processes of its runtime.
pub fn descends(records: &[u8], tid: u32, ancestor: u32) -> bool {
    let mut at = tid;
    for _ in 0..16 {
        if at == ancestor {
            return at != 0;
        }
        let Some(next) = records.chunks_exact(RECORD_SIZE).map(Process).find(|p| p.tid() == at) else {
            return false;
        };
        at = next.parent();
    }
    false
}

impl LinuxLaunch {
    /// Only match published LXE applications. A script's interpreter or
    /// the desktop entry's name may differ from the Finder bundle name.
    pub fn score(&self, path: &str, info: &str) -> u8 {
        let Some(id) = info
            .lines()
            .find_map(|s| s.strip_prefix("lxe_desktop="))
            .and_then(|s| s.strip_suffix(".desktop"))
        else {
            return 0;
        };
        let Some(stem) = path.rsplit('/').next().and_then(|s| s.strip_suffix(".app")) else {
            return 0;
        };
        let mut rank = if !self.bundle.is_empty() && stem.eq_ignore_ascii_case(&self.bundle) {
            8
        } else if self.bundle.len() == 23 && stem.starts_with(&self.bundle) {
            // sysinfo carries only 23 name bytes. Resolve ties by desktop ID.
            4
        } else {
            0
        };
        if !self.program.is_empty() {
            if id.eq_ignore_ascii_case(&self.program) {
                rank += 3;
            } else if id
                .rsplit('.')
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(&self.program))
                || stem.eq_ignore_ascii_case(&self.program)
            {
                rank += 2;
            } else if info
                .lines()
                .filter_map(|s| s.strip_prefix("name="))
                .any(|s| s.eq_ignore_ascii_case(&self.program))
            {
                rank += 1;
            }
        }
        rank
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(tid: u32, parent: u32, name: &str) -> [u8; RECORD_SIZE] {
        let mut buf = [0; RECORD_SIZE];
        buf[..4].copy_from_slice(&tid.to_le_bytes());
        buf[8..8 + name.len()].copy_from_slice(name.as_bytes());
        buf[60..64].copy_from_slice(&parent.to_le_bytes());
        buf
    }

    #[test]
    fn windows_belong_to_the_start_at_the_top_of_their_chain() {
        let data = [
            record(10, 2, "Launch"), record(11, 10, "lxe"), record(12, 11, "lxegui"),
            record(20, 2, "wxe"), record(30, 31, "loop"), record(31, 30, "loop"),
        ].concat();
        assert!(descends(&data, 12, 10) && descends(&data, 20, 20));
        assert!(!descends(&data, 12, 20) && !descends(&data, 20, 10));
        let data = [data, [record(21, 20, "WINWORD.EXE"), record(22, 21, "wxeui")].concat()].concat();
        assert!(hosted_by(&data, 22, "winword.exe"));
        assert!(!hosted_by(&data, 22, "winword.exe.exe") && !hosted_by(&data, 21, "winword.exe"));
        assert!(!descends(&data, 30, 10) && !descends(&data, 99, 10) && !descends(&data, 0, 0));
    }

    #[test]
    fn private_bus_does_not_replace_the_desktop_application() {
        let mut threads = vec![
            record(10, 0, "lxegui"),
            record(11, 10, "dbus-run-session"),
            record(12, 11, "dbus-daemon"),
            record(13, 11, "qterminal"),
            record(14, 13, "bash"),
            record(15, 11, "worker"),
        ];
        threads[5][7] = 1;
        let launch = owner(&threads.concat(), 10).unwrap().1.unwrap();
        assert_eq!(launch.program, "qterminal");
        assert_eq!(launch.score("/Applications/QTerminal.app", "lxe_desktop=qterminal.desktop"), 3);
        assert_eq!(launch.score("/Applications/Bash.app", "lxe_desktop=bash.desktop"), 0);
        threads.push(record(16, 11, "other"));
        assert!(owner(&threads.concat(), 10).unwrap().1.unwrap().program.is_empty());
    }

    #[test]
    fn a_windows_program_has_the_name_of_its_file() {
        let data = [
            record(20, 2, "wxe"), record(21, 20, "WINWORD.EXE"), record(22, 21, "wxeui"),
            record(23, 20, "wxeui"), record(24, 2, ".exe"), record(25, 24, "wxeui"),
        ].concat();
        assert_eq!(windows_program(&data, 22).as_deref(), Some("WINWORD"));
        assert_eq!(windows_program(&data, 23), None);
        assert_eq!(windows_program(&data, 25), None);
        assert_eq!(windows_program(&data, 99), None);
    }

    #[test]
    fn launcher_identifies_a_renamed_bundle_even_when_the_child_is_a_script() {
        let mut threads = vec![[0u8; RECORD_SIZE]; 91];
        threads.extend([
            record(110, 31, "Workspace"),
            record(111, 110, "lxe"),
            record(112, 111, "lxegui"),
            record(113, 112, "python3"),
        ]);
        let data = threads.concat();
        let launch = owner(&data, 112).unwrap().1.unwrap();
        assert_eq!(launch.launcher, 110);
        let path = "/Applications/Work/Workspace.app";
        assert!(launch.score(path, "lxe_desktop=org.tools.Editor.desktop") > 0);
        assert_eq!(launch.score(path, "name=Workspace\nexec=Launch"), 0);
        assert!(owner(&data, 110).unwrap().1.is_none());
        assert!(owner(&data[..80], 112).is_none());
    }

    #[test]
    fn direct_launch_uses_the_child_of_the_right_display() {
        let data = [
            record(51, 40, "lxegui"),
            record(52, 51, "firefox-esr"),
            record(67, 45, "lxegui"),
            record(68, 67, "thunderbird"),
        ]
        .concat();
        let launch = owner(&data, 51).unwrap().1.unwrap();
        assert!(
            launch.score(
                "/Applications/Firefox ESR.app",
                "lxe_desktop=firefox-esr.desktop"
            ) > 0
        );
        assert_eq!(
            launch.score("/Applications/Mail.app", "lxe_desktop=thunderbird.desktop"),
            0
        );
        let second = owner(&data, 67).unwrap().1.unwrap();
        assert!(
            second.score(
                "/Applications/Mail.app",
                "lxe_desktop=org.mozilla.Thunderbird.desktop"
            ) > 0
        );
    }
}
