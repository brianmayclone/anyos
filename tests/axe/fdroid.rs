//! Run against an authentic entry.jar of a source and its index. An optional
//! matching package allows testing the APK verification layers independently.
mod repo;
mod signature;

fn main() {
    use std::{
        env, fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    let args: Vec<_> = env::args().skip(1).collect();
    if let [mode, path] = args.as_slice() {
        if mode == "--upstream" {
            let p = repo::original();
            assert!(p.icon.is_none());
            assert!(p
                .path
                .starts_with("https://github.com/twofas/2fas-android/releases/download/"));
            check_apk(p, path);
            println!("PASS signed upstream package, identity and tamper checks");
            return;
        }
    }
    assert!(
        matches!(args.len(), 3 | 5),
        "source entry.jar index-v2.json [package.id file.apk] or --upstream TwoFas.apk"
    );
    let source = libaxe::source(&args[0]).expect("known source");
    let args = &args[1..];
    assert!(repo::valid_id("org.example_app.test2"));
    for id in ["example", "a..b", ".a", "a.b/", "a.3", "a.b\n"] {
        assert!(!repo::valid_id(id));
    }
    assert!(!repo::valid_id(&format!("a.{}", "b".repeat(219))));
    let bytes = fs::read(&args[0]).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let entry = repo::entry(bytes.clone(), now, source).expect("fresh, signed entry.jar");
    let late = repo::entry(bytes.clone(), entry.timestamp + 15 * 86400000, source);
    assert!(late.is_none() || source.key != "fdroid");
    assert!(repo::entry(bytes.clone(), 0, source).is_none());
    assert!(repo::entry(bytes[..bytes.len() / 2].to_vec(), now, source).is_none());
    for other in libaxe::SOURCES.iter().filter(|s| s.key != source.key) {
        assert!(repo::entry(bytes.clone(), now, other).is_none(), "key of {}", other.name);
    }
    for at in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[at] ^= 1;
        if let Some(e) = repo::entry(bad, now, source) {
            // Unused fields of the archive are outside the signature.
            assert!(e.digest == entry.digest && e.size == entry.size && e.timestamp == entry.timestamp);
        }
    }
    let mut index = fs::read(&args[1]).unwrap();
    index[0] ^= 1;
    assert!(repo::catalog(&index, &entry, source, |_| panic!("published invalid index")).is_none());
    index[0] ^= 1;
    let mut tested = false;
    let mut icons = 0;
    let count = repo::catalog(&index, &entry, source, |p| {
        icons += p.icon.is_some() as usize;
        assert!(p.url().starts_with(source.base));
        if args.get(2) != Some(&p.id) {
            return;
        }
        check_apk(p, &args[3]);
        tested = true;
    })
    .expect("valid signed catalog");
    assert_eq!(tested, args.len() == 4);
    println!("PASS {}: {count} packages, {icons} icons, optional APK checked = {tested}", source.name);
}

fn check_apk(mut p: repo::Package, path: &str) {
    use libtls::crypto::sha256::sha256;
    let mut apk = std::fs::read(path).unwrap();
    repo::verify_apk(apk.clone(), &p).unwrap();
    assert!(repo::verify_identity(apk.clone(), "org.invalid", &p.digest, &p.signer).is_err());
    assert!(repo::verify_identity(apk.clone(), &p.id, &p.digest, &"0".repeat(64)).is_err());
    apk[32] ^= 1;
    assert!(repo::verify_apk(apk.clone(), &p).is_err());
    p.digest = repo::hex(&sha256(&apk));
    assert!(repo::verify_apk(apk, &p).is_err());
}
