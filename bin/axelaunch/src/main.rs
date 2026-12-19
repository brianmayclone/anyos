//! Finder launcher. Only fixed AXE profiles may be selected by a bundle.
//! The system CLI validates the caller's own installation on every launch.
#![no_std]
#![no_main]

use anyos_std::{fs, process};
anyos_std::entry!(main);

fn main() {
    let mut stat = [0; 7];
    if fs::lstat("Info.conf", &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 || stat[1] > 1024
    {
        process::exit(1)
    }
    let info = fs::read_to_string("Info.conf").unwrap_or_default();
    let command = match info
        .lines()
        .find_map(|line| line.strip_prefix("axe_package="))
    {
        Some("de.sesu8642.feudaltactics") => "axe open de.sesu8642.feudaltactics",
        Some("com.shatteredpixel.shatteredpixeldungeon") => {
            "axe open com.shatteredpixel.shatteredpixeldungeon"
        }
        Some("com.unciv.app") => "axe open com.unciv.app",
        Some("com.twofasapp") => "axe open com.twofasapp",
        Some("com.beemdevelopment.aegis") => "axe open com.beemdevelopment.aegis",
        _ => process::exit(1),
    };
    let tid = process::spawn("/System/bin/axe", command);
    if tid == 0 || tid == u32::MAX {
        process::exit(1)
    }
    process::exit(process::waitpid(tid));
}
