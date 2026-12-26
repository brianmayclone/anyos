//! EnterNotify and LeaveNotify of the core protocol. Toolkits without XInput2
//! mark the menu row or button under the pointer only through these events.
use super::drawable::Drawables;
use super::protocol::{input_positions, put16, put32};
use alloc::{vec, vec::Vec};

const ROOT: u32 = 1;
const ENTER: u8 = 7;
const LEAVE: u8 = 8;
/// Window, event mask and owner_events of an active pointer grab.
pub(super) type Grab = Option<(u32, u16, bool)>;

#[derive(Default)]
pub(super) struct Crossings {
    /// Window under the pointer that the clients know of. Zero: none yet.
    at: u32,
    grab: Grab,
}

/// What all events of one pointer movement have in common.
pub(super) struct Moment {
    pub seq: u16,
    pub time: u32,
    pub root: (i32, i32),
    pub state: u16,
    pub focus: u32,
}

/// The window and its parents up to the root window.
fn chain(tree: &Drawables, mut win: u32) -> Vec<u32> {
    let mut out = Vec::new();
    while win > ROOT {
        let Ok(s) = tree.get(win) else { break };
        out.push(win);
        win = s.parent;
    }
    out.push(ROOT);
    out
}

/// The innermost window at a position inside `top`, or the root window.
pub(super) fn window_at(tree: &Drawables, top: u32, (x, y): (i32, i32)) -> u32 {
    let inside = tree.get(top).is_ok_and(|s| {
        x >= 0 && y >= 0 && x < s.w as i32 && y < s.h as i32
    });
    if !inside {
        return ROOT;
    }
    let (mut current, mut x, mut y) = (top, x, y);
    while let Ok((child, _, _)) = tree.translate(current, current, x, y) {
        let Ok(s) = tree.get(child) else { break };
        (current, x, y) = (child, x - s.x, y - s.y);
    }
    current
}

/// Event window, kind, detail and child, in the order of the specification.
fn steps(tree: &Drawables, from: u32, to: u32) -> Vec<(u32, u8, u8, u32)> {
    let (old, new) = (chain(tree, from), chain(tree, to));
    if old[0] == new[0] {
        return Vec::new();
    }
    let common = old.iter().copied().find(|w| new.contains(w)).unwrap_or(ROOT);
    let up = old.iter().position(|w| *w == common).unwrap_or(0);
    let down = new.iter().position(|w| *w == common).unwrap_or(0);
    // Ancestor 0, Virtual 1, Inferior 2, Nonlinear 3, NonlinearVirtual 4.
    let (leave, enter, between) = match (up, down) {
        (0, _) => (2, 0, 1),
        (_, 0) => (0, 2, 1),
        _ => (3, 3, 4),
    };
    let child = |path: &[u32], i: usize| if i == 0 { 0 } else { path[i - 1] };
    let mut out = vec![(old[0], LEAVE, leave, if up == 0 { new[down - 1] } else { 0 })];
    out.extend((1..up).map(|i| (old[i], LEAVE, between, child(&old, i))));
    out.extend((1..down).rev().map(|i| (new[i], ENTER, between, child(&new, i))));
    out.push((new[0], ENTER, enter, if down == 0 { old[up - 1] } else { 0 }));
    out
}

impl Crossings {
    /// The pointer is in window `to` now. Returns the events to send.
    pub fn moved(&mut self, tree: &Drawables, grab: Grab, to: u32, now: &Moment) -> Vec<[u8; 32]> {
        let mut out = Vec::new();
        let before = self.grab;
        if before.map(|g| g.0) != grab.map(|g| g.0) {
            // A grab moves the pointer to its window, its end moves it back.
            let from = before.map_or(self.at, |g| g.0);
            match grab {
                Some(g) => emit(&mut out, tree, before, (from, g.0), 1, now),
                None => emit(&mut out, tree, None, (from, self.at), 2, now),
            }
        }
        self.grab = grab;
        emit(&mut out, tree, grab, (self.at, to), 0, now);
        self.at = to;
        out
    }

    /// The pointer left the desktop window `top`. Another window may have
    /// reported the pointer already.
    pub fn left(&mut self, tree: &Drawables, grab: Grab, top: u32, now: &Moment) -> Vec<[u8; 32]> {
        if !chain(tree, self.at).contains(&top) {
            return Vec::new();
        }
        self.moved(tree, grab, ROOT, now)
    }
}

fn emit(
    out: &mut Vec<[u8; 32]>, tree: &Drawables, grab: Grab, (from, to): (u32, u32), mode: u8, now: &Moment,
) {
    for (win, kind, detail, child) in steps(tree, from, to) {
        let Ok(s) = tree.get(win) else { continue };
        let mask = match grab {
            Some((w, mask, owner)) => {
                (if w == win { mask as u32 } else { 0 }) | if owner { s.events } else { 0 }
            }
            None => s.events,
        };
        if mask & (1 << (kind - 3)) == 0 {
            continue;
        }
        let Ok((_, x, y)) = tree.translate(ROOT, win, now.root.0, now.root.1) else { continue };
        let mut b = [0; 32];
        (b[0], b[1]) = (kind, detail);
        put16(&mut b, 2, now.seq);
        put32(&mut b, 4, now.time);
        put32(&mut b, 8, ROOT);
        put32(&mut b, 12, win);
        put32(&mut b, 16, child);
        input_positions(&mut b, now.root, (x, y));
        put16(&mut b, 28, now.state);
        b[30] = mode;
        let focused = now.focus == ROOT || chain(tree, win).contains(&now.focus);
        b[31] = 2 | focused as u8;
        out.push(b);
    }
}
