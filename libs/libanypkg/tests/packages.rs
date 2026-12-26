//! cargo +stable test --release --features host --target x86_64-unknown-linux-gnu
use libanypkg::{build::{self, Content}, manifest::compare, publishers::{Computer, List}, unpack, Item, Manifest, Package, DAMAGED};
use libtls::crypto::ed25519;

const ROOT: [u8; 32] = [1; 32];
const KEY: [u8; 32] = [2; 32];
const HERE: Computer = Computer { system: "0.5.5800", arch: "x86_64" };
const INFO: &str = "id=org.example.paint\nname=Paint\nexec=Paint\nversion=1.4\ncategory=Graphics\ncapabilities=display, filesystem\n";

fn manifest() -> Manifest {
    let s = String::from;
    Manifest {
        id: s("org.example.paint"), name: s("Paint"), version: s("1.4"), publisher: s("Example"), arch: s("x86_64"),
        system: s("0.5.5800"), rights: vec![s("filesystem"), s("display")], items: vec![],
    }
}
/// Numbers without a pattern, so that a block stays as it is
fn noise(n: usize) -> Vec<u8> {
    let mut x = 1u64;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect()
}
fn content() -> Content {
    let mut c = Content::default();
    c.file("Info.conf", INFO.as_bytes(), false);
    c.file("Paint", &[7; 3 << 20], true);
    c.folder("Resources");
    c.file("Resources/empty", b"", false);
    c.file("Resources/noise", &noise(2_500_000), false);
    c
}
fn sealed(change: impl FnOnce(&mut Manifest), content: Content) -> Vec<u8> {
    let mut m = manifest();
    change(&mut m);
    build::package(m, content, &KEY).unwrap()
}
fn list(lines: &str) -> List {
    let key = libanypkg::manifest::hex(&ed25519::public_key(&KEY));
    let text = format!("anypkg-publishers 1\nserial 1\n{}", lines.replace("KEY", &key));
    List::open(&build::publishers(&text, &ROOT).unwrap(), &[ed25519::public_key(&ROOT)]).unwrap()
}
const USUAL: &str = "publisher KEY org.example.* - Example\n";
fn files(package: &[u8]) -> Result<Vec<(String, Vec<u8>)>, &'static str> {
    let p = Package::open(package)?;
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut new = true;
    unpack(package, &p, &mut |item, part, last| {
        if new { out.push((item.path().into(), vec![])) }
        out.last_mut().unwrap().1.extend_from_slice(part);
        new = last;
        Ok(())
    })?;
    Ok(out)
}

#[test]
fn comes_back_as_it_was() {
    let file = sealed(|_| (), content());
    let all = files(&file).unwrap();
    let names: Vec<_> = all.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Info.conf", "Paint", "Resources", "Resources/empty", "Resources/noise"]);
    assert!(all[1].1 == [7; 3 << 20] && all[3].1.is_empty() && all[4].1 == noise(2_500_000));
    assert!(file.len() < 2_600_000);
    let p = Package::open(&file[..]).unwrap();
    p.manifest.agrees_with(INFO).unwrap();
    assert_eq!(p.manifest.items[1], Item::File { path: "Paint".into(), size: 3 << 20, sha256: libtls::crypto::sha256::sha256(&[7; 3 << 20]), program: true });
    assert_eq!(Package::from_head(p.head.clone()).unwrap().manifest, p.manifest);
    list(USUAL).allow(&p, None, &HERE).unwrap();
    assert!(file == sealed(|_| (), content()));
}
#[test]
fn every_changed_byte_is_found() {
    let mut c = Content::default();
    c.file("Info.conf", INFO.as_bytes(), false);
    c.file("Paint", &noise(300), true);
    let file = sealed(|_| (), c);
    for at in 0..file.len() {
        let mut bad = file.clone();
        bad[at] ^= 0x10;
        assert!(files(&bad).is_err(), "byte {at}");
    }
    for end in 0..file.len() {
        assert!(files(&file[..end]).is_err(), "end {end}");
    }
    assert_eq!(files(&[&file[..], b"x"].concat()).unwrap_err(), DAMAGED);
}
#[test]
fn paths_stay_in_the_application() {
    let long = format!("Resources/{}", "x".repeat(150));
    for path in ["../out", "a/../../out", "/out", "", ".", "Resources//a", "Resources/./a", "a\\b", "c:", "missing/a", "nul\0", "line\nfile",
        "end.", "end ", ".package", ".Package", "info.CONF", "\u{131}nfo.conf", "resources", "Resources/EMPTY", &long]
    {
        let mut c = content();
        c.file(path, b"x", false);
        assert!(build::package(manifest(), c, &KEY).is_err(), "{path:?}");
    }
    build::package(manifest(), Content::default(), &KEY).unwrap_err();
    // Whoever writes a package without this library gets no further.
    for (from, to) in [("folder Resources", "folder ../sources"), ("Resources/empty", "Resources/../ty"), ("rights f", "rights  "), ("x86_64\n", "x86_64\r")] {
        let text = Package::open(&sealed(|_| (), content())[..]).unwrap().manifest.text();
        assert_eq!(text.matches(from).count(), 1);
        Manifest::parse(&text.replace(from, to)).unwrap_err();
    }
}
#[test]
fn checks_the_description() {
    let p = Package::open(&sealed(|_| (), content())[..]).unwrap().manifest;
    for (from, to) in [("org.example.paint", "org.example.other"), ("=1.4", "=1.5"), ("exec=Paint", "exec=../Paint"), ("exec=Paint", "exec=Resources"),
        ("display,", "display,device,"), (", filesystem", ""), ("category=Graphics", "id=org.example.other"), ("name=Paint", "name=Settings")]
    {
        assert!(p.agrees_with(&INFO.replace(from, to)).is_err(), "{to}");
    }
    p.agrees_with(&INFO.replace('\n', "\r\n")).unwrap();
}
#[test]
fn only_known_publishers() {
    let open = |change: fn(&mut Manifest)| Package::open(&sealed(change, content())[..]).unwrap();
    let paint = open(|_| ());
    let no = |list: List, p: &Package, old: Option<&Package>, part: &str| {
        let why = list.allow(p, old, &HERE).unwrap_err();
        assert!(why.contains(part), "{why}");
    };
    no(list(""), &paint, None, "not know the publisher");
    no(list("publisher KEY org.other.* - Example\n"), &paint, None, "not know the publisher");
    no(list("publisher KEY org.example.* - Somebody\n"), &paint, None, "not know the publisher");
    no(list(&format!("{USUAL}blocked KEY\n")), &paint, None, "blocked");
    no(list(&format!("{USUAL}minimum org.example.paint 1.4.1\n")), &paint, None, "known fault");
    list(&format!("{USUAL}minimum org.example.paint 1.4\n")).allow(&paint, None, &HERE).unwrap();
    list("publisher KEY org.example.paint - Example\n").allow(&paint, None, &HERE).unwrap();
    // A name that only begins the same
    no(list(USUAL), &open(|m| m.id = "org.example-other.paint".into()), None, "not know the publisher");
    let device = open(|m| m.rights.push("device".into()));
    no(list(USUAL), &device, None, "rights");
    list("publisher KEY org.example.* device,system Example\n").allow(&device, None, &HERE).unwrap();
    no(list(USUAL), &open(|m| m.arch = "aarch64".into()), None, "processor");
    no(list(USUAL), &open(|m| m.system = "0.6".into()), None, "newer version of anyOS");
    // What is installed
    let (older, newer) = (open(|m| m.version = "1.3.9".into()), open(|m| m.version = "1.10".into()));
    list(USUAL).allow(&paint, Some(&older), &HERE).unwrap();
    list(USUAL).allow(&paint, Some(&paint), &HERE).unwrap();
    no(list(USUAL), &paint, Some(&newer), "newer version is installed");
    no(list(USUAL), &paint, Some(&open(|m| m.id = "org.example.other".into())), "Another application");
}
#[test]
fn only_a_root_signs_the_list() {
    let text = format!("anypkg-publishers 1\nserial 9\npublisher {} org.example.* - Example\n", "ab".repeat(32));
    let file = build::publishers(&text, &ROOT).unwrap();
    let root = ed25519::public_key(&ROOT);
    let new = List::open(&file, &[[0; 32], root]).unwrap();
    assert!(List::open(&file, &[]).is_err() && List::open(&file, &[ed25519::public_key(&KEY)]).is_err() && List::open(&file[..90], &[root]).is_err());
    for at in 0..file.len() {
        let mut bad = file.clone();
        bad[at] ^= 1;
        assert!(List::open(&bad, &[root]).is_err(), "byte {at}");
    }
    assert_eq!(new.serial, 9);
    for bad in ["anypkg-publishers 2\nserial 1\n", "anypkg-publishers 1\n", "anypkg-publishers 1\nserial 1", "anypkg-publishers 1\nserial 1\nother x\n"] {
        assert!(build::publishers(bad, &ROOT).is_err());
    }
}
#[test]
fn compares_versions_by_number() {
    use std::cmp::Ordering::*;
    for (a, b, is) in [("1.10", "1.9", Greater), ("1", "1.0.0", Equal), ("0.5.5800", "0.5.10000", Less), ("2", "1.9.9.9", Greater)] {
        assert_eq!(compare(a, b), is, "{a} {b}");
    }
    for bad in ["", "1.", "1.x", "-1", "1.2.3.4.5", "1234567890", "+1"] {
        assert!(!libanypkg::manifest::valid_version(bad), "{bad}");
    }
}
