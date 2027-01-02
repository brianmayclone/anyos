//! rustc --edition 2021 --test tests/package_install.rs -o build/package-install && build/package-install
//! Installs packages of apkg into a temporary folder: all files or none.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libzip_client;

pub use std::format;
pub use package::plain_name;
#[path = "../libs/stdlib/src/collections/mod.rs"]
pub mod collections;
#[path = "../libs/stdlib/src/hashmap.rs"]
pub mod hashmap;
#[path = "../libs/stdlib/src/json.rs"]
pub mod json;
#[path = "../libs/stdlib/src/timezone.rs"]
mod timezone;
mod sys {
    pub fn uptime_ms() -> u32 { 0 }
    pub fn time(_: &mut [u8; 8]) -> u32 { 0 }
}
#[path = "../libs/libinstall/src/catalog.rs"]
mod catalog;
#[path = "../libs/libzip/src/tar.rs"]
mod tar;
mod gzip {
    pub fn is_gzip(_: &[u8]) -> bool { false }
    pub fn gzip_decompress(_: &[u8]) -> Option<Vec<u8>> { None }
}
#[path = "../libs/libinstall/src/package.rs"]
mod package;
#[path = "../libs/libinstall/src/transaction.rs"]
mod transaction;
#[path = "../libs/libinstall/src/util.rs"]
mod util;

pub struct TarReader(tar::TarReader);
impl TarReader {
    pub fn open(path: &str) -> Option<Self> { tar::TarReader::parse(std::fs::read(path).ok()?).map(Self) }
    pub fn entry_count(&self) -> u32 { self.0.entries.len() as u32 }
    pub fn entry_name(&self, i: u32) -> String { self.0.entries[i as usize].name.clone() }
    pub fn entry_is_dir(&self, i: u32) -> bool { self.0.entries[i as usize].is_dir }
    pub fn entry_typeflag(&self, i: u32) -> u32 { self.0.entries[i as usize].typeflag as u32 }
    pub fn extract_to_file(&self, i: u32, path: &str) -> bool {
        self.0.entry_data(i as usize).is_some_and(|data| std::fs::write(path, data).is_ok())
    }
}

/// The calls of anyOS on the folder of the test
pub mod fs {
    use std::{cell::RefCell, collections::BTreeMap, fs as host, io::{Read, Write}};
    pub const O_WRITE: u32 = 1;
    pub const O_APPEND: u32 = 2;
    pub const O_CREATE: u32 = 4;
    pub const O_TRUNC: u32 = 8;
    pub const O_SYNC: u32 = 16;
    thread_local! {
        static OPEN: RefCell<(u32, BTreeMap<u32, host::File>)> = RefCell::default();
        /// The exchange that fails, counted down
        pub static BREAK: RefCell<Option<u32>> = RefCell::default();
    }
    fn code(ok: bool) -> u32 { if ok { 0 } else { u32::MAX } }
    pub fn mkdir(p: &str) -> u32 { code(host::create_dir(p).is_ok()) }
    pub fn unlink(p: &str) -> u32 { code(host::remove_file(p).or_else(|_| host::remove_dir(p)).is_ok()) }
    pub fn remove_tree(p: &str) -> bool { host::remove_dir_all(p).is_ok() }
    pub fn stat(p: &str, _: &mut [u32; 7]) -> u32 { code(host::metadata(p).is_ok()) }
    pub fn full_size(_: &str, short: u32) -> u64 { short as u64 }
    pub fn rename(a: &str, b: &str) -> u32 {
        let broken = BREAK.with_borrow_mut(|n| match n {
            Some(0) => true,
            Some(n) => { *n -= 1; false }
            None => false,
        });
        code(!broken && host::rename(a, b).is_ok())
    }
    pub fn write_bytes(p: &str, d: &[u8]) -> Result<(), ()> { host::write(p, d).map_err(|_| ()) }
    pub fn read_to_string(p: &str) -> Result<String, ()> { host::read_to_string(p).map_err(|_| ()) }
    pub fn open(p: &str, flags: u32) -> u32 {
        let file = host::OpenOptions::new().read(flags & O_WRITE == 0).write(flags & O_WRITE != 0 && flags & O_APPEND == 0)
            .append(flags & O_APPEND != 0).create(flags & O_CREATE != 0).truncate(flags & O_TRUNC != 0).open(p);
        let Ok(file) = file else { return u32::MAX };
        OPEN.with_borrow_mut(|(n, all)| { *n += 1; all.insert(*n, file); *n })
    }
    pub fn close(fd: u32) -> u32 { code(OPEN.with_borrow_mut(|(_, all)| all.remove(&fd)).is_some()) }
    pub fn read(fd: u32, b: &mut [u8]) -> u32 { OPEN.with_borrow_mut(|(_, all)| all.get_mut(&fd).unwrap().read(b).map_or(u32::MAX, |n| n as u32)) }
    pub fn write(fd: u32, b: &[u8]) -> u32 { OPEN.with_borrow_mut(|(_, all)| all.get_mut(&fd).unwrap().write(b).map_or(u32::MAX, |n| n as u32)) }
    pub fn fsync(_: i32) -> bool { true }
    pub struct Found { pub name: String, pub file_type: u8 }
    pub fn read_dir(p: &str) -> Result<Vec<Found>, ()> {
        let all = host::read_dir(p).map_err(|_| ())?.flatten();
        Ok(all.map(|e| Found { name: e.file_name().into_string().unwrap(), file_type: e.path().is_dir() as u8 }).collect())
    }
}

struct Root(String);
impl Root {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("anyos-package-{}-{name}", std::process::id()));
        std::fs::create_dir_all(path.join("root/System/bin")).unwrap();
        Self(path.to_str().unwrap().into())
    }
    fn at(&self, path: &str) -> String { format!("{}/root{path}", self.0) }
    fn install(&self, tar: Vec<u8>) -> Result<Vec<String>, String> {
        std::fs::write(format!("{}/p.tar", self.0), tar).unwrap();
        package::install_package_archive(&format!("{}/p.tar", self.0), &self.at("")).map(|r| r.files)
    }
    fn read(&self, path: &str) -> Option<String> { std::fs::read_to_string(self.at(path)).ok() }
    /// All files of the test, also beside the root
    fn all(&self) -> Vec<String> {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                if e.path().is_dir() { walk(&e.path(), out) } else { out.push(e.path().to_str().unwrap().into()) }
            }
        }
        let mut out = Vec::new();
        walk(self.0.as_ref(), &mut out);
        out.iter().map(|p| p[self.0.len()..].to_string()).filter(|p| p != "/p.tar").collect()
    }
}
impl Drop for Root {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn pack(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::TarWriter::new();
    tar.add_file("p-1.0/pkg.json", b"{}");
    for (name, data) in files {
        if name.ends_with('/') { tar.add_directory(name) } else { tar.add_file(name, data.as_bytes()) }
    }
    tar.finish()
}

#[test]
fn installs_and_replaces() {
    let r = Root::new("fine");
    std::fs::write(r.at("/System/bin/a"), "old").unwrap();
    let files = r.install(pack(&[("p-1.0/files/System/bin/a", "new"), ("p-1.0/files/Applications/B.app/", ""), ("p-1.0/files/Applications/B.app/B", "b")])).unwrap();
    assert_eq!(files, [r.at("/System/bin/a"), r.at("/Applications/B.app/B")]);
    assert_eq!((r.read("/System/bin/a").as_deref(), r.read("/Applications/B.app/B").as_deref()), (Some("new"), Some("b")));
    // A second change does not bring back a copy of the first one.
    fs::BREAK.set(Some(1));
    r.install(pack(&[("p-1.0/files/System/bin/a", "newer"), ("p-1.0/files/System/bin/c", "c")])).unwrap_err();
    fs::BREAK.set(None);
    assert_eq!(r.read("/System/bin/a").as_deref(), Some("new"));
    assert_eq!(r.read("/System/bin/c"), None);
    r.install(pack(&[("p-1.0/files/System/bin/a", "newer")])).unwrap();
    assert_eq!(r.read("/System/bin/a").as_deref(), Some("newer"));
}
#[test]
fn refuses_before_it_writes() {
    let cases: [(&str, &[(&str, &str)]); 7] = [
        ("up", &[("p-1.0/files/System/bin/a", "x"), ("p-1.0/files/../../out", "x")]),
        ("dot", &[("p-1.0/files/System/./bin/a", "x")]),
        ("empty", &[("p-1.0/files//out", "x")]),
        ("back", &[("p-1.0/files/System\\bin", "x")]),
        ("twice", &[("p-1.0/files/System/bin/a", "x"), ("p-1.0/files/System/bin/A", "y")]),
        ("both", &[("p-1.0/files/System/a", "x"), ("p-1.0/files/System/a/", "")]),
        ("folder", &[("p-1.0/files/..", "x")]),
    ];
    for (name, files) in cases {
        let r = Root::new(name);
        r.install(pack(files)).unwrap_err();
        assert_eq!(r.all(), [""; 0], "{name}");
    }
}
#[test]
fn refuses_links_and_other_archives() {
    let r = Root::new("link");
    let mut link = pack(&[("p-1.0/files/System/bin/a", "x")]);
    // The second header becomes a link, with a valid sum.
    let head = &mut link[1024..1536];
    head[156] = b'2';
    head[148..156].fill(b' ');
    let sum: u32 = head.iter().map(|b| *b as u32).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    assert!(r.install(link).unwrap_err().contains("unknown kind"));
    r.install(tar::TarWriter::new().finish()).unwrap_err();
    let mut cut = pack(&[("p-1.0/files/System/bin/a", "x"), ("p-1.0/files/System/bin/b", &"y".repeat(5000))]);
    cut.truncate(4096);
    r.install(cut).unwrap_err();
    assert_eq!(r.all(), [""; 0]);
}
#[test]
fn waits_for_an_interrupted_update() {
    let r = Root::new("pending");
    std::fs::create_dir_all(r.at("/.anyos-upgrade")).unwrap();
    std::fs::write(r.at("/.anyos-upgrade/pending"), "").unwrap();
    assert!(r.install(pack(&[("p-1.0/files/System/bin/a", "x")])).unwrap_err().contains("restart"));
    assert_eq!(r.read("/System/bin/a"), None);
}

#[cfg(test)]
mod catalog_tests {
    use super::{catalog::acceptable, json::Value};

    const INDEX: &str = include_str!("../sysroot/System/etc/apkg/index.json");
    const ARCH: &str = "x86_64";
    const NOW: u64 = 1_798_761_600; // 2027-01-01 00:00:00 UTC

    fn dated(timestamp: &str) -> Value {
        let mut index = Value::parse(INDEX).unwrap();
        index.set("generated", Value::String(timestamp.into()));
        index
    }

    fn candidate() -> Value {
        dated("2026-12-31T23:59:59")
    }

    fn rows(index: &mut Value) -> &mut Vec<Value> {
        index.as_object_mut().unwrap().get_mut("packages").unwrap().as_array_mut().unwrap()
    }

    fn accepts(index: &Value) -> bool {
        acceptable(INDEX.as_bytes(), index.to_string().as_bytes(), ARCH, NOW)
    }

    #[test]
    fn damaged_or_mixed_cache_can_be_refreshed_from_the_bundled_catalog() {
        use super::catalog::use_cached;
        let mut mixed = candidate();
        rows(&mut mixed)[0].set("version", Value::String("0.0.0".into()));
        rows(&mut mixed)[1].set("version", Value::String("99.0.0".into()));
        let mixed = mixed.to_string();
        let base = INDEX.as_bytes();
        let next = candidate().to_string();
        assert!(acceptable(mixed.as_bytes(), mixed.as_bytes(), ARCH, NOW));
        for bad in [mixed.as_bytes(), &[0u8; 1024][..]] {
            assert_eq!(use_cached(base, bad, ARCH), Some(false));
            assert!(acceptable(base, next.as_bytes(), ARCH, NOW));
            assert_eq!(use_cached(base, next.as_bytes(), ARCH), Some(true));
        }
        assert_eq!(use_cached(b"{}", b"broken", ARCH), None);
    }

    #[test]
    fn accepts_unchanged_and_newer_but_never_rolls_back() {
        let original = INDEX.as_bytes();
        let newer = candidate().to_string();
        assert!(acceptable(original, original, ARCH, NOW));
        assert!(acceptable(original, newer.as_bytes(), ARCH, NOW));
        assert!(!acceptable(newer.as_bytes(), original, ARCH, NOW));
        assert!(acceptable(original, newer.as_bytes(), ARCH, 0));
        assert!(!acceptable(newer.as_bytes(), original, ARCH, 0));
    }

    #[test]
    fn refuses_changed_content_with_the_same_generation() {
        let mut edited = candidate();
        let original = edited.to_string();
        rows(&mut edited)[0].set("description", Value::String("Edited".into()));
        assert!(!acceptable(original.as_bytes(), edited.to_string().as_bytes(), ARCH, NOW));
    }

    #[test]
    fn rejects_invalid_and_future_dates() {
        assert!(accepts(&dated("2027-01-02T00:00:00")));
        assert!(!accepts(&dated("2027-01-02T00:00:01")));
        for timestamp in [
            "", "2026-12-31", "2026-11-31T12:00:00", "2026-12-31T24:00:00",
            "2026-12-31T23:60:00", "2026-12-31T23:59:60", "2099-01-01T00:00:00",
        ] {
            assert!(!accepts(&dated(timestamp)), "{timestamp}");
        }
    }

    #[test]
    fn rejects_malformed_and_empty_catalogs() {
        for data in [b"".as_slice(), b"\xff", b"[]", b"{}", b"null", INDEX.trim_end().strip_suffix('}').unwrap().as_bytes()] {
            assert!(!acceptable(INDEX.as_bytes(), data, ARCH, NOW));
        }
        let mut index = candidate();
        rows(&mut index).push(Value::Null);
        assert!(!accepts(&index));
        rows(&mut index).clear();
        assert!(!accepts(&index));
    }

    #[test]
    fn newer_catalog_cannot_downgrade_a_package_by_changing_case_or_order() {
        let mut current = dated("2026-12-30T00:00:00");
        let mut next = candidate();
        let name = rows(&mut current)[0]["name"].as_str().unwrap().to_ascii_uppercase();
        rows(&mut current)[0].set("version", Value::String("1.10.0".into()));
        rows(&mut next)[0].set("name", Value::String(name));
        rows(&mut next)[0].set("version", Value::String("1.9.9".into()));
        rows(&mut next).reverse();
        let old = current.to_string();
        assert!(!acceptable(old.as_bytes(), next.to_string().as_bytes(), ARCH, NOW));
        rows(&mut next).last_mut().unwrap().set("version", Value::String("1.11.0".into()));
        assert!(acceptable(old.as_bytes(), next.to_string().as_bytes(), ARCH, NOW));
    }

    #[test]
    fn rejects_duplicate_packages_and_bad_metadata() {
        let mut index = candidate();
        let mut duplicate = rows(&mut index)[0].clone();
        let name = duplicate["name"].as_str().unwrap().to_ascii_uppercase();
        duplicate.set("name", Value::String(name));
        rows(&mut index).push(duplicate);
        assert!(!accepts(&index));
        for (key, value) in [
            ("arch", "aarch64"), ("version", "1.2.3.4"), ("version", "2..1"),
            ("md5", "short"), ("md5", "z7924f796851fbae1517ad0040420716"),
            ("filename", "archive.zip"), ("size", "123"),
        ] {
            let mut index = candidate();
            rows(&mut index)[0].set(key, Value::String(value.into()));
            assert!(!accepts(&index), "{key}={value}");
        }
        let mut index = candidate();
        rows(&mut index)[0].set("size", Value::parse("0").unwrap());
        assert!(!accepts(&index));
    }

    #[test]
    fn size_limit_applies_before_parsing() {
        let mut bytes = candidate().to_string().into_bytes();
        bytes.resize(super::catalog::MAX_BYTES, b' ');
        assert!(acceptable(INDEX.as_bytes(), &bytes, ARCH, NOW));
        bytes.push(b' ');
        assert!(!acceptable(INDEX.as_bytes(), &bytes, ARCH, NOW));
    }

    #[test]
    fn rejects_paths_in_any_package() {
        for key in ["name", "filename"] {
            for path in ["", "..", "../escape.tar.gz", "/tmp/file", r"folder\file"] {
                let mut index = candidate();
                rows(&mut index).last_mut().unwrap().set(key, Value::String(path.into()));
                assert!(!accepts(&index), "{key}={path:?}");
            }
        }
    }

    #[test]
    fn rejects_excessive_nesting_even_in_optional_fields() {
        let mut index = candidate();
        index.set("extra", Value::String("[{".repeat(80)));
        assert!(accepts(&index), "brackets inside strings do not increase depth");
        let mut nested = Value::Null;
        for _ in 0..80 {
            nested = Value::Array(vec![nested]);
        }
        index.set("extra", nested);
        assert!(!accepts(&index));
    }
}
