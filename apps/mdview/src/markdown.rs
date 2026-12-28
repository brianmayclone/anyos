// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Read Markdown text for the viewer. These helpers classify lines, collect
//! links and prepare display text without opening files or creating widgets.

use anyos_std::{String, Vec};

// ── Word wrapping ────────────────────────────────────────────────────────────

pub(super) fn word_wrap(text: &str, max_chars: usize) -> String {
    let mut result = String::new();
    let mut col = 0usize;

    for word in text.split(' ') {
        if word.is_empty() {
            continue;
        }
        let wlen = word.len();
        if col > 0 && col + 1 + wlen > max_chars {
            result.push('\n');
            col = 0;
        }
        if col > 0 {
            result.push(' ');
            col += 1;
        }
        result.push_str(word);
        col += wlen;
    }
    result
}

// ── Emoji shortcode replacement ──────────────────────────────────────────────

/// Map emoji shortcodes to Unicode emoji characters.
/// Rendered via NotoColorEmoji bitmap font (CBDT/CBLC) with cross-font fallback.
fn emoji_for_shortcode(code: &str) -> Option<&'static str> {
    match code {
        // Faces
        "smile" | "smiley" | "grinning" => Some("\u{1F600}"),
        "grin" => Some("\u{1F601}"),
        "laughing" | "satisfied" => Some("\u{1F606}"),
        "joy" => Some("\u{1F602}"),
        "wink" => Some("\u{1F609}"),
        "blush" => Some("\u{1F60A}"),
        "heart_eyes" => Some("\u{1F60D}"),
        "kissing_heart" => Some("\u{1F618}"),
        "yum" => Some("\u{1F60B}"),
        "sunglasses" | "cool" => Some("\u{1F60E}"),
        "smirk" => Some("\u{1F60F}"),
        "relaxed" => Some("\u{263A}"),
        "stuck_out_tongue" => Some("\u{1F61B}"),
        "stuck_out_tongue_winking_eye" => Some("\u{1F61C}"),
        "stuck_out_tongue_closed_eyes" => Some("\u{1F61D}"),
        "disappointed" | "sad" => Some("\u{1F61E}"),
        "worried" => Some("\u{1F61F}"),
        "angry" => Some("\u{1F620}"),
        "rage" => Some("\u{1F621}"),
        "cry" => Some("\u{1F622}"),
        "sob" => Some("\u{1F62D}"),
        "fearful" => Some("\u{1F628}"),
        "scream" => Some("\u{1F631}"),
        "sweat" => Some("\u{1F613}"),
        "sweat_smile" => Some("\u{1F605}"),
        "confused" => Some("\u{1F615}"),
        "pensive" => Some("\u{1F614}"),
        "flushed" => Some("\u{1F633}"),
        "sleeping" | "zzz" => Some("\u{1F634}"),
        "sleepy" => Some("\u{1F62A}"),
        "mask" => Some("\u{1F637}"),
        "neutral_face" => Some("\u{1F610}"),
        "expressionless" => Some("\u{1F611}"),
        "unamused" => Some("\u{1F612}"),
        "thinking" | "thinking_face" => Some("\u{1F914}"),
        "innocent" | "angel" => Some("\u{1F607}"),
        "imp" | "devil" => Some("\u{1F608}"),
        // Symbols
        "heart" => Some("\u{2764}"),
        "broken_heart" => Some("\u{1F494}"),
        "star" => Some("\u{2B50}"),
        "fire" | "flame" => Some("\u{1F525}"),
        "thumbsup" | "+1" => Some("\u{1F44D}"),
        "thumbsdown" | "-1" => Some("\u{1F44E}"),
        "clap" => Some("\u{1F44F}"),
        "wave" => Some("\u{1F44B}"),
        "ok_hand" => Some("\u{1F44C}"),
        "point_up" => Some("\u{261D}"),
        "point_down" => Some("\u{1F447}"),
        "point_left" => Some("\u{1F448}"),
        "point_right" => Some("\u{1F449}"),
        "raised_hands" => Some("\u{1F64C}"),
        "pray" => Some("\u{1F64F}"),
        "muscle" => Some("\u{1F4AA}"),
        "eyes" => Some("\u{1F440}"),
        "warning" => Some("\u{26A0}"),
        "white_check_mark" | "check" => Some("\u{2705}"),
        "x" | "cross_mark" => Some("\u{274C}"),
        "exclamation" | "heavy_exclamation_mark" => Some("\u{2757}"),
        "question" => Some("\u{2753}"),
        "100" => Some("\u{1F4AF}"),
        "rocket" => Some("\u{1F680}"),
        "tada" => Some("\u{1F389}"),
        "sparkles" => Some("\u{2728}"),
        "zap" | "lightning" => Some("\u{26A1}"),
        "bulb" => Some("\u{1F4A1}"),
        "bug" => Some("\u{1F41B}"),
        "gear" => Some("\u{2699}"),
        "lock" => Some("\u{1F512}"),
        "key" => Some("\u{1F511}"),
        "hammer" => Some("\u{1F528}"),
        "wrench" => Some("\u{1F527}"),
        "package" => Some("\u{1F4E6}"),
        "book" | "open_book" => Some("\u{1F4D6}"),
        "memo" | "pencil" => Some("\u{1F4DD}"),
        "clipboard" => Some("\u{1F4CB}"),
        "calendar" => Some("\u{1F4C5}"),
        "link" => Some("\u{1F517}"),
        "email" | "envelope" => Some("\u{1F4E7}"),
        "computer" | "desktop_computer" => Some("\u{1F4BB}"),
        "phone" | "telephone" => Some("\u{1F4DE}"),
        "globe_with_meridians" | "earth_americas" => Some("\u{1F30E}"),
        "sun" | "sunny" => Some("\u{2600}"),
        "cloud" => Some("\u{2601}"),
        "umbrella" => Some("\u{2614}"),
        "snowflake" => Some("\u{2744}"),
        "coffee" => Some("\u{2615}"),
        "pizza" => Some("\u{1F355}"),
        "beer" => Some("\u{1F37A}"),
        "trophy" => Some("\u{1F3C6}"),
        "gem" => Some("\u{1F48E}"),
        "crown" => Some("\u{1F451}"),
        "bell" => Some("\u{1F514}"),
        "mega" | "loudspeaker" => Some("\u{1F4E2}"),
        "speech_balloon" => Some("\u{1F4AC}"),
        "thought_balloon" => Some("\u{1F4AD}"),
        _ => None,
    }
}

// ── UTF-8 helper ────────────────────────────────────────────────────────────

/// Push one UTF-8 character from `bytes` at `pos` into `out`.
/// Returns the number of bytes consumed.
fn push_utf8(out: &mut String, bytes: &[u8], pos: usize) -> usize {
    let b = bytes[pos];
    let seq_len = if b < 0x80 {
        1
    } else if b < 0xE0 {
        2
    } else if b < 0xF0 {
        3
    } else {
        4
    };
    let end = (pos + seq_len).min(bytes.len());
    if let Ok(s) = core::str::from_utf8(&bytes[pos..end]) {
        out.push_str(s);
    } else {
        out.push(b as char);
    }
    end - pos
}

// ── Typographic replacements ────────────────────────────────────────────────

/// Replace typographic shortcuts: (c)→©, (r)→®, (tm)→™, (p)→§, +-→±, ...→…, --→–, ---→—
fn replace_typographic(text: &str) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = String::new();
    let mut i = 0;

    while i < len {
        // (tm) (TM) (Tm) → ™  (4 chars, check before 3-char patterns)
        if i + 3 < len && bytes[i] == b'(' {
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            let b3 = bytes[i + 3];
            if (b1 == b't' || b1 == b'T') && (b2 == b'm' || b2 == b'M') && b3 == b')' {
                out.push('\u{2122}');
                i += 4;
                continue;
            }
        }
        // (c) (C) → ©
        if i + 2 < len
            && bytes[i] == b'('
            && (bytes[i + 1] == b'c' || bytes[i + 1] == b'C')
            && bytes[i + 2] == b')'
        {
            out.push('\u{00A9}');
            i += 3;
            continue;
        }
        // (r) (R) → ®
        if i + 2 < len
            && bytes[i] == b'('
            && (bytes[i + 1] == b'r' || bytes[i + 1] == b'R')
            && bytes[i + 2] == b')'
        {
            out.push('\u{00AE}');
            i += 3;
            continue;
        }
        // (p) (P) → §
        if i + 2 < len
            && bytes[i] == b'('
            && (bytes[i + 1] == b'p' || bytes[i + 1] == b'P')
            && bytes[i + 2] == b')'
        {
            out.push('\u{00A7}');
            i += 3;
            continue;
        }
        // --- → em dash (before --)
        if i + 2 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' && bytes[i + 2] == b'-' {
            out.push('\u{2014}');
            i += 3;
            continue;
        }
        // -- → en dash
        if i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            out.push('\u{2013}');
            i += 2;
            continue;
        }
        // ... → ellipsis
        if i + 2 < len && bytes[i] == b'.' && bytes[i + 1] == b'.' && bytes[i + 2] == b'.' {
            out.push('\u{2026}');
            i += 3;
            continue;
        }
        // +- → ±
        if i + 1 < len && bytes[i] == b'+' && bytes[i + 1] == b'-' {
            out.push('\u{00B1}');
            i += 2;
            continue;
        }
        i += push_utf8(&mut out, bytes, i);
    }
    out
}

/// Try to match an emoticon shortcut at position `i`. Returns (emoji, length) or None.
fn match_emoticon(bytes: &[u8], i: usize) -> Option<(&'static str, usize)> {
    let rem = bytes.len() - i;
    // 3-char emoticons
    if rem >= 3 {
        match &bytes[i..i + 3] {
            b":-)" => return Some(("\u{1F642}", 3)), // slightly smiling face
            b":-(" => return Some(("\u{1F61E}", 3)), // disappointed face
            b":-D" => return Some(("\u{1F600}", 3)), // grinning face
            b":-P" => return Some(("\u{1F61B}", 3)), // tongue out
            b":-O" => return Some(("\u{1F62E}", 3)), // open mouth
            b":-/" => return Some(("\u{1F615}", 3)), // confused
            b":-|" => return Some(("\u{1F610}", 3)), // neutral
            b":-*" => return Some(("\u{1F618}", 3)), // kissing
            b"8-)" => return Some(("\u{1F60E}", 3)), // sunglasses
            b";-)" => return Some(("\u{1F609}", 3)), // winking
            b">:(" => return Some(("\u{1F620}", 3)), // angry
            b">:)" => return Some(("\u{1F608}", 3)), // devil
            _ => {}
        }
    }
    // 2-char emoticons
    if rem >= 2 {
        match &bytes[i..i + 2] {
            b":)" => return Some(("\u{1F642}", 2)), // slightly smiling
            b":(" => return Some(("\u{1F61E}", 2)), // disappointed
            b":D" => return Some(("\u{1F600}", 2)), // grinning
            b":P" => return Some(("\u{1F61B}", 2)), // tongue out
            b":O" => return Some(("\u{1F62E}", 2)), // open mouth
            b";)" => return Some(("\u{1F609}", 2)), // winking
            b"<3" => return Some(("\u{2764}", 2)),  // heart
            _ => {}
        }
    }
    None
}

fn replace_emojis(text: &str) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = String::new();
    let mut i = 0;

    while i < len {
        // Emoji shortcode :name:
        if bytes[i] == b':' && i + 2 < len {
            let start = i + 1;
            let mut end = start;
            while end < len && bytes[end] != b':' && bytes[end] != b' ' && bytes[end] != b'\n' {
                end += 1;
            }
            if end < len && bytes[end] == b':' && end > start {
                let code = &text[start..end];
                if let Some(emoji) = emoji_for_shortcode(code) {
                    out.push_str(emoji);
                    i = end + 1;
                    continue;
                }
            }
        }
        // Emoticon shortcuts (:-) 8-) ;) etc.)
        // Only match if preceded by whitespace/start or follows whitespace
        let at_boundary =
            i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\n' || bytes[i - 1] == b'\t';
        if at_boundary {
            if let Some((emoji, consumed)) = match_emoticon(bytes, i) {
                // Check that emoticon ends at boundary (space, newline, end, or punctuation)
                let after = i + consumed;
                let end_ok = after >= len
                    || bytes[after] == b' '
                    || bytes[after] == b'\n'
                    || bytes[after] == b'\t'
                    || bytes[after] == b','
                    || bytes[after] == b'.'
                    || bytes[after] == b'!'
                    || bytes[after] == b'?';
                if end_ok {
                    out.push_str(emoji);
                    i += consumed;
                    continue;
                }
            }
        }
        i += push_utf8(&mut out, bytes, i);
    }
    out
}

// ── Link extraction ─────────────────────────────────────────────────────────

pub(super) struct LinkInfo {
    pub(super) display: String,
    pub(super) url: String,
}

/// Extract [text](url) links and bare https:// URLs from markdown text.
pub(super) fn extract_links(text: &str) -> Vec<LinkInfo> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut links = Vec::new();
    let mut i = 0;

    while i < len {
        // ![alt](url) — skip images
        if bytes[i] == b'!' && i + 1 < len && bytes[i + 1] == b'[' {
            i += 2;
            while i < len && bytes[i] != b']' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            if i < len && bytes[i] == b'(' {
                i += 1;
                while i < len && bytes[i] != b')' {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            }
            continue;
        }
        // [text](url)
        if bytes[i] == b'[' && (i == 0 || bytes[i - 1] != b'!') {
            let bracket_start = i;
            i += 1;
            let text_start = i;
            while i < len && bytes[i] != b']' {
                i += 1;
            }
            if i >= len {
                continue;
            }
            let link_text = &text[text_start..i];
            i += 1; // skip ]
            if i < len && bytes[i] == b'(' {
                i += 1;
                let url_start = i;
                // Handle optional title: [text](url "title")
                let mut paren_depth = 1;
                while i < len && paren_depth > 0 {
                    if bytes[i] == b'(' {
                        paren_depth += 1;
                    }
                    if bytes[i] == b')' {
                        paren_depth -= 1;
                    }
                    if paren_depth > 0 {
                        i += 1;
                    }
                }
                let url_raw = &text[url_start..i];
                // Strip title if present
                let url = if let Some(space) = url_raw.find(' ') {
                    url_raw[..space].trim()
                } else {
                    url_raw.trim()
                };
                if i < len {
                    i += 1;
                } // skip )
                if !url.is_empty() && (url.starts_with("http://") || url.starts_with("https://")) {
                    links.push(LinkInfo {
                        display: String::from(link_text),
                        url: String::from(url),
                    });
                }
            }
            continue;
        }
        // Bare URL: http:// or https://
        if i + 7 < len && (text[i..].starts_with("http://") || text[i..].starts_with("https://")) {
            let url_start = i;
            while i < len
                && bytes[i] != b' '
                && bytes[i] != b'\n'
                && bytes[i] != b')'
                && bytes[i] != b'>'
            {
                i += 1;
            }
            let url = &text[url_start..i];
            links.push(LinkInfo {
                display: String::from(url),
                url: String::from(url),
            });
            continue;
        }
        // Skip one full UTF-8 character
        let b = bytes[i];
        i += if b < 0x80 {
            1
        } else if b < 0xE0 {
            2
        } else if b < 0xF0 {
            3
        } else {
            4
        };
    }
    links
}

// ── Inline markdown stripping ────────────────────────────────────────────────

/// Try to process a markdown link `[text](url)` or image `![alt](url)` at position `i`.
/// Returns `Some(new_i)` if handled (writing result to `out`), or `None`.
fn try_strip_link(text: &str, bytes: &[u8], i: usize, out: &mut String) -> Option<usize> {
    let len = bytes.len();
    // ![alt](url) → [Image: alt]
    if bytes[i] == b'!' && i + 1 < len && bytes[i + 1] == b'[' {
        let mut j = i + 2;
        let start = j;
        while j < len && bytes[j] != b']' {
            j += 1;
        }
        let alt = &text[start..j];
        if j < len {
            j += 1;
        }
        if j < len && bytes[j] == b'(' {
            j += 1;
            while j < len && bytes[j] != b')' {
                j += 1;
            }
            if j < len {
                j += 1;
            }
        }
        out.push_str("[Image: ");
        out.push_str(alt);
        out.push(']');
        return Some(j);
    }
    // [text](url) → text  or  [text] → text
    if bytes[i] == b'[' {
        if i + 1 < len && bytes[i + 1] == b'^' {
            return None;
        }
        let mut j = i + 1;
        let start = j;
        while j < len && bytes[j] != b']' {
            j += 1;
        }
        let link_text = &text[start..j];
        if j < len {
            j += 1;
        }
        if j < len && bytes[j] == b'(' {
            j += 1;
            while j < len && bytes[j] != b')' {
                j += 1;
            }
            if j < len {
                j += 1;
            }
        }
        out.push_str(link_text);
        return Some(j);
    }
    None
}

/// Strip common inline markers: **bold**, *italic*, `code`, [text](url)
pub(super) fn strip_inline(text: &str) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = String::new();
    let mut i = 0;

    while i < len {
        // ~~strikethrough~~
        if i + 1 < len && bytes[i] == b'~' && bytes[i + 1] == b'~' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'~' && bytes[i + 1] == b'~') {
                if let Some(ni) = try_strip_link(text, bytes, i, &mut out) {
                    i = ni;
                    continue;
                }
                i += push_utf8(&mut out, bytes, i);
            }
            if i + 1 < len {
                i += 2;
            }
            continue;
        }
        // **bold** or __bold__
        if i + 1 < len
            && ((bytes[i] == b'*' && bytes[i + 1] == b'*')
                || (bytes[i] == b'_' && bytes[i + 1] == b'_'))
        {
            let marker = bytes[i];
            i += 2;
            while i + 1 < len && !(bytes[i] == marker && bytes[i + 1] == marker) {
                if let Some(ni) = try_strip_link(text, bytes, i, &mut out) {
                    i = ni;
                    continue;
                }
                i += push_utf8(&mut out, bytes, i);
            }
            if i + 1 < len {
                i += 2;
            }
            continue;
        }
        // *italic* or _italic_ (single)
        if (bytes[i] == b'*' || bytes[i] == b'_') && i + 1 < len && bytes[i + 1] != b' ' {
            let marker = bytes[i];
            i += 1;
            while i < len && bytes[i] != marker {
                if let Some(ni) = try_strip_link(text, bytes, i, &mut out) {
                    i = ni;
                    continue;
                }
                i += push_utf8(&mut out, bytes, i);
            }
            if i < len {
                i += 1;
            }
            continue;
        }
        // `inline code` — push content verbatim (no link processing)
        if bytes[i] == b'`' {
            i += 1;
            while i < len && bytes[i] != b'`' {
                i += push_utf8(&mut out, bytes, i);
            }
            if i < len {
                i += 1;
            }
            continue;
        }
        // Links and images
        if let Some(ni) = try_strip_link(text, bytes, i, &mut out) {
            i = ni;
            continue;
        }
        i += push_utf8(&mut out, bytes, i);
    }
    let typographic = replace_typographic(&out);
    replace_emojis(&typographic)
}

// Table cells and block prefixes

pub(super) fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') {
        return false;
    }
    // Check if all cells are separator cells like ---, :---, ---:, :---:
    for cell in trimmed.split('|') {
        let c = cell.trim();
        if c.is_empty() {
            continue;
        }
        let stripped = c.trim_start_matches(':').trim_end_matches(':');
        if stripped.is_empty() || !stripped.as_bytes().iter().all(|&b| b == b'-') {
            return false;
        }
    }
    true
}

pub(super) fn parse_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    // Strip leading/trailing |
    let inner = if trimmed.starts_with('|') && trimmed.ends_with('|') {
        &trimmed[1..trimmed.len() - 1]
    } else if trimmed.starts_with('|') {
        &trimmed[1..]
    } else {
        trimmed
    };
    inner
        .split('|')
        .map(|cell| String::from(strip_inline(cell.trim())))
        .collect()
}

pub(super) fn is_hr_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let ch = bytes[0];
    if ch != b'-' && ch != b'*' && ch != b'_' {
        return false;
    }
    bytes.iter().all(|&b| b == ch || b == b' ')
}

pub(super) fn heading_level(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut level = 0;
    while level < bytes.len() && bytes[level] == b'#' {
        level += 1;
    }
    if level >= 1 && level <= 6 && level < bytes.len() && bytes[level] == b' ' {
        Some((level, &line[level + 1..]))
    } else {
        None
    }
}

/// Returns (ordered, text, indent_level) where indent_level is number of leading spaces / 2.
pub(super) fn list_item_text(line: &str) -> Option<(bool, &str, usize)> {
    let indent = line.len() - line.trim_start().len();
    let indent_level = indent / 2;
    let trimmed = line.trim_start();
    // Unordered: - item, * item, + item
    if trimmed.len() >= 2
        && (trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ "))
    {
        return Some((false, &trimmed[2..], indent_level));
    }
    // Ordered: 1. item, 12. item
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] >= b'0' && bytes[i] <= b'9' {
        i += 1;
    }
    if i > 0 && i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1] == b' ' {
        return Some((true, &trimmed[i + 2..], indent_level));
    }
    None
}

/// Returns (text, nesting_depth) for blockquote lines.
pub(super) fn blockquote_text(line: &str) -> Option<(&str, usize)> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('>') {
        return None;
    }
    let mut depth = 0usize;
    let bytes = trimmed.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && bytes[pos] == b'>' {
        depth += 1;
        pos += 1;
        // Skip optional space after >
        if pos < bytes.len() && bytes[pos] == b' ' {
            pos += 1;
        }
    }
    Some((&trimmed[pos..], depth))
}
