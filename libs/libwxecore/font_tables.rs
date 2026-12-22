// SPDX-License-Identifier: MIT
//! DirectWrite and the anyOS text server use the same TrueType parser.
//! Only index the bundled default font, never files supplied by a PE.
use crate::ttf::TtfFont;
use std::fmt::Write;
use std::path::Path;

pub fn generate(dir: &Path) {
    let source = "../../sysroot/System/fonts/inter-regular.ttf";
    println!("cargo:rerun-if-changed={source}");
    let font = TtfFont::parse(std::fs::read(source).expect("reading the default WXE font"))
        .expect("parsing the default WXE font");
    assert_eq!(font.units_per_em, 2048);
    let mut output = String::from("static const DwGlyphRange dw_map[] = {\n");
    // Run-length encode consecutive Unicode-to-glyph ranges.
    let mut start = 0;
    let mut first = 0u16;
    for cp in 0..=0x110000 {
        let glyph = font.char_to_glyph(cp);
        if first != 0 && (glyph == 0 || first as u32 + cp - start != glyph as u32) {
            writeln!(output, "{{{start},{},{first}}},", cp - 1).unwrap();
            first = 0;
        }
        if first == 0 && glyph != 0 {
            first = glyph;
            start = cp;
        }
    }
    output.push_str("};\nstatic const DwGlyph dw_glyphs[] = {\n");
    for id in 0..font.num_glyphs {
        let advance = font.advance_width(id);
        let left = font.lsb(id);
        let mut bbox = [0; 4];
        if let Some(offset) = font.glyph_offset(id) {
            let pos = font.glyf_offset + offset;
            let b = &font.data[pos + 2..pos + 10];
            for (dest, bytes) in bbox.iter_mut().zip(b.chunks_exact(2)) {
                *dest = i16::from_be_bytes([bytes[0], bytes[1]]);
            }
        }
        let [xmin, ymin, xmax, ymax] = bbox;
        writeln!(output, "{{{advance},{left},{xmin},{ymin},{xmax},{ymax}}},").unwrap();
    }
    output.push_str("};\n");
    outline_data(&font, &mut output);
    layout_tags(&font.data, &mut output);
    std::fs::write(dir.join("font_metrics.inc"), output).unwrap();
}

// Collect the font's supported script, language and feature combinations
// from the OpenType layout tables. An absent language tag denotes the
// default language system. Merge duplicate features across GPOS and GSUB.
fn layout_tags(font: &[u8], output: &mut String) {
    use std::collections::BTreeSet;
    let u16_at = |p| u16::from_be_bytes([font[p], font[p + 1]]) as usize;
    let u32_at = |p| u32::from_be_bytes(font[p..p + 4].try_into().unwrap()) as usize;
    let tag = |p| u32::from_le_bytes(font[p..p + 4].try_into().unwrap());
    let mut tags = BTreeSet::new();
    for i in 0..u16_at(4) {
        let rec = 12 + i * 16;
        if !matches!(&font[rec..rec + 4], b"GSUB" | b"GPOS") {
            continue;
        }
        let base = u32_at(rec + 8);
        let scripts = base + u16_at(base + 4);
        let features = base + u16_at(base + 6);
        for j in 0..u16_at(scripts) {
            let item = scripts + 2 + j * 6;
            let script = tag(item);
            let table = scripts + u16_at(item + 4);
            tags.insert((script, 0, 0));
            for k in 0..=u16_at(table + 2) {
                let (language, offset) = if k == 0 {
                    (0, u16_at(table))
                } else {
                    let lang = table + 4 + (k - 1) * 6;
                    (tag(lang), u16_at(lang + 4))
                };
                if offset == 0 {
                    continue;
                }
                tags.insert((script, language, 0));
                let sys = table + offset;
                for l in 0..=u16_at(sys + 4) {
                    let id = u16_at(if l == 0 { sys + 2 } else { sys + 4 + l * 2 });
                    if id < u16_at(features) {
                        tags.insert((script, language, tag(features + 2 + id * 6)));
                    }
                }
            }
        }
    }
    output.push_str("static const uint32_t dw_layout_tags[][3] = {\n");
    for (script, language, feature) in tags {
        writeln!(output, "{{{script},{language},{feature}}},").unwrap();
    }
    output.push_str("};\n");
}

// Store flattened contours as signed coordinate deltas. One flag bit per
// coordinate distinguishes control points and the end of each contour.
// The PE side never needs to parse a client-provided font or chase composite
// glyph references. Offsets and contour boundaries come from libfont.
fn outline_data(font: &TtfFont, output: &mut String) {
    fn append(data: &mut Vec<u8>, delta: i32, flag: bool) {
        let zigzag = ((delta << 1) ^ (delta >> 31)) as u32;
        let mut value = zigzag << 1 | u32::from(flag);
        while value >= 128 {
            data.push((value as u8) | 128);
            value >>= 7;
        }
        data.push(value as u8);
    }

    let mut data = Vec::new();
    output.push_str("static const unsigned dw_offsets[] = {\n");
    for id in 0..font.num_glyphs {
        writeln!(output, "{},", data.len()).unwrap();
        let Some(outline) = font.glyph_outline(id) else { continue };
        let (mut x, mut y) = (0, 0);
        let mut first = 0;
        for end in outline.contour_ends {
            let last = end as usize;
            for (i, p) in outline.points[first..=last].iter().enumerate() {
                append(&mut data, i32::from(p.x) - x, p.on_curve);
                append(&mut data, i32::from(p.y) - y, first + i == last);
                x = i32::from(p.x);
                y = i32::from(p.y);
            }
            first = last + 1;
        }
    }
    writeln!(output, "{}}};", data.len()).unwrap();
    output.push_str("static const unsigned char dw_contours[] =\n");
    for chunk in data.chunks(128) {
        output.push('"');
        for byte in chunk {
            write!(output, "\\x{byte:02x}").unwrap();
        }
        output.push_str("\"\n");
    }
    output.push_str(";\n");
}
