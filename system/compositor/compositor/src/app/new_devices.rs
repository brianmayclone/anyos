//! Runs before the desktop appears, only at the first sign-in of a user: the
//! introduction, or on images without one the setup of devices without a
//! driver. System Update offers drivers later.
use crate::render::{acquire_lock, desktop_ref, release_lock};
use anyos_std::{fs, process, sys, Vec};

const SETTINGS: &str = "/Applications/Settings.app";
/// The installer writes it. Other images start without an introduction.
const INTRODUCTION: &str = "/System/settings/introduction";
/// The desktop waits that long for a driver to be found.
const PATIENCE_MS: u32 = 10_000;

/// What Settings shows this user. It notes the user as introduced.
fn mode() -> Option<&'static str> {
    if libconf_schema::profile("compositor").read_bool("introduced") == Some(true) {
        return None;
    }
    if fs::stat(INTRODUCTION, &mut [0; 7]) == 0 {
        return Some("--introduction");
    }
    let needed = process::getuid() == 0 && sys::driver_update_targets().iter().any(|t| t.missing);
    needed.then_some("--new-devices")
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
                if let Some(mode) = mode() {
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
