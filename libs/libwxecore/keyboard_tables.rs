// SPDX-License-Identifier: MIT
// Build a reverse index from anyOS's printable PS/2 layout layers for the
// two Windows ABIs. The layout files only need this data type at build time.
struct KeyboardLayout {
    normal: [char; 128],
    shift: [char; 128],
    altgr: [char; 128],
    shift_altgr: [char; 128],
}
#[path = "../../kernel/src/drivers/input/layout/ch.rs"]
mod ch;
#[path = "../../kernel/src/drivers/input/layout/de.rs"]
mod de;
#[path = "../../kernel/src/drivers/input/layout/fr.rs"]
mod fr;
#[path = "../../kernel/src/drivers/input/layout/pl.rs"]
mod pl;
#[path = "../../kernel/src/drivers/input/layout/us.rs"]
mod us;

pub fn generate() {
    println!("cargo:rerun-if-changed=keyboard_tables.rs");
    println!("cargo:rerun-if-changed=../../kernel/src/drivers/input/layout");
    // VK_OEM keys vary by layout even for the same physical key.
    let scans = [
        0x0c, 0x0d, 0x1a, 0x1b, 0x27, 0x28, 0x29, 0x2b, 0x32, 0x33, 0x34, 0x35, 0x56,
    ];
    let us = [
        0xbd, 0xbb, 0xdb, 0xdd, 0xba, 0xde, 0xc0, 0xdc, 0, 0xbc, 0xbe, 0xbf, 0xe2,
    ];
    let de = [
        0xdb, 0xdd, 0xba, 0xbb, 0xc0, 0xde, 0xdc, 0xbf, 0, 0xbc, 0xbe, 0xbd, 0xe2,
    ];
    let ch = [
        0xdb, 0xdd, 0xba, 0xc0, 0xde, 0xdc, 0xbf, 0xdf, 0, 0xbc, 0xbe, 0xbd, 0xe2,
    ];
    let fr = [
        0xdb, 0xbb, 0xdd, 0xba, 0, 0xc0, 0xde, 0xdc, 0xbc, 0xbe, 0xbf, 0xdf, 0xe2,
    ];
    let mut table =
        String::from("static const struct { unsigned short lang, ch, vk; } wxe_keys[] = {\n");
    for (lang, layout, oem) in [
        (0x0409, &us::LAYOUT_US, us),
        (0x0407, &de::LAYOUT_DE, de),
        (0x0807, &ch::LAYOUT_CH, ch),
        (0x040c, &fr::LAYOUT_FR, fr),
        (0x0415, &pl::LAYOUT_PL, us),
    ] {
        for (shift, layer) in [
            (0, &layout.normal),
            (1, &layout.shift),
            (6, &layout.altgr),
            (7, &layout.shift_altgr),
        ] {
            for (scan, &ch) in layer.iter().enumerate() {
                if ch == '\0' || ch as u32 > 65535 {
                    continue;
                }
                let base = layout.normal[scan];
                let key = if base.is_ascii_alphabetic() {
                    base.to_ascii_uppercase() as u32
                } else if (2..=11).contains(&scan) {
                    b"1234567890"[scan - 2] as u32
                } else if let Some(i) = scans.iter().position(|&n| n == scan) {
                    oem[i]
                } else {
                    continue;
                };
                if key != 0 {
                    table.push_str(&format!(
                        "{{{lang},{},{}}},\n",
                        ch as u32,
                        key | (shift << 8)
                    ));
                }
            }
        }
    }
    table.push_str("};\n");
    let dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dir.join("keyboard_tables.h"), table).unwrap();
}
