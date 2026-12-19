//! Progress reported by the thread that owns a Dock item.
//! Task IDs are local to the owner. Zero denotes the application-wide job.

/// Measured values use thousandths. Clear completed and cancelled tasks with Hidden.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Hidden,
    Busy,
    Normal(u32),
    Error(u32),
    Paused(u32),
}

pub const SET_PROGRESS: u32 = 4;

impl Progress {
    pub fn from_parts(state: u32, value: u32) -> Option<Self> {
        if value > 1000 {
            return None;
        }
        Some(match state {
            0 => Self::Hidden,
            1 => Self::Busy,
            2 => Self::Normal(value),
            4 => Self::Error(value),
            8 => Self::Paused(value),
            _ => return None,
        })
    }

    pub fn parts(self) -> (u32, u32) {
        match self {
            Self::Hidden => (0, 0),
            Self::Busy => (1, 0),
            Self::Normal(n) => (2, n.min(1000)),
            Self::Error(n) => (4, n.min(1000)),
            Self::Paused(n) => (8, n.min(1000)),
        }
    }
}

/// Publish from the UI thread. Success means acceptance by the event bus.
/// The Dock draws the most recently updated active task for the owner.
#[cfg(not(any(test, feature = "host")))]
pub fn set_progress(task: u32, state: Progress) -> bool {
    use crate::raw::{syscall2, SYS_EVT_CHAN_EMIT};
    let channel = crate::ipc::evt_chan_create("dock");
    if channel == 0 || channel == u32::MAX {
        return false;
    }
    let (kind, value) = state.parts();
    let message = [SET_PROGRESS, crate::process::getpid(), task, kind, value];
    syscall2(SYS_EVT_CHAN_EMIT, channel as u64, message.as_ptr() as u64) == 0
}

#[cfg(any(test, feature = "host"))]
pub fn set_progress(_: u32, _: Progress) -> bool {
    false
}
