//! Tags, attributes, sizes, colours and entities of HTML.

use alloc::string::String;

pub(super) fn find_tag_end(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub(super) fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find(name) {
        let at = from + p;
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric()
            && lower.as_bytes()[at - 1] != b'-';
        let rest = &attrs[at + name.len()..];
        let rest_t = rest.trim_start();
        if before_ok && rest_t.starts_with('=') {
            let v = rest_t[1..].trim_start();
            let val = if let Some(q) = v.strip_prefix('"') {
                q.split('"').next().unwrap_or("")
            } else if let Some(q) = v.strip_prefix('\'') {
                q.split('\'').next().unwrap_or("")
            } else {
                v.split(|c: char| c.is_whitespace()).next().unwrap_or("")
            };
            let mut out = String::new();
            decode_entities(val, &mut out);
            return Some(out);
        }
        from = at + name.len();
    }
    None
}

pub(super) fn align_value(s: &str) -> Option<u8> {
    match s.trim().to_ascii_lowercase().as_str() {
        "center" => Some(1),
        "right" | "end" => Some(2),
        "left" | "start" | "justify" => Some(0),
        _ => None,
    }
}

pub(super) fn is_mono_family(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.contains("mono") || l.contains("courier") || l.contains("consolas")
}

pub(super) fn parse_size_px(s: &str) -> Option<u8> {
    let s = s.trim();
    let px = if let Some(n) = s.strip_suffix("px") {
        n.trim().parse::<f32>().ok()?
    } else if let Some(n) = s.strip_suffix("pt") {
        n.trim().parse::<f32>().ok()? * 4.0 / 3.0
    } else {
        match s {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 12.0,
            "medium" => return None,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            _ => return None,
        }
    };
    if px < 6.0 || px > 120.0 {
        return None;
    }
    Some(px as u8)
}

pub(super) fn parse_color(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some(0xFF00_0000 | v),
            3 => {
                let r = (v >> 8) & 0xF;
                let g = (v >> 4) & 0xF;
                let b = v & 0xF;
                Some(0xFF00_0000 | (r * 17) << 16 | (g * 17) << 8 | b * 17)
            }
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")) {
        let inner = inner.trim_end_matches(')');
        let mut it = inner.split(|c| c == ',' || c == ' ' || c == '/').filter(|p| !p.is_empty());
        let r = it.next()?.trim().parse::<f32>().ok()? as u32;
        let g = it.next()?.trim().parse::<f32>().ok()? as u32;
        let b = it.next()?.trim().parse::<f32>().ok()? as u32;
        return Some(0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255));
    }
    let rgb = match s {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "gray" | "grey" => 0x808080,
        "silver" => 0xC0C0C0,
        "orange" => 0xFFA500,
        "yellow" => 0xFFFF00,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "navy" => 0x000080,
        "teal" => 0x008080,
        "lime" => 0x00FF00,
        "aqua" | "cyan" => 0x00FFFF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "olive" => 0x808000,
        _ => return None,
    };
    Some(0xFF00_0000 | rgb)
}

pub(super) fn decode_entities(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut run_start = 0usize;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                if semi <= 10 {
                    let ent = &s[i + 1..i + semi];
                    let rep: Option<char> = if let Some(num) = ent.strip_prefix('#') {
                        let v = if let Some(h) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                            u32::from_str_radix(h, 16).ok()
                        } else {
                            num.parse::<u32>().ok()
                        };
                        v.and_then(char::from_u32)
                    } else {
                        match ent {
                            "amp" => Some('&'),
                            "lt" => Some('<'),
                            "gt" => Some('>'),
                            "quot" => Some('"'),
                            "apos" => Some('\''),
                            "nbsp" => Some('\u{a0}'),
                            "auml" => Some('ä'),
                            "Auml" => Some('Ä'),
                            "ouml" => Some('ö'),
                            "Ouml" => Some('Ö'),
                            "uuml" => Some('ü'),
                            "Uuml" => Some('Ü'),
                            "szlig" => Some('ß'),
                            "euro" => Some('€'),
                            "copy" => Some('©'),
                            "reg" => Some('®'),
                            "hellip" => Some('…'),
                            "ndash" => Some('–'),
                            "mdash" => Some('—'),
                            "laquo" => Some('«'),
                            "raquo" => Some('»'),
                            "bull" => Some('•'),
                            "eacute" => Some('é'),
                            "egrave" => Some('è'),
                            "agrave" => Some('à'),
                            "ccedil" => Some('ç'),
                            _ => None,
                        }
                    };
                    if let Some(c) = rep {
                        out.push_str(&s[run_start..i]);
                        out.push(c);
                        i += semi + 1;
                        run_start = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[run_start..]);
}
