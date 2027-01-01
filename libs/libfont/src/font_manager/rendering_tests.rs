use super::*;

const INTER: &[u8] = include_bytes!("../../../../sysroot/System/fonts/inter-regular.ttf");
const MONO: &[u8] = include_bytes!("../../../../sysroot/System/fonts/jetbrains-mono.ttf");
/// Widths in font units, calculated with HarfBuzz.
const KERNED: &[(&str, u32)] = &[
    ("AVATAR", 7664), ("Type", 4793), ("To, We", 6664), ("LTV.", 4089), ("7. 11", 3735), ("Ärger Tür", 9147), ("Ты ГУ.", 6399),
];

#[test]
fn kerning_and_fractional_advances_match_the_font() {
    let id = load_font_data(INTER.to_vec()) as u16;
    // At 2048 px one pixel is one font unit.
    for (text, width) in KERNED { assert_eq!(measure_string(text, id, 2048).0, *width, "{text}"); }
    // Rounding every advance would make ten letters several pixels off.
    let ten = measure_string("nnnnnnnnnn", id, 2048).0;
    assert_eq!(measure_string("nnnnnnnnnn", id, 13).0, (ten * 13 + 1024) / 2048);
    unload_font(id);
}

#[test]
fn ligatures_replace_their_letters_in_width_and_ink() {
    let id = load_font_data(include_bytes!("../../../../sysroot/System/fonts/dejavu-sans.ttf").to_vec()) as u16;
    let render = |text| {
        let mut pixels = vec![0; 256 * 48];
        draw_string_buf(pixels.as_mut_ptr(), 256, 48, 0, 0, u32::MAX, id, 24, text);
        pixels
    };
    for (letters, joined) in [("fi", "\u{fb01}"), ("ffi", "\u{fb03}"), ("a fl", "a \u{fb02}"), ("fi\nffl", "\u{fb01}\n\u{fb04}")] {
        assert_eq!(measure_string(letters, id, 2048), measure_string(joined, id, 2048), "{letters}");
        assert!(render(letters) == render(joined), "{letters}");
    }
    assert!(render("f i") != render("\u{fb01}"));
    unload_font(id);
}

#[test]
fn broken_ligature_tables_are_harmless() {
    let font = include_bytes!("../../../../sysroot/System/fonts/dejavu-sans.ttf");
    let table = (0..64).map(|i| 12 + i * 16).find(|&at| &font[at..at + 4] == b"GSUB").unwrap();
    let start = u32::from_be_bytes(font[table + 8..table + 12].try_into().unwrap()) as usize;
    let length = u32::from_be_bytes(font[table + 12..table + 16].try_into().unwrap()) as usize;
    for at in (start..start + length).step_by(37) {
        let mut broken = font.to_vec();
        broken[at] = 0xff;
        if let Some(ligatures) = Ligatures::parse(&broken) {
            for glyph in 0..200 { ligatures.find(&broken, glyph, || Some(76)); }
        }
    }
}

#[test]
fn fixed_pitch_columns_are_whole_pixels() {
    let id = load_font_data(MONO.to_vec()) as u16;
    for size in 8..=32 {
        let cell = measure_string("W", id, size).0;
        for text in ["iiii", "AVAV", "To. ", "├──┤"] {
            assert_eq!(measure_string(text, id, size).0, cell * 4, "{text} {size}");
        }
    }
    unload_font(id);
}

#[test]
fn characters_that_no_font_has_show_one_of_the_same_shape() {
    let id = load_font_data(MONO.to_vec()) as u16;
    let render = |text| {
        let mut pixels = vec![0; 64 * 32];
        draw_string_buf(pixels.as_mut_ptr(), 64, 32, 0, 0, u32::MAX, id, 16, text);
        pixels
    };
    for (missing, twin) in [("⏵⏵", "▶▶"), ("⎿ a", "└ a")] {
        assert!(render(missing) == render(twin) && measure_string(missing, id, 16) == measure_string(twin, id, 16), "{missing}");
    }
    unload_font(id);
}

#[test]
fn small_text_has_sharp_horizontal_strokes() {
    let id = load_font_data(INTER.to_vec()) as u16;
    for size in 11..=20 {
        for letter in ["H", "z", "E"] {
            let mut px = vec![0u32; 32 * 32];
            draw_string_buf(px.as_mut_ptr(), 32, 32, 2, 0, u32::MAX, id, size, letter);
            let rows: Vec<u32> = px.chunks_exact(32)
                .map(|r| r.iter().map(|p| p >> 24).max().unwrap()).collect();
            let first = rows.iter().position(|&v| v > 0).unwrap();
            let last = rows.iter().rposition(|&v| v > 0).unwrap();
            // A blurred edge would start with a faint row.
            assert!(rows[first] > 200 && rows[last] > 200, "{letter} {size}: {rows:?}");
        }
    }
    unload_font(id);
}

#[test]
fn missing_system_fonts_keep_their_ids() {
    let mut fonts = FontManager::new();
    fonts.fonts.resize_with(SYSTEM_FONTS, || FontSlot::Failed);
    assert_eq!(fonts.add_font(TtfFont::parse(INTER.to_vec()).unwrap()) as usize, SYSTEM_FONTS);
}

#[test]
fn common_symbols_and_letters_have_a_glyph() {
    let mut lock = ManagerLock::acquire();
    let fonts = lock.manager();
    for face in [SYSTEM_FONT_ID, SYSTEM_FONT_BOLD, SYSTEM_FONT_MONO] {
        for ch in "☰☐☑✔✖✉☎❮❯⋮⋯⚙✎─│█ʃŋʁҚאبԱ".chars() {
            let (glyph, id) = fonts.resolve(face, ch, false);
            assert!(glyph != 0 && id != SYSTEM_FONT_EMOJI, "{ch} in face {face}");
        }
        // The own glyph wins, and emoji stay in colour.
        assert_eq!(fonts.resolve(face, 'a', false).1, face);
        assert_eq!(fonts.resolve(face, '😀', false).1, SYSTEM_FONT_EMOJI);
        assert_eq!(fonts.resolve(face, '✔', true).1, SYSTEM_FONT_EMOJI);
    }
}

#[test]
fn bidi_controls_have_no_ink_or_advance() {
    let font = load_font_data(include_bytes!("../../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
    assert_ne!(font, u32::MAX);
    let id = font as u16;
    let plain = "Ready";
    let expected = measure_string(plain, id, 16);
    let render = |text| {
        let mut pixels = vec![0; 128 * 32];
        draw_string_buf(pixels.as_mut_ptr(), 128, 32, 0, 0, u32::MAX, id, 16, text);
        pixels
    };
    let pixels = render(plain);
    assert!(pixels.iter().any(|&p| p != 0));
    for marked in [
        "\u{202a}Ready\u{202c}",
        "\u{200e}Re\u{200f}a\u{061c}dy",
        "\u{2066}R\u{2069}e\u{2067}a\u{2069}d\u{2068}y\u{2069}",
        "\u{202b}\u{202c}Re\u{202d}ad\u{202c}y\u{202e}\u{202c}",
    ] {
        assert_eq!(measure_string(marked, id, 16), expected);
        assert!(render(marked) == pixels);
    }
    assert!(measure_string("Re ady", id, 16).0 > expected.0);
    unload_font(id);
}

#[test]
fn opaque_blend_matches_reference_at_every_coverage() {
    for bg in [0x00, 0x31, 0x88, 0xbf, 0xff] {
        for fg in [0x00, 0x45, 0xaa, 0xff] {
            for a in 0..=255 {
                let chan = |src: u32, dst: u32| (src * a + dst * (255 - a) + 127) / 255;
                let want = 0xff000000 | chan(fg, bg) << 16 | chan(183, 41) << 8
                    | chan(255 - fg, 255 - bg);
                let dst = 0xff000000 | bg << 16 | 41 << 8 | (255 - bg);
                assert_eq!(alpha_blend_pixel(dst, a, fg as u8, 183, (255 - fg) as u8), want);
            }
        }
    }
    assert_eq!(alpha_blend_pixel(0, 127, 2, 4, 6), 0x7f020406);
    assert_eq!(alpha_blend_pixel(0x800000ff, 128, 255, 0, 0), 0xc0aa0055);
}

#[test]
fn lcd_has_neutral_weight_and_cannot_color_an_identical_background() {
    for offset in 3..6 {
        let mut row = [0; 12];
        row[offset] = 240;
        filter_lcd(&mut row, 12);
        for phase in 0..3 {
            assert_eq!(row[phase..].iter().step_by(3).copied().sum::<u8>(), 80);
        }
    }
    let same = subpixel_blend(0xff00aaff, 20, 33, 99, 255, 0, 0xaa, 0xff);
    assert_eq!(same, 0xff00aaff);
    let black = subpixel_blend(0xffffffff, 51, 102, 153, 255, 0, 0, 0);
    assert_eq!(black, 0xffcc9966);
    let transparent = subpixel_blend(0, 51, 102, 153, 255, 255, 255, 255);
    assert_eq!(transparent, 0x66ffffff);
}

#[test]
fn caption_origin_centres_rendered_ink_at_odd_and_even_heights() {
    let font = load_font_data(include_bytes!("../../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
    assert_ne!(font, u32::MAX);
    for size in [11, 12, 13, 14, 15, 16, 18, 20, 24, 28] {
        let center = caption_center(font as u16, size);
        for h in [size as u32 + 7, size as u32 + 8, 41] {
            let mut pixels = vec![0; (64*h) as usize];
            let top = (h as i32 - center).div_euclid(2);
            draw_string_buf(pixels.as_mut_ptr(), 64, h, 0, top, u32::MAX, font as u16, size, "H");
            let ink = |row: &[u32]| row.iter().any(|p| p >> 24 >= 128);
            let first = pixels.chunks_exact(64).position(ink).unwrap() as i32;
            let last = pixels.chunks_exact(64).rposition(ink).unwrap() as i32;
            assert!((first + last + 1 - h as i32).abs() <= 1, "size={size}, h={h}, {first}..{last}");
        }
    }
    unload_font(font as u16);
}

#[test]
fn fractional_dpi_accents_and_clipped_multiline_text() {
    let font = load_font_data(include_bytes!("../../../../sysroot/System/fonts/inter-regular.ttf").to_vec());
    assert_ne!(font, u32::MAX);
    let id = font as u16;
    for size in [12, 13, 14, 15, 16, 18, 20, 21, 24, 28] {
        let sample = "Schriftgrößen für Straße / Büro   TWíÆ Åÿ üÖ yjp   AaBbCcD";
        let (w, h) = measure_string(sample, id, size);
        let mut pixels = vec![0; (w * (h + 4)) as usize];
        draw_string_buf(pixels.as_mut_ptr(), w, h + 4, 0, 2, u32::MAX, id, size, sample);
        // Allow low-coverage antialiasing bleed at the typographic extents.
        for row in [0, 1, h + 2, h + 3] {
            let edge = &pixels[(row * w) as usize..][..w as usize];
            assert!(edge.iter().all(|px| px >> 24 < 16), "clipped size={size} row={row}");
        }
        assert!(pixels.iter().any(|&px| px >> 24 >= 128));
        pixels.fill(0);
        let multiline = "Long line crossing clip\nAa";
        draw_string_buf_clipped(pixels.as_mut_ptr(), w, h + 4, 0, 1 - h as i32,
            u32::MAX, id, size, multiline, 0, 1, 16, h as i32 + 1);
        assert!(pixels.iter().any(|&px| px >> 24 >= 128), "second line missing");
        assert!(pixels.chunks_exact(w as usize).all(|row| row[16..].iter().all(|&p| p == 0)));
    }
    unload_font(id);
}
