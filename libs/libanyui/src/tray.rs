//! Clicks on icons in the menu bar, and menus that open below them.
//! Such a menu needs no window of the program.

use crate::control::{self, ControlId};
use crate::popup_layout::Kind;
use crate::{compositor, event_loop, popup, state, theme, AnyuiState, Callback};

#[derive(Default)]
pub(crate) struct Clicks {
    /// Callbacks for the secondary button: (icon, callback, userdata).
    menus: alloc::vec::Vec<(u32, Callback, u64)>,
    /// The icon whose next click is one with the secondary button.
    secondary: Option<u32>,
    /// Place of the last click on the screen, in physical pixels.
    place: (i32, i32),
}

/// The callback for a click event of the compositor. Without one of its own
/// the secondary button counts as a usual click.
pub(crate) fn clicked(st: &mut AnyuiState, event: &[u32; 5]) -> Option<(Callback, u64)> {
    let icon = event[2];
    let secondary = st.tray.secondary.take() == Some(icon);
    st.tray.place = (event[3] as i32, event[4] as i32);
    let find = |list: &[(u32, Callback, u64)]| {
        list.iter().find(|e| e.0 == icon).map(|e| (e.1, e.2))
    };
    secondary.then(|| find(&st.tray.menus)).flatten().or_else(|| find(&st.tray_callbacks))
}

pub(crate) fn secondary(st: &mut AnyuiState, event: &[u32; 5]) {
    st.tray.secondary = Some(event[2]);
}

pub(crate) fn removed(st: &mut AnyuiState, icon: u32) {
    st.tray.menus.retain(|e| e.0 != icon);
}

/// Register a callback for clicks with the secondary button.
#[no_mangle]
pub extern "C" fn anyui_on_tray_menu(icon_id: u32, cb: Callback, userdata: u64) {
    let st = state();
    removed(st, icon_id);
    st.tray.menus.push((icon_id, cb, userdata));
}

/// Open a context menu where an icon in the menu bar was clicked last.
#[no_mangle]
pub extern "C" fn anyui_open_tray_menu(menu: ControlId) -> u32 {
    let st = state();
    event_loop::dismiss_popup_pub(st);
    if control::find_idx(&st.controls, menu).is_none() {
        return 0;
    }
    let (x, y) = st.tray.place;
    // Below the menu bar, which is not part of the work area.
    let top = crate::dialogs::work_area().1 as i32;
    let anchor = (theme::unscale(x), theme::unscale(y).max(top), 0, 0);
    popup::open(st, popup::SCREEN, menu, anchor, Kind::Pointer, popup::Owner::Menu) as u32
}
