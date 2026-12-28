//! How a tab is divided into panes: a tree of splits with a session at every
//! end, its layout on the screen and its form in the recovery file.

use alloc::boxed::Box;
use anyos_std::{String, Vec};

use crate::recovery::restore_scrollback_into;
use crate::session::Session;

pub(crate) const PANE_BORDER: u16 = 2;

pub(crate) const COLOR_PANE_BORDER: u32 = 0xFF444444;

pub(crate) const COLOR_PANE_ACTIVE_BORDER: u32 = 0xFF50FA7B;

pub(crate) type PaneId = u32;

#[derive(Clone, Copy)]
pub(crate) struct Rect {
    pub(crate) x: u16,
    pub(crate) y: u16,
    pub(crate) w: u16,
    pub(crate) h: u16,
}

pub(crate) enum PaneNode {
    Leaf {
        id: PaneId,
        session: Session,
    },
    HSplit {
        left: Box<PaneNode>,
        right: Box<PaneNode>,
        ratio: f32,
    },
    VSplit {
        top: Box<PaneNode>,
        bottom: Box<PaneNode>,
        ratio: f32,
    },
}

impl PaneNode {
    pub(crate) fn find_session(&self, pane_id: PaneId) -> Option<&Session> {
        match self {
            PaneNode::Leaf { id, session } => {
                if *id == pane_id {
                    Some(session)
                } else {
                    None
                }
            }
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => left
                .find_session(pane_id)
                .or_else(|| right.find_session(pane_id)),
        }
    }

    pub(crate) fn find_session_mut(&mut self, pane_id: PaneId) -> Option<&mut Session> {
        match self {
            PaneNode::Leaf { id, session } => {
                if *id == pane_id {
                    Some(session)
                } else {
                    None
                }
            }
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                if let Some(s) = left.find_session_mut(pane_id) {
                    Some(s)
                } else {
                    right.find_session_mut(pane_id)
                }
            }
        }
    }

    pub(crate) fn for_each_session_mut(&mut self, f: impl Fn(&mut Session) + Copy) {
        match self {
            PaneNode::Leaf { session, .. } => f(session),
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                left.for_each_session_mut(f);
                right.for_each_session_mut(f);
            }
        }
    }

    pub(crate) fn first_pane_id(&self) -> PaneId {
        match self {
            PaneNode::Leaf { id, .. } => *id,
            PaneNode::HSplit { left, .. } => left.first_pane_id(),
            PaneNode::VSplit { top, .. } => top.first_pane_id(),
        }
    }

    /// Collect all pane IDs in this subtree.
    pub(crate) fn collect_pane_ids(&self, out: &mut Vec<PaneId>) {
        match self {
            PaneNode::Leaf { id, .. } => out.push(*id),
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                left.collect_pane_ids(out);
                right.collect_pane_ids(out);
            }
        }
    }

    /// Collect all sessions in this subtree.
    fn collect_sessions(&self) -> Vec<&Session> {
        let mut out = Vec::new();
        self.collect_sessions_inner(&mut out);
        out
    }

    fn collect_sessions_inner<'a>(&'a self, out: &mut Vec<&'a Session>) {
        match self {
            PaneNode::Leaf { session, .. } => out.push(session),
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                left.collect_sessions_inner(out);
                right.collect_sessions_inner(out);
            }
        }
    }

    /// Layout: assign rects to each pane. Returns Vec<(PaneId, Rect)>.
    pub(crate) fn layout(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        let mut result = Vec::new();
        self.layout_inner(area, &mut result);
        result
    }

    fn layout_inner(&self, area: Rect, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            PaneNode::Leaf { id, .. } => {
                out.push((*id, area));
            }
            PaneNode::HSplit { left, right, ratio } => {
                let left_w = ((area.w as f32) * ratio) as u16;
                let right_w = area.w.saturating_sub(left_w + PANE_BORDER);
                left.layout_inner(
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: left_w,
                        h: area.h,
                    },
                    out,
                );
                right.layout_inner(
                    Rect {
                        x: area.x + left_w + PANE_BORDER,
                        y: area.y,
                        w: right_w,
                        h: area.h,
                    },
                    out,
                );
            }
            PaneNode::VSplit { top, bottom, ratio } => {
                let top_h = ((area.h as f32) * ratio) as u16;
                let bottom_h = area.h.saturating_sub(top_h + PANE_BORDER);
                top.layout_inner(
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: area.w,
                        h: top_h,
                    },
                    out,
                );
                bottom.layout_inner(
                    Rect {
                        x: area.x,
                        y: area.y + top_h + PANE_BORDER,
                        w: area.w,
                        h: bottom_h,
                    },
                    out,
                );
            }
        }
    }

    /// Find which pane contains a pixel coordinate.
    pub(crate) fn pane_at_point(&self, area: Rect, px: u16, py: u16) -> Option<PaneId> {
        match self {
            PaneNode::Leaf { id, .. } => {
                if px >= area.x && px < area.x + area.w && py >= area.y && py < area.y + area.h {
                    Some(*id)
                } else {
                    None
                }
            }
            PaneNode::HSplit { left, right, ratio } => {
                let left_w = ((area.w as f32) * ratio) as u16;
                let right_w = area.w.saturating_sub(left_w + PANE_BORDER);
                let left_area = Rect {
                    x: area.x,
                    y: area.y,
                    w: left_w,
                    h: area.h,
                };
                let right_area = Rect {
                    x: area.x + left_w + PANE_BORDER,
                    y: area.y,
                    w: right_w,
                    h: area.h,
                };
                left.pane_at_point(left_area, px, py)
                    .or_else(|| right.pane_at_point(right_area, px, py))
            }
            PaneNode::VSplit { top, bottom, ratio } => {
                let top_h = ((area.h as f32) * ratio) as u16;
                let bottom_h = area.h.saturating_sub(top_h + PANE_BORDER);
                let top_area = Rect {
                    x: area.x,
                    y: area.y,
                    w: area.w,
                    h: top_h,
                };
                let bottom_area = Rect {
                    x: area.x,
                    y: area.y + top_h + PANE_BORDER,
                    w: area.w,
                    h: bottom_h,
                };
                top.pane_at_point(top_area, px, py)
                    .or_else(|| bottom.pane_at_point(bottom_area, px, py))
            }
        }
    }
}

pub(crate) struct Tab {
    pub(crate) root: PaneNode,
    pub(crate) active_pane_id: PaneId,
    pub(crate) title: String,
    pub(crate) manual_title: bool,
    pub(crate) displayed: String,
}

impl Tab {
    pub(crate) fn caption(&self) -> &str {
        if !self.manual_title {
            if let Some(s) = self.root.find_session(self.active_pane_id) {
                let job = &s.buf.activity;
                if !job.title.is_empty() {
                    return &job.title;
                }
                if !job.program.is_empty() {
                    return &job.program;
                }
            }
        }
        &self.title
    }
}

/// Serializable description of a pane layout (without live session data).
/// Used to save/restore tab layouts in profiles.

impl PaneNode {
    /// Serialize the pane tree structure to JSON (layout only, no session data).
    pub(crate) fn layout_to_json(&self) -> anyos_std::json::Value {
        use anyos_std::json::Value;
        match self {
            PaneNode::Leaf { session, .. } => {
                let mut obj = Value::new_object();
                obj.set("type", Value::from("leaf"));
                obj.set("cwd", Value::from(session.shell.cwd.as_str()));
                obj
            }
            PaneNode::HSplit { left, right, ratio } => {
                let mut obj = Value::new_object();
                obj.set("type", Value::from("hsplit"));
                obj.set("ratio", Value::from((*ratio as f64 * 1000.0) as i64));
                obj.set("left", left.layout_to_json());
                obj.set("right", right.layout_to_json());
                obj
            }
            PaneNode::VSplit { top, bottom, ratio } => {
                let mut obj = Value::new_object();
                obj.set("type", Value::from("vsplit"));
                obj.set("ratio", Value::from((*ratio as f64 * 1000.0) as i64));
                obj.set("top", top.layout_to_json());
                obj.set("bottom", bottom.layout_to_json());
                obj
            }
        }
    }
}

/// Recreate a PaneNode tree from a saved layout JSON, allocating fresh sessions.
/// Profile defaults needed during tree rebuild (before APP is initialized).
pub(crate) struct SessionDefaults {
    pub(crate) font_size: u16,
    pub(crate) color_prompt: u32,
    pub(crate) color_fg: u32,
    pub(crate) scrollback: usize,
}

pub(crate) fn rebuild_pane_tree(
    layout: &anyos_std::json::Value,
    next_id: &mut PaneId,
    cols: usize,
    rows: usize,
    aliases: &[(String, String)],
    defaults: &SessionDefaults,
) -> PaneNode {
    let typ = layout["type"].as_str().unwrap_or("leaf");
    match typ {
        "hsplit" => {
            let ratio = layout["ratio"].as_i64().unwrap_or(500) as f32 / 1000.0;
            let left_cols = ((cols as f32) * ratio) as usize;
            let right_cols = cols.saturating_sub(left_cols);
            let left = rebuild_pane_tree(
                &layout["left"],
                next_id,
                left_cols.max(1),
                rows,
                aliases,
                defaults,
            );
            let right = rebuild_pane_tree(
                &layout["right"],
                next_id,
                right_cols.max(1),
                rows,
                aliases,
                defaults,
            );
            PaneNode::HSplit {
                left: Box::new(left),
                right: Box::new(right),
                ratio,
            }
        }
        "vsplit" => {
            let ratio = layout["ratio"].as_i64().unwrap_or(500) as f32 / 1000.0;
            let top_rows = ((rows as f32) * ratio) as usize;
            let bot_rows = rows.saturating_sub(top_rows);
            let top = rebuild_pane_tree(
                &layout["top"],
                next_id,
                cols,
                top_rows.max(1),
                aliases,
                defaults,
            );
            let bottom = rebuild_pane_tree(
                &layout["bottom"],
                next_id,
                cols,
                bot_rows.max(1),
                aliases,
                defaults,
            );
            PaneNode::VSplit {
                top: Box::new(top),
                bottom: Box::new(bottom),
                ratio,
            }
        }
        _ => {
            // leaf
            let id = *next_id;
            *next_id += 1;
            let aliases_vec: Vec<(String, String)> = aliases
                .iter()
                .map(|(a, b)| (a.clone(), b.clone()))
                .collect();
            let mut session = Session::new(
                cols.max(1),
                rows.max(1),
                aliases_vec,
                defaults.font_size,
                defaults.color_prompt,
                defaults.color_fg,
            );
            session.buf.max_scrollback = defaults.scrollback;
            // Restore cwd if saved
            if let Some(cwd) = layout["cwd"].as_str() {
                if !cwd.is_empty() {
                    session.shell.cwd = String::from(cwd);
                }
            }
            // Restore scrollback if saved
            if let Some(scrollback) = layout["scrollback"].as_str() {
                restore_scrollback_into(&mut session.buf, scrollback);
            }
            session.show_prompt();
            PaneNode::Leaf { id, session }
        }
    }
}
