//! Places of menus and lists that open beside a control. Pure arithmetic in
//! device pixels, shared by all openers and by `tests/popup_layout.rs`.

/// Left, top, width and height.
pub type Area = (i32, i32, i32, i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A menu at the pointer. It moves up as far as necessary.
    Pointer,
    /// The choices of a control. They may cover it if they fit nowhere else.
    List,
    /// Suggestions while typing. The text field always stays visible.
    Suggestions,
}

/// The part of the screen for menus: the work area, or the whole screen if the
/// anchor lies outside of it, as in a full-screen program. The shadow of the
/// menu needs `margin` on all sides.
pub fn room(work: Area, screen: (i32, i32), anchor: Area, margin: i32) -> Area {
    let inside = anchor.0 < work.0 + work.2
        && anchor.0 + anchor.2 >= work.0
        && anchor.1 < work.1 + work.3
        && anchor.1 + anchor.3 >= work.1;
    let a = if inside { work } else { (0, 0, screen.0, screen.1) };
    let left = a.0.max(margin);
    let top = a.1.max(margin);
    let right = (a.0 + a.2).min(screen.0 - margin);
    let bottom = (a.1 + a.3).min(screen.1 - margin);
    (left, top, (right - left).max(1), (bottom - top).max(1))
}

/// Left and top edge and the height that is left for the menu. Content that is
/// taller than this scrolls.
pub fn place(room: Area, anchor: Area, size: (i32, i32), kind: Kind) -> (i32, i32, i32) {
    let (w, h) = size;
    let bottom = room.1 + room.3;
    let x = anchor.0.min(room.0 + room.2 - w).max(room.0);
    let under = (anchor.1 + anchor.3).clamp(room.1, bottom);
    let over = anchor.1.clamp(room.1, bottom);
    let (below, above) = (bottom - under, over - room.1);
    let (y, h) = if h <= below {
        (under, h)
    } else if kind != Kind::Pointer && h <= above {
        (over - h, h)
    } else if kind == Kind::Suggestions {
        if below >= above { (under, below) } else { (room.1, above) }
    } else {
        let h = h.min(room.3);
        (bottom - h, h)
    };
    (x, y, h)
}

/// The scroll offset that shows the row from `top` to `bottom` in a view.
pub fn reveal(scroll: i32, view: i32, content: i32, top: i32, bottom: i32) -> i32 {
    let scroll = if top < scroll {
        top
    } else if bottom > scroll + view {
        bottom - view
    } else {
        scroll
    };
    scroll.min(content - view).max(0)
}
