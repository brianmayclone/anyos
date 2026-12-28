//! Images are produced on the spot with Clang and ld64.lld.
use libmacho::*;
use std::{fs, path::PathBuf, process::Command};

fn build(name: &str, source: &str, args: &[&str]) -> Vec<u8> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&dir).unwrap();
    let (c, o, out) = (dir.join("t.c"), dir.join("t.o"), dir.join("t"));
    let stub = dir.join("libSystem.tbd");
    fs::write(&c, source).unwrap();
    fs::write(
        &stub,
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ x86_64-macos, arm64-macos ]\n\
         install-name: '/usr/lib/libSystem.B.dylib'\nexports:\n\
         \x20 - targets: [ x86_64-macos, arm64-macos ]\n    symbols: [ _puts, _exit, dyld_stub_binder ]\n...\n",
    )
    .unwrap();
    let arch = if args.contains(&"arm64") { "arm64" } else { "x86_64" };
    let run = |cmd: &mut Command| assert!(cmd.status().unwrap().success(), "{cmd:?}");
    run(Command::new("clang").args(["-target", &format!("{arch}-apple-macos11"), "-O1", "-c"]).arg(&c).arg("-o").arg(&o));
    let extra: Vec<_> = args.iter().filter(|a| **a != "arm64").collect();
    run(Command::new("ld64.lld")
        .args(["-arch", arch, "-platform_version", "macos", "11.0", "11.0"])
        .args(extra).arg(&o).arg(&stub).arg("-o").arg(&out));
    fs::read(out).unwrap()
}

const SOURCE: &str = "int puts(const char*); int value = 7; int *pointer = &value;\n\
    int (*imported)(const char*) = puts;\n\
    int shown(void) { return *pointer; }\n int main(void) { return puts(\"hi\") + imported(\"\"); }\n";

fn fixups<'a>(image: &Image<'a>) -> Vec<Fixup<'a>> {
    let mut all = Vec::new();
    image.for_each_fixup(&mut |f| { all.push(f); Ok(()) }).unwrap();
    all
}

fn check(data: &[u8]) {
    let image = Image::parse(data).unwrap();
    assert!(matches!(image.entry, Entry::Main { .. }));
    assert_eq!(image.dylibs[0].path, "/usr/lib/libSystem.B.dylib");
    let base = image.header_address().unwrap();
    let address = |name| match image.export(name).unwrap().unwrap().kind {
        ExportKind::Regular(offset) => base + offset,
        other => panic!("{other:?}"),
    };
    let all = fixups(&image);
    let (value, pointer, imported) = (address("_value"), address("_pointer"), address("_imported"));
    assert!(all.iter().any(|f| matches!(f, Fixup::Rebase { at, target, .. } if *at == pointer && *target == value)));
    assert!(all.iter().any(|f| matches!(f, Fixup::Bind { at, bind, .. }
        if *at == imported && bind.name == "_puts" && bind.ordinal == Ordinal::Library(0))));
    let mut names = Vec::new();
    image.for_each_export(|n, _| names.push(n.to_string())).unwrap();
    assert!(names.contains(&"_shown".to_string()));
    assert_eq!(image.export("_show").unwrap(), None);
    assert_eq!(image.export("_shownx").unwrap(), None);
    assert!(image.symbols().any(|s| s.name == "_main" && s.is_defined()));
}

#[test]
fn chained() {
    check(&build("chained", SOURCE, &["-fixup_chains"]));
}

#[test]
fn opcodes() {
    check(&build("opcodes", SOURCE, &["-no_fixup_chains"]));
}

#[test]
fn arm64() {
    let data = build("arm64", SOURCE, &["arm64", "-fixup_chains"]);
    assert_eq!(slices(&data).unwrap()[0].cpu, CPU_ARM64);
    check(&data);
}

/// Damaged files must give an error or a result, never a panic or a hang.
#[test]
fn damaged() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
    for args in [["-fixup_chains"], ["-no_fixup_chains"]] {
        let good = build(&format!("damaged{}", args[0]), SOURCE, &args);
        let interesting: Vec<usize> = (0..good.len()).filter(|&i| good[i] != 0).collect();
        for round in 0..20_000 {
            let mut bad = good.clone();
            for _ in 0..1 + random() % 4 {
                let i = interesting[random() as usize % interesting.len()];
                bad[i] = random() as u8;
            }
            if round % 5 == 0 { bad.truncate(random() as usize % good.len()); }
            let _ = slices(&bad);
            if let Ok(image) = Image::parse(&bad) {
                let mut count = 0u32;
                let _ = image.for_each_fixup(&mut |_| {
                    count += 1;
                    if count > 100_000 { Err(Error::Range) } else { Ok(()) }
                });
                let _ = image.for_each_export(|_, _| {});
                let _ = image.export("_shown");
                let _ = image.symbols().count();
                let _ = image.span();
            }
        }
    }
}

/// Optional: checks real programs named in MXE_IMAGES.
#[test]
fn local_programs() {
    for path in std::env::var("MXE_IMAGES").unwrap_or_default().split_whitespace() {
        let data = fs::read(path).unwrap();
        for s in slices(&data).unwrap() {
            let image = Image::parse(&data[s.offset as usize..][..s.size as usize]).unwrap();
            let all = fixups(&image);
            println!("{path}: cpu {:#x}, {} fixups, entry {:?}", s.cpu, all.len(), image.entry);
        }
    }
}

/// Apple's current linker ends a name that begins another one with an edge
/// that has no text.
#[test]
fn edges_without_text() {
    let mut data = build("edges", SOURCE, &["-dylib", "-install_name", "/t.dylib"]);
    let trie = b"\0\x01_f\0\x06\0\x02_more\0\x11\0\x15\x02\0\x05\0\x02\0\x07\0";
    // All names begin with "_", so the one that the linker wrote starts like this.
    let at = data.windows(4).rposition(|w| w == b"\0\x01_\0").unwrap();
    data[at..at + trie.len()].copy_from_slice(trie);
    let image = Image::parse(&data).unwrap();
    let found = |name| image.export(name).unwrap().map(|e| e.kind);
    assert_eq!(found("_f"), Some(ExportKind::Regular(7)));
    assert_eq!(found("_f_more"), Some(ExportKind::Regular(5)));
    assert_eq!(found("_"), None);
    assert_eq!(found("_f_mor"), None);

    // The longer name goes on behind the edge without text, beside one with text.
    let trie = b"\0\x01_f\0\x06\0\x02L\0\x0d\0\x11\x02\0\x05\0\x02\0\x07\x01M\0\x0d";
    data[at..at + trie.len()].copy_from_slice(trie);
    let image = Image::parse(&data).unwrap();
    let found = |name| image.export(name).unwrap().map(|e| e.kind);
    assert_eq!(found("_f"), Some(ExportKind::Regular(7)));
    assert_eq!(found("_fL"), Some(ExportKind::Regular(5)));
    assert_eq!(found("_fM"), Some(ExportKind::Regular(5)));
    assert_eq!(found("_fN"), None);
}

/// The linker of Go stores what debuggers read in a segment without memory.
#[test]
fn segments_without_memory() {
    let extra = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("debug-lines");
    fs::write(&extra, "lines").unwrap();
    let mut data = build("debug", SOURCE, &["arm64", "-sectcreate", "__DWARF", "__debug_line", extra.to_str().unwrap()]);
    let name = data.windows(16).position(|w| w == b"__DWARF\0\0\0\0\0\0\0\0\0").unwrap();
    data[name + 24..name + 32].fill(0); // vmsize
    let image = Image::parse(&data).unwrap();
    assert!(image.segments.iter().any(|s| s.name == "__DWARF" && s.filesize == 0));
    assert!(image.sections.iter().all(|s| s.segment != "__DWARF"));
    check(&data);
}
