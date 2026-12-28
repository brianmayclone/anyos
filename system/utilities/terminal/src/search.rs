//! Search in the text of a session and in the history of its commands.

use anyos_std::{String, Vec};

use crate::app;

pub(crate) struct SearchState {
    pub(crate) active: bool,
    pub(crate) query: String,
    pub(crate) matches: Vec<(usize, usize, usize)>, // (line_idx, col_start, col_end)
    pub(crate) current_match: usize,
}

impl SearchState {
    pub(crate) fn new() -> Self {
        Self {
            active: false,
            query: String::new(),
            matches: Vec::new(),
            current_match: 0,
        }
    }

    pub(crate) fn next_match(&mut self) {
        if !self.matches.is_empty() {
            self.current_match = (self.current_match + 1) % self.matches.len();
        }
    }

    pub(crate) fn prev_match(&mut self) {
        if !self.matches.is_empty() {
            if self.current_match == 0 {
                self.current_match = self.matches.len() - 1;
            } else {
                self.current_match -= 1;
            }
        }
    }
}

pub(crate) struct ReverseSearchState {
    pub(crate) active: bool,
    pub(crate) query: String,
    pub(crate) result: Option<String>,
    result_index: Option<usize>,
}

impl ReverseSearchState {
    pub(crate) fn new() -> Self {
        Self {
            active: false,
            query: String::new(),
            result: None,
            result_index: None,
        }
    }
}

/// Perform search in the active session's buffer (separate borrow to avoid conflicts).
pub(crate) fn do_search_in_active_session() {
    let a = app();
    let pane_id = a.tabs[a.active_tab].active_pane_id;
    if a.tabs[a.active_tab].root.find_session(pane_id).is_some() {
        // Inline search to avoid borrow conflict
        let query = a.search.query.clone();
        let a = app();
        a.search.matches.clear();
        a.search.current_match = 0;
        if query.is_empty() {
            return;
        }
        let q = query.as_bytes();
        let pane_id = a.tabs[a.active_tab].active_pane_id;
        if let Some(sess) = a.tabs[a.active_tab].root.find_session(pane_id) {
            for (line_idx, line) in sess.buf.lines.iter().enumerate() {
                let line_len = line.len();
                if line_len < q.len() {
                    continue;
                }
                for col in 0..=line_len - q.len() {
                    let mut found = true;
                    for (i, &qb) in q.iter().enumerate() {
                        let ch = line[col + i].ch as u8;
                        let a = if qb >= b'A' && qb <= b'Z' {
                            qb + 32
                        } else {
                            qb
                        };
                        let b = if ch >= b'A' && ch <= b'Z' {
                            ch + 32
                        } else {
                            ch
                        };
                        if a != b {
                            found = false;
                            break;
                        }
                    }
                    if found {
                        a.search.matches.push((line_idx, col, col + q.len()));
                    }
                }
            }
        }
    }
}

/// Perform reverse search in the active session's history.
pub(crate) fn do_reverse_search_in_active_session() {
    let a = app();
    let query = a.reverse_search.query.clone();
    a.reverse_search.result = None;
    a.reverse_search.result_index = None;
    if query.is_empty() {
        return;
    }
    let pane_id = a.tabs[a.active_tab].active_pane_id;
    if let Some(sess) = a.tabs[a.active_tab].root.find_session(pane_id) {
        let q_lower: String = query
            .chars()
            .map(|c| {
                if c >= 'A' && c <= 'Z' {
                    (c as u8 + 32) as char
                } else {
                    c
                }
            })
            .collect();
        for (i, entry) in sess.shell.history.entries().iter().enumerate().rev() {
            let entry_lower: String = entry
                .chars()
                .map(|c| {
                    if c >= 'A' && c <= 'Z' {
                        (c as u8 + 32) as char
                    } else {
                        c
                    }
                })
                .collect();
            if entry_lower.contains(q_lower.as_str()) {
                let a = app();
                a.reverse_search.result = Some(entry.clone());
                a.reverse_search.result_index = Some(i);
                return;
            }
        }
    }
}
