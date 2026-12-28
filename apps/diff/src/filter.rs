//! Leaves out what the user does not want to compare: spaces, empty lines,
//! comments, text of their choice.

use anyos_std::{String, Vec, i18n};

use crate::state::app;
use crate::syntax::{SyntaxLang, strip_comments};
use crate::view::recompute;

fn normalize_for_compare(line: &str, ignore_ws: bool) -> String {
    if !ignore_ws {
        return String::from(line);
    }
    let mut result = String::new();
    let mut in_space = true;
    for c in line.chars() {
        if c == ' ' || c == '\t' {
            if !in_space && !result.is_empty() {
                result.push(' ');
                in_space = true;
            }
        } else {
            result.push(c);
            in_space = false;
        }
    }
    if result.ends_with(' ') {
        result.pop();
    }
    result
}

pub(crate) fn lines_for_compare(
    lines: &[String],
    ignore_ws: bool,
    ignore_blank: bool,
    ignore_comments: bool,
    lang: SyntaxLang,
    text_filter: &str,
) -> Vec<String> {
    let mut in_block = false;
    lines
        .iter()
        .map(|l| {
            let mut s = if ignore_comments && lang != SyntaxLang::None {
                strip_comments(l, lang, &mut in_block)
            } else {
                String::from(l.as_str())
            };
            if !text_filter.is_empty() {
                // Simple substring removal filter
                while let Some(pos) = s.find(text_filter) {
                    let end = pos + text_filter.len();
                    s = anyos_std::format!("{}{}", &s[..pos], &s[end..]);
                }
            }
            if ignore_blank && s.trim().is_empty() {
                String::from("")
            } else {
                normalize_for_compare(&s, ignore_ws)
            }
        })
        .collect()
}

pub(crate) fn toggle_ignore_whitespace() {
    let s = app();
    s.ignore_whitespace = !s.ignore_whitespace;
    recompute();
}

pub(crate) fn toggle_ignore_blank_lines() {
    let s = app();
    s.ignore_blank_lines = !s.ignore_blank_lines;
    recompute();
}

pub(crate) fn toggle_ignore_comments() {
    let s = app();
    s.ignore_comments = !s.ignore_comments;
    let state = if s.ignore_comments {
        i18n::t("ON")
    } else {
        i18n::t("OFF")
    };
    let msg = anyos_std::format!("{}: {}", i18n::t("Ignore comments"), state);
    s.status_label.set_text(&msg);
    recompute();
}

fn set_text_filter(filter: &str) {
    let s = app();
    s.text_filter = String::from(filter);
    if filter.is_empty() {
        s.status_label.set_text(i18n::t("Text filter cleared"));
    } else {
        let msg = i18n::tf("Filter: \"{}\"", &[&filter]);
        s.status_label.set_text(&msg);
    }
    recompute();
}

fn prompt_text_filter() {
    // Re-use the goto_line panel for text filter input
    let s = app();
    s.goto_active = true;
    s.goto_panel.set_visible(true);
    s.goto_field.set_text(&s.text_filter);
    s.goto_field.focus();
    s.status_label
        .set_text("Enter text filter (empty to clear):");
}
