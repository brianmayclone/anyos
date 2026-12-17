// SPDX-License-Identifier: MIT
//! X11 core color names on a TrueColor screen. Values are from the X11
//! rgb.txt color standard, which differs from CSS for names such as green.
//! Index zero is the unnumbered color, followed by shades 1–4 if defined.
#[rustfmt::skip]
const NAMES: &[(&str, &[u32])] = &[
    ("aliceblue", &[0xf0f8ff]),
    ("antiquewhite", &[0xfaebd7, 0xffefdb, 0xeedfcc, 0xcdc0b0, 0x8b8378]),
    ("aquamarine", &[0x7fffd4, 0x7fffd4, 0x76eec6, 0x66cdaa, 0x458b74]),
    ("azure", &[0xf0ffff, 0xf0ffff, 0xe0eeee, 0xc1cdcd, 0x838b8b]),
    ("beige", &[0xf5f5dc]),
    ("bisque", &[0xffe4c4, 0xffe4c4, 0xeed5b7, 0xcdb79e, 0x8b7d6b]),
    ("black", &[0x000000]),
    ("blanchedalmond", &[0xffebcd]),
    ("blue", &[0x0000ff, 0x0000ff, 0x0000ee, 0x0000cd, 0x00008b]),
    ("blueviolet", &[0x8a2be2]),
    ("brown", &[0xa52a2a, 0xff4040, 0xee3b3b, 0xcd3333, 0x8b2323]),
    ("burlywood", &[0xdeb887, 0xffd39b, 0xeec591, 0xcdaa7d, 0x8b7355]),
    ("cadetblue", &[0x5f9ea0, 0x98f5ff, 0x8ee5ee, 0x7ac5cd, 0x53868b]),
    ("chartreuse", &[0x7fff00, 0x7fff00, 0x76ee00, 0x66cd00, 0x458b00]),
    ("chocolate", &[0xd2691e, 0xff7f24, 0xee7621, 0xcd661d, 0x8b4513]),
    ("coral", &[0xff7f50, 0xff7256, 0xee6a50, 0xcd5b45, 0x8b3e2f]),
    ("cornflowerblue", &[0x6495ed]),
    ("cornsilk", &[0xfff8dc, 0xfff8dc, 0xeee8cd, 0xcdc8b1, 0x8b8878]),
    ("cyan", &[0x00ffff, 0x00ffff, 0x00eeee, 0x00cdcd, 0x008b8b]),
    ("darkblue", &[0x00008b]),
    ("darkcyan", &[0x008b8b]),
    ("darkgoldenrod", &[0xb8860b, 0xffb90f, 0xeead0e, 0xcd950c, 0x8b6508]),
    ("darkgray", &[0xa9a9a9]),
    ("darkgreen", &[0x006400]),
    ("darkkhaki", &[0xbdb76b]),
    ("darkmagenta", &[0x8b008b]),
    ("darkolivegreen", &[0x556b2f, 0xcaff70, 0xbcee68, 0xa2cd5a, 0x6e8b3d]),
    ("darkorange", &[0xff8c00, 0xff7f00, 0xee7600, 0xcd6600, 0x8b4500]),
    ("darkorchid", &[0x9932cc, 0xbf3eff, 0xb23aee, 0x9a32cd, 0x68228b]),
    ("darkred", &[0x8b0000]),
    ("darksalmon", &[0xe9967a]),
    ("darkseagreen", &[0x8fbc8f, 0xc1ffc1, 0xb4eeb4, 0x9bcd9b, 0x698b69]),
    ("darkslateblue", &[0x483d8b]),
    ("darkslategray", &[0x2f4f4f, 0x97ffff, 0x8deeee, 0x79cdcd, 0x528b8b]),
    ("darkturquoise", &[0x00ced1]),
    ("darkviolet", &[0x9400d3]),
    ("deeppink", &[0xff1493, 0xff1493, 0xee1289, 0xcd1076, 0x8b0a50]),
    ("deepskyblue", &[0x00bfff, 0x00bfff, 0x00b2ee, 0x009acd, 0x00688b]),
    ("dimgray", &[0x696969]),
    ("dodgerblue", &[0x1e90ff, 0x1e90ff, 0x1c86ee, 0x1874cd, 0x104e8b]),
    ("firebrick", &[0xb22222, 0xff3030, 0xee2c2c, 0xcd2626, 0x8b1a1a]),
    ("floralwhite", &[0xfffaf0]),
    ("forestgreen", &[0x228b22]),
    ("gainsboro", &[0xdcdcdc]),
    ("ghostwhite", &[0xf8f8ff]),
    ("gold", &[0xffd700, 0xffd700, 0xeec900, 0xcdad00, 0x8b7500]),
    ("goldenrod", &[0xdaa520, 0xffc125, 0xeeb422, 0xcd9b1d, 0x8b6914]),
    ("gray", &[0xbebebe]),
    ("green", &[0x00ff00, 0x00ff00, 0x00ee00, 0x00cd00, 0x008b00]),
    ("greenyellow", &[0xadff2f]),
    ("honeydew", &[0xf0fff0, 0xf0fff0, 0xe0eee0, 0xc1cdc1, 0x838b83]),
    ("hotpink", &[0xff69b4, 0xff6eb4, 0xee6aa7, 0xcd6090, 0x8b3a62]),
    ("indianred", &[0xcd5c5c, 0xff6a6a, 0xee6363, 0xcd5555, 0x8b3a3a]),
    ("ivory", &[0xfffff0, 0xfffff0, 0xeeeee0, 0xcdcdc1, 0x8b8b83]),
    ("khaki", &[0xf0e68c, 0xfff68f, 0xeee685, 0xcdc673, 0x8b864e]),
    ("lavender", &[0xe6e6fa]),
    ("lavenderblush", &[0xfff0f5, 0xfff0f5, 0xeee0e5, 0xcdc1c5, 0x8b8386]),
    ("lawngreen", &[0x7cfc00]),
    ("lemonchiffon", &[0xfffacd, 0xfffacd, 0xeee9bf, 0xcdc9a5, 0x8b8970]),
    ("lightblue", &[0xadd8e6, 0xbfefff, 0xb2dfee, 0x9ac0cd, 0x68838b]),
    ("lightcoral", &[0xf08080]),
    ("lightcyan", &[0xe0ffff, 0xe0ffff, 0xd1eeee, 0xb4cdcd, 0x7a8b8b]),
    ("lightgoldenrod", &[0xeedd82, 0xffec8b, 0xeedc82, 0xcdbe70, 0x8b814c]),
    ("lightgoldenrodyellow", &[0xfafad2]),
    ("lightgray", &[0xd3d3d3]),
    ("lightgreen", &[0x90ee90]),
    ("lightpink", &[0xffb6c1, 0xffaeb9, 0xeea2ad, 0xcd8c95, 0x8b5f65]),
    ("lightsalmon", &[0xffa07a, 0xffa07a, 0xee9572, 0xcd8162, 0x8b5742]),
    ("lightseagreen", &[0x20b2aa]),
    ("lightskyblue", &[0x87cefa, 0xb0e2ff, 0xa4d3ee, 0x8db6cd, 0x607b8b]),
    ("lightslateblue", &[0x8470ff]),
    ("lightslategray", &[0x778899]),
    ("lightsteelblue", &[0xb0c4de, 0xcae1ff, 0xbcd2ee, 0xa2b5cd, 0x6e7b8b]),
    ("lightyellow", &[0xffffe0, 0xffffe0, 0xeeeed1, 0xcdcdb4, 0x8b8b7a]),
    ("limegreen", &[0x32cd32]),
    ("linen", &[0xfaf0e6]),
    ("magenta", &[0xff00ff, 0xff00ff, 0xee00ee, 0xcd00cd, 0x8b008b]),
    ("maroon", &[0xb03060, 0xff34b3, 0xee30a7, 0xcd2990, 0x8b1c62]),
    ("mediumaquamarine", &[0x66cdaa]),
    ("mediumblue", &[0x0000cd]),
    ("mediumorchid", &[0xba55d3, 0xe066ff, 0xd15fee, 0xb452cd, 0x7a378b]),
    ("mediumpurple", &[0x9370db, 0xab82ff, 0x9f79ee, 0x8968cd, 0x5d478b]),
    ("mediumseagreen", &[0x3cb371]),
    ("mediumslateblue", &[0x7b68ee]),
    ("mediumspringgreen", &[0x00fa9a]),
    ("mediumturquoise", &[0x48d1cc]),
    ("mediumvioletred", &[0xc71585]),
    ("midnightblue", &[0x191970]),
    ("mintcream", &[0xf5fffa]),
    ("mistyrose", &[0xffe4e1, 0xffe4e1, 0xeed5d2, 0xcdb7b5, 0x8b7d7b]),
    ("moccasin", &[0xffe4b5]),
    ("navajowhite", &[0xffdead, 0xffdead, 0xeecfa1, 0xcdb38b, 0x8b795e]),
    ("navy", &[0x000080]),
    ("navyblue", &[0x000080]),
    ("oldlace", &[0xfdf5e6]),
    ("olivedrab", &[0x6b8e23, 0xc0ff3e, 0xb3ee3a, 0x9acd32, 0x698b22]),
    ("orange", &[0xffa500, 0xffa500, 0xee9a00, 0xcd8500, 0x8b5a00]),
    ("orangered", &[0xff4500, 0xff4500, 0xee4000, 0xcd3700, 0x8b2500]),
    ("orchid", &[0xda70d6, 0xff83fa, 0xee7ae9, 0xcd69c9, 0x8b4789]),
    ("palegoldenrod", &[0xeee8aa]),
    ("palegreen", &[0x98fb98, 0x9aff9a, 0x90ee90, 0x7ccd7c, 0x548b54]),
    ("paleturquoise", &[0xafeeee, 0xbbffff, 0xaeeeee, 0x96cdcd, 0x668b8b]),
    ("palevioletred", &[0xdb7093, 0xff82ab, 0xee799f, 0xcd6889, 0x8b475d]),
    ("papayawhip", &[0xffefd5]),
    ("peachpuff", &[0xffdab9, 0xffdab9, 0xeecbad, 0xcdaf95, 0x8b7765]),
    ("peru", &[0xcd853f]),
    ("pink", &[0xffc0cb, 0xffb5c5, 0xeea9b8, 0xcd919e, 0x8b636c]),
    ("plum", &[0xdda0dd, 0xffbbff, 0xeeaeee, 0xcd96cd, 0x8b668b]),
    ("powderblue", &[0xb0e0e6]),
    ("purple", &[0xa020f0, 0x9b30ff, 0x912cee, 0x7d26cd, 0x551a8b]),
    ("red", &[0xff0000, 0xff0000, 0xee0000, 0xcd0000, 0x8b0000]),
    ("rosybrown", &[0xbc8f8f, 0xffc1c1, 0xeeb4b4, 0xcd9b9b, 0x8b6969]),
    ("royalblue", &[0x4169e1, 0x4876ff, 0x436eee, 0x3a5fcd, 0x27408b]),
    ("saddlebrown", &[0x8b4513]),
    ("salmon", &[0xfa8072, 0xff8c69, 0xee8262, 0xcd7054, 0x8b4c39]),
    ("sandybrown", &[0xf4a460]),
    ("seagreen", &[0x2e8b57, 0x54ff9f, 0x4eee94, 0x43cd80, 0x2e8b57]),
    ("seashell", &[0xfff5ee, 0xfff5ee, 0xeee5de, 0xcdc5bf, 0x8b8682]),
    ("sienna", &[0xa0522d, 0xff8247, 0xee7942, 0xcd6839, 0x8b4726]),
    ("skyblue", &[0x87ceeb, 0x87ceff, 0x7ec0ee, 0x6ca6cd, 0x4a708b]),
    ("slateblue", &[0x6a5acd, 0x836fff, 0x7a67ee, 0x6959cd, 0x473c8b]),
    ("slategray", &[0x708090, 0xc6e2ff, 0xb9d3ee, 0x9fb6cd, 0x6c7b8b]),
    ("snow", &[0xfffafa, 0xfffafa, 0xeee9e9, 0xcdc9c9, 0x8b8989]),
    ("springgreen", &[0x00ff7f, 0x00ff7f, 0x00ee76, 0x00cd66, 0x008b45]),
    ("steelblue", &[0x4682b4, 0x63b8ff, 0x5cacee, 0x4f94cd, 0x36648b]),
    ("tan", &[0xd2b48c, 0xffa54f, 0xee9a49, 0xcd853f, 0x8b5a2b]),
    ("thistle", &[0xd8bfd8, 0xffe1ff, 0xeed2ee, 0xcdb5cd, 0x8b7b8b]),
    ("tomato", &[0xff6347, 0xff6347, 0xee5c42, 0xcd4f39, 0x8b3626]),
    ("turquoise", &[0x40e0d0, 0x00f5ff, 0x00e5ee, 0x00c5cd, 0x00868b]),
    ("violet", &[0xee82ee]),
    ("violetred", &[0xd02090, 0xff3e96, 0xee3a8c, 0xcd3278, 0x8b2252]),
    ("wheat", &[0xf5deb3, 0xffe7ba, 0xeed8ae, 0xcdba96, 0x8b7e66]),
    ("white", &[0xffffff]),
    ("whitesmoke", &[0xf5f5f5]),
    ("yellow", &[0xffff00, 0xffff00, 0xeeee00, 0xcdcd00, 0x8b8b00]),
    ("yellowgreen", &[0x9acd32]),
];

fn named(name: &[u8]) -> Option<u32> {
    // All supported names including the optional shade fit without
    // allocating storage proportional to a client's request.
    let mut lower = [0u8; 32];
    let mut size = 0;
    for &byte in name {
        if byte != b' ' {
            *lower.get_mut(size)? = byte.to_ascii_lowercase();
            size += 1;
        }
    }
    let split = lower[..size]
        .iter()
        .position(u8::is_ascii_digit)
        .unwrap_or(size);
    if lower[..split].ends_with(b"grey") {
        lower[split - 2] = b'a';
    }
    let key = core::str::from_utf8(&lower[..split]).ok()?;
    let shade = if split < size {
        let suffix = &lower[split..size];
        if suffix.len() > 1 && suffix[0] == b'0' || !suffix.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let number = core::str::from_utf8(suffix).ok()?.parse::<u8>().ok()?;
        if key == "gray" && number <= 100 {
            // The original gray ramp rounds the two half steps down.
            let level = match number {
                50 => 127,
                90 => 229,
                n => (n as u32 * 255 + 50) / 100,
            };
            return Some(level * 0x010101);
        }
        if number == 0 {
            return None;
        }
        number as usize
    } else {
        0
    };
    let index = NAMES.binary_search_by_key(&key, |(name, _)| *name).ok()?;
    NAMES[index].1.get(shade).copied()
}

fn hex(digits: &[u8]) -> Option<u16> {
    if !(1..=4).contains(&digits.len()) || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u16::from_str_radix(core::str::from_utf8(digits).ok()?, 16).ok()
}

pub(super) fn resolve(name: &[u8]) -> Option<[u16; 3]> {
    let mut result = [0; 3];
    if let Some(digits) = name.strip_prefix(b"#") {
        // Old-style #RGB specifies the high bits, unlike scaled rgb:R/G/B.
        if !matches!(digits.len(), 3 | 6 | 9 | 12) {
            return None;
        }
        let width = digits.len() / 3;
        for (value, part) in result.iter_mut().zip(digits.chunks_exact(width)) {
            *value = hex(part)? << (16 - 4 * width);
        }
    } else if name
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"rgb:"))
    {
        let mut parts = name[4..].split(|&c| c == b'/');
        for value in &mut result {
            let part = parts.next()?;
            let channel = hex(part)? as u32;
            *value = (channel * 65535 / ((1 << (4 * part.len())) - 1)) as u16;
        }
        if parts.next().is_some() {
            return None;
        }
    } else {
        let pixel = named(name)?;
        for (value, shift) in result.iter_mut().zip([16, 8, 0]) {
            *value = ((pixel >> shift) & 255) as u16 * 257;
        }
    }
    Some(result)
}
