//! Puts the route tables together while libwxecore is built.
//!
//! `routes/dll/NAME.txt` and `routes/ui/NAME.txt` list what the system DLL NAME
//! exports, one `Function=route` per line. The generated DLLs keep the order of
//! the lines. `src/rootfs.rs` includes the result as one text for each folder,
//! with `NAME!` in front of every line. docs/wxe/architecture.md explains routes.

use std::{fmt::Write, fs, path::Path};

pub fn generate(out: &Path) {
    println!("cargo:rerun-if-changed=routes.rs");
    println!("cargo:rerun-if-changed=routes");
    let dll = "# WXE DLL route manifest v4 (relocatable Win64 profile images)";
    fs::write(out.join("dll_routes.txt"), table(Path::new("routes/dll"), dll)).unwrap();
    fs::write(out.join("ui_routes.txt"), table(Path::new("routes/ui"), "# WXE UI route manifest v1")).unwrap();
}

fn table(folder: &Path, title: &str) -> String {
    let mut files: Vec<_> = fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|end| end == "txt"))
        .collect();
    files.sort();
    let mut text = format!("{title}\n# format: dll!export=route\n");
    for file in files {
        let dll = file.file_stem().unwrap().to_str().expect("name of a DLL");
        for (index, line) in fs::read_to_string(&file).unwrap().lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let complete = line.split_once('=').is_some_and(|(name, route)| !name.is_empty() && !route.is_empty());
            assert!(complete, "{}:{}: expected Function=route", file.display(), index + 1);
            writeln!(text, "{dll}!{line}").unwrap();
        }
    }
    text
}
