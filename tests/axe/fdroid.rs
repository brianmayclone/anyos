//! Run against an authentic F-Droid entry.jar and its index. An optional
//! matching package allows testing the APK verification layers independently.
mod repo;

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
        matches!(args.len(), 2 | 4),
        "entry.jar index-v2.json [package.id file.apk] or --upstream TwoFas.apk"
    );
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
    let entry = repo::entry(bytes.clone(), now).expect("fresh, signed entry.jar");
    assert!(repo::entry(bytes.clone(), entry.timestamp + 15 * 86400000).is_none());
    assert!(repo::entry(bytes.clone(), 0).is_none());
    assert!(repo::entry(bytes[..bytes.len() / 2].to_vec(), now).is_none());
    let mut index = fs::read(&args[1]).unwrap();
    index[0] ^= 1;
    assert!(repo::catalog(&index, &entry, |_| panic!("published invalid index")).is_none());
    index[0] ^= 1;
    let mut tested = false;
    let count = repo::catalog(&index, &entry, |p| {
        if args.get(2) != Some(&p.id) {
            return;
        }
        check_apk(p, &args[3]);
        tested = true;
    })
    .expect("valid signed catalog");
    assert_eq!(tested, args.len() == 4);
    println!("PASS {count} packages, optional APK checked = {tested}");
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
    assert_eq!(
        repo::verify_apk(apk, &p).unwrap_err(),
        "Unsupported or invalid APK v2 signature"
    );
}
