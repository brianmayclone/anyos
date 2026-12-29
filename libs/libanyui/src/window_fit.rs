//! Windows that are larger than the screen. The window gets the size that
//! fits, its content keeps the size the program asked for and scrolls.
use crate::control::{self, ControlId, ControlKind, DockStyle};
use crate::window_room::{self as room, Size};
use crate::AnyuiState;
use anyos_std::ui::window::{WIN_FLAG_BORDERLESS, WIN_FLAG_SHADOW};

const NOT_RESIZABLE: u32 = 0x02;

/// The scroll view and the page between a window and its controls.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    scroll: ControlId,
    page: ControlId,
}

/// Dialogs and windows of a fixed size. Panels without a frame and shadow,
/// such as the Dock, place themselves.
pub(crate) fn applies(flags: u32) -> bool {
    let panel = flags & WIN_FLAG_BORDERLESS != 0
        && flags & WIN_FLAG_SHADOW == 0;
    flags & NOT_RESIZABLE != 0 && !panel
}

pub(crate) fn title_height(flags: u32) -> u32 {
    if flags & WIN_FLAG_BORDERLESS != 0 { 0 } else { 28 }
}

/// The size of a window whose content has the size `wanted`.
pub(crate) fn size(wanted: Size, flags: u32) -> Size {
    let area = crate::dialogs::work_area();
    let title = title_height(flags);
    room::view(wanted, (area.2, area.3.saturating_sub(title)))
}

/// A window with a frame that can shrink and has to.
pub(crate) fn too_large(wanted: Size, flags: u32) -> bool {
    flags & (NOT_RESIZABLE | WIN_FLAG_BORDERLESS) == 0 && size(wanted, flags) != wanted
}

/// Keep a window on the screen that was placed for its full size.
pub(crate) fn place(at: (i32, i32), view: Size) -> (i32, i32) {
    let middle = (at.0 + view.0 as i32 / 2, at.1 + view.1 as i32 / 2);
    let area = crate::screens::work_area_at(middle.0, middle.1);
    let along = |at: i32, start: u32, span: u32, size: u32| {
        if at == -1 { -1 } else { at.min((start + span) as i32 - size as i32).max(start as i32) }
    };
    (along(at.0, area.0, area.2, view.0), along(at.1, area.1, area.3, view.1))
}

/// Where the controls of `id` really live.
pub(crate) fn container(st: &AnyuiState, id: ControlId) -> ControlId {
    let window = st.windows.iter().position(|w| *w == id);
    window.and_then(|i| st.comp_windows[i].frame).map_or(id, |frame| frame.page)
}

/// The smallest size of the content.
pub(crate) fn least(st: &AnyuiState, wi: usize) -> Size {
    let cw = &st.comp_windows[wi];
    let full_screen = cw.saved_logical_size_fs.is_some();
    if applies(cw.flags) && !full_screen {
        return cw.wanted;
    }
    let Some(i) = control::find_idx(&st.controls, st.windows[wi]) else { return (0, 0) };
    let base = st.controls[i].base();
    if full_screen {
        // The program covers the screen itself. The size it asked for belongs
        // to the window it comes back to.
        return (base.min_w, base.min_h);
    }
    let adapts = st.controls[i].get_event_callback(control::EVENT_RESIZE).is_some();
    if !adapts && rigid(st, container(st, base.id)) {
        return (cw.wanted.0.max(base.min_w), cw.wanted.1.max(base.min_h));
    }
    (base.min_w, base.min_h)
}

/// Whether the controls inside stay where they are when the size changes.
fn rigid(st: &AnyuiState, id: ControlId) -> bool {
    let Some(i) = control::find_idx(&st.controls, id) else { return false };
    let inside = st.controls[i].base().children.iter()
        .filter_map(|&id| control::find_idx(&st.controls, id))
        .filter(|&i| st.controls[i].kind() != ControlKind::Tooltip);
    let mut docked = inside.clone().filter(|&i| st.controls[i].base().dock != DockStyle::None);
    match (docked.next(), docked.next()) {
        (None, _) => inside.count() > 0,
        // One view that only fills the window
        (Some(i), None) => inside.count() == 1
            && st.controls[i].kind() == ControlKind::View
            && rigid(st, st.controls[i].id()),
        _ => false,
    }
}

/// Give the window control the size `view` and its content at least `wanted`.
pub(crate) fn arrange(st: &mut AnyuiState, wi: usize, view: Size, wanted: Size) {
    let win = st.windows[wi];
    let Some(at) = control::find_idx(&st.controls, win) else { return };
    st.controls[at].set_size(view.0, view.1);
    let short = view.0 < wanted.0 || view.1 < wanted.1;
    if short && st.comp_windows[wi].frame.is_none() {
        insert(st, wi, win);
    }
    let Some(frame) = st.comp_windows[wi].frame else { return };
    if let Some(i) = control::find_idx(&st.controls, frame.scroll) {
        st.controls[i].set_size(view.0, view.1);
    }
    settle(st, wi, wanted);
    st.needs_layout = true;
}

/// Size the page. The controls of a window come after the window itself, so
/// this runs again before every layout.
fn settle(st: &mut AnyuiState, wi: usize, wanted: Size) {
    let Some(frame) = st.comp_windows[wi].frame else { return };
    let Some(scroll) = control::find_idx(&st.controls, frame.scroll) else { return };
    let view = st.controls[scroll].size();
    let middle = middle(st, frame.page);
    let least = middle.map_or(wanted, |(_, fixed)| room::elastic(wanted, fixed));
    let short = view.0 < least.0 || view.1 < least.1;
    let page = if short { room::page(view, least) } else { view };
    if let Some(outer) = control::cast_mut::<crate::controls::scroll_view::ScrollView>(
        &mut st.controls[scroll], ControlKind::ScrollView,
    ) {
        // Nothing else tells that the window goes on below.
        outer.always_show_bars = short;
    }
    if let Some(i) = control::find_idx(&st.controls, frame.page) {
        if st.controls[i].size() != page {
            st.controls[i].set_size(page.0, page.1);
        }
    }
    let Some((id, _)) = middle else { return };
    let Some(i) = control::find_idx(&st.controls, id) else { return };
    if let Some(inner) = control::cast_mut::<crate::controls::scroll_view::ScrollView>(
        &mut st.controls[i], ControlKind::ScrollView,
    ) {
        // It takes over from the bar of the window.
        inner.always_show_bars = view.1 < wanted.1;
    }
}

pub(crate) fn before_layout(st: &mut AnyuiState, wi: usize) {
    if st.comp_windows[wi].frame.is_some() {
        let least = least(st, wi);
        settle(st, wi, least);
    }
}

/// The scroll view that fills the window between docked rows, and the height
/// of these rows.
fn middle(st: &AnyuiState, page: ControlId) -> Option<(ControlId, u32)> {
    let mut found = None;
    let mut fixed = 0;
    for &id in &st.controls[control::find_idx(&st.controls, page)?].base().children {
        let Some(i) = control::find_idx(&st.controls, id) else { continue };
        let base = st.controls[i].base();
        if !base.visible || st.controls[i].kind() == ControlKind::Tooltip {
            continue;
        }
        match base.dock {
            DockStyle::Top | DockStyle::Bottom => {
                fixed += base.h + (base.margin.top + base.margin.bottom).max(0) as u32;
            }
            DockStyle::Fill if st.controls[i].kind() == ControlKind::ScrollView => found = Some(id),
            _ => return None,
        }
    }
    found.map(|id| (id, fixed))
}

fn insert(st: &mut AnyuiState, wi: usize, win: ControlId) {
    let mut create = |parent, kind| {
        let id = st.next_id;
        st.next_id += 1;
        st.controls.push(crate::controls::create_control(kind, id, parent, 0, 0, 1, 1, &[]));
        id
    };
    let scroll = create(win, ControlKind::ScrollView);
    let page = create(scroll, ControlKind::View);
    let at = |st: &AnyuiState, id| control::find_idx(&st.controls, id);
    let Some(window) = at(st, win) else { return };
    // A tooltip belongs to the window itself.
    let (stay, moved): (alloc::vec::Vec<_>, alloc::vec::Vec<_>) =
        st.controls[window].base().children.iter().copied().partition(|&id| {
            at(st, id).is_some_and(|i| st.controls[i].kind() == ControlKind::Tooltip)
        });
    st.controls[window].base_mut().children = core::iter::once(scroll).chain(stay).collect();
    for &id in &moved {
        if let Some(i) = at(st, id) {
            st.controls[i].set_parent(page);
        }
    }
    if let Some(i) = at(st, page) {
        st.controls[i].base_mut().children = moved;
    }
    if let Some(i) = at(st, scroll) {
        st.controls[i].base_mut().children.push(page);
    }
    st.comp_windows[wi].frame = Some(Frame { scroll, page });
}

/// The part of the window that shows the page, without the scroll bars.
pub(crate) fn shown(st: &AnyuiState, wi: usize) -> Option<(i32, i32, u32, u32)> {
    let frame = st.comp_windows[wi].frame?;
    let base = st.controls[control::find_idx(&st.controls, frame.scroll)?].base();
    Some((base.x, base.y, base.w.saturating_sub(room::BAR), base.h.saturating_sub(room::BAR)))
}

/// Another page begins at its top, not where the last one was left.
pub(crate) fn to_start(st: &mut AnyuiState, wi: usize) {
    let Some(frame) = st.comp_windows[wi].frame else { return };
    let Some(i) = control::find_idx(&st.controls, frame.scroll) else { return };
    if let Some(view) = control::cast_mut::<crate::controls::scroll_view::ScrollView>(
        &mut st.controls[i], ControlKind::ScrollView,
    ) {
        view.set_scroll_offsets(view.scroll_x, 0);
    }
}

/// Scroll every view around the control so that it can be seen.
pub(crate) fn reveal(st: &mut AnyuiState, id: ControlId) {
    let Some(target) = control::find_idx(&st.controls, id) else { return };
    let (w, h) = st.controls[target].size();
    let mut parent = st.controls[target].parent_id();
    while let Some(i) = control::find_idx(&st.controls, parent) {
        let up = st.controls[i].parent_id();
        let (x, y) = control::abs_position(&st.controls, id);
        let (left, top) = control::abs_position(&st.controls, parent);
        if let Some(view) = control::cast_mut::<crate::controls::scroll_view::ScrollView>(
            &mut st.controls[i], ControlKind::ScrollView,
        ) {
            let (sx, sy) = view.scroll_offsets();
            let (vw, vh) = view.viewport_size();
            let show = crate::popup_layout::reveal;
            let across = show(sx, vw as i32, view.content_width as i32, x - left + sx, x - left + sx + w as i32);
            let down = show(sy, vh as i32, view.content_height as i32, y - top + sy, y - top + sy + h as i32);
            view.set_scroll_offsets(across, down);
        }
        if up == 0 || up == parent {
            break;
        }
        parent = up;
    }
}
