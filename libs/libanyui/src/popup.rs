//! Opens menus and lists in a window of their own. All openers share this path.

use crate::control::{self, ControlId, ControlKind};
use crate::controls::context_menu::ContextMenu;
use crate::popup_layout::{place, room, Kind};
use crate::{compositor, theme, AnyuiState, PopupInfo};

/// Space for the shadow around the menu, in logical pixels.
const MARGIN: i32 = 16;
/// BORDERLESS | NOT_RESIZABLE | ALWAYS_ON_TOP | NO_MOVE
const FLAGS: u32 = 0x01 | 0x02 | 0x04 | 0x100;

/// In place of a window: the anchor is a place on the screen.
pub(crate) const SCREEN: usize = usize::MAX;

/// The control that receives the choice, besides the menu itself.
pub(crate) enum Owner {
    Menu,
    TextEdit(ControlId),
    DropDown(ControlId),
    ComboBox(ControlId),
    AutoComplete(ControlId),
}

/// Show `items` below or above a control. `selected` is the row to start with.
pub(crate) fn open_list(
    st: &mut AnyuiState,
    window: usize,
    control: ControlId,
    items: &[u8],
    selected: Option<u32>,
    owner: Owner,
) -> bool {
    let Some(i) = control::find_idx(&st.controls, control) else { return false };
    let (x, y) = control::abs_position(&st.controls, control);
    let (w, h) = (st.controls[i].base().w, st.controls[i].base().h);
    let menu = st.next_id;
    st.next_id += 1;
    st.controls.push(crate::controls::create_control(
        ControlKind::ContextMenu, menu, 0, 0, 0, 0, 0, items,
    ));
    if let Some(m) = control::find_idx(&st.controls, menu) {
        let b = st.controls[m].base_mut();
        b.w = b.w.max(w);
        if let Some(row) = selected {
            b.state = row;
        }
    }
    let kind = if matches!(owner, Owner::AutoComplete(_)) { Kind::Suggestions } else { Kind::List };
    let opened = open(st, window, menu, (x, y, w, h), kind, owner);
    if !opened {
        st.controls.retain(|c| c.id() != menu);
    }
    opened
}

/// Show an existing menu beside `anchor`, a rectangle of the window in logical
/// pixels. The caller closes a previous popup first.
pub(crate) fn open(
    st: &mut AnyuiState,
    window: usize,
    menu: ControlId,
    anchor: (i32, i32, u32, u32),
    kind: Kind,
    owner: Owner,
) -> bool {
    let Some(m) = control::find_idx(&st.controls, menu) else { return false };
    let (cx, cy) = match st.comp_windows.get(window) {
        Some(w) => compositor::get_window_position(st.channel_id, st.sub_id, w.window_id),
        None if window == SCREEN => (0, 0),
        None => return false,
    };
    let (ax, ay) = (cx + theme::scale_i32(anchor.0), cy + theme::scale_i32(anchor.1));
    // From here on the places count from the corner of the screen.
    let (left, top, work, screen) = match crate::screens::beside(ax, ay) {
        Some((left, top, w, h)) => (left, top, (0, 0, w, h), (w, h)),
        None => {
            let (sw, sh) = compositor::screen_size();
            let work = crate::dialogs::work_area();
            let work = (
                theme::scale(work.0) as i32,
                theme::scale(work.1) as i32,
                theme::scale(work.2) as i32,
                theme::scale(work.3) as i32,
            );
            (0, 0, work, (sw as i32, sh as i32))
        }
    };
    let anchor = (
        ax - left,
        ay - top,
        theme::scale(anchor.2) as i32,
        theme::scale(anchor.3) as i32,
    );
    let margin = theme::scale_i32(MARGIN);
    let room = room(work, screen, anchor, margin);

    let Some(list) = control::cast_mut::<ContextMenu>(&mut st.controls[m], ControlKind::ContextMenu)
    else {
        return false;
    };
    if matches!(owner, Owner::Menu | Owner::TextEdit(_)) {
        list.prepare_commands(theme::unscale(room.2).max(1) as u32);
    }
    let w = list.text_base.base.w;
    let content = theme::scale(list.content_height()) as i32;
    let (x, y, h) = place(room, anchor, (theme::scale(w) as i32, content), kind);
    list.fit(if h < content { theme::unscale(h).max(1) as u32 } else { u32::MAX });
    list.text_base.base.visible = false;
    let h = list.text_base.base.h;

    let width = theme::scale(w + 2 * MARGIN as u32);
    let height = theme::scale(h + 2 * MARGIN as u32);
    let Some((window_id, shm_id, surface)) = compositor::create_window(
        st.channel_id, st.sub_id, left + x - margin, top + y - margin, width, height, FLAGS,
    ) else {
        return false;
    };
    st.controls[m].set_position(0, 0);
    let mut info = PopupInfo {
        window_id,
        shm_id,
        surface,
        width,
        height,
        back_buffer: alloc::vec![0u32; (width * height) as usize],
        menu_id: menu,
        owner_win_idx: window,
        margin: MARGIN,
        dirty: true,
        owner_dropdown: None,
        owner_combobox: None,
        owner_autocomplete: None,
        owner_text_edit: None,
    };
    match owner {
        Owner::Menu => {}
        Owner::TextEdit(id) => info.owner_text_edit = Some(id),
        Owner::DropDown(id) => info.owner_dropdown = Some(id),
        Owner::ComboBox(id) => info.owner_combobox = Some(id),
        Owner::AutoComplete(id) => info.owner_autocomplete = Some(id),
    }
    // The popup keeps the focus that it got on creation, for the keyboard.
    // Focusing the main window here would dismiss it through EVT_FOCUS_LOST.
    st.popup = Some(info);
    true
}
