//! rustc --edition 2021 --test tests/archive_unpack.rs -o build/archive-unpack && build/archive-unpack
//! Nothing in an archive is written outside of the folder it is unpacked into.
extern crate alloc;
extern crate self as anyos_std;

#[path = "../libs/libzip_client/src/unpack.rs"]
mod unpack;
#[allow(dead_code)]
#[path = "../libs/libzip/src/tar.rs"]
mod tar;
mod gzip {
    pub fn is_gzip(_: &[u8]) -> bool { false }
    pub fn gzip_decompress(_: &[u8]) -> Option<Vec<u8>> { None }
}
use std::{fs as host, os::unix::fs::symlink, path::PathBuf};
use unpack::{inside, Unpacker};

/// The calls of anyOS on the folder of the test
pub mod fs {
    use std::{fs as host, os::unix::fs::symlink as link};
    fn code(ok: bool) -> u32 { if ok { 0 } else { u32::MAX } }
    pub fn mkdir(p: &str) -> u32 { code(host::create_dir(p).is_ok()) }
    pub fn unlink(p: &str) -> u32 { code(host::remove_file(p).is_ok()) }
    pub fn symlink(target: &str, p: &str) -> u32 { code(link(target, p).is_ok()) }
    pub fn read_to_vec(p: &str) -> Result<Vec<u8>, ()> { host::read(p).map_err(|_| ()) }
    pub fn write_bytes(p: &str, d: &[u8]) -> Result<(), ()> { host::write(p, d).map_err(|_| ()) }
    pub fn lstat(p: &str, stat: &mut [u32; 7]) -> u32 {
        let Ok(found) = host::symlink_metadata(p) else { return u32::MAX };
        *stat = [found.is_dir() as u32, 0, found.is_symlink() as u32, 0, 0, 0, 0];
        0
    }
}

struct Place(PathBuf);
impl Place {
    /// `out` is unpacked into, `secret` beside it must stay as it is.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("archive-unpack-{}-{name}", std::process::id()));
        host::create_dir_all(root.join("out")).unwrap();
        host::write(root.join("secret"), "old").unwrap();
        Self(root)
    }
    fn out(&self) -> String { self.0.join("out").to_str().unwrap().into() }
    fn read(&self, path: &str) -> Option<String> { host::read_to_string(self.0.join(path)).ok() }
}
impl Drop for Place {
    fn drop(&mut self) {
        let secret = self.read("secret");
        let beside = host::read_dir(&self.0).unwrap().count();
        host::remove_dir_all(&self.0).unwrap();
        if !std::thread::panicking() {
            assert_eq!((secret.as_deref(), beside), (Some("old"), 2), "something was written outside");
        }
    }
}

fn put(to: &Unpacker, name: &str) -> unpack::Result<()> { to.file(name, |path| host::write(path, "new").is_ok()) }

#[test]
fn names_stay_inside() {
    for (name, path) in [
        ("a/b", "a/b"), ("./a//b/", "a/b"), ("/etc/x", "etc/x"), ("//a", "a"), ("\\a\\b", "a/b"),
        ("a..b/..c/...", "a..b/..c/..."), ("a/b:c", "a/b:c"), ("12:30", "12:30"), (".", ""), ("/", ""), ("", ""),
    ] {
        assert_eq!(inside(name).as_deref(), Ok(path), "{name}");
    }
    for name in ["..", "../a", "a/../b", "a/..", "/../a", "..\\a", "a\\..\\..\\b", "C:\\a", "c:/a", "C:a", "/C:/a", "a\0b"] {
        assert!(inside(name).is_err(), "{name}");
    }
}

#[test]
fn a_refused_entry_does_not_stop_the_others() {
    let place = Place::new("names");
    let out = place.out();
    let to = Unpacker::new(&out);
    for name in ["../secret", "a/../../secret", "..\\secret", ".", "a\0", &"n".repeat(256)] {
        assert!(put(&to, name).is_err(), "{name}");
    }
    assert!(to.folder("../new").is_err());
    put(&to, "/a/b/c").unwrap();
    to.folder("d/e/").unwrap();
    to.folder("./").unwrap();
    assert_eq!(place.read("out/a/b/c").as_deref(), Some("new"));
    assert!(place.0.join("out/d/e").is_dir());
    assert!(put(&to, "a/b/c/d").is_err(), "a file is no folder");
}

#[test]
fn links_stay_inside() {
    let place = Place::new("links");
    let out = place.out();
    let to = Unpacker::new(&out);
    put(&to, "lib/real").unwrap();
    for target in ["/etc", "../..", "../../secret", "x/../../..", "../lib/../../secret", "..\\..\\secret", "\\etc", "C:/x", "", "a\0"] {
        assert!(to.symbolic_link("dir/link", target).is_err(), "{target}");
    }
    assert!(to.symbolic_link("link", "../secret").is_err());
    assert!(to.symbolic_link("../link", "a").is_err());
    to.symbolic_link("lib/short", "real").unwrap();
    to.symbolic_link("bin/all", "..").unwrap();
    to.symbolic_link("bin/tool", "../lib/real").unwrap();
    assert_eq!(place.read("out/bin/tool").as_deref(), Some("new"));
}

#[test]
fn nothing_is_written_through_a_link() {
    let place = Place::new("through");
    let out = place.out();
    let to = Unpacker::new(&out);
    to.folder("real").unwrap();
    to.symbolic_link("way", "real").unwrap();
    assert!(put(&to, "way/file").is_err());
    assert!(to.folder("way/folder").is_err());
    assert!(to.symbolic_link("way/link", "x").is_err());
    // Links that were there before and lead out
    symlink("../secret", place.0.join("out/file")).unwrap();
    symlink("..", place.0.join("out/up")).unwrap();
    assert!(put(&to, "up/secret").is_err());
    put(&to, "file").unwrap();
    assert_eq!(place.read("out/file").as_deref(), Some("new"));
    assert!(!place.0.join("out/file").is_symlink(), "the link is replaced");
}

#[test]
fn hard_links_only_name_unpacked_files() {
    let place = Place::new("hard");
    let out = place.out();
    let to = Unpacker::new(&out);
    put(&to, "a/first").unwrap();
    to.hard_link("b/second", "a/first").unwrap();
    to.hard_link("a/first", "./a/first").unwrap();
    assert_eq!(place.read("out/a/first").as_deref(), Some("new"));
    assert_eq!(place.read("out/b/second").as_deref(), Some("new"));
    symlink("..", place.0.join("out/up")).unwrap();
    symlink("../secret", place.0.join("out/link")).unwrap();
    for target in ["../secret", "up/secret", "link", "missing"] {
        assert!(to.hard_link("copy", target).is_err(), "{target}");
    }
    assert!(to.hard_link("../copy", "a/first").is_err());
}

#[test]
fn a_size_beyond_the_archive_is_no_entry_to_read() {
    for size in [[0xff; 12], [0x80, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe, 0]] {
        let mut writer = tar::TarWriter::new();
        writer.add_file("first", b"1");
        writer.add_file("second", b"2");
        let mut bytes = writer.finish();
        bytes[1024 + 124..1024 + 136].copy_from_slice(&size);
        bytes[1024 + 148..1024 + 156].fill(b' ');
        let sum: u32 = bytes[1024..1536].iter().map(|b| *b as u32).sum();
        bytes[1024 + 148..1024 + 154].copy_from_slice(format!("{sum:06o}").as_bytes());
        let reader = tar::TarReader::parse(bytes).unwrap();
        assert_eq!(reader.entry_data(0), Some(&b"1"[..]));
        assert_eq!((reader.entry_count(), reader.entry_data(1)), (2, None));
    }
}
