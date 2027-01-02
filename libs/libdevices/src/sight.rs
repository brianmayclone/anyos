//! Asks once whether the picture of a new graphics driver can be seen. Only a
//! person knows: a driver can report its work as done while the monitor is dark.
use alloc::format;
use anyos_std::{ipc, println, process, sys};

const SETTINGS: &str = "/Applications/Settings.app/Settings";
/// Somebody who used the computer in this time can see the window.
const THERE_MS: u32 = 300_000;
/// The window counts down from 20 seconds. This is for a window that never came.
const LONGEST_MS: u32 = 60_000;
/// Time for open programs to save
const CLOSE_MS: u32 = 8_000;
/// `CMD_ASK_CLOSE` of the compositor
const ASK_CLOSE: u32 = 0x104E;

/// Since when the countdown runs. It stops and begins anew when nobody has used the
/// computer for a while: nobody can answer in an empty room, or while it works at night.
pub fn counting(since: Option<u32>) -> Option<u32> {
    (process::unused_ms() < THERE_MS).then(|| since.unwrap_or_else(sys::uptime_ms))
}

pub(crate) struct Question {
    /// 0 if the window could not be opened
    tid: u32,
    /// Since somebody is there
    since: Option<u32>,
}
impl Question {
    pub(crate) fn ask([bus, slot, function]: [u8; 3]) -> Self {
        let tid = process::spawn(SETTINGS, &format!("Settings --graphics-seen {bus:02x}:{slot:02x}.{function}"));
        Self { tid: if tid == u32::MAX { 0 } else { tid }, since: None }
    }
    /// `None` while the window is open. A window that fails is no confirmation, but the
    /// computer does not restart before somebody is there.
    pub(crate) fn answer(&mut self) -> Option<bool> {
        self.since = counting(self.since);
        let late = self.since.is_some_and(|since| sys::uptime_ms().wrapping_sub(since) >= LONGEST_MS);
        if self.tid == 0 {
            return self.since.map(|_| false);
        }
        match process::try_waitpid(self.tid) {
            process::STILL_RUNNING | process::STOPPED if !late => None,
            process::STILL_RUNNING | process::STOPPED => {
                process::kill(self.tid);
                Some(false)
            }
            0 => Some(true),
            _ => {
                self.tid = 0;
                self.since.map(|_| false)
            }
        }
    }
    /// The driver has stopped meanwhile.
    pub(crate) fn close(self) {
        if self.tid != 0 && process::try_waitpid(self.tid) == process::STILL_RUNNING {
            process::kill(self.tid);
        }
    }
}
/// After a driver that did not work: true if the card could not show a picture
/// again and somebody is signed in. Before that `init` restarts the computer.
pub fn lost() -> bool {
    process::desktop_session().is_some() && sys::windows_display_dark()
}

/// A driver can fail at night, while a long job runs. That must not end with a restart
/// before somebody is back, who finds a dark screen.
pub fn wait_for_somebody() {
    while process::unused_ms() >= THERE_MS {
        process::sleep(1000);
    }
}

/// For whoever has just switched a driver on, once `display::activate` has failed and the
/// record says so. If the screen may be dark now, only a restart brings the standard display.
/// The restart closes all programs first, and with the one that was clicked its children
/// end. So a program of its own does it.
pub fn after_failure() {
    if !lost() {
        return;
    }
    let tid = process::spawn("/System/bin/driverctl", "driverctl graphics-lost");
    if tid == 0 || tid == u32::MAX || !process::detach(tid) {
        restart_if_lost();
    }
}
/// A package loads for minutes, so whoever clicked may be away with work left open.
pub fn restart_if_lost() {
    if lost() {
        wait_for_somebody();
        // Another driver can have started meanwhile.
        if lost() {
            restart();
        }
    }
}

/// Restart with the standard display, after the record says that the driver is given up.
pub fn restart() -> ! {
    println!("graphics: no picture was confirmed, the computer restarts with the standard display");
    if process::desktop_session().is_some() {
        let desktop = ipc::evt_chan_create("compositor");
        if desktop != u32::MAX && process::allow_close_all() {
            ipc::evt_chan_emit(desktop, &[ASK_CLOSE, 0, 0, 0, 0]);
            process::sleep(CLOSE_MS);
        }
    }
    process::reboot()
}
