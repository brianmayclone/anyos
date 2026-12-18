//! Map native anyUI roles to the Win32 system-color indices. A COLORREF
//! stores red in the low byte, with no alpha component.
use anyos_std::ipc;
use core::sync::atomic::Ordering;
use libanyui_client::{self as ui, theme};
use libwxeui::SystemColors;

fn colorref(argb: u32) -> u32 {
    (argb & 0xff00) | ((argb & 255) << 16) | ((argb >> 16) & 255)
}

pub(super) fn publish(to: &SystemColors) {
    let light = theme::is_light();
    let t = theme::colors();
    let mode = 1 + light as u32;
    if to.mode.load(Ordering::Acquire) == mode
        && to.values[26].load(Ordering::Relaxed) == colorref(t.accent)
    {
        return;
    }
    let colors = [
        t.scrollbar_track, // COLOR_SCROLLBAR
        t.window_bg,       // COLOR_BACKGROUND
        t.toolbar_bg,      // COLOR_ACTIVECAPTION
        t.tab_inactive_bg,
        t.card_bg,  // COLOR_MENU
        t.input_bg, // COLOR_WINDOW
        t.input_border,
        t.text, // COLOR_MENUTEXT
        t.text, // COLOR_WINDOWTEXT
        t.text, // COLOR_CAPTIONTEXT
        t.input_focus,
        t.input_border,
        t.window_bg, // COLOR_APPWORKSPACE
        t.selection,
        t.check_mark,
        t.control_bg, // COLOR_BTNFACE
        t.control_pressed,
        t.text_disabled,
        t.text,
        t.text_secondary,
        theme::lighten(t.control_bg, 48),
        theme::darken(t.control_pressed, 40),
        t.control_hover,
        t.text, // COLOR_INFOTEXT
        t.card_bg,
        0,        // Not a defined index.
        t.accent, // COLOR_HOTLIGHT
        t.toolbar_bg,
        t.tab_inactive_bg,
        t.selection,
        t.toolbar_bg, // COLOR_MENUBAR
    ];
    to.mode.store(0, Ordering::Release);
    for (out, argb) in to.values.iter().zip(colors) {
        out.store(colorref(argb), Ordering::Relaxed);
    }
    to.mode.store(mode, Ordering::Release);
}

// GetSysColor is also valid before creating any windows. Provide the
// same theme and accent selection without creating a compositor window.
pub(super) fn run(args: &str) {
    let Some((id, owner)) = args.split_once(' ') else {
        return;
    };
    let (Ok(id), Ok(owner)) = (id.parse::<u32>(), owner.parse::<u32>()) else {
        return;
    };
    let address = ipc::shm_map_transfer(id, owner, core::mem::size_of::<SystemColors>() as u32);
    if address == 0 {
        return;
    }
    if ui::init() {
        publish(unsafe { &*(address as *const SystemColors) });
    }
    ipc::shm_unmap(id);
}
