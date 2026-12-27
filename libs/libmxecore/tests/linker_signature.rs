//! Programs for Apple Silicon always have a signature, at least one from the
//! linker. It covers the code, not the bundle around it.
use libdmg::folder::{open, Item};
use libdmg::Kind;
use libmxecore::signature::{check, Signature};
use libtls::crypto::sha256::sha256;

const LINKER: u32 = 0x2_0002;

/// A program of one page with a signature that names nothing but its code.
fn program(flags: u32) -> Vec<u8> {
    let mut code = vec![0u8; 4096];
    let head = [0xfeed_facfu32, 0x0100_000c, 0, 2, 1, 16, 0, 0, 0x1d, 16, 4096, 20 + 44 + 32];
    for (at, word) in head.iter().enumerate() {
        code[at * 4..at * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let hash = sha256(&code);
    let words = |list: &[u32]| list.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
    code.extend(words(&[0xfade_0cc0, 20 + 44 + 32, 1, 0, 20]));
    code.extend(words(&[0xfade_0c02, 44 + 32, 0x2_0001, flags, 44, 0, 0, 1, 4096]));
    code.extend([32, 2, 0, 12, 0, 0, 0, 0]);
    code.extend(hash);
    code
}

fn judge(program: &[u8], seal: Option<&str>) -> Signature {
    let info = "<plist><dict><key>CFBundleExecutable</key><string>run</string></dict></plist>";
    let mut files = vec![("A.app/Contents/Info.plist", info.as_bytes()), ("A.app/Contents/MacOS/run", program)];
    files.extend(seal.map(|s| ("A.app/Contents/_CodeSignature/CodeResources", s.as_bytes())));
    let mut items = Vec::new();
    for folder in ["A.app", "A.app/Contents", "A.app/Contents/MacOS", "A.app/Contents/_CodeSignature"] {
        items.push(Item { path: folder.into(), kind: Kind::Folder, size: 0, executable: false, target: String::new() });
    }
    for (path, data) in &files {
        items.push(Item { path: (*path).into(), kind: Kind::File, size: data.len() as u64, executable: path.ends_with("run"), target: String::new() });
    }
    let bytes: Vec<u8> = files.iter().flat_map(|f| f.1.to_vec()).collect();
    let volume = open(&items, Box::new(bytes)).unwrap();
    check(&volume, volume.find("A.app").unwrap(), &|n, at, buf| volume.read(n, at, buf)).unwrap()
}

#[test]
fn a_program_from_the_linker_is_not_signed_and_not_damaged() {
    assert_eq!(judge(&program(LINKER), None), Signature::None);
}

#[test]
fn everything_else_stays_damaged() {
    let damaged = |s: Signature| assert!(matches!(s, Signature::Damaged(_)), "{s:?}");
    // The code was changed after the linker.
    let mut changed = program(LINKER);
    changed[2000] ^= 1;
    damaged(judge(&changed, None));
    // Signed by somebody, without what belongs to the bundle.
    damaged(judge(&program(2), None));
    // A bundle that was signed got another program.
    damaged(judge(&program(LINKER), Some("<plist><dict></dict></plist>")));
}
