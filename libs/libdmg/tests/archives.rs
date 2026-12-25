//! Synthetic ZIP and TAR archives and damaged variants of them.
use libdmg::{archive, Kind, Result, Volume};
use libzip::{crc32::crc32, deflate::deflate, gzip::gzip_compress};

type File<'a> = (&'a str, u32, &'a [u8]); // path, mode, content

const FILES: &[File] = &[
    ("A.app/", 0o40755, b""),
    ("A.app/run", 0o100755, b"program program program"),
    ("A.app/deep/er/text", 0o100644, b""),
    ("A.app/link", 0o120755, b"run"),
];

fn zip(files: &[File], pack: bool, comment: &str) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (path, mode, data) in files {
        let packed = if pack { deflate(data) } else { data.to_vec() };
        let mut middle = Vec::new();
        middle.extend([20, 0, 0, 0, pack as u8 * 8, 0, 0, 0, 0, 0]);
        for n in [crc32(data), packed.len() as u32, data.len() as u32, path.len() as u32] {
            middle.extend(n.to_le_bytes());
        }
        list.extend(b"PK\x01\x02\x14\x03");
        list.extend(&middle);
        list.extend([0; 6]);
        list.extend((mode << 16).to_le_bytes());
        list.extend((out.len() as u32).to_le_bytes());
        list.extend(path.bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&middle);
        out.extend(path.bytes());
        out.extend(packed);
    }
    let start = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([files.len() as u8, 0, files.len() as u8, 0]);
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend((comment.len() as u16).to_le_bytes());
    out.extend(comment.bytes());
    out
}

fn tar(files: &[(&str, u8, &[u8], &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, kind, data, link) in files {
        let mut head = [0u8; 512];
        head[..path.len()].copy_from_slice(path.as_bytes());
        head[100..108].copy_from_slice(b"0000755\0");
        head[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        head[148..156].fill(b' ');
        head[156] = *kind;
        head[157..157 + link.len()].copy_from_slice(link.as_bytes());
        head[257..265].copy_from_slice(b"ustar\x0000");
        let sum: u32 = head.iter().map(|&b| b as u32).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend(head);
        out.extend(*data);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

fn read(data: Vec<u8>) -> Result<Volume> {
    assert!(archive::is(&data) || data.len() < 4 || !data.starts_with(b"PK\x03\x04"));
    archive::open(&data, Vec::new(), &mut |_| Ok(()))
}

fn text(v: &Volume, path: &str) -> String {
    String::from_utf8(v.content(v.find(path).unwrap(), 999).unwrap()).unwrap()
}

#[test]
fn zip_contents() {
    for (pack, comment) in [(false, ""), (true, "a comment")] {
        let v = read(zip(FILES, pack, comment)).unwrap();
        assert_eq!((text(&v, "A.app/run"), text(&v, "A.app/link"), text(&v, "A.app/deep/er/text")), ("program program program".into(), "run".into(), String::new()));
        let node = |path: &str| &v.nodes[v.find(path).unwrap()];
        assert_eq!((node("A.app/link").kind, node("A.app/deep").kind), (Kind::Link, Kind::Folder));
        assert_eq!((node("A.app/run").mode, node("A.app/deep/er/text").mode), (0o755, 0o644));
    }
    for (path, mode) in [("../a", 0o100644), ("a/../../b", 0o100644), ("a", 0o020644)] {
        assert!(read(zip(&[(path, mode, b"")], false, "")).is_err());
    }
}

#[test]
fn tar_contents() {
    let long = format!("A.app/{}", "n".repeat(150));
    let extended = format!("{} path={long}\n", long.len() + 10);
    let data = tar(&[
        ("./A.app", b'5', b"", ""), ("./A.app/run", b'0', b"program", ""), ("A.app/same", b'1', b"", "A.app/run"),
        ("A.app/link", b'2', b"", "run"), ("A.app/._run", b'0', b"\0\x05\x16\x07attributes", ""),
        ("x", b'x', extended.as_bytes(), ""), ("short", b'0', b"long", ""),
    ]);
    let v = read(gzip_compress(&data)).unwrap();
    assert_eq!((text(&v, "A.app/run"), text(&v, "A.app/same"), text(&v, "A.app/link"), text(&v, &long)), ("program".into(), "program".into(), "run".into(), "long".into()));
    assert!(v.find("A.app/._run").is_none() && v.find("short").is_none());
    for bad in [("../a", b'0', &b""[..], ""), ("a", b'3', b"", ""), ("a", b'1', b"", "missing")] {
        assert!(read(gzip_compress(&tar(&[bad]))).is_err());
    }
}

#[test]
fn damage_is_noticed() {
    let mut state = 9u64;
    let mut below = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    };
    let (packed, plain) = (zip(FILES, true, ""), tar(&[("a/run", b'0', b"program", ""), ("a/l", b'2', b"", "run")]));
    for at in 0..packed.len() {
        assert!(read(packed[..at].to_vec()).is_err());
    }
    for round in 0..20_000 {
        let mut data = if round % 2 == 0 { packed.clone() } else { plain.clone() };
        for _ in 0..1 + below(4) {
            let at = below(data.len());
            data[at] = below(256) as u8;
        }
        let _ = read(if round % 2 == 0 { data } else { gzip_compress(&data) });
    }
}
