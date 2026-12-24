//! Values of properties: reading, checking and writing them.
use super::*;

pub(super) fn is_valid_control_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (i, b) in trimmed.bytes().enumerate() {
        let valid = match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => true,
            b'0'..=b'9' => i > 0,
            _ => false,
        };
        if !valid {
            return false;
        }
    }
    true
}

pub fn parse_box_edges(value: &str) -> (i32, i32, i32, i32) {
    let mut parts = value
        .split(',')
        .map(|part| parse_i32(part.trim()).unwrap_or(0));
    let first = parts.next().unwrap_or(0);
    let second = parts.next();
    let third = parts.next();
    let fourth = parts.next();
    match (second, third, fourth) {
        (Some(v), None, None) => (first, v, first, v),
        (Some(t), Some(r), None) => (first, t, r, t),
        (Some(t), Some(r), Some(b)) => (first, t, r, b),
        _ => (first, first, first, first),
    }
}

pub fn normalized_layout_value(value: &str) -> &'static str {
    let value = value.trim();
    if value.eq_ignore_ascii_case("top") || value == "1" {
        "top"
    } else if value.eq_ignore_ascii_case("bottom") || value == "2" {
        "bottom"
    } else if value.eq_ignore_ascii_case("left") || value == "3" {
        "left"
    } else if value.eq_ignore_ascii_case("right") || value == "4" {
        "right"
    } else if value.eq_ignore_ascii_case("fill") || value == "5" {
        "fill"
    } else if value.eq_ignore_ascii_case("horizontal") {
        "horizontal"
    } else {
        "none"
    }
}

pub(super) fn has_property_name(names: &[&str], name: &str) -> bool {
    names.iter().any(|candidate| same_property(candidate, name))
}

pub fn same_property(a: &str, b: &str) -> bool {
    let na = normalized_property(a);
    let nb = normalized_property(b);
    if na == "custom" || nb == "custom" {
        a.eq_ignore_ascii_case(b)
    } else {
        na == nb
    }
}

pub(super) fn normalized_property(value: &str) -> &'static str {
    match value {
        "Name" | "name" => "name",
        "Title" | "title" => "title",
        "Text" | "text" => "text",
        "X" | "x" => "x",
        "Y" | "y" => "y",
        "Width" | "width" => "width",
        "Height" | "height" => "height",
        "Enabled" | "enabled" => "enabled",
        "Visible" | "visible" => "visible",
        "Tooltip" | "tooltip" => "tooltip",
        "Accent" | "accent" => "accent",
        "Default" | "default" => "default",
        "TextAlign" | "text_align" | "textalign" => "text_align",
        "FontSize" | "font_size" | "fontsize" => "font_size",
        "FontWeight" | "font_weight" | "fontweight" => "font_weight",
        "TextColor" | "text_color" | "textcolor" => "text_color",
        "Placeholder" | "placeholder" => "placeholder",
        "ReadOnly" | "read_only" | "readonly" => "read_only",
        "Password" | "password" => "password",
        "MaxLength" | "max_length" | "maxlength" => "max_length",
        "Value" | "value" => "value",
        "Checked" | "checked" => "checked",
        "Items" | "items" => "items",
        "SelectedIndex" | "selected_index" | "selectedindex" => "selected_index",
        "Dock" | "dock" => "dock",
        "Anchor" | "anchor" => "anchor",
        "Columns" | "columns" => "columns",
        "Padding" | "padding" => "padding",
        "Margin" | "margin" => "margin",
        "Orientation" | "orientation" => "orientation",
        "Spacing" | "spacing" => "spacing",
        "Parent" | "parent" => "parent",
        "PageIndex" | "page_index" | "pageindex" => "page_index",
        "ActivePage" | "active_page" | "activepage" => "active_page",
        "PageHeight" | "page_height" | "pageheight" => "page_height",
        "BackgroundColor" | "background_color" | "backgroundcolor" => "background_color",
        "BorderColor" | "border_color" | "bordercolor" => "border_color",
        "OnClick" | "on_click" | "onclick" => "onclick",
        "OnDoubleClick" | "on_double_click" | "ondoubleclick" => "ondoubleclick",
        "OnChanged" | "on_changed" | "onchanged" => "onchanged",
        "OnSubmit" | "on_submit" | "onsubmit" => "onsubmit",
        _ => "custom",
    }
}

/// Value of `name=` in a line of `name=value` pairs. A quoted value can hold
/// anything, also what looks like another pair.
pub(super) fn attr(line: &str, name: &str) -> Option<String> {
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        chars.peek()?;
        let mut key = String::new();
        while let Some(c) = chars.next_if(|c| *c != '=' && !c.is_whitespace()) {
            key.push(c);
        }
        if chars.next_if_eq(&'=').is_none() {
            continue;
        }
        let mut value = String::new();
        if chars.next_if_eq(&'"').is_some() {
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next()? {
                        'n' => value.push('\n'),
                        other => value.push(other),
                    },
                    _ => value.push(c),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                value.push(c);
            }
        }
        if key == name {
            return Some(value);
        }
    }
}

pub(super) fn attr_u32(line: &str, name: &str, default: u32) -> u32 {
    attr(line, name)
        .and_then(|v| parse_u32(&v))
        .unwrap_or(default)
}

pub(super) fn attr_i32(line: &str, name: &str, default: i32) -> i32 {
    attr(line, name)
        .and_then(|v| parse_i32(&v))
        .unwrap_or(default)
}

pub fn parse_u32(value: &str) -> Option<u32> {
    let mut out = 0u32;
    for b in value.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        out = out.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    Some(out)
}

pub(super) fn parse_i32(value: &str) -> Option<i32> {
    if let Some(rest) = value.strip_prefix('-') {
        parse_u32(rest).and_then(|v| {
            if v <= i32::MAX as u32 {
                Some(-(v as i32))
            } else {
                None
            }
        })
    } else {
        parse_u32(value).and_then(|v| {
            if v <= i32::MAX as u32 {
                Some(v as i32)
            } else {
                None
            }
        })
    }
}

pub fn parse_boolish(value: &str) -> Option<bool> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("true")
        || value.eq_ignore_ascii_case("yes")
        || value.eq_ignore_ascii_case("on")
        || value == "1"
    {
        Some(true)
    } else if value.eq_ignore_ascii_case("false")
        || value.eq_ignore_ascii_case("no")
        || value.eq_ignore_ascii_case("off")
        || value == "0"
    {
        Some(false)
    } else {
        None
    }
}

pub(super) fn color_hex(value: &str) -> Option<String> {
    validate_argb_color(value).ok()?;
    let trimmed = value.trim();
    Some(String::from(&trimmed[1..]))
}

pub(super) fn validate_argb_color(value: &str) -> Result<(), &'static str> {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 9 || bytes[0] != b'#' {
        return Err("Color must use #AARRGGBB");
    }
    for &byte in &bytes[1..] {
        if !byte.is_ascii_hexdigit() {
            return Err("Color must use #AARRGGBB");
        }
    }
    Ok(())
}

pub(super) fn clamp_u32(value: u32, min: u32, max: u32) -> u32 {
    value.max(min).min(max)
}

pub(super) fn clamp_i32(value: i32, min: i32, max: i32) -> i32 {
    value.max(min).min(max)
}

pub(super) fn escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}
