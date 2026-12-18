#![cfg(feature = "host")]

use libzip_client::squashfs::{read_dir, read_file, Entry, Kind};
use std::fs;
use std::process::Command;

fn read(image: &[u8], path: &str, limit: usize) -> Result<Vec<u8>, &'static str> {
    read_file(
        |pos, buf| {
            let Some(src) = image.get(pos as usize..).and_then(|b| b.get(..buf.len())) else {
                return false;
            };
            buf.copy_from_slice(src);
            true
        },
        image.len() as u64,
        path,
        limit,
    )
}

fn fixture() -> Vec<u8> {
    // One raw data block and two raw metadata blocks, with a single
    // basic directory containing a basic regular file named "test".
    let mut image = vec![0u8; 196];
    image[..4].copy_from_slice(b"hsqs");
    image[12..16].copy_from_slice(&4096u32.to_le_bytes());
    image[20] = 1;
    image[22] = 12;
    image[28] = 4;
    image[40] = 196;
    image[64] = 100;
    image[72] = 170;
    image[96..100].copy_from_slice(b"data");
    image[100..102].copy_from_slice(&0x8044u16.to_le_bytes());
    image[102] = 1;
    image[126] = 27;
    image[134] = 2;
    image[150] = 96;
    image[154..158].fill(255);
    image[162] = 4;
    image[166..170].copy_from_slice(&0x01000004u32.to_le_bytes());
    image[170..172].copy_from_slice(&0x8018u16.to_le_bytes());
    image[184] = 32;
    image[188] = 2;
    image[190] = 3;
    image[192..].copy_from_slice(b"test");
    image
}

fn list(image: &[u8], path: &str, limit: usize) -> Result<Vec<Entry>, &'static str> {
    read_dir(
        |pos, buf| {
            let Some(src) = image.get(pos as usize..).and_then(|b| b.get(..buf.len())) else {
                return false;
            };
            buf.copy_from_slice(src);
            true
        },
        image.len() as u64,
        path,
        limit,
    )
}

#[test]
fn directory_bounds_and_names() {
    let image = fixture();
    assert_eq!(
        list(&image, "", 1).unwrap(),
        [Entry {
            name: b"test".to_vec(),
            kind: Kind::File
        }]
    );
    assert!(list(&image, "", 0).is_err());
    for path in ["test", "test/", ".", "..", "/", "/test"] {
        assert!(list(&image, path, 1).is_err());
    }
    for (offset, value) in [
        (185, 32),
        (188, 0),
        (188, 15),
        (190, 9),
        (193, 0),
        (194, b'/'),
    ] {
        let mut bad = image.clone();
        bad[offset] = value;
        assert!(list(&bad, "", 8).is_err(), "offset {offset}");
    }
    let mut raw = image;
    raw[192..].copy_from_slice(b"\xff\x1b[0");
    assert_eq!(list(&raw, "", 1).unwrap()[0].name, b"\xff\x1b[0");
}

#[test]
fn raw_file_and_errors() {
    let image = fixture();
    assert_eq!(read(&image, "test", 4).unwrap(), b"data");
    assert!(read(&image, "test", 3).is_err());
    for path in [
        "",
        "/",
        "../test",
        "./test",
        "/test",
        "test/other",
        "absent",
    ] {
        assert!(read(&image, path, 64).is_err());
    }
    for end in 0..image.len() {
        assert!(read(&image[..end], "test", 4).is_err());
    }
    for i in [
        28, 32, 40, 64, 72, 100, 102, 126, 134, 150, 166, 170, 172, 184, 190,
    ] {
        let mut bad = image.clone();
        bad[i..i + 4].fill(255);
        assert!(read(&bad, "test", 4).is_err(), "offset {i}");
    }
}

#[test]
fn bounded_inflate() {
    let plain = vec![0; 16384];
    let input = libzip_client::deflate(&plain).unwrap();
    assert_eq!(
        libzip_client::inflate_bounded(&input, plain.len()).unwrap(),
        plain
    );
    assert!(libzip_client::inflate_bounded(&input, plain.len() - 1).is_none());
}

#[test]
#[ignore = "requires mksquashfs and xz"]
fn independent_writer() {
    let temp = std::env::temp_dir().join(format!("anyos-squashfs-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    let dir = temp.join("input");
    fs::create_dir_all(dir.join("meta")).unwrap();
    let name = "meta/snap.yaml";
    let content = "name: sample\ndescription: |\n".to_string()
        + &"  repeated text for compression\n".repeat(1100);
    fs::write(dir.join(name), &content).unwrap();
    fs::write(dir.join("small"), b"small").unwrap();
    fs::write(dir.join("empty"), b"").unwrap();
    fs::write(dir.join("zeros"), vec![0; 11000]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(name, dir.join("link")).unwrap();
    let xz = Command::new("xz")
        .args(["-c", "--block-size=4096"])
        .arg(dir.join(name))
        .output()
        .unwrap();
    assert!(xz.status.success());
    assert_eq!(
        libzip_client::unxz_bounded(&xz.stdout, content.len()).unwrap(),
        content.as_bytes()
    );
    assert!(libzip_client::unxz_bounded(&xz.stdout, content.len() - 1).is_none());
    // Exercise indexed directories whose entries span metadata blocks.
    for i in 0..500 {
        fs::write(dir.join(format!("index-entry-{i:04}")), b"x").unwrap();
    }
    for codec in ["xz", "gzip", "lzo"] {
        for flag in ["-always-use-fragments", "-no-fragments"] {
            let path = temp.join(format!("{codec}{flag}.snap"));
            let result = Command::new("mksquashfs")
                .arg(&dir)
                .arg(&path)
                .args([
                    "-processors",
                    "1",
                    "-noappend",
                    "-comp",
                    codec,
                    "-b",
                    "4096",
                    flag,
                ])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let image = fs::read(path).unwrap();
            let reader = |pos: u64, buf: &mut [u8]| {
                let Some(src) = image.get(pos as usize..).and_then(|b| b.get(..buf.len())) else {
                    return false;
                };
                buf.copy_from_slice(src);
                true
            };
            let mut checked = 0;
            libzip_client::squashfs::walk_index(reader, image.len() as u64, 1024, 65536, |item| {
                let expected: &[u8] = match item.name {
                    "snap.yaml" => content.as_bytes(),
                    "small" => b"small",
                    "zeros" => &[0; 11000],
                    "empty" => &[],
                    _ => return Ok(()),
                };
                for start in [0, 3, 4095, 8000, expected.len().saturating_sub(1)] {
                    let got = libzip_client::squashfs::read_range(
                        reader,
                        image.len() as u64,
                        item.inode,
                        65536,
                        start,
                        4100,
                    )?;
                    let end = (start + 4100).min(expected.len());
                    assert_eq!(got, expected[start.min(end)..end]);
                }
                checked += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(checked, 4);
            let children = list(&image, "", 512).unwrap();
            assert!(children
                .iter()
                .any(|e| e.name == b"meta" && e.kind == Kind::Directory));
            assert!(children
                .iter()
                .any(|e| e.name == b"index-entry-0499" && e.kind == Kind::File));
            #[cfg(unix)]
            assert!(children
                .iter()
                .any(|e| e.name == b"link" && e.kind == Kind::Link));
            assert!(list(&image, "link", 1).is_err());
            assert!(list(&image, "", 499).is_err());
            assert_eq!(list(&image, "meta", 1).unwrap()[0].name, b"snap.yaml");
            assert_eq!(
                read(&image, name, content.len()).unwrap(),
                content.as_bytes()
            );
            assert_eq!(read(&image, "small", 5).unwrap(), b"small");
            assert_eq!(read(&image, "empty", 0).unwrap(), b"");
            assert_eq!(read(&image, "zeros", 11000).unwrap(), vec![0; 11000]);
            assert!(read(&image, "link", 65536).is_err());
        }
    }
    fs::remove_dir_all(temp).unwrap();
}

#[test]
#[ignore = "provide ANYOS_SNAP_SAMPLE and unsquashfs"]
fn original_package() {
    let path = std::env::var("ANYOS_SNAP_SAMPLE").unwrap();
    let expected = Command::new("unsquashfs")
        .args(["-processors", "1", "-cat", &path, "meta/snap.yaml"])
        .output()
        .unwrap();
    assert!(expected.status.success());
    assert_eq!(
        read(&fs::read(path).unwrap(), "meta/snap.yaml", 256 * 1024).unwrap(),
        expected.stdout
    );
}

#[test]
fn mount_walk_is_bounded_and_rejects_mismatched_inodes() {
    fn tree(image: &[u8], nodes: usize, limit: usize) -> Result<usize, &'static str> {
        let mut count = 0;
        libzip_client::squashfs::walk_index(
            |pos, buf| {
                let Some(src) = image.get(pos as usize..).and_then(|b| b.get(..buf.len())) else {
                    return false;
                };
                buf.copy_from_slice(src);
                true
            },
            image.len() as u64,
            nodes,
            limit,
            |record| {
                assert_eq!(record.parent, 0);
                if count == 0 {
                    assert_eq!(record.kind, Kind::Directory);
                    assert_eq!(record.name, "");
                } else {
                    assert_eq!(record.name, "test");
                    assert_eq!(record.size, 4);
                }
                count += 1;
                Ok(())
            },
        )?;
        Ok(count)
    }

    assert_eq!(tree(&fixture(), 2, 4), Ok(2));
    assert!(tree(&fixture(), 1, 4).is_err());
    assert!(tree(&fixture(), 2, 3).is_err());
    for (offset, value) in [(134, 3), (188, 3), (188, 1), (20, 6), (192, 0xff)] {
        let mut bad = fixture();
        bad[offset] = value;
        assert!(tree(&bad, 2, 4).is_err());
    }
}

#[test]
#[ignore = "requires ANYOS_SNAP_CORE and unsquashfs"]
fn core_index_and_offset_reads() {
    use libzip_client::squashfs::{read_range, walk_index as walk};
    let path = std::env::var("ANYOS_SNAP_CORE").unwrap();
    let image = fs::read(&path).unwrap();
    let reader = |pos: u64, buf: &mut [u8]| {
        let Some(data) = image.get(pos as usize..).and_then(|b| b.get(..buf.len())) else {
            return false;
        };
        buf.copy_from_slice(data);
        true
    };
    let mut names = vec![String::new()];
    let mut sampled = 0;
    let mut links = 0;
    let mut devices = 0;
    walk(reader, image.len() as u64, 16384, 128 << 20, |record| {
        let name = if record.name.is_empty() {
            String::new()
        } else {
            format!("{}/{}", names[record.parent + 1], record.name)
        };
        if record.kind == Kind::Link {
            assert!(record.link.is_some());
            links += 1;
        }
        if record.kind == Kind::Special {
            devices += 1;
        }
        if name == "/meta/snap.yaml" || name == "/bin/bash" {
            let expected = Command::new("unsquashfs")
                .args(["-processors", "1", "-cat", &path, &name[1..]])
                .output()
                .unwrap();
            assert!(expected.status.success());
            let data = &expected.stdout;
            assert_eq!(record.size, data.len());
            for offset in [0, 5, 131070, record.size - 1, record.size] {
                let got = read_range(
                    reader,
                    image.len() as u64,
                    record.inode,
                    128 << 20,
                    offset,
                    32768,
                )?;
                assert_eq!(
                    got,
                    data[offset.min(data.len())..(offset + 32768).min(data.len())]
                );
            }
            sampled += 1;
        }
        names.push(name);
        Ok(())
    })
    .unwrap();
    assert!(links > 0 && devices > 0 && names.len() > 10000);
    assert_eq!(sampled, 2);
}
