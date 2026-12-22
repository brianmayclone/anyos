//! Runs before the desktop appears: the introduction at the first sign-in of a
//! user, later only the setup of devices without a driver.
use crate::render::{acquire_lock, desktop_ref, release_lock};
use anyos_std::{format, fs, process, sys, Vec};

const SETTINGS: &str = "/Applications/Settings.app";
/// Devices without a driver that were searched for already. Settings writes it.
const SEARCHED: &str = "/System/Drivers/nt.searched";
/// The installer writes it. Other images start without an introduction.
const INTRODUCTION: &str = "/System/settings/introduction";
/// The desktop waits that long for a driver to be found.
const PATIENCE_MS: u32 = 10_000;

/// A device needs a driver.
fn needed() -> bool {
    let known = fs::read_to_string(SEARCHED).unwrap_or_default();
    sys::driver_targets().iter().any(|t| {
        let line = format!("{} {:04X}:{:04X}", env!("ANYOS_VERSION"), t.id[0], t.id[1]);
        t.missing && !known.lines().any(|l| l == line)
    })
}
/// This user has not seen the introduction yet.
fn introduce() -> bool {
    fs::stat(INTRODUCTION, &mut [0; 7]) == 0
        && libconf_schema::profile("compositor").read_bool("introduced") != Some(true)
}
fn has_window(tid: u32) -> bool {
    acquire_lock();
    let found = unsafe { desktop_ref() }.windows.iter().any(|w| w.owner_tid == tid);
    release_lock();
    found
}

/// Setup of the current session
#[derive(Default)]
pub(super) enum Setup {
    #[default]
    Open,
    Running { tid: u32, since: u32, shown: bool },
    Done,
}
impl Setup {
    /// True as soon as the desktop may appear.
    pub(super) fn finished(&mut self, services: &mut Vec<u32>) -> bool {
        match self {
            Self::Done => return true,
            Self::Open => {
                let mode = if introduce() {
                    Some("--introduction")
                } else {
                    (process::getuid() == 0 && needed()).then_some("--new-devices")
                };
                if let Some(mode) = mode {
                    let tid = process::spawn(SETTINGS, mode);
                    if tid != 0 && tid != u32::MAX {
                        services.push(tid);
                        *self = Self::Running { tid, since: sys::uptime_ms(), shown: false };
                        return false;
                    }
                }
            }
            Self::Running { tid, since, shown } => {
                let visible = has_window(*tid);
                *shown |= visible;
                let searching = !*shown && sys::uptime_ms().wrapping_sub(*since) < PATIENCE_MS;
                if process::try_waitpid(*tid) == process::STILL_RUNNING && (visible || searching) {
                    return false;
                }
            }
        }
        *self = Self::Done;
        true
    }
}
