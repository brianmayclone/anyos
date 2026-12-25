// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Colours as text (CSS Color 4) to ARGB8888.

use crate::types::clamp01;

pub fn parse_color(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some((name, rest)) = text.split_once('(') {
        return parse_function(name.trim(), rest.strip_suffix(')').unwrap_or(rest));
    }
    if text.eq_ignore_ascii_case("transparent") {
        return Some(0);
    }
    let mut lower = [0u8; 24];
    let lower = lower.get_mut(..text.len())?;
    lower.copy_from_slice(text.as_bytes());
    lower.make_ascii_lowercase();
    let at = NAMES.binary_search_by(|(name, _)| name.as_bytes().cmp(lower)).ok()?;
    Some(0xFF00_0000 | NAMES[at].1)
}

/// `rgb`, `rgba`, `rrggbb` or `rrggbbaa`.
fn parse_hex(hex: &str) -> Option<u32> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) { return None; }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let long = match hex.len() {
        6 => value << 8 | 0xFF,
        8 => value,
        3 | 4 => {
            let short = if hex.len() == 3 { value << 4 | 0xF } else { value };
            (0..4).fold(0, |all, at| all | (short >> (at * 4) & 0xF) * 0x11 << (at * 8))
        }
        _ => return None,
    };
    Some(long.rotate_right(8))
}

fn parse_function(name: &str, arguments: &str) -> Option<u32> {
    let mut parts = [""; 4];
    let mut count = 0;
    for part in arguments.split([',', ' ', '/', '\t', '\n']).filter(|part| !part.is_empty()) {
        *parts.get_mut(count)? = part;
        count += 1;
    }
    if count < 3 { return None; }
    // A share, or a number of which `whole` make a share of one.
    let share = |part: &str, whole: f32| -> Option<f32> {
        if part == "none" { return Some(0.0); }
        Some(clamp01(match part.strip_suffix('%') {
            Some(percent) => percent.parse::<f32>().ok()? / 100.0,
            None => part.parse::<f32>().ok()? / whole,
        }))
    };
    let alpha = if count == 4 { share(parts[3], 1.0)? } else { 1.0 };
    let [r, g, b] = if name.eq_ignore_ascii_case("rgb") || name.eq_ignore_ascii_case("rgba") {
        [share(parts[0], 255.0)?, share(parts[1], 255.0)?, share(parts[2], 255.0)?]
    } else if name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla") {
        hsl(degrees(parts[0])?, share(parts[1], 100.0)?, share(parts[2], 100.0)?)
    } else {
        return None;
    };
    let byte = |share: f32| (share * 255.0 + 0.5) as u32;
    Some(byte(alpha) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b))
}

fn degrees(text: &str) -> Option<f32> {
    for (unit, factor) in [("deg", 1.0), ("grad", 0.9), ("rad", 57.295_78), ("turn", 360.0)] {
        if let Some(number) = text.strip_suffix(unit) {
            return Some(number.parse::<f32>().ok()? * factor);
        }
    }
    text.parse().ok()
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> [f32; 3] {
    let hue = (hue % 360.0 + 360.0) % 360.0;
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue / 30.0) % 12.0;
        lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

/// In alphabetical order.
static NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF), ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4), ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF), ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887), ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00), ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED), ("cornsilk", 0xFFF8DC), ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF), ("darkblue", 0x00008B), ("darkcyan", 0x008B8B), ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400), ("darkgrey", 0xA9A9A9), ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC), ("darkred", 0x8B0000), ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B), ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F), ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493), ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC), ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080), ("green", 0x008000),
    ("greenyellow", 0xADFF2F), ("grey", 0x808080), ("honeydew", 0xF0FFF0), ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C), ("indigo", 0x4B0082), ("ivory", 0xFFFFF0), ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5), ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD), ("lightblue", 0xADD8E6), ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF), ("lightgoldenrodyellow", 0xFAFAD2), ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90), ("lightgrey", 0xD3D3D3), ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA), ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899), ("lightslategrey", 0x778899), ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00), ("limegreen", 0x32CD32), ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF), ("maroon", 0x800000), ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3), ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE), ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585), ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1), ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080), ("oldlace", 0xFDF5E6), ("olive", 0x808000), ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500), ("orangered", 0xFF4500), ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98), ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5), ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD), ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("rebeccapurple", 0x663399),
    ("red", 0xFF0000), ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072), ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57), ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D), ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4), ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE), ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5), ("yellow", 0xFFFF00), ("yellowgreen", 0x9ACD32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_every_form() {
        assert!(NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (text, color) in [
            ("#f00", 0xFFFF0000), ("#1234", 0x44112233), ("#0a1B2c", 0xFF0A1B2C), ("#11223380", 0x80112233),
            ("Red", 0xFFFF0000), ("rebeccapurple", 0xFF663399), ("yellowgreen", 0xFF9ACD32), ("transparent", 0),
            ("rgb(1, 2,3)", 0xFF010203), ("rgb(100% 0% 50% / 50%)", 0x80FF0080), ("rgba(0,0,0,.2)", 0x33000000),
            ("hsl(120, 100%, 25%)", 0xFF008000), ("hsl(-120deg 100% 50% / 1)", 0xFF0000FF), ("hsl(0 0% 50%)", 0xFF808080),
        ] {
            assert_eq!(parse_color(text), Some(color), "{text}");
        }
        for text in ["", "#12", "#+12345", "nothing", "rgb(1,2)", "rgb(1,2,3,4,5)", "lab(1 2 3)", "\u{e4}\u{f6}"] {
            assert_eq!(parse_color(text), None, "{text}");
        }
    }
}
