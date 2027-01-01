#![allow(dead_code)]
// Offline integration of the real fetch loop and libhttpwire. No TLS/network test.
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libhttps;
use std::cell::{Cell, RefCell};
#[path = "../system/daemons/apkgd/src/fetch.rs"]
mod fetch;

thread_local! {
    static REPLY: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    static CLOCK: Cell<u32> = const { Cell::new(0) };
    static DELAY: Cell<u32> = const { Cell::new(0) };
    static STEP: Cell<usize> = const { Cell::new(32768) };
}
pub mod sys {
    pub fn uptime_ms() -> u32 {
        crate::CLOCK.with(|t| t.get())
    }
}
pub struct Timeouts {
    pub resolve: u32,
    pub connect: u32,
    pub send: u32,
    pub receive: u32,
    pub total: u32,
}
pub struct Connection(std::io::Cursor<Vec<u8>>);
impl Connection {
    pub fn open(
        host: &str,
        port: u16,
        secure: bool,
        limits: Timeouts,
        _: fn() -> bool,
    ) -> Result<Self, ()> {
        assert_eq!((host, port, secure), ("mirror.example", 443, true));
        assert_eq!(limits.total, 30_000);
        let reply = REPLY.with(|r| r.take().expect("unexpected second connection"));
        Ok(Self(std::io::Cursor::new(reply)))
    }
    pub fn send(&mut self, data: &[u8]) -> Result<(), ()> {
        let request = std::str::from_utf8(data).unwrap();
        assert!(request.starts_with("GET /repo/index.json HTTP/1.1\r\nHost: mirror.example\r\n"));
        assert!(request.contains("\r\nAccept-Encoding: identity\r\n"));
        Ok(())
    }
    pub fn read(&mut self, data: &mut [u8]) -> i32 {
        use std::io::Read;
        let size = STEP.with(|s| s.get()).min(data.len());
        CLOCK.with(|c| c.set(c.get().wrapping_add(DELAY.with(|t| t.get()))));
        self.0.read(&mut data[..size]).unwrap() as i32
    }
}
fn get(input: impl Into<Vec<u8>>, step: usize, delay: u32) -> Option<Vec<u8>> {
    CLOCK.with(|t| t.set(u32::MAX - 100));
    REPLY.with(|r| r.replace(Some(input.into())));
    STEP.with(|s| s.set(step));
    DELAY.with(|d| d.set(delay));
    fetch::fetch("https://mirror.example/repo/")
}
#[test]
fn rejects_redirects_and_compression() {
    for code in [301, 302, 303, 307, 308] {
        let reply = format!("HTTP/1.1 {code} Redirect\r\nLocation: https://mirror.example/new\r\nContent-Length: 2\r\n\r\n{{}}");
        assert!(get(reply, 256, 0).is_none());
    }
    for coding in [
        "gzip",
        "GZip",
        "identity, gzip",
        "identity\r\nContent-Encoding: gzip",
    ] {
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: {coding}\r\nContent-Length: 2\r\n\r\n{{}}"
        );
        assert!(get(reply, 5, 0).is_none());
    }
}
#[test]
fn split_headers_and_chunks() {
    let reply =
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n{\r\n1\r\n}\r\n0\r\n\r\n";
    for step in 1..=reply.len() {
        assert_eq!(get(reply, step, 0).unwrap(), b"{}");
    }
    assert!(get(&reply[..reply.len() - 1], 10, 0).is_none());
}
#[test]
fn size_limits() {
    const LIMIT: usize = 4 * 1024 * 1024;
    for size in [LIMIT, LIMIT + 1] {
        let mut reply =
            format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{size:x}\r\n")
                .into_bytes();
        reply.resize(reply.len() + size, b'x');
        reply.extend_from_slice(b"\r\n0\r\n\r\n");
        assert_eq!(
            get(reply, 32768, 0).map(|d| d.len()),
            (size == LIMIT).then_some(size)
        );
    }
    let long = format!(
        "HTTP/1.1 200 OK\r\nX: {}\r\nContent-Length: 2\r\n\r\n{{}}",
        "a".repeat(32768)
    );
    assert!(get(long, 32768, 0).is_none());
}
#[test]
fn elapsed_limit_including_clock_wrap() {
    let reply = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(get(reply, 256, 29_999).unwrap(), b"{}");
    assert!(get(reply, 256, 30_000).is_none());
    assert!(get(reply, 9, 6_000).is_none());
}

extern crate self as libinstall;
#[path = "../libs/stdlib/src/error.rs"]
mod error;
#[path = "../libs/libinstall/src/mirrors.rs"]
mod mirrors;
#[path = "../libs/libinstall/src/repository.rs"]
mod repository;
#[path = "../system/daemons/apkgd/src/storage.rs"]
mod storage;

// Publication is tested independently from admission in package_install.rs.
mod catalog {
    pub const MAX_BYTES: usize = 4 << 20;
    pub fn acceptable(_: &[u8], _: &[u8], _: &str, _: u64) -> bool {
        unreachable!()
    }
}

mod fs {
    use crate::error::Error;
    pub use std::io::Write;
    use std::{cell::RefCell, collections::HashMap};
    #[derive(Default)]
    struct Node {
        data: Vec<u8>,
        mode: u16,
        directory: bool,
        synced: bool,
        link: bool,
    }
    thread_local! {
        static NODES: RefCell<HashMap<String,Node>> = RefCell::default();
        pub static STOP: std::cell::Cell<&'static str> = const {std::cell::Cell::new("")};
    }
    fn put(path: &str, node: Node) {
        NODES.with_borrow_mut(|n| n.insert(path.into(), node));
    }
    pub fn seed(path: &str, data: &[u8], link: bool) {
        put(
            path,
            Node {
                data: data.into(),
                mode: 0xf11,
                link,
                ..Node::default()
            },
        );
    }
    pub fn lstat_result(path: &str, info: &mut [u32; 7]) -> Result<u32, Error> {
        NODES.with_borrow(|nodes| {
            let n = nodes.get(path).ok_or(Error::NotFound)?;
            *info = [
                n.directory as u32,
                n.data.len() as u32,
                n.link as u32,
                0,
                0,
                n.mode as u32,
                0,
            ];
            Ok(0)
        })
    }
    pub fn lstat(path: &str, info: &mut [u32; 7]) -> u32 {
        lstat_result(path, info).unwrap_or(u32::MAX)
    }
    pub fn mkdir(p: &str) -> u32 {
        put(
            p,
            Node {
                directory: true,
                ..Node::default()
            },
        );
        0
    }
    pub fn chmod(p: &str, mode: u16) -> u32 {
        NODES.with_borrow_mut(|n| n.get_mut(p).unwrap().mode = mode);
        0
    }
    pub fn unlink(p: &str) -> u32 {
        NODES
            .with_borrow_mut(|n| n.remove(p))
            .map_or(u32::MAX, |_| 0)
    }
    pub fn read_to_vec(p: &str) -> Result<Vec<u8>, Error> {
        NODES.with_borrow(|n| n.get(p).map(|f| f.data.clone()).ok_or(Error::NotFound))
    }
    pub fn read_to_string(p: &str) -> Result<String, Error> {
        String::from_utf8(read_to_vec(p)?).map_err(|_| Error::InvalidInput)
    }
    pub const DRAFT: &str = "/System/var/apkg/staging/index.new";
    pub struct File;
    impl File {
        pub fn create(p: &str) -> Result<Self, Error> {
            assert_eq!(p, DRAFT);
            assert_eq!(read_to_vec(p), Err(Error::NotFound));
            put(p, Node::default());
            Ok(Self)
        }
        pub fn fd(&self) -> u32 {
            7
        }
    }
    impl Write for File {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            NODES.with_borrow_mut(|n| n.get_mut(DRAFT).unwrap().data.extend_from_slice(bytes));
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    pub fn fsync(fd: i32) -> bool {
        assert_eq!(fd, 7);
        if STOP.get() == "sync" {
            return false;
        }
        NODES.with_borrow_mut(|n| {
            let draft = n.get_mut(DRAFT).unwrap();
            draft.synced = true;
            if STOP.get() == "damage" {
                draft.data[0] ^= 1;
            }
        });
        true
    }
    pub fn rename(old: &str, new: &str) -> u32 {
        assert_eq!(old, DRAFT);
        assert_eq!(new, crate::repository::INDEX);
        if STOP.get() == "rename" {
            return u32::MAX;
        }
        let draft = NODES.with_borrow_mut(|n| n.remove(old).unwrap());
        assert!(draft.synced);
        assert_eq!(draft.mode, 0xf11);
        put(new, draft);
        0
    }
}

#[test]
fn interrupted_publication_preserves_previous_index() {
    use repository::INDEX;
    for stop in ["sync", "damage", "rename"] {
        assert!(storage::prepare());
        fs::seed(INDEX, b"current", false);
        fs::STOP.set(stop);
        assert_eq!(storage::publish(b"next", 0), None);
        assert_eq!(fs::read_to_vec(INDEX).unwrap(), b"current");
        assert!(fs::read_to_vec(fs::DRAFT).is_ok());
        fs::STOP.set("");
        assert!(storage::prepare());
        assert_eq!(fs::read_to_vec(INDEX).unwrap(), b"current");
        assert_eq!(storage::publish(b"retry", 0), Some(()));
        assert_eq!(fs::read_to_vec(INDEX).unwrap(), b"retry");
        assert!(fs::read_to_vec(fs::DRAFT).is_err());
    }
}

#[test]
fn only_configured_https_source_or_default() {
    let path = "/System/etc/apkg/mirrors.conf";
    assert_eq!(storage::source().unwrap(), "https://anyos-pkg.web.app");
    fs::seed(path, b"# mirrors\nhttp://a\nhttps://b\nhttps://c", false);
    assert_eq!(storage::source().unwrap(), "https://b");
    fs::chmod(path, 0xf33);
    assert!(storage::source().is_none());
    fs::seed(path, b"https://b", true);
    assert!(storage::source().is_none());
    assert!(!storage::prepare());
}

#[test]
fn mirror_edits_preserve_comments_and_use_download_addresses() {
    let old = "# first\r\nhttp://legacy\r\nhttps://EXAMPLE.org/repo/\r\n# last";
    fs::seed(mirrors::PATH, old.as_bytes(), false);
    assert_eq!(mirrors::sources().unwrap(), ["https://example.org/repo"]);
    assert_eq!(
        mirrors::edit(old, "https://example.org/repo", true),
        Ok(None)
    );
    let removed = mirrors::edit(old, "https://example.org/repo", false)
        .unwrap()
        .unwrap();
    assert_eq!(removed, "# first\r\nhttp://legacy\r\n# last");
    fs::seed(mirrors::PATH, removed.as_bytes(), false);
    assert_eq!(mirrors::sources().unwrap(), ["https://anyos-pkg.web.app"]);
    assert_eq!(
        mirrors::edit(&removed, "http://legacy", false)
            .unwrap()
            .unwrap(),
        "# first\r\n# last"
    );
    let added = mirrors::edit(old, "https://other.example", true)
        .unwrap()
        .unwrap();
    assert_eq!(added, format!("{old}\nhttps://other.example\n"));
    fs::seed(mirrors::PATH, added.as_bytes(), false);
    assert_eq!(
        mirrors::sources().unwrap(),
        ["https://example.org/repo", "https://other.example"]
    );
    assert_eq!(storage::source().unwrap(), mirrors::sources().unwrap()[0]);
}

#[test]
fn mirror_edits_reject_invalid_or_oversized_additions() {
    for s in [
        "",
        "# first",
        "http://insecure",
        "https://a\nhttps://b",
        "https://a?redirect",
        "https://a#fragment",
    ] {
        assert!(mirrors::edit("", s, true).is_err());
    }
    assert!(mirrors::edit(&"#".repeat(mirrors::MAX_CONFIG), "https://a", true).is_err());
}
