//! cargo test --target x86_64-unknown-linux-gnu. The tests that need real
//! images make them with xorriso and are left out without it.
use libiso::{index, read_file, Error, Index, Kind};

mod udf;
use std::{fs, path::PathBuf, process::Command};

fn from(image: &[u8]) -> impl FnMut(u64, &mut [u8]) -> bool + '_ {
    |at, buf| {
        let Some(bytes) = usize::try_from(at).ok().and_then(|at| image.get(at..)?.get(..buf.len())) else { return false };
        buf.copy_from_slice(bytes);
        true
    }
}

fn open(image: &[u8]) -> Result<Index, Error> {
    index(from(image), image.len() as u64, 1000)
}

fn paths(index: &Index) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for item in &index.items {
        let above = if item.parent == 0 { "" } else { &all[item.parent - 1] };
        all.push(format!("{above}/{}", item.name));
    }
    all
}

fn content(image: &[u8], index: &Index, path: &str) -> Vec<u8> {
    let at = paths(index).iter().position(|p| p == path).unwrap_or_else(|| panic!("{path}"));
    let Kind::File(parts) = &index.items[at].kind else { panic!("{path} is no file") };
    let mut buf = vec![0; index.items[at].size() as usize + 9];
    let n = read_file(from(image), parts, 0, &mut buf).unwrap();
    buf.truncate(n);
    buf
}

fn both(n: u32) -> [u8; 8] {
    let mut b = [0; 8];
    b[..4].copy_from_slice(&n.to_le_bytes());
    b[4..].copy_from_slice(&n.to_be_bytes());
    b
}

fn record(name: &[u8], block: u32, len: u32, flags: u8, extras: &[u8]) -> Vec<u8> {
    let mut r = vec![0; 33];
    r[2..10].copy_from_slice(&both(block));
    r[10..18].copy_from_slice(&both(len));
    r[18..25].copy_from_slice(&[126, 12, 25, 12, 0, 0, 4]);
    r[25] = flags;
    r[32] = name.len() as u8;
    r.extend_from_slice(name);
    if r.len() % 2 == 1 {
        r.push(0);
    }
    r.extend_from_slice(extras);
    r[0] = r.len() as u8;
    r
}

/// Top folder in sector 18, "sub" in 19, more entries in 20, content in 21.
fn image(rock_ridge: bool) -> Vec<u8> {
    let mut image = vec![0; 23 * 2048];
    let mut put = |sector: usize, bytes: &[u8]| image[sector * 2048..][..bytes.len()].copy_from_slice(bytes);
    let mut main = vec![0; 190];
    main[..7].copy_from_slice(b"\x01CD001\x01");
    main[40..72].copy_from_slice(format!("{:32}", "TESTDISC").as_bytes());
    main[128..130].copy_from_slice(&2048u16.to_le_bytes());
    main[156..190].copy_from_slice(&record(&[0], 18, 2048, 2, &[]));
    put(16, &main);
    put(17, b"\xffCD001\x01");
    let extra = |bytes: &[u8]| if rock_ridge { bytes.to_vec() } else { Vec::new() };
    let mut more = b"CE\x1c\x01".to_vec();
    for n in [20, 100, 14] {
        more.extend_from_slice(&both(n));
    }
    let top = [
        record(&[0], 18, 2048, 2, &extra(b"SP\x07\x01\xbe\xef\x00")),
        record(&[1], 18, 2048, 2, &[]),
        record(b"BIG.BIN;1", 21, 2048, 0x80, &[]),
        record(b"BIG.BIN;1", 22, 5, 0, &[]),
        record(b"README.TXT;1", 21, 5, 0, &extra(&more)),
        record(b"SUB", 19, 2048, 2, &[]),
        record(b"ZLINK", 0, 0, 0, &extra(b"SL\x0e\x01\x00\x04\x00\x00\x05hello")),
    ];
    put(18, &top.concat());
    // This folder contains the top folder again.
    put(19, &[record(&[0], 19, 2048, 2, &[]), record(b"LOOP", 18, 2048, 2, &[]), record(b"EMPTY.", 0, 0, 0, &[])].concat());
    put(20, &[&[0; 100][..], b"NM\x0e\x01\x00Read me!!"].concat());
    put(21, b"Hallo");
    put(22, b"Welt!");
    image
}

#[test]
fn names_of_the_standard() {
    let image = image(false);
    let index = open(&image).unwrap();
    assert_eq!(index.label, "TESTDISC");
    assert_eq!(paths(&index), ["/big.bin", "/readme.txt", "/sub", "/zlink", "/sub/loop", "/sub/empty"]);
    assert_eq!(content(&image, &index, "/readme.txt"), b"Hallo");
    assert_eq!(content(&image, &index, "/sub/empty"), b"");
    // Noon, one hour east of Greenwich.
    assert_eq!(index.items[1].modified, 1_798_196_400);
}

#[test]
fn long_names_and_links() {
    let image = image(true);
    let index = open(&image).unwrap();
    assert_eq!(content(&image, &index, "/Read me!!"), b"Hallo");
    let link = index.items.iter().find(|item| item.name == "zlink").unwrap();
    assert_eq!(link.kind, Kind::Link("../hello".into()));
}

#[test]
fn a_file_of_several_parts() {
    let image = image(false);
    let index = open(&image).unwrap();
    let Kind::File(parts) = &index.items[0].kind else { panic!() };
    assert_eq!(index.items[0].size(), 2053);
    let mut buf = [0; 9];
    assert_eq!(read_file(from(&image), parts, 2046, &mut buf), Ok(7));
    assert_eq!(&buf[..7], b"\0\0Welt!");
    assert_eq!(read_file(from(&image), parts, 2053, &mut buf), Ok(0));
    assert_eq!(read_file(from(&image), parts, u64::MAX, &mut buf), Ok(0));
}

#[test]
fn damaged_and_foreign_files() {
    assert_eq!(open(b"").unwrap_err(), Error::Unknown);
    assert_eq!(open(&vec![0; 1 << 20]).unwrap_err(), Error::Unknown);
    let good = image(true);
    assert_eq!(open(&good[..18 * 2048 + 100]).unwrap_err(), Error::Damaged);
    // The content is missing: the folders are there, reading says so.
    let cut = &good[..21 * 2048];
    let index = open(cut).unwrap();
    let Kind::File(parts) = &index.items[0].kind else { panic!() };
    assert_eq!(read_file(from(cut), parts, 0, &mut [0; 9]), Err(Error::Damaged));
    // A top folder of 4 GiB.
    let mut huge = good.clone();
    huge[16 * 2048 + 166..][..4].fill(0xFF);
    assert_eq!(open(&huge).unwrap_err(), Error::Damaged);
    assert_eq!(libiso::index(from(&good), good.len() as u64, 3).unwrap_err(), Error::TooLarge);
}

fn use_all(image: &[u8]) {
    let Ok(index) = open(image) else { return };
    assert!(index.items.len() <= 1000);
    let mut buf = vec![0; 5000];
    for (n, item) in index.items.iter().enumerate() {
        assert!(item.parent <= n && !item.name.is_empty() && item.name.len() <= 255);
        assert!(!item.name.contains(['/', '\0']) && item.name != "." && item.name != "..");
        if let Kind::File(parts) = &item.kind {
            for offset in [0, 2047, item.size().saturating_sub(3)] {
                let _ = read_file(from(image), parts, offset, &mut buf);
            }
        }
    }
}

#[test]
fn random_damage() {
    let mut images = vec![image(false), image(true)];
    images.extend(made(&["-R", "-J"]).into_iter().chain(made(&["--norock", "-J"])).map(|(image, _)| image));
    for good in images {
        damage(&good, 40_000, |_, _| {});
    }
}

/// Change a few bytes at random, `repair` sees the image and the places.
fn damage(good: &[u8], times: usize, repair: impl Fn(&mut [u8], &[usize])) {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % below
    };
    // Only the sectors with descriptors and folders.
    let used: Vec<usize> = (0..good.len()).filter(|&at| at >= 16 * 2048 && good[at] != 0).take(20_000).collect();
    for _ in 0..times {
        let mut bad = good.to_vec();
        let mut places = Vec::new();
        for _ in 0..1 + random(4) {
            let at = used[random(used.len())] + random(3);
            if at < bad.len() {
                bad[at] = [0, 1, 0x7F, 0x80, 0xFF, random(256) as u8][random(6)];
                places.push(at);
            }
        }
        repair(&mut bad, &places);
        if random(8) == 0 {
            bad.truncate(random(good.len()));
        }
        use_all(&bad);
    }
}

/// An image made by xorriso, and the folder that went into it.
fn made(options: &[&str]) -> Option<(Vec<u8>, PathBuf)> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("iso{}{:?}", options.concat(), std::thread::current().id()));
    let _ = fs::remove_dir_all(&dir);
    let source = dir.join("in");
    fs::create_dir_all(source.join("Größe und Maß/a/b/c/d/e/f/g/h/i")).unwrap();
    fs::write(source.join("Größe und Maß/Ein langer Name mit Leerzeichen.text"), b"lang").unwrap();
    fs::write(source.join("Größe und Maß/a/b/c/d/e/f/g/h/i/tief.txt"), b"tief").unwrap();
    fs::write(source.join("data.bin"), (0..100_000u32).map(|n| (n / 7) as u8).collect::<Vec<_>>()).unwrap();
    for (target, name) in [("data.bin", "link"), ("tree/../link", "second"), ("Größe und Maß", "tree"), ("round", "round"),
        ("../data.bin", "outside"), ("/data.bin", "absolute")] {
        std::os::unix::fs::symlink(target, source.join(name)).unwrap();
    }
    for n in 0..200 {
        fs::write(source.join(format!("a/file number {n}")).to_str().map(|p| p.replace("/a/", "/")).unwrap(), n.to_string()).unwrap();
    }
    let done = Command::new("xorriso").args(["-as", "mkisofs", "-quiet", "-V", "MADE"]).args(options)
        .arg("-o").arg(dir.join("out.iso")).arg(&source).status();
    if !done.is_ok_and(|status| status.success()) {
        eprintln!("without xorriso");
        return None;
    }
    Some((fs::read(dir.join("out.iso")).unwrap(), source))
}

#[test]
fn images_of_xorriso() {
    for (options, link) in [(&["-R", "-J"][..], true), (&["-R"], true), (&["--norock", "-J"], false)] {
        let Some((image, source)) = made(options) else { return };
        let index = open(&image).unwrap();
        assert_eq!(index.label, "MADE");
        for path in ["/data.bin", "/file number 0", "/file number 199", "/Größe und Maß/Ein langer Name mit Leerzeichen.text",
            "/Größe und Maß/a/b/c/d/e/f/g/h/i/tief.txt"] {
            assert_eq!(content(&image, &index, path), fs::read(source.join(&path[1..])).unwrap(), "{options:?} {path}");
        }
        if link {
            // The folder above the target of "tree" is the top folder.
            for path in ["/link", "/second"] {
                assert_eq!(content(&image, &index, path), fs::read(source.join("data.bin")).unwrap(), "{path}");
            }
            for name in ["tree", "round", "outside", "absolute"] {
                assert!(index.items.iter().any(|item| item.name == name && matches!(item.kind, Kind::Link(_))), "{name}");
            }
        }
    }
}
