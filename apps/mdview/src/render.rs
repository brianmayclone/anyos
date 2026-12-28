// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Build the preview for one document. The document code supplies the panel
//! and manages its lifetime, while markdown handles the text itself.

use crate::markdown::{
    blockquote_text, extract_links, heading_level, is_hr_line, is_table_separator, list_item_text,
    parse_table_row, strip_inline, word_wrap,
};
use crate::{anyui, colors, FONT_MONO};
use anyos_std::{String, Vec};
use anyui::Widget;

// ── Font IDs ──────────────────────────────────────────────────────────────────
const FONT_REGULAR: u32 = 0;
const FONT_BOLD: u32 = 1;

/// Links and list bullets.
const TEXT_LINK: u32 = 0xFF3B8EEA;

// ── Heading sizes ────────────────────────────────────────────────────────────
const H_SIZES: [u32; 6] = [28, 24, 20, 18, 16, 15];

// ── Wrap width (characters) ──────────────────────────────────────────────────
const WRAP_WIDTH: usize = 110;

// ── Markdown renderer ────────────────────────────────────────────────────────

fn add_spacing(panel: &anyui::View, height: u32) {
    let spacer = anyui::Label::new("");
    spacer.set_size(10, height);
    spacer.set_dock(anyui::DOCK_TOP);
    panel.add(&spacer);
}

fn add_heading(panel: &anyui::View, text: &str, level: usize) {
    let lvl = if level > 6 { 5 } else { level - 1 };
    let size = H_SIZES[lvl];

    add_spacing(panel, if level <= 2 { 12 } else { 8 });

    let stripped = strip_inline(text);
    let label = anyui::Label::new(&stripped);
    label.set_font(FONT_BOLD);
    label.set_font_size(size);
    label.set_text_color(colors().text);
    label.set_padding(16, 2, 16, 2);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    panel.add(&label);

    // Underline for H1 and H2
    if level <= 2 {
        let div = anyui::Divider::new();
        div.set_size(1, 1);
        div.set_color(colors().separator);
        div.set_margin(16, 4, 16, 4);
        div.set_dock(anyui::DOCK_TOP);
        panel.add(&div);
    }
}

fn add_paragraph(panel: &anyui::View, text: &str) {
    // Extract links before stripping inline markers
    let links = extract_links(text);

    let stripped = strip_inline(text);
    let wrapped = word_wrap(&stripped, WRAP_WIDTH);
    let label = anyui::Label::new(&wrapped);
    label.set_font(FONT_REGULAR);
    label.set_font_size(14);
    label.set_text_color(colors().text);
    label.set_padding(16, 4, 16, 4);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    panel.add(&label);

    // Render clickable link tags below the paragraph text
    for link in &links {
        let display = if link.display == link.url {
            // Bare URL — show as-is
            anyos_std::format!("  \u{1F517} {}", link.url)
        } else {
            anyos_std::format!("  \u{1F517} {} \u{2014} {}", link.display, link.url)
        };
        let tag = anyui::Tag::new(&display);
        tag.set_text_color(TEXT_LINK);
        tag.set_color(colors().card_bg);
        tag.set_font_size(12);
        // Measure text to set correct tag size (auto_size not implemented for Tags)
        let (tw, _th) = anyui::measure_text(&display, 0, 12);
        tag.set_size(tw + 16, 22); // 8px padding on each side, 22px height
        tag.set_padding(20, 0, 16, 2);
        let url = link.url.clone();
        tag.on_click(move |_| {
            anyos_std::process::launch_app("/Applications/Surf.app", &anyos_std::format!("Surf {}", url));
        });
        // Keep only the measured link clickable, not the whole row.
        let row = anyui::View::new();
        row.set_dock(anyui::DOCK_TOP);
        row.set_auto_size(true);
        row.add(&tag);
        panel.add(&row);
    }
}

fn add_code_block(panel: &anyui::View, lines: &[&str]) {
    let code_text = {
        let mut s = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                s.push('\n');
            }
            s.push_str(line);
        }
        s
    };

    let container = anyui::View::new();
    container.set_color(colors().card_bg);
    container.set_margin(16, 4, 16, 4);
    container.set_padding(12, 8, 12, 8);
    container.set_dock(anyui::DOCK_TOP);
    container.set_auto_size(true);

    let label = anyui::Label::new(&code_text);
    label.set_font(FONT_MONO);
    label.set_font_size(13);
    label.set_text_color(colors().text);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    container.add(&label);

    panel.add(&container);
}

fn add_list_item(
    panel: &anyui::View,
    text: &str,
    ordered: bool,
    number: usize,
    indent_level: usize,
) {
    let stripped = strip_inline(text);
    // Build indent prefix: 2 spaces per indent level
    let mut prefix = String::new();
    prefix.push_str("  ");
    for _ in 0..indent_level {
        prefix.push_str("    ");
    }
    let prefixed = if ordered {
        anyos_std::format!("{}{}. {}", prefix, number, stripped)
    } else {
        let bullet = match indent_level {
            0 => "\u{2022}", // •
            1 => "\u{25E6}", // ◦
            _ => "\u{2023}", // ‣
        };
        anyos_std::format!("{}{} {}", prefix, bullet, stripped)
    };
    let wrapped = word_wrap(&prefixed, WRAP_WIDTH);
    let label = anyui::Label::new(&wrapped);
    label.set_font(FONT_REGULAR);
    label.set_font_size(14);
    label.set_text_color(colors().text);
    label.set_padding(16, 1, 16, 1);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    panel.add(&label);
}

fn add_blockquote(panel: &anyui::View, text: &str, depth: usize) {
    let stripped = strip_inline(text);
    // Build bar prefix: one │ per nesting level
    let mut prefix = String::from("  ");
    for _ in 0..depth {
        prefix.push('\u{2502}');
        prefix.push(' ');
    }
    let prefixed = anyos_std::format!("{}{}", prefix, stripped);
    let wrapped = word_wrap(&prefixed, WRAP_WIDTH - 4 * depth);

    let container = anyui::View::new();
    container.set_color(colors().card_bg);
    let left_margin = 16 + (depth.saturating_sub(1) * 8) as i32;
    container.set_margin(left_margin, 2, 16, 2);
    container.set_padding(8, 4, 8, 4);
    container.set_dock(anyui::DOCK_TOP);
    container.set_auto_size(true);

    let label = anyui::Label::new(&wrapped);
    label.set_font(FONT_REGULAR);
    label.set_font_size(14);
    label.set_text_color(colors().text_secondary);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    container.add(&label);

    panel.add(&container);
}

fn add_horizontal_rule(panel: &anyui::View) {
    add_spacing(panel, 6);
    let div = anyui::Divider::new();
    div.set_size(1, 1);
    div.set_color(colors().separator);
    div.set_margin(16, 0, 16, 0);
    div.set_dock(anyui::DOCK_TOP);
    panel.add(&div);
    add_spacing(panel, 6);
}

fn add_table(panel: &anyui::View, header: &[String], rows: &[Vec<String>]) {
    let num_cols = header.len();
    if num_cols == 0 {
        return;
    }

    // Calculate column widths (char-based, minimum 6)
    let mut col_widths: Vec<usize> = header.iter().map(|h| h.len().max(6)).collect();
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            if c < col_widths.len() {
                col_widths[c] = col_widths[c].max(cell.len());
            }
        }
    }

    // Build a text-based table
    let mut table_text = String::new();

    // Header row
    for (c, h) in header.iter().enumerate() {
        if c > 0 {
            table_text.push_str(" \u{2502} ");
        }
        table_text.push_str(h);
        let pad = col_widths
            .get(c)
            .copied()
            .unwrap_or(0)
            .saturating_sub(h.len());
        for _ in 0..pad {
            table_text.push(' ');
        }
    }
    table_text.push('\n');

    // Separator
    for (c, w) in col_widths.iter().enumerate() {
        if c > 0 {
            table_text.push_str("\u{2500}\u{253C}\u{2500}");
        }
        for _ in 0..*w {
            table_text.push('\u{2500}');
        }
    }
    table_text.push('\n');

    // Data rows
    for row in rows {
        for c in 0..num_cols {
            if c > 0 {
                table_text.push_str(" \u{2502} ");
            }
            let cell = row.get(c).map(|s| s.as_str()).unwrap_or("");
            table_text.push_str(cell);
            let pad = col_widths
                .get(c)
                .copied()
                .unwrap_or(0)
                .saturating_sub(cell.len());
            for _ in 0..pad {
                table_text.push(' ');
            }
        }
        table_text.push('\n');
    }

    // Render as a code-like block
    let container = anyui::View::new();
    container.set_color(colors().card_bg);
    container.set_margin(16, 4, 16, 4);
    container.set_padding(12, 8, 12, 8);
    container.set_dock(anyui::DOCK_TOP);
    container.set_auto_size(true);

    let label = anyui::Label::new(table_text.trim_end());
    label.set_font(FONT_MONO);
    label.set_font_size(13);
    label.set_text_color(colors().text);
    label.set_dock(anyui::DOCK_TOP);
    label.set_auto_size(true);
    container.add(&label);

    panel.add(&container);
}

/// Dock rows to the top so layout measures text at the available width
/// and repositions subsequent rows when a child changes height.
pub(super) fn render_markdown(md: &str) -> anyui::View {
    let panel = anyui::View::new();
    panel.set_dock(anyui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_padding(0, 8, 0, 8);
    fill_preview(md, &panel);
    panel
}

fn fill_preview(md: &str, panel: &anyui::View) {
    let lines: Vec<&str> = md.split('\n').collect();
    let total = lines.len();
    let mut i = 0;
    let mut para_buf = String::new();
    let mut ordered_counter = 0usize;

    while i < total {
        let line = lines[i];

        // Fenced code block
        if line.trim_start().starts_with("```") {
            // Flush paragraph
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            i += 1;
            let mut code_lines: Vec<&str> = Vec::new();
            while i < total && !lines[i].trim_start().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < total {
                i += 1;
            } // skip closing ```
            add_code_block(panel, &code_lines);
            continue;
        }

        // Indented code block (4 spaces or 1 tab)
        if (line.starts_with("    ") || line.starts_with("\t")) && para_buf.is_empty() {
            let mut code_lines: Vec<&str> = Vec::new();
            while i < total {
                let cl = lines[i];
                if cl.starts_with("    ") {
                    code_lines.push(&cl[4..]);
                    i += 1;
                } else if cl.starts_with("\t") {
                    code_lines.push(&cl[1..]);
                    i += 1;
                } else if cl.trim().is_empty() {
                    // Blank line inside indented block — include only if more indented lines follow
                    let mut has_more = false;
                    let mut j = i + 1;
                    while j < total {
                        if lines[j].starts_with("    ") || lines[j].starts_with("\t") {
                            has_more = true;
                            break;
                        }
                        if !lines[j].trim().is_empty() {
                            break;
                        }
                        j += 1;
                    }
                    if has_more {
                        code_lines.push("");
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            add_code_block(panel, &code_lines);
            continue;
        }

        // Empty line → paragraph break
        if line.trim().is_empty() {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            ordered_counter = 0;
            add_spacing(panel, 4);
            i += 1;
            continue;
        }

        // Heading
        if let Some((level, text)) = heading_level(line) {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            add_heading(panel, text, level);
            i += 1;
            continue;
        }

        // Horizontal rule
        if is_hr_line(line) {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            add_horizontal_rule(panel);
            i += 1;
            continue;
        }

        // Blockquote
        if let Some((text, depth)) = blockquote_text(line) {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            add_blockquote(panel, text, depth);
            i += 1;
            continue;
        }

        // List item
        if let Some((ordered, text, indent_level)) = list_item_text(line) {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            if ordered {
                ordered_counter += 1;
            }
            add_list_item(panel, text, ordered, ordered_counter, indent_level);
            i += 1;
            continue;
        }

        // Table: line with | and next line is separator
        if line.contains('|') && i + 1 < total && is_table_separator(lines[i + 1]) {
            if !para_buf.is_empty() {
                add_paragraph(panel, &para_buf);
                para_buf.clear();
            }
            let header = parse_table_row(line);
            i += 2; // skip header + separator
            let mut rows: Vec<Vec<String>> = Vec::new();
            while i < total && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(parse_table_row(lines[i]));
                i += 1;
            }
            add_table(panel, &header, &rows);
            continue;
        }

        // Regular paragraph text — accumulate
        if !para_buf.is_empty() {
            para_buf.push(' ');
        }
        para_buf.push_str(line);
        i += 1;
    }

    // Flush remaining paragraph
    if !para_buf.is_empty() {
        add_paragraph(panel, &para_buf);
    }

    // Bottom spacing
    add_spacing(panel, 20);
}
