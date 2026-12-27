//! Programs without a desktop: the services of the machine and what they start.
//!
//! As in session 0 of Windows, their windows exist for themselves only. They
//! are neither on the desktop of the user nor in the dock, and never take the
//! keyboard. The account alone does not tell: an installation that somebody
//! approved has the same one and shows its windows.
use super::{current_process_pd, last_error_address, write_user_u32, WXE_PROCESSES};
use crate::task::users::windows_setup;

/// ERROR_REQUIRES_INTERACTIVE_WINDOWSTATION
const NO_DESKTOP: u32 = 1459;

/// Where a new process belongs. Its creator asks once, before it loads the
/// program, so that the PEB, the token and the table of the kernel agree.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The number of the session, 0 without a desktop.
    pub session: u32,
    pub background: bool,
}

impl Place {
    /// `service`: started as one, and not by a program for itself. What a program
    /// without a desktop starts has none either, however deep. Nothing ends that:
    /// a child always runs as the account of its creator, and `CreateProcessAsUser`
    /// refuses the token of another user. If a service may one day start a program
    /// for the user at the desktop, that program gets the place of this user here.
    ///
    /// Everything else is in the session of the desktop if it runs as the user who
    /// signed in there or as an administrator of Windows. The number is the one of
    /// the sign-in, so a process that outlives it does not belong to the next.
    pub(crate) fn of_child(service: bool) -> Self {
        let background = service || current();
        let desktop = crate::syscall::handlers::sys_desktop_session(0);
        // A thread that acts for a caller starts programs of its own process.
        let uid = crate::task::scheduler::current_process_identity().0;
        let shown = desktop != 0 && !background && (desktop as u16 == uid || windows_setup::installer(uid));
        Self { session: if shown { desktop >> 16 } else { 0 }, background }
    }
}

/// Whether this is the case for the current process.
pub(super) fn current() -> bool {
    let pd = current_process_pd();
    WXE_PROCESSES.lock().iter().any(|p| Some(p.pd) == pd && p.background)
}

/// Nobody could answer a question. Sets the error if that is so.
pub(super) fn refuses_question() -> bool {
    let refused = current();
    if refused {
        write_user_u32(last_error_address(), NO_DESKTOP);
    }
    refused
}

/// A text of a program for one line of the log: at most so many characters,
/// and none that could begin another line or control a terminal.
pub(super) struct Line<'a>(pub &'a str, pub usize);

impl core::fmt::Display for Line<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        use core::fmt::Write;
        for c in self.0.chars().take(self.1) {
            // Marks for the direction of text can hide what stands there.
            let hidden = c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            f.write_char(if hidden { ' ' } else { c })?;
        }
        if self.0.chars().nth(self.1).is_some() { f.write_str("...") } else { Ok(()) }
    }
}
