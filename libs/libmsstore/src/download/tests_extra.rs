//! Host checks for partial writes, read-back boundaries and publication.
use super::{save, valid_installer, write_all, Installer};
use alloc::{format, vec::Vec};
use std::fs;
use std::io::Write;
use std::path::Path;

fn sample() -> Installer {
    Installer {
        url: "https://example.org/setup.exe".into(),
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        kind: "exe".into(),
        arch: "x64".into(),
        scope: "user".into(),
        silent: "/quiet".into(),
        locale: "en-US".into(),
        registration: None,
    }
}

fn in_directory(name: &str, check: impl FnOnce(&Path, &str)) {
    let dir = std::env::temp_dir().join(format!("anyos-msstore-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    check(&dir, dir.join("setup.exe").to_str().unwrap());
    // Also checks that every temporary file was removed.
    fs::remove_dir(&dir).unwrap();
}

#[test]
fn installer_fields_are_checked_before_fetch() {
    let valid = sample();
    assert!(valid_installer(&valid));
    let msi = Installer {
        kind: "msi".into(),
        url: "https://example.org/a/Setup.MSI".into(),
        arch: "x86".into(),
        scope: "machine".into(),
        silent: "/qn /norestart".into(),
        locale: "".into(),
        ..sample()
    };
    assert!(valid_installer(&msi));
    for invalid in [
        Installer {
            kind: "msi".into(),
            ..sample()
        },
        Installer {
            url: "http://example.org/setup.exe".into(),
            ..sample()
        },
        Installer {
            sha256: "g".repeat(64),
            ..sample()
        },
        Installer {
            sha256: "0".repeat(63),
            ..sample()
        },
        Installer {
            arch: "other".into(),
            ..sample()
        },
        Installer {
            scope: "".into(),
            ..sample()
        },
        Installer {
            silent: "/quiet /extra".into(),
            ..sample()
        },
        Installer {
            locale: "en--US".into(),
            ..sample()
        },
        Installer {
            locale: "abcdefgh-abcdefgh-abcdefgh-abcdefgh-x".into(),
            ..sample()
        },
    ] {
        assert!(!valid_installer(&invalid));
        assert_eq!(
            save(
                &invalid,
                "/setup.exe",
                |_, _| {},
                |_| panic!("unexpected fetch")
            ),
            Err("Invalid installer")
        );
    }
}

#[test]
fn short_writes_resume_at_the_first_unwritten_byte() {
    let mut output = Vec::new();
    assert!(write_all(b"abcde", |part| {
        let n = part.len().min(2);
        output.extend_from_slice(&part[..n]);
        n as u32
    }));
    assert_eq!(output, b"abcde");
    assert!(write_all(b"", |_| panic!("empty write")));
    for error in [0, 3, u32::MAX] {
        let mut calls = 0;
        assert!(!write_all(b"abc", |part| {
            calls += 1;
            match calls {
                1 => 1,
                2 => {
                    assert_eq!(part, b"bc");
                    error
                }
                _ => panic!("write continued after failure"),
            }
        }));
        assert_eq!(calls, 2);
    }
}

#[test]
fn extra_bytes_fail_even_when_the_saved_digest_matches() {
    in_directory("length", |dir, path| {
        let mut installer = sample();
        // Expected digest for "abcd". Only "abc" came from the transfer.
        installer.sha256 =
            "88d4266fd4e6338d13b845fcf289579d209c897823b9217da3e161936f031589".into();
        let result = save(
            &installer,
            path,
            |_, _| {},
            |put| {
                assert!(put(b"abc", None));
                let part = dir.read_dir().unwrap().next().unwrap().unwrap().path();
                assert_eq!(part.extension().unwrap(), "part");
                fs::OpenOptions::new()
                    .append(true)
                    .open(&part)
                    .unwrap()
                    .write_all(b"d")
                    .unwrap();
                assert_eq!(fs::read(part).unwrap(), b"abcd");
                true
            },
        );
        assert_eq!(result, Err("Installer checksum mismatch"));
        assert!(!Path::new(path).exists());
    });
}

#[test]
fn destination_created_during_transfer_is_preserved() {
    in_directory("collision", |_, path| {
        let result = save(
            &sample(),
            path,
            |_, _| {},
            |put| {
                assert!(put(b"a", Some(3)));
                assert!(!Path::new(path).exists());
                fs::write(path, b"existing").unwrap();
                put(b"bc", Some(3))
            },
        );
        assert_eq!(result, Err("Cannot publish download"));
        assert_eq!(fs::read(path).unwrap(), b"existing");
        fs::remove_file(path).unwrap();
    });
}

#[test]
fn cache_file_type_must_match_even_with_a_valid_digest() {
    in_directory("cache-type", |dir, _| {
        let mut i = sample();
        let base = "https://cdn.storeedgefd.dsx.mp.microsoft.com/eus2/cachedpackages";
        let id = "12345678-1234-4567-89ab-0123456789ab";
        for (payload, digest, kind) in [
            (
                &b"MZexample"[..],
                "21f932e17c7404319b93d460a4d92c792d30472b409565af82792e041101b630",
                "exe",
            ),
            (
                &b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"[..],
                "6dda1524c96123bdeaba431bb8bcf4eaae977606559d411919ffdda50edf3efe",
                "msi",
            ),
        ] {
            i.sha256 = digest.into();
            for ext in ["exe", "msi"] {
                i.kind = ext.into();
                i.url = if ext == "exe" {
                    format!("{base}/{id}_{digest}")
                } else {
                    format!("{base}/12345678/{id}/{digest}/file")
                };
                assert!(valid_installer(&i));
                let path = dir.join(format!("setup.{ext}"));
                let result = save(
                    &i,
                    path.to_str().unwrap(),
                    |_, _| {},
                    |put| {
                        assert!(put(payload, None));
                        true
                    },
                );
                if kind == ext {
                    result.unwrap();
                    assert_eq!(fs::read(&path).unwrap(), payload);
                    fs::remove_file(path).unwrap();
                } else {
                    assert_eq!(result, Err("Invalid installer"));
                }
                assert_eq!(dir.read_dir().unwrap().count(), 0);
            }
        }
    });
}
