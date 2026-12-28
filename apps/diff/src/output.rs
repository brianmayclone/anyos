//! Writes the differences to a file.

use anyos_std::{String, i18n};

use crate::compare::DiffKind;
use crate::state::app;

pub(crate) fn save_output() {
    let s = app();
    if s.output_path.is_empty() {
        return;
    }
    // Write unified diff output
    let mut output = String::new();
    let left_name = if s.left_label.is_empty() {
        &s.left_path
    } else {
        &s.left_label
    };
    let right_name = if s.right_label.is_empty() {
        &s.right_path
    } else {
        &s.right_label
    };
    output.push_str("--- ");
    output.push_str(left_name);
    output.push('\n');
    output.push_str("+++ ");
    output.push_str(right_name);
    output.push('\n');
    for dl in &s.diff_lines {
        match dl.kind {
            DiffKind::Equal => {
                output.push(' ');
                if let Some(li) = dl.left_idx {
                    if li < s.left_lines.len() {
                        output.push_str(&s.left_lines[li]);
                    }
                }
                output.push('\n');
            }
            DiffKind::Deleted => {
                output.push('-');
                if let Some(li) = dl.left_idx {
                    if li < s.left_lines.len() {
                        output.push_str(&s.left_lines[li]);
                    }
                }
                output.push('\n');
            }
            DiffKind::Added => {
                output.push('+');
                if let Some(ri) = dl.right_idx {
                    if ri < s.right_lines.len() {
                        output.push_str(&s.right_lines[ri]);
                    }
                }
                output.push('\n');
            }
            DiffKind::Changed => {
                output.push('-');
                if let Some(li) = dl.left_idx {
                    if li < s.left_lines.len() {
                        output.push_str(&s.left_lines[li]);
                    }
                }
                output.push('\n');
                output.push('+');
                if let Some(ri) = dl.right_idx {
                    if ri < s.right_lines.len() {
                        output.push_str(&s.right_lines[ri]);
                    }
                }
                output.push('\n');
            }
        }
    }
    if anyos_std::fs::write_bytes(&s.output_path, output.as_bytes()).is_ok() {
        let msg = i18n::tf("Output saved to {}", &[&s.output_path]);
        s.status_label.set_text(&msg);
    }
}
