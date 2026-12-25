//! When to tell that a program goes on. No dependencies, for tests on the host.

/// A window that closes this soon after a click or key was closed by the user.
/// Splash screens and launchers close their windows by themselves.
const CAUSED_MS: u32 = 3000;
/// A program with a menu bar icon normally stays.
const WITH_ICON_MS: u32 = 1500;
/// Others may still be saving before they end.
const WITHOUT_ICON_MS: u32 = 6000;

#[derive(Default)]
pub struct Background {
    windows: bool,
    last_action: Option<u32>,
    closed: Option<u32>,
    pub told: bool,
}

impl Background {
    /// The user clicked or pressed a key in a window of the program.
    pub fn action(&mut self, now: u32) {
        self.last_action = Some(now);
    }

    /// Whether to tell the user now. At most once for each start.
    pub fn due(&mut self, now: u32, windows: bool, icon: bool) -> bool {
        if windows {
            self.closed = None;
        } else if self.windows {
            let caused = self.last_action.is_some_and(|at| now.wrapping_sub(at) < CAUSED_MS);
            self.closed = caused.then_some(now);
        }
        self.windows = windows;
        let patience = if icon { WITH_ICON_MS } else { WITHOUT_ICON_MS };
        self.closed.is_some_and(|at| now.wrapping_sub(at) >= patience) && !self.told
    }
}
