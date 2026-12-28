// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Manage open documents and their tabs. The window sends commands here
//! to edit or save the source and to refresh the preview when switching views.

use crate::{anyui, app, render::render_markdown, FONT_MONO};
use anyos_std::{i18n, String};
use anyui::Widget;

pub(super) struct OpenFile {
    path: String,
    content: String,
    panel: anyui::StackPanel,
    source_editor: Option<anyui::TextEditor>,
    showing_source: bool,
    modified: bool,
}

// ── Utility ──────────────────────────────────────────────────────────────────

fn basename(path: &str) -> &str {
    anyos_std::path::basename(path)
}

fn tab_labels(files: &[OpenFile]) -> String {
    let mut s = String::new();
    for (i, f) in files.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        if f.modified {
            s.push('*');
        }
        s.push_str(basename(&f.path));
    }
    s
}

// ── File operations ──────────────────────────────────────────────────────────

pub(super) fn open_file(path: &str) {
    let s = app();

    // Check if already open → switch to it
    for (i, f) in s.files.iter().enumerate() {
        if f.path == path {
            switch_tab(i);
            return;
        }
    }

    // Read file
    let content = match anyos_std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => {
            anyos_std::println!("mdview: failed to read {}", path);
            return;
        }
    };

    // Hide current active panel and source editor
    if !s.files.is_empty() && s.active < s.files.len() {
        s.files[s.active].panel.set_visible(false);
        if let Some(ref editor) = s.files[s.active].source_editor {
            editor.set_visible(false);
        }
    }

    // Create content panel
    let panel = anyui::StackPanel::vertical();
    panel.set_dock(anyui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_padding(0, 8, 0, 8);

    // Render markdown into the panel
    render_markdown(&content, &panel);

    // Add panel to scroll view
    s.scroll.add(&panel);

    // Track the file
    let idx = s.files.len();
    s.files.push(OpenFile {
        path: String::from(path),
        content,
        panel,
        source_editor: None,
        showing_source: false,
        modified: false,
    });
    s.active = idx;

    // Update UI
    let labels = tab_labels(&s.files);
    s.tab_bar.set_text(&labels);
    s.tab_bar.set_state(idx as u32);
    s.tab_bar.set_visible(true);

    update_status();
}

pub(super) fn close_tab(index: usize) {
    let s = app();
    if index >= s.files.len() {
        return;
    }

    // Remove panel and source editor from scroll view
    s.files[index].panel.remove();
    if let Some(ref editor) = s.files[index].source_editor {
        editor.remove();
    }
    s.files.remove(index);

    if s.files.is_empty() {
        s.active = 0;
        s.tab_bar.set_visible(false);
        s.path_label.set_text(i18n::t("No file open"));
        s.status_label.set_text(i18n::t("Ready"));
        return;
    }

    // Adjust active index
    if s.active >= s.files.len() {
        s.active = s.files.len() - 1;
    }

    // Show the new active panel
    for (i, f) in s.files.iter().enumerate() {
        f.panel.set_visible(i == s.active);
    }

    let labels = tab_labels(&s.files);
    s.tab_bar.set_text(&labels);
    s.tab_bar.set_state(s.active as u32);
    update_status();
}

pub(super) fn switch_tab(index: usize) {
    let s = app();
    if index >= s.files.len() {
        return;
    }

    // Hide all panels and source editors, show target
    for (i, f) in s.files.iter().enumerate() {
        if i == index {
            if f.showing_source {
                f.panel.set_visible(false);
                if let Some(ref editor) = f.source_editor {
                    editor.set_visible(true);
                }
            } else {
                f.panel.set_visible(true);
                if let Some(ref editor) = f.source_editor {
                    editor.set_visible(false);
                }
            }
        } else {
            f.panel.set_visible(false);
            if let Some(ref editor) = f.source_editor {
                editor.set_visible(false);
            }
        }
    }
    s.active = index;
    s.tab_bar.set_state(index as u32);
    update_status();
}

/// Re-render the markdown panel for the active file from its `content`.
fn rerender_active() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let idx = s.active;

    // Remove old rendered panel
    s.files[idx].panel.remove();

    // Create new rendered panel
    let panel = anyui::StackPanel::vertical();
    panel.set_dock(anyui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_padding(0, 8, 0, 8);
    render_markdown(&s.files[idx].content, &panel);
    s.scroll.add(&panel);

    s.files[idx].panel = panel;
}

/// Read editor text back into `content`, mark modified if changed.
fn sync_editor_to_content() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let idx = s.active;
    let file = &mut s.files[idx];
    if let Some(ref editor) = file.source_editor {
        // Without a readable text the last one stays, instead of an empty file.
        let Some(new) = editor.text_bytes().and_then(|text| String::from_utf8(text).ok()) else { return };
        if new != file.content {
            file.content = new;
            file.modified = true;
        }
    }
}

pub(super) fn toggle_source() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let idx = s.active;

    if s.files[idx].showing_source {
        // Sync editor content back and re-render
        sync_editor_to_content();
        if let Some(ref editor) = s.files[idx].source_editor {
            editor.set_visible(false);
        }
        // Re-render markdown from (possibly updated) content
        rerender_active();
        s.files[idx].panel.set_visible(true);
        s.files[idx].showing_source = false;
        update_tab_labels();
    } else {
        // Switch to source view
        s.files[idx].panel.set_visible(false);

        if s.files[idx].source_editor.is_none() {
            // Create source editor on first use
            let editor = anyui::TextEditor::new(900, 600);
            editor.set_dock(anyui::DOCK_FILL);
            editor.set_text(&s.files[idx].content);
            editor.set_show_line_numbers(true);
            editor.set_editor_font(FONT_MONO, 13);
            editor.on_key_down(|ke| {
                if ke.ctrl() {
                    match ke.char_code {
                        0x63 | 0x43 => {
                            app().status_label.set_text("Copied selection");
                        }
                        0x78 | 0x58 => {
                            app().status_label.set_text("Cut selection");
                            let s = app();
                            if !s.files.is_empty() {
                                s.files[s.active].modified = true;
                            }
                            update_tab_labels();
                        }
                        0x76 | 0x56 => {
                            app().status_label.set_text("Pasted");
                            let s = app();
                            if !s.files.is_empty() {
                                s.files[s.active].modified = true;
                            }
                            update_tab_labels();
                        }
                        _ => {}
                    }
                }
            });
            s.scroll.add(&editor);
            s.files[idx].source_editor = Some(editor);
        } else {
            s.files[idx]
                .source_editor
                .as_ref()
                .unwrap()
                .set_visible(true);
        }
        s.files[idx].showing_source = true;
    }
}

fn update_tab_labels() {
    let s = app();
    let labels = tab_labels(&s.files);
    s.tab_bar.set_text(&labels);
}

pub(super) fn save_file() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let idx = s.active;

    // If source editor is visible, sync content first
    if s.files[idx].showing_source {
        sync_editor_to_content();
    }

    let path = s.files[idx].path.clone();
    let content = s.files[idx].content.as_bytes();
    if anyos_std::fs::write_bytes(&path, content).is_ok() {
        s.files[idx].modified = false;
        update_tab_labels();
        update_status();
    }
}

pub(super) fn save_file_as() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let idx = s.active;

    // If source editor is visible, sync content first
    if s.files[idx].showing_source {
        sync_editor_to_content();
    }

    let default_name = basename(&s.files[idx].path);
    if let Some(new_path) = anyui::FileDialog::save_file(default_name) {
        let content = s.files[idx].content.as_bytes();
        if anyos_std::fs::write_bytes(&new_path, content).is_ok() {
            s.files[idx].path = new_path;
            s.files[idx].modified = false;
            update_tab_labels();
            update_status();
        }
    }
}

// ── Clipboard operations ─────────────────────────────────────────────────────

/// Copy: in source mode → editor.copy(). In rendered mode → copy full markdown content.
pub(super) fn clipboard_copy() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let file = &s.files[s.active];
    if file.showing_source {
        if let Some(ref editor) = file.source_editor {
            if editor.copy() {
                s.status_label.set_text(i18n::t("Copied selection"));
            }
        }
    } else {
        // Rendered view: copy entire markdown content
        anyui::clipboard_set(&file.content);
        s.status_label.set_text(i18n::t("Copied markdown content"));
    }
}

/// Cut: only works in source mode.
pub(super) fn clipboard_cut() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let file = &mut s.files[s.active];
    if file.showing_source {
        if let Some(ref editor) = file.source_editor {
            if editor.cut() {
                file.modified = true;
                update_tab_labels();
                s.status_label.set_text(i18n::t("Cut selection"));
            }
        }
    }
}

/// Paste: only works in source mode.
pub(super) fn clipboard_paste() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let file = &mut s.files[s.active];
    if file.showing_source {
        if let Some(ref editor) = file.source_editor {
            let n = editor.paste();
            if n > 0 {
                file.modified = true;
                update_tab_labels();
                s.status_label.set_text(i18n::t("Pasted from clipboard"));
            }
        }
    }
}

/// Select all: in source mode → editor.select_all(). In rendered mode → copy all.
pub(super) fn select_all() {
    let s = app();
    if s.files.is_empty() {
        return;
    }
    let file = &s.files[s.active];
    if file.showing_source {
        if let Some(ref editor) = file.source_editor {
            editor.select_all();
        }
    } else {
        // Rendered view: copy all content to clipboard as convenience
        anyui::clipboard_set(&file.content);
        s.status_label
            .set_text(i18n::t("All content copied to clipboard"));
    }
}

fn update_status() {
    let s = app();
    if s.files.is_empty() {
        s.path_label.set_text(i18n::t("No file open"));
        s.status_label.set_text(i18n::t("Ready"));
        return;
    }

    let file = &s.files[s.active];
    let name = basename(&file.path);
    s.path_label.set_text(&file.path);

    let status = anyos_std::format!("{} | {} {}", name, s.files.len(), i18n::t("file(s) open"));
    s.status_label.set_text(&status);
}
