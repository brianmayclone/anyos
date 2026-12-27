use libaxe::{executable, inspect, x86_64_shared_header, Sample};
use libzip::zip::ZipWriter;

#[test]
fn executable_names() {
    assert_eq!(
        executable("app_process64").as_deref(),
        Some("/System/axe/system/bin/app_process64")
    );
    for name in [
        "",
        "..",
        ".app",
        "/tmp/Orbit",
        "a/b",
        "a b",
        "a\0b",
        &"x".repeat(121),
    ] {
        assert_eq!(executable(name), None);
    }
}

#[test]
fn architecture_and_elf_type() {
    let mut elf = [0; 64];
    elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    elf[16..24].copy_from_slice(&[3, 0, 62, 0, 1, 0, 0, 0]);
    elf[52] = 64;
    assert!(x86_64_shared_header(&elf));
    assert!(!x86_64_shared_header(&elf[..63]));
    for (offset, value) in [(0, 0), (4, 1), (5, 2), (16, 2), (18, 183)] {
        let mut bad = elf;
        bad[offset] = value;
        assert!(!x86_64_shared_header(&bad));
    }
}

#[test]
fn unsupported_or_ambiguous_manifests() {
    assert!(inspect(vec![]).is_err());
    let mut w = ZipWriter::new();
    w.add("classes.dex", b"fixture", false);
    assert_eq!(inspect(w.finish()), Err("Missing AndroidManifest.xml"));
    let mut w = ZipWriter::new();
    for _ in 0..2 {
        w.add("AndroidManifest.xml", b"fixture", false);
    }
    assert_eq!(inspect(w.finish()), Err("Duplicate manifest"));
    let mut w = ZipWriter::new();
    w.add("AndroidManifest.xml", b"<manifest />", false);
    assert_eq!(
        inspect(w.finish()),
        Err("Invalid or unsupported binary manifest")
    );
}

#[test]
fn bounded_manifest_inflation() {
    let mut w = ZipWriter::new();
    w.add("AndroidManifest.xml", &vec![0; 8192], true);
    let mut zip = w.finish();
    let dir = zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    zip[dir + 24..dir + 28].copy_from_slice(&64u32.to_le_bytes());
    assert_eq!(inspect(zip.clone()), Err("Bad compressed manifest"));
    zip[dir + 24..dir + 28].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(inspect(zip), Err("Manifest exceeds 1 MiB"));
}

#[test]
fn orbit_package() {
    let root = std::env::temp_dir().join(format!("axe-test-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/axe/build.sh");
    assert!(std::process::Command::new(script)
        .arg(&root)
        .status()
        .unwrap()
        .success());
    let apk = std::fs::read(root.join("Orbit.apk")).unwrap();
    let library = std::fs::read(root.join("liborbit.so")).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    // The local build script specifically produces an x86_64 APK.
    if cfg!(target_arch = "aarch64") {
        assert!(x86_64_shared_header(&library));
        assert!(Sample::Orbit.range(apk.clone()).is_none());
        assert!(inspect(apk).unwrap().contains("x86_64 listed, no arm64-v8a listed"));
        return;
    }
    let (offset, length) = Sample::Orbit.range(apk.clone()).unwrap();
    assert_eq!(&apk[offset as usize..(offset + length) as usize], library);
    let report = inspect(apk.clone()).unwrap();
    assert!(report.contains("org.anyos.axe.orbit"));
    assert!(report.contains("x86_64 listed"));
    for i in [offset as usize - 1, offset as usize + 500] {
        let mut bad = apk.clone();
        bad[i] ^= 1;
        assert!(Sample::Orbit.range(bad).is_none());
    }
    let mut w = ZipWriter::new();
    w.add("lib/x86_64/liborbit.so", &library, true);
    assert!(Sample::Orbit.range(w.finish()).is_none());
}
