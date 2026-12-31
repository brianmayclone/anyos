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
#[path = "../../kernel/src/drivers/input/layout/es.rs"]
mod es;
#[path = "../../kernel/src/drivers/input/layout/fr.rs"]
mod fr;
#[path = "../../kernel/src/drivers/input/layout/pl.rs"]
mod pl;
#[path = "../../kernel/src/drivers/input/layout/us.rs"]
mod us;
#[path = "../../kernel/src/drivers/input/layout/windows_keys.rs"]
mod windows_keys;

/// Scan codes without a prefix
const SCANS: usize = 0x59;

pub fn generate() {
    println!("cargo:rerun-if-changed=keyboard_tables.rs");
    println!("cargo:rerun-if-changed=../../kernel/src/drivers/input/layout");
    let mut table =
        String::from("static const struct { unsigned short lang, ch, vk; } wxe_keys[] = {\n");
    let mut keys = format!(
        "typedef struct {{ unsigned short language, character[{SCANS}]; unsigned char key[{SCANS}]; }} LayoutKeys;\nstatic const LayoutKeys layout_keys[] = {{\n"
    );
    // In the order of LayoutId
    for (number, (lang, layout)) in [
        (0x0409, &us::LAYOUT_US),
        (0x0407, &de::LAYOUT_DE),
        (0x0807, &ch::LAYOUT_CH),
        (0x040c, &fr::LAYOUT_FR),
        (0x0415, &pl::LAYOUT_PL),
        (0x040a, &es::LAYOUT_ES),
    ]
    .into_iter()
    .enumerate()
    {
        let key_at = |scan: usize| windows_keys::character_key(number, scan as u32, layout.normal[scan]);
        let list = |value: &dyn Fn(usize) -> u32| (0..SCANS).map(|scan| format!("{},", value(scan))).collect::<String>();
        let (characters, codes) = (list(&|scan| if key_at(scan) == 0 { 0 } else { layout.normal[scan] as u32 }), list(&key_at));
        keys.push_str(&format!("{{{lang}, {{{characters}}}, {{{codes}}}}},\n"));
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
                let key = key_at(scan);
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
    std::fs::write(dir.join("layout_keys.h"), keys + "};\n").unwrap();
}
