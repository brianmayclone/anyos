//! The tabs of the window and what can be done with them: open, close, divide,
//! restore, change the font and the colours.

use alloc::boxed::Box;
use anyos_std::{String, Vec, format};

use crate::{closing, console};
use crate::foreground::fit;
use crate::panes::{PaneId, PaneNode, Rect, SessionDefaults, Tab, rebuild_pane_tree};
use crate::profile::Profile;
use crate::recovery::SavedTab;
use crate::search::{ReverseSearchState, SearchState};
use crate::session::{Session, cell_dims_for_font};
use crate::startup::load_dotenv;
use crate::style::{SCROLLBAR_WIDTH, TEXT_PAD, Theme};

pub(crate) struct TerminalApp {
    pub(crate) win_id: u32,
    pub(crate) window_title: String,
    pub(crate) canvas_w: u32,
    pub(crate) canvas_h: u32,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active_tab: usize,
    pub(crate) next_pane_id: PaneId,
    pub(crate) profiles: Vec<Profile>,
    pub(crate) active_profile: Profile,
    pub(crate) search: SearchState,
    pub(crate) reverse_search: ReverseSearchState,
    pub(crate) bg_alpha: u8, // 0-255 (255 = fully opaque)
    pub(crate) theme_name: String,
    pub(crate) cursor_blink_on: bool,     // current blink phase (true = visible)
    pub(crate) cursor_blink_elapsed: u32, // ms since last toggle
    pub(crate) autosave_counter: u32,     // counts timer ticks for periodic scrollback save
    /// Named keyboard pipe for pager programs (more, less) running in pipelines.
    /// Pipeline processes have stdin_pipe=0 (stdin is the data pipe), so we
    /// forward keyboard events here instead.  Pagers open this by reading TERM_KBD_PIPE env.
    pub(crate) term_kbd_pipe: u32,
    pub(crate) focused: bool,
    /// Set in the console window of a single program.
    pub(crate) console: Option<console::Request>,
}

impl TerminalApp {
    pub(crate) fn content_area(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.canvas_w as u16,
            h: self.canvas_h as u16,
        }
    }

    pub(crate) fn content_cols_rows(&self) -> (usize, usize) {
        let area = self.content_area();
        let (cw, ch) = self.active_cell_dims();
        let usable_w = area.w.saturating_sub(SCROLLBAR_WIDTH as u16);
        let cols = (usable_w.saturating_sub(TEXT_PAD * 2) / cw) as usize;
        let rows = (area.h.saturating_sub(TEXT_PAD * 2) / ch) as usize;
        (cols.max(1), rows.max(1))
    }

    /// Get font_size/cell_w/cell_h of the active pane's session (fallback to profile default).
    fn active_cell_dims(&self) -> (u16, u16) {
        let tab = &self.tabs[self.active_tab];
        if let Some(sess) = tab.root.find_session(tab.active_pane_id) {
            (sess.cell_w, sess.cell_h)
        } else {
            cell_dims_for_font(self.active_profile.font_size)
        }
    }

    pub(crate) fn active_font_size(&self) -> u16 {
        let tab = &self.tabs[self.active_tab];
        if let Some(sess) = tab.root.find_session(tab.active_pane_id) {
            sess.font_size
        } else {
            self.active_profile.font_size
        }
    }

    fn active_tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    fn active_tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    pub(crate) fn active_session(&self) -> Option<&Session> {
        let tab = self.active_tab();
        tab.root.find_session(tab.active_pane_id)
    }

    pub(crate) fn active_session_mut(&mut self) -> Option<&mut Session> {
        let pane_id = self.tabs[self.active_tab].active_pane_id;
        self.tabs[self.active_tab].root.find_session_mut(pane_id)
    }

    fn alloc_pane_id(&mut self) -> PaneId {
        let id = self.next_pane_id;
        self.next_pane_id += 1;
        id
    }

    fn new_session(&self, cols: usize, rows: usize) -> Session {
        let aliases = load_dotenv();
        let mut sess = Session::new(
            cols,
            rows,
            aliases,
            self.active_profile.font_size,
            self.active_profile.color_prompt,
            self.active_profile.color_fg,
        );
        sess.buf.max_scrollback = self.active_profile.scrollback;
        sess
    }

    /// Snapshot current tabs into SavedTab list (for profile saving).
    pub(crate) fn snapshot_tabs(&self) -> Vec<SavedTab> {
        let mut saved = Vec::new();
        for tab in &self.tabs {
            saved.push(SavedTab {
                title: tab.title.clone(),
                manual_title: tab.manual_title,
                layout: tab.root.layout_to_json(),
            });
        }
        saved
    }

    /// Restore tabs from a profile's saved_tabs. Replaces current tabs.
    pub(crate) fn restore_tabs(&mut self, saved_tabs: &[SavedTab]) {
        if saved_tabs.is_empty() {
            return;
        }
        let aliases = load_dotenv();
        let alias_pairs: Vec<(String, String)> = aliases;
        let (cols, rows) = self.content_cols_rows();

        let mut new_tabs = Vec::new();
        for st in saved_tabs {
            let mut next_id = self.next_pane_id;
            let defaults = SessionDefaults {
                font_size: self.active_profile.font_size,
                color_prompt: self.active_profile.color_prompt,
                color_fg: self.active_profile.color_fg,
                scrollback: self.active_profile.scrollback,
            };
            let root = rebuild_pane_tree(
                &st.layout,
                &mut next_id,
                cols,
                rows,
                &alias_pairs,
                &defaults,
            );
            self.next_pane_id = next_id;
            let active_pane = root.first_pane_id();
            new_tabs.push(Tab {
                root,
                active_pane_id: active_pane,
                title: st.title.clone(),
                manual_title: st.manual_title,
                displayed: String::new(),
            });
        }
        self.tabs = new_tabs;
        self.active_tab = 0;
    }

    pub(crate) fn new_tab(&mut self) {
        if self.console.is_some() {
            return; // no command line in here
        }
        let (cols, rows) = self.content_cols_rows();
        let pane_id = self.alloc_pane_id();
        let mut session = self.new_session(cols, rows);

        // Welcome message for new tabs
        session.buf.current_fg = self.active_profile.color_dim;
        session.buf.write_str(anyos_std::i18n::t("New tab\n\n"));
        session.show_prompt();

        let tab = Tab {
            root: PaneNode::Leaf {
                id: pane_id,
                session,
            },
            active_pane_id: pane_id,
            title: format!("Tab {}", self.tabs.len() + 1),
            manual_title: false,
            displayed: String::new(),
        };
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
    }

    pub(crate) fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 {
            return; // Don't close last tab — handled by caller
        }
        self.tabs.remove(idx).root.for_each_session_mut(closing::begin);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
    }

    /// Split the active pane horizontally (side by side).
    pub(crate) fn split_horizontal(&mut self) {
        if self.console.is_some() {
            return; // no command line in here
        }
        let pane_id = self.tabs[self.active_tab].active_pane_id;
        let (cols, rows) = self.content_cols_rows();
        let new_id = self.alloc_pane_id();
        let mut new_session = self.new_session(cols, rows / 2);
        new_session.show_prompt();
        let mut opt = Some(new_session);

        let tab = &mut self.tabs[self.active_tab];
        Self::split_node(&mut tab.root, pane_id, new_id, &mut opt, false);
        tab.active_pane_id = new_id;
    }

    /// Split the active pane vertically (side by side).
    pub(crate) fn split_vertical(&mut self) {
        if self.console.is_some() {
            return; // no command line in here
        }
        let pane_id = self.tabs[self.active_tab].active_pane_id;
        let (cols, rows) = self.content_cols_rows();
        let new_id = self.alloc_pane_id();
        let mut new_session = self.new_session(cols / 2, rows);
        new_session.show_prompt();
        let mut opt = Some(new_session);

        let tab = &mut self.tabs[self.active_tab];
        Self::split_node(&mut tab.root, pane_id, new_id, &mut opt, true);
        tab.active_pane_id = new_id;
    }

    fn split_node(
        node: &mut PaneNode,
        target_id: PaneId,
        new_id: PaneId,
        new_session: &mut Option<Session>,
        horizontal: bool,
    ) -> bool {
        match node {
            PaneNode::Leaf { id, .. } => {
                if *id != target_id {
                    return false;
                }
                let sess = match new_session.take() {
                    Some(s) => s,
                    None => return false,
                };
                let old_node = core::mem::replace(
                    node,
                    PaneNode::Leaf {
                        id: 0,
                        session: Session::new(1, 1, Vec::new(), 14, 0xFF50FA7B, 0xFFCCCCCC),
                    },
                );
                let new_leaf = PaneNode::Leaf {
                    id: new_id,
                    session: sess,
                };
                if horizontal {
                    *node = PaneNode::HSplit {
                        left: Box::new(old_node),
                        right: Box::new(new_leaf),
                        ratio: 0.5,
                    };
                } else {
                    *node = PaneNode::VSplit {
                        top: Box::new(old_node),
                        bottom: Box::new(new_leaf),
                        ratio: 0.5,
                    };
                }
                true
            }
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                Self::split_node(left, target_id, new_id, new_session, horizontal)
                    || Self::split_node(right, target_id, new_id, new_session, horizontal)
            }
        }
    }

    /// Close a pane. Returns true if the pane was removed.
    pub(crate) fn close_pane(&mut self, pane_id: PaneId) -> bool {
        let tab = &mut self.tabs[self.active_tab];
        // If it's the only pane, don't close (caller should close tab)
        let mut ids = Vec::new();
        tab.root.collect_pane_ids(&mut ids);
        if ids.len() <= 1 {
            return false;
        }

        if let Some(session) = tab.root.find_session_mut(pane_id) {
            closing::begin(session);
        }
        if Self::remove_node(&mut tab.root, pane_id) {
            // If active pane was closed, pick first remaining
            if tab.active_pane_id == pane_id {
                tab.active_pane_id = tab.root.first_pane_id();
            }
            true
        } else {
            false
        }
    }

    fn remove_node(node: &mut PaneNode, target_id: PaneId) -> bool {
        match node {
            PaneNode::Leaf { .. } => false,
            PaneNode::HSplit { left, right, .. }
            | PaneNode::VSplit {
                top: left,
                bottom: right,
                ..
            } => {
                // Check if left child is the target leaf
                if let PaneNode::Leaf { id, .. } = left.as_ref() {
                    if *id == target_id {
                        // Replace this split with the right child
                        let right_node = core::mem::replace(
                            right.as_mut(),
                            PaneNode::Leaf {
                                id: 0,
                                session: Session::new(1, 1, Vec::new(), 14, 0xFF50FA7B, 0xFFCCCCCC),
                            },
                        );
                        *node = right_node;
                        return true;
                    }
                }
                // Check if right child is the target leaf
                if let PaneNode::Leaf { id, .. } = right.as_ref() {
                    if *id == target_id {
                        let left_node = core::mem::replace(
                            left.as_mut(),
                            PaneNode::Leaf {
                                id: 0,
                                session: Session::new(1, 1, Vec::new(), 14, 0xFF50FA7B, 0xFFCCCCCC),
                            },
                        );
                        *node = left_node;
                        return true;
                    }
                }
                // Recurse
                Self::remove_node(left, target_id) || Self::remove_node(right, target_id)
            }
        }
    }

    /// Update cols/rows for all panes after resize or split.
    pub(crate) fn update_pane_sizes(&mut self) {
        let area = self.content_area();
        for tab in &mut self.tabs {
            let layout = tab.root.layout(area);
            for (pane_id, rect) in layout {
                if let Some(sess) = tab.root.find_session_mut(pane_id) {
                    let cw = sess.cell_w;
                    let ch = sess.cell_h;
                    // Reserve space for scrollbar on the right
                    let usable_w = rect.w.saturating_sub(SCROLLBAR_WIDTH as u16);
                    let new_cols = (usable_w.saturating_sub(TEXT_PAD * 2) / cw) as usize;
                    let new_rows = (rect.h.saturating_sub(TEXT_PAD * 2) / ch) as usize;
                    sess.buf.cols = new_cols.max(1);
                    sess.buf.visible_rows = new_rows.max(1);
                    if let Some(fp) = &sess.fg_proc {
                        fit(fp.stdin_pipe, &sess.buf);
                    }
                    // Clamp scroll_offset so cursor stays visible
                    sess.buf.clamp_scroll();
                }
            }
        }
    }

    /// Change font size for the active pane and recalculate.
    pub(crate) fn set_font_size(&mut self, size: u16) {
        if let Some(sess) = self.active_session_mut() {
            sess.set_font_size(size);
        }
        self.update_pane_sizes();
    }

    /// Set font size on ALL sessions (used when switching profiles).
    pub(crate) fn set_font_size_all(&mut self, size: u16) {
        for tab in &mut self.tabs {
            tab.root.for_each_session_mut(|sess| {
                sess.set_font_size(size);
            });
        }
        self.update_pane_sizes();
    }

    /// Apply a theme by name.
    pub(crate) fn apply_theme(&mut self, theme: &Theme) {
        self.active_profile.color_bg = theme.bg;
        self.active_profile.color_fg = theme.fg;
        self.active_profile.color_prompt = theme.prompt;
        self.active_profile.color_title = theme.title;
        self.active_profile.color_dim = theme.dim;
        self.active_profile.color_select_bg = theme.select_bg;
        self.active_profile.color_select_fg = theme.select_fg;
        self.theme_name = String::from(theme.name);
    }

    /// Apply background alpha (transparency).
    pub(crate) fn apply_bg_alpha(&mut self) {
        let alpha = self.bg_alpha as u32;
        let bg = self.active_profile.color_bg;
        self.active_profile.color_bg = (alpha << 24) | (bg & 0x00FFFFFF);
    }
}

/// Helper: get the pane rect for a specific pane in the active tab.
fn get_pane_rect(app: &TerminalApp, pane_id: PaneId) -> Rect {
    let area = app.content_area();
    let tab = &app.tabs[app.active_tab];
    let layout = tab.root.layout(area);
    for (id, rect) in layout {
        if id == pane_id {
            return rect;
        }
    }
    area
}
