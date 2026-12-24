use alloc::string::String;
use anyos_std::fs;

use crate::config::LxeConfig;
use crate::installation::{Findings, Installation};
use crate::package::package_installed;
use crate::rootfs::find_linux_bash;

#[derive(Clone)]
pub enum LxeShellAvailability {
    Ready { rootfs: String, bash: String },
    MissingRootfs { rootfs: String },
    MissingBash { rootfs: String },
}

impl LxeShellAvailability {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

/// Whether programs that need Linux can use it. This is the one place to ask.
pub fn installation() -> Installation {
    state(&LxeConfig::launch_paths())
}

pub fn ready() -> bool {
    installation() == Installation::Ready
}

fn state(config: &LxeConfig) -> Installation {
    let shell = find_linux_bash(&config.rootfs).is_some();
    match LxeConfig::installation() {
        // Somebody deleted the files without lxed.
        Some(Installation::Ready) if !shell => Installation::Incomplete,
        Some(state) => state,
        // lxed has not looked yet.
        None if shell => Installation::Ready,
        None => Installation::Missing,
    }
}

/// What lxed finds on the disk. Every file of the packages is only looked up
/// if that can still change the answer.
pub fn look(config: &LxeConfig, before: Option<Installation>) -> Findings {
    let report = fs::read_to_string(&alloc::format!("{}/bootstrap-state", config.db)).unwrap_or_default();
    Findings {
        shell: find_linux_bash(&config.rootfs).is_some(),
        parts: PARTS.iter().any(|path| {
            // lxed creates an empty dpkg status file before the first installation.
            let mut st = [0; 7];
            fs::stat(&alloc::format!("{}/{}", config.rootfs, path), &mut st) == 0 && st[1] > 0
        }),
        packages: before != Some(Installation::Ready)
            && config.bootstrap_seed.iter().all(|p| package_installed(config, p, &config.rootfs)),
        finished: report.lines().any(|line| line.trim() == "Status: complete"),
    }
}

const PARTS: &[&str] = &["etc/debian_version", "usr/bin/apt", "usr/bin/dash", "bin/dash", "var/lib/dpkg/status"];

pub fn shell_availability(config: &LxeConfig) -> LxeShellAvailability {
    let rootfs = config.rootfs.clone();
    match (state(config), find_linux_bash(&config.rootfs)) {
        (Installation::Ready, Some(bash)) => LxeShellAvailability::Ready { rootfs, bash },
        (Installation::Missing, _) => LxeShellAvailability::MissingRootfs { rootfs },
        _ => LxeShellAvailability::MissingBash { rootfs },
    }
}
