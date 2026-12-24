//! A synthetic installer package and damaged variants of it.
use libdmg::{pkg::{self, Package}, xar::Archive, Kind, Result};
use libtls::crypto::sha1::sha1;
use libzip::zlib::zlib_compress;

type File<'a> = (&'a str, u32, &'a [u8], u32, u32); // path, mode, content, inode, links

fn cpio(files: &[File], new: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, mode, data, inode, links) in files.iter().chain([&("TRAILER!!!", 0, &b""[..], 0, 1)]) {
        let (name, len) = (path.len() + 1, data.len());
        if new {
            out.extend(format!("070701{inode:08x}{mode:08x}{:08x}{:08x}{links:08x}{:08x}{len:08x}{:08x}{:08x}{:08x}{:08x}{name:08x}{:08x}", 0, 0, 5, 0, 0, 0, 0, 0).bytes());
        } else {
            out.extend(format!("070707{:06o}{inode:06o}{mode:06o}{:06o}{:06o}{links:06o}{:06o}{:011o}{name:06o}{len:011o}", 1, 0, 0, 0, 5).bytes());
        }
        out.extend(path.bytes());
        out.push(0);
        let pad = |out: &mut Vec<u8>| while new && out.len() % 4 != 0 { out.push(0) };
        pad(&mut out);
        out.extend(*data);
        pad(&mut out);
    }
    out
}

fn pbzx(data: &[u8]) -> Vec<u8> {
    let mut out = b"pbzx\0\0\0\0\x01\0\0\0".to_vec();
    for part in data.chunks(300) {
        out.extend((part.len() as u64).to_be_bytes());
        out.extend((part.len() as u64).to_be_bytes());
        out.extend(part);
    }
    out
}

fn xar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut heap = vec![0; 20];
    let mut list = String::new();
    for (path, data) in files {
        let sum: String = sha1(data).iter().map(|b| format!("{b:02x}")).collect();
        let entry = format!("<data><archived-checksum style=\"sha1\">{sum}</archived-checksum><size>{0}</size><length>{0}</length>\
            <offset>{1}</offset><encoding style=\"application/octet-stream\"/></data>", data.len(), heap.len());
        heap.extend(*data);
        let (folder, name) = path.split_once('/').unwrap_or(("", path));
        let file = format!("<file><name>{name}</name>{entry}</file>");
        list += &if folder.is_empty() { file } else { format!("<file><name>{folder}</name><type>directory</type>{file}</file>") };
    }
    let toc = format!("<?xml version=\"1.0\"?><xar><toc><checksum style=\"sha1\"><size>20</size><offset>0</offset></checksum>{list}</toc></xar>");
    let packed = zlib_compress(toc.as_bytes());
    heap[..20].copy_from_slice(&sha1(&packed));
    let mut out = b"xar!\0\x1c\0\x01".to_vec();
    out.extend((packed.len() as u64).to_be_bytes());
    out.extend((toc.len() as u64).to_be_bytes());
    out.extend([0, 0, 0, 1]);
    out.extend(packed);
    out.extend(heap);
    out
}

fn read(data: Vec<u8>) -> Result<Package> {
    pkg::open(&Archive::open(Box::new(data))?, Vec::new(), &mut |_| Ok(()))
}

const FILES: &[File] = &[
    (".", 0o40755, b"", 1, 2),
    ("./A.app", 0o40755, b"", 2, 2),
    ("./A.app/run", 0o100755, b"program", 3, 2),
    ("./A.app/same", 0o100755, b"", 3, 2),
    ("./A.app/link", 0o120755, b"run", 4, 1),
    ("./A.app/._run", 0o100644, b"\0\x05\x16\x07attributes", 5, 1),
    ("./A.app/._own", 0o100644, b"a file of the program", 6, 1),
];

#[test]
fn contents() {
    let info = b"<pkg-info install-location=\"/Applications\"><scripts><postinstall file=\"./x\"/></scripts></pkg-info>";
    let second = b"<pkg-info install-location='/'/>";
    for new in [false, true] {
        let first = cpio(FILES, new);
        let more = cpio(&[("./usr/local/bin/tool", 0o100755, b"tool", 9, 1), ("./Applications/A.app/run", 0o100755, b"newer", 8, 1)], new);
        for payload in [first.clone(), pbzx(&first), libzip::gzip::gzip_compress(&first)] {
            let p = read(xar(&[("a.pkg/PackageInfo", info), ("a.pkg/Payload", &payload), ("b.pkg/PackageInfo", second), ("b.pkg/Payload", &more)])).unwrap();
            let v = &p.volume;
            let text = |path: &str| String::from_utf8(v.content(v.find(path).unwrap(), 99).unwrap()).unwrap();
            assert!(p.scripts);
            assert_eq!((text("Applications/A.app/run"), text("Applications/A.app/same"), text("Applications/A.app/link")), ("newer".into(), "program".into(), "run".into()));
            assert_eq!((v.nodes[v.find("Applications/A.app/link").unwrap()].kind, text("usr/local/bin/tool")), (Kind::Link, "tool".into()));
            assert!(v.find("Applications/A.app/._run").is_none() && v.find("Applications/A.app/._own").is_some());
        }
    }
    let one = |file: File| read(xar(&[("PackageInfo", second), ("Payload", &cpio(&[file], false))]));
    assert!(!one(("a", 0o100644, b"", 1, 1)).unwrap().scripts);
    assert!(one(("../a", 0o100644, b"", 1, 1)).is_err() && one(("a/../../b", 0o100644, b"", 1, 1)).is_err() && one(("a", 0o020644, b"", 1, 1)).is_err());
}

#[test]
fn damage_is_noticed() {
    let payload = cpio(FILES, false);
    let whole = xar(&[("PackageInfo", b"<pkg-info/>"), ("Payload", &payload)]);
    assert!(read(whole.clone()).is_ok());
    // Behind the head everything is covered by a checksum.
    for at in 0..whole.len() {
        let mut data = whole.clone();
        data[at] ^= 1 << (at % 8);
        assert!(read(data).is_err() || at < 28, "byte {at}");
        assert!(read(whole[..at].to_vec()).is_err());
    }
    // With matching checksums the readers themselves have to cope.
    let mut state = 9u64;
    let mut below = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    };
    for round in 0..20_000 {
        let mut data = if round % 2 == 0 { payload.clone() } else { pbzx(&payload) };
        for _ in 0..1 + below(4) {
            let at = below(data.len());
            data[at] = if below(2) == 0 { b'0' + below(8) as u8 } else { below(256) as u8 };
        }
        let _ = read(xar(&[("PackageInfo", b"<pkg-info/>"), ("Payload", &data)]));
        let mut info = b"<pkg-info install-location=\"/a&amp;b\"><scripts><x a='1'/></scripts></pkg-info>".to_vec();
        let at = below(info.len());
        info[at] = b"<>/\"'&;= a"[below(10)];
        let _ = read(xar(&[("PackageInfo", &info), ("Payload", &payload)]));
    }
}
