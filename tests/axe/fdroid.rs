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
    if args.first().is_some_and(|mode| mode == "--changes") {
        return changes(&args[1..]);
    }
    if args.first().is_some_and(|mode| mode == "--rows") {
        return rows(&args[1..]);
    }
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
            assert!(e.index.digest == entry.index.digest && e.index.size == entry.index.size && e.timestamp == entry.timestamp);
        }
    }
    let index = fs::read(&args[1]).unwrap();
    let mut bad = index.clone();
    bad[0] ^= 1;
    assert!(repo::Snapshot::whole(&entry, bad).is_none());
    let whole = repo::Snapshot::whole(&entry, index).expect("valid signed catalog");
    let mut tested = false;
    let mut icons = 0;
    let mut last = None;
    let count = repo::catalog(&whole, source, |p| {
        last = Some((p.id.clone(), p.digest.clone(), p.signer.clone(), p.path.clone(), p.size));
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
    let last = last.unwrap();
    let one = repo::find(&whole, source, &last.0).expect("a single package");
    assert_eq!((one.id, one.digest, one.signer, one.path, one.size), last);
    assert!(repo::find(&whole, source, "org.example.missing").is_none());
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

/// SOURCE entry.jar index-v2.json OLD-index-v2.json changes.json: the old
/// catalog with the changes has to hold the same packages as the new one.
fn changes(args: &[String]) {
    use std::{collections::BTreeMap, fs, time::Instant};
    let source = libaxe::source(&args[0]).expect("known source");
    let read = |n: usize| fs::read(&args[n]).unwrap();
    let entry = repo::base(read(1), source).expect("signed entry.jar");
    let (old, patch) = (read(3), read(4));
    let text = std::str::from_utf8(&old[..old.len().min(1 << 20)]).unwrap_or("");
    let time = text.split("\"timestamp\":").nth(1).or_else(|| std::str::from_utf8(&old).unwrap().split("\"timestamp\":").nth(1));
    let digits: String = time.unwrap().trim_start().chars().take_while(char::is_ascii_digit).collect();
    // The entry.jar of the old catalog is gone, only its file was kept.
    let base = repo::Entry {
        timestamp: digits.parse().unwrap(),
        index: repo::Signed { size: old.len(), digest: repo::hex(&libtls::crypto::sha256::sha256(&old)) },
        changes: Vec::new(),
    };
    let list = |snapshot: &repo::Snapshot| {
        let mut all = BTreeMap::new();
        let start = Instant::now();
        repo::catalog(snapshot, source, |p| {
            let row = (p.title.clone(), p.version.clone(), p.code, p.digest.clone(), p.signer.clone(), p.url(), p.size, p.summary.clone(), p.icon.clone());
            assert!(all.insert(p.id.clone(), row).is_none(), "{} twice", p.id);
        })
        .expect("catalog");
        println!("read in {} ms", start.elapsed().as_millis());
        all
    };
    let mut bad = patch.clone();
    bad[patch.len() / 2] ^= 1;
    assert!(repo::Snapshot::changed(&entry, &base, old.clone(), bad).is_none(), "changed patch");
    let mut bad = old.clone();
    bad[old.len() / 2] ^= 1;
    assert!(repo::Snapshot::changed(&entry, &base, bad, patch.clone()).is_none(), "changed base");
    let before = list(&repo::Snapshot::whole(&base, old.clone()).unwrap());
    let new = list(&repo::Snapshot::whole(&entry, read(2)).expect("new catalog"));
    let merged = list(&repo::Snapshot::changed(&entry, &base, old, patch).expect("changes for this catalog"));
    assert_ne!(before, new);
    for id in new.keys().chain(merged.keys()) {
        assert_eq!(new.get(id), merged.get(id), "{id}");
    }
    println!("PASS {}: {} packages, the same with changes", source.name, merged.len());
}

/// OUTPUT-FOLDER SOURCE entry.jar index-v2.json ...: the lists of the App
/// Store for a system that has not loaded a catalog yet.
fn rows(args: &[String]) {
    use std::{collections::BTreeSet, fs};
    let (mut apps, mut icons, mut known) = (String::new(), String::new(), BTreeSet::new());
    for part in args[1..].chunks(3) {
        let source = libaxe::source(&part[0]).expect("known source");
        let entry = repo::base(fs::read(&part[1]).unwrap(), source).expect("signed entry.jar");
        let whole = repo::Snapshot::whole(&entry, fs::read(&part[2]).unwrap()).expect("signed catalog");
        repo::catalog(&whole, source, |p| {
            if p.id == repo::TWO_FAS || !known.insert(p.id.clone()) {
                return;
            }
            let name = if p.title.trim().is_empty() { &p.id } else { &p.title };
            apps += &format!("{}\t{}\t{}\t{}\t0\t1\t{}\n", p.id, name, p.version, p.summary, p.source);
            icons += p.icon.as_deref().unwrap_or("");
        })
        .expect("catalog");
    }
    fs::write(format!("{}/android.tsv", args[0]), apps).unwrap();
    fs::write(format!("{}/android-icons.tsv", args[0]), icons).unwrap();
    println!("PASS {} apps", known.len());
}
