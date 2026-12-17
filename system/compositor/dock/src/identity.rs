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
        launch.program = child.name().into();
    }
    Some((name.into(), Some(launch)))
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
