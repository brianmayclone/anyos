//! Tells the user that a program goes on after its last window has closed.
//! Without a hint nobody expects it, and nothing in the dock shows it.
use super::*;

/// How long the hint stays. It is unexpected and has two sentences.
const SHOWN_MS: u32 = 8000;

#[path = "background/timing.rs"]
mod timing;
pub(super) use timing::Background;

impl Background {
    /// Notice clicks and keys. Call it before they go to the program.
    pub(super) fn observe(&mut self, now: u32, clients: &[Connection]) {
        const CLOSE: u8 = 0;
        const KEY: u8 = 2;
        const BUTTON: u8 = 4;
        if clients.iter().flat_map(|c| c.display.views.values()).any(|view| {
            view.inputs.borrow().iter().any(|event| matches!(event.0, CLOSE | KEY | BUTTON))
        }) {
            self.action(now);
        }
    }

    pub(super) fn check(&mut self, now: u32, clients: &[Connection], child: &mut crate::Client, application: &str) {
        if self.told {
            return;
        }
        let windows = clients.iter().any(|c| c.display.views.keys().any(|&xid| {
            !c.display.state.is_splash(xid) && c.display.tree.get(xid).is_ok_and(|s| !s.override_redirect)
        }));
        let icon = clients.iter().any(|c| c.display.tray.values().any(|item| item.native.is_some()));
        if !self.due(now, windows, icon) || child.exited() {
            return;
        }
        self.told = true;
        use anyos_std::i18n::{self, t};
        i18n::init();
        let message = if icon {
            t("Still running without a window. Click its icon in the menu bar to open it.")
        } else {
            t("Still running without a window. You can end it in Activity Monitor.")
        };
        let artwork = clients.iter().find_map(|c| c.display.tray_artwork.as_deref());
        ui::show_notification(application, message, artwork, SHOWN_MS);
    }
}
