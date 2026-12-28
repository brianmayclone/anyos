use libaxe::inspect;
use libzip::zip::ZipWriter;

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
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/axe/orbit/build.sh");
    assert!(std::process::Command::new(script).arg(&root).status().unwrap().success());
    let apk = std::fs::read(root.join("Orbit.apk")).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let report = inspect(apk).unwrap();
    assert!(report.contains("org.anyos.axe.orbit"));
    assert!(report.contains("x86_64 listed"));
}
