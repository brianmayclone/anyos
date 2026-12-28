//! Fills the table with the compared lines, and the labels around it.

use anyos_std::{String, Vec, i18n};
use libanyui_client as anyui;

use crate::changed_text::char_diff_flags;
use crate::compare::DiffKind;
use crate::state::{AppState, app};
use crate::syntax::{SyntaxLang, colorize_line};
use crate::theme::NUM_COLS;
use crate::whitespace::{expand_tabs, make_whitespace_visible};

pub(crate) fn heading<'a>(label: &'a str, usual: &'a str) -> &'a str {
    if label.is_empty() { usual } else { label }
}

fn write_num(buf: &mut Vec<u8>, n: usize) {
    if n == 0 {
        buf.push(b'0');
        return;
    }
    let start = buf.len();
    let mut v = n;
    while v > 0 {
        buf.push(b'0' + (v % 10) as u8);
        v /= 10;
    }
    buf[start..].reverse();
}

pub(crate) fn make_title(left_path: &str, right_path: &str) -> String {
    if left_path.is_empty() && right_path.is_empty() {
        return String::from(i18n::t("Diff"));
    }
    let left = if left_path.is_empty() {
        i18n::t("(none)")
    } else {
        left_path.rsplit('/').next().unwrap_or(left_path)
    };
    let right = if right_path.is_empty() {
        i18n::t("(none)")
    } else {
        right_path.rsplit('/').next().unwrap_or(right_path)
    };
    anyos_std::format!("{} vs {} - {}", left, right, i18n::t("Diff"))
}

pub(crate) fn get_text_field_text(field: &anyui::TextField) -> String {
    let mut buf = [0u8; 1024];
    let len = field.get_text(&mut buf);
    let s = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
    String::from(s)
}

pub(crate) fn populate_grid(s: &AppState) {
    let n = s.diff_lines.len();
    if n == 0 {
        s.grid.set_row_count(0);
        s.grid.set_cell_colors(&[]);
        s.grid.set_cell_bg_colors(&[]);
        s.grid.set_char_colors(&[], &[]);
        s.grid.set_minimap_colors(&[]);
        s.grid.set_connector_lines(&[]);
        return;
    }

    let t = &s.theme;
    let tw = s.tab_width;
    let show_ws = s.show_whitespace;
    s.grid.set_row_count(n as u32);

    let mut data_buf: Vec<u8> = Vec::new();
    let total_cells = n * NUM_COLS;
    let mut text_colors: Vec<u32> = Vec::new();
    text_colors.resize(total_cells, 0);
    let mut bg_colors: Vec<u32> = Vec::new();
    bg_colors.resize(total_cells, 0);
    let mut char_colors: Vec<u32> = Vec::new();
    let mut char_color_offsets: Vec<u32> = Vec::new();
    char_color_offsets.resize(total_cells, u32::MAX);

    // Minimap colors — one per row
    let mut minimap: Vec<u32> = Vec::new();
    minimap.resize(n, 0);

    const WS_DIM_COLOR: u32 = 0xFF555555;

    // Current hunk range for highlighting
    let (cur_start, cur_end) = if !s.hunks.is_empty() && s.current_hunk < s.hunks.len() {
        (s.hunks[s.current_hunk].start, s.hunks[s.current_hunk].end)
    } else {
        (usize::MAX, usize::MAX)
    };

    for (row, dl) in s.diff_lines.iter().enumerate() {
        if row > 0 {
            data_buf.push(0x1E);
        }
        let base = row * NUM_COLS;
        let cur = row >= cur_start && row < cur_end;

        // Col 0: Left line number
        if let Some(li) = dl.left_idx {
            write_num(&mut data_buf, li + 1);
        }
        data_buf.push(0x1F);

        // Col 1: Left text (with tab expansion / whitespace vis)
        let left_text_start = data_buf.len();
        let mut left_ws_markers: Vec<usize> = Vec::new();
        match dl.kind {
            DiffKind::Added => {}
            _ => {
                if let Some(li) = dl.left_idx {
                    if li < s.left_lines.len() {
                        if show_ws {
                            let (vis, markers) = make_whitespace_visible(&s.left_lines[li], tw);
                            left_ws_markers = markers;
                            data_buf.extend_from_slice(vis.as_bytes());
                        } else {
                            let expanded = expand_tabs(&s.left_lines[li], tw);
                            data_buf.extend_from_slice(expanded.as_bytes());
                        }
                    }
                }
            }
        }
        let left_text_end = data_buf.len();
        let left_text_len = left_text_end - left_text_start;
        data_buf.push(0x1F);

        // Col 2: Connector marker
        match dl.kind {
            DiffKind::Added => data_buf.push(b'+'),
            DiffKind::Deleted => data_buf.push(b'-'),
            DiffKind::Changed => data_buf.push(b'~'),
            DiffKind::Equal => {}
        }
        data_buf.push(0x1F);

        // Col 3: Right line number
        if let Some(ri) = dl.right_idx {
            write_num(&mut data_buf, ri + 1);
        }
        data_buf.push(0x1F);

        // Col 4: Right text (with tab expansion / whitespace vis)
        let right_text_start = data_buf.len();
        let mut right_ws_markers: Vec<usize> = Vec::new();
        match dl.kind {
            DiffKind::Deleted => {}
            _ => {
                if let Some(ri) = dl.right_idx {
                    if ri < s.right_lines.len() {
                        if show_ws {
                            let (vis, markers) = make_whitespace_visible(&s.right_lines[ri], tw);
                            right_ws_markers = markers;
                            data_buf.extend_from_slice(vis.as_bytes());
                        } else {
                            let expanded = expand_tabs(&s.right_lines[ri], tw);
                            data_buf.extend_from_slice(expanded.as_bytes());
                        }
                    }
                }
            }
        }
        let right_text_end = data_buf.len();
        let right_text_len = right_text_end - right_text_start;

        // Text colors + per-character colors
        match dl.kind {
            DiffKind::Equal => {
                // Syntax highlighting for equal lines
                if s.left_lang != SyntaxLang::None && left_text_len > 0 {
                    let left_bytes = &data_buf[left_text_start..left_text_end];
                    let mut syn = colorize_line(left_bytes, s.left_lang);
                    // Overlay whitespace markers
                    if show_ws && !left_ws_markers.is_empty() {
                        if syn.is_empty() {
                            syn.resize(left_text_len, 0);
                        }
                        for &pos in &left_ws_markers {
                            if pos < syn.len() {
                                syn[pos] = WS_DIM_COLOR;
                            }
                        }
                    }
                    if !syn.is_empty() {
                        char_color_offsets[base + 1] = char_colors.len() as u32;
                        char_colors.extend_from_slice(&syn);
                    }
                } else if show_ws && !left_ws_markers.is_empty() {
                    let mut syn: Vec<u32> = Vec::new();
                    syn.resize(left_text_len, 0);
                    for &pos in &left_ws_markers {
                        if pos < syn.len() {
                            syn[pos] = WS_DIM_COLOR;
                        }
                    }
                    char_color_offsets[base + 1] = char_colors.len() as u32;
                    char_colors.extend_from_slice(&syn);
                }
                if s.right_lang != SyntaxLang::None && right_text_len > 0 {
                    let right_bytes = &data_buf[right_text_start..right_text_end];
                    let mut syn = colorize_line(right_bytes, s.right_lang);
                    if show_ws && !right_ws_markers.is_empty() {
                        if syn.is_empty() {
                            syn.resize(right_text_len, 0);
                        }
                        for &pos in &right_ws_markers {
                            if pos < syn.len() {
                                syn[pos] = WS_DIM_COLOR;
                            }
                        }
                    }
                    if !syn.is_empty() {
                        char_color_offsets[base + 4] = char_colors.len() as u32;
                        char_colors.extend_from_slice(&syn);
                    }
                } else if show_ws && !right_ws_markers.is_empty() {
                    let mut syn: Vec<u32> = Vec::new();
                    syn.resize(right_text_len, 0);
                    for &pos in &right_ws_markers {
                        if pos < syn.len() {
                            syn[pos] = WS_DIM_COLOR;
                        }
                    }
                    char_color_offsets[base + 4] = char_colors.len() as u32;
                    char_colors.extend_from_slice(&syn);
                }
            }
            DiffKind::Added => {
                text_colors[base + 2] = t.text_added;
                text_colors[base + 4] = t.text_added;
                minimap[row] = t.conn_added;
            }
            DiffKind::Deleted => {
                text_colors[base + 1] = t.text_deleted;
                text_colors[base + 2] = t.text_deleted;
                minimap[row] = t.conn_deleted;
            }
            DiffKind::Changed => {
                text_colors[base + 1] = t.text_changed;
                text_colors[base + 2] = t.text_changed;
                text_colors[base + 4] = t.text_changed;
                minimap[row] = t.conn_changed;

                // Compute per-character highlight for differing chars
                // Use original (un-transformed) text for diff comparison
                let left_text = match dl.left_idx {
                    Some(li) if li < s.left_lines.len() => s.left_lines[li].as_bytes(),
                    _ => &[],
                };
                let right_text = match dl.right_idx {
                    Some(ri) if ri < s.right_lines.len() => s.right_lines[ri].as_bytes(),
                    _ => &[],
                };
                let (left_diff, right_diff) = char_diff_flags(left_text, right_text);

                // Col 1 (left text) per-char colors — map from original to displayed
                char_color_offsets[base + 1] = char_colors.len() as u32;
                if show_ws || tw != 4 {
                    // Displayed text may differ in length from original; build per-displayed-char colors
                    for i in 0..left_text_len {
                        let ws_mark = show_ws && left_ws_markers.contains(&i);
                        if ws_mark {
                            char_colors.push(WS_DIM_COLOR);
                        } else {
                            // Approximate: same position mapping (works when only spaces expand)
                            char_colors.push(if i < left_diff.len() && left_diff[i] != 0 {
                                t.text_changed_hl
                            } else {
                                0
                            });
                        }
                    }
                } else {
                    for idx in 0..left_diff.len() {
                        char_colors.push(if left_diff[idx] != 0 {
                            t.text_changed_hl
                        } else {
                            0
                        });
                    }
                }

                // Col 4 (right text) per-char colors
                char_color_offsets[base + 4] = char_colors.len() as u32;
                if show_ws || tw != 4 {
                    for i in 0..right_text_len {
                        let ws_mark = show_ws && right_ws_markers.contains(&i);
                        if ws_mark {
                            char_colors.push(WS_DIM_COLOR);
                        } else {
                            char_colors.push(if i < right_diff.len() && right_diff[i] != 0 {
                                t.text_changed_hl
                            } else {
                                0
                            });
                        }
                    }
                } else {
                    for idx in 0..right_diff.len() {
                        char_colors.push(if right_diff[idx] != 0 {
                            t.text_changed_hl
                        } else {
                            0
                        });
                    }
                }
            }
        }

        // Line number colors
        if dl.left_idx.is_some() {
            text_colors[base + 0] = t.line_num_color;
        }
        if dl.right_idx.is_some() {
            text_colors[base + 3] = t.line_num_color;
        }

        // Background colors (brighter for current hunk)
        match dl.kind {
            DiffKind::Equal => {}
            DiffKind::Added => {
                bg_colors[base + 2] = if cur { t.conn_added_cur } else { t.conn_added };
                bg_colors[base + 3] = if cur { t.bg_added_cur } else { t.bg_added };
                bg_colors[base + 4] = if cur { t.bg_added_cur } else { t.bg_added };
            }
            DiffKind::Deleted => {
                bg_colors[base + 0] = if cur { t.bg_deleted_cur } else { t.bg_deleted };
                bg_colors[base + 1] = if cur { t.bg_deleted_cur } else { t.bg_deleted };
                bg_colors[base + 2] = if cur {
                    t.conn_deleted_cur
                } else {
                    t.conn_deleted
                };
            }
            DiffKind::Changed => {
                bg_colors[base + 0] = if cur { t.bg_changed_cur } else { t.bg_changed };
                bg_colors[base + 1] = if cur { t.bg_changed_cur } else { t.bg_changed };
                bg_colors[base + 2] = if cur {
                    t.conn_changed_cur
                } else {
                    t.conn_changed
                };
                bg_colors[base + 3] = if cur { t.bg_changed_cur } else { t.bg_changed };
                bg_colors[base + 4] = if cur { t.bg_changed_cur } else { t.bg_changed };
            }
        }
    }

    s.grid.set_data_raw(&data_buf);
    s.grid.set_cell_colors(&text_colors);
    s.grid.set_cell_bg_colors(&bg_colors);
    s.grid.set_char_colors(&char_colors, &char_color_offsets);
    s.grid.set_minimap_colors(&minimap);

    // Build connector lines from hunks
    let mut connectors: Vec<(u32, u32, u32, u8)> = Vec::new();
    for (hi, hunk) in s.hunks.iter().enumerate() {
        let is_cur = hi == s.current_hunk;
        // Determine hunk color from the first diff line kind
        let color = if hunk.start < s.diff_lines.len() {
            match s.diff_lines[hunk.start].kind {
                DiffKind::Added => {
                    if is_cur {
                        t.conn_added_cur
                    } else {
                        t.conn_added
                    }
                }
                DiffKind::Deleted => {
                    if is_cur {
                        t.conn_deleted_cur
                    } else {
                        t.conn_deleted
                    }
                }
                DiffKind::Changed => {
                    if is_cur {
                        t.conn_changed_cur
                    } else {
                        t.conn_changed
                    }
                }
                DiffKind::Equal => 0,
            }
        } else {
            0
        };
        if color != 0 {
            connectors.push((hunk.start as u32, hunk.end as u32, color, 1));
        }
    }
    s.grid.set_connector_lines(&connectors);
    s.grid.set_connector_column(2);
}

pub(crate) fn update_labels(s: &AppState) {
    let stats = anyos_std::format!("+{}  −{}  ~{}", s.num_added, s.num_deleted, s.num_changed);
    s.stats_label.set_text(&stats);

    let left_name = if s.left_path.is_empty() {
        i18n::t("(none)")
    } else {
        s.left_path.rsplit('/').next().unwrap_or(&s.left_path)
    };
    let right_name = if s.right_path.is_empty() {
        i18n::t("(none)")
    } else {
        s.right_path.rsplit('/').next().unwrap_or(&s.right_path)
    };
    if s.left_path.is_empty() && s.right_path.is_empty() {
        s.status_label.set_text(i18n::t("Open two files to compare them."));
        return;
    }
    let lmod = if s.left_modified { "*" } else { "" };
    let rmod = if s.right_modified { "*" } else { "" };

    let status = anyos_std::format!(
        "+{}  −{}  ~{}  |  {}{} vs {}{}  |  {} {}",
        s.num_added,
        s.num_deleted,
        s.num_changed,
        left_name,
        lmod,
        right_name,
        rmod,
        s.diff_lines.len(),
        i18n::t("lines")
    );
    s.status_label.set_text(&status);

    if !s.hunks.is_empty() {
        let hunk_info = anyos_std::format!(
            "{} {}/{}",
            i18n::t("Diff"),
            s.current_hunk + 1,
            s.hunks.len()
        );
        s.hunk_label.set_text(&hunk_info);
    } else {
        s.hunk_label.set_text(i18n::t("No diffs"));
    }

    // File info bar
    let left_info = anyos_std::format!(
        "{}{} ({} {}) UTF-8",
        left_name,
        lmod,
        s.left_lines.len(),
        i18n::t("lines")
    );
    s.left_info_label.set_text(&left_info);
    let right_info = anyos_std::format!(
        "{}{} ({} {}) UTF-8",
        right_name,
        rmod,
        s.right_lines.len(),
        i18n::t("lines")
    );
    s.right_info_label.set_text(&right_info);
}

pub(crate) fn update_title() {
    let s = app();
    let title = make_title(&s.left_path, &s.right_path);
    s.win.set_title(&title);
}
