#![no_std]
#![no_main]
//! Asks the real service about records that somebody damaged. Needs root.
use anyos_std::{fs, println, String, Vec};
use anyos_std::format;
use libkeyring::{Error, Keyring};

anyos_std::entry!(main);

/// All sealed files below a folder.
fn records(folder: &str, out: &mut Vec<String>) {
    for entry in fs::read_dir(folder).into_iter().flatten().filter(|e| !matches!(e.name.as_str(), "." | "..")) {
        let path = format!("{folder}/{}", entry.name);
        if entry.file_type == 1 { records(&path, out) } else if entry.name != "master.key" { out.push(path) }
    }
}

fn hex(name: &str) -> String {
    name.bytes().map(|b| format!("{b:02x}")).collect()
}

/// The file of one of our records.
fn file(name: &str) -> String {
    let (mut all, wanted) = (Vec::new(), format!("/{}", hex(name)));
    records("/System/keyring", &mut all);
    all.into_iter().find(|path| path.ends_with(wanted.as_str())).expect("no such record")
}

fn load(name: &str) -> Result<Vec<u8>, Error> {
    Keyring::connect()?.load(name)
}

fn main() {
    let mut raw = [0u8; 64];
    let step = anyos_std::process::args(&mut raw).trim();
    // Some steps run while the service is stopped.
    let keyring = Keyring::connect();
    let good = match step {
        // With the service of the version before.
        "prepare" => keyring.is_ok_and(|mut keyring| ["old", "bent", "short", "empty", "gone"].iter().all(|n| keyring.store(n, n.as_bytes()).is_ok())),
        "old" => ["old", "bent", "short", "empty", "gone"].iter().all(|n| load(n).as_deref() == Ok(n.as_bytes())),
        "damaged" => {
            let mut keyring = keyring.expect("no keyring");
            let bent = file("bent");
            let mut record = fs::read_to_vec(&bent).unwrap();
            *record.last_mut().unwrap() ^= 1;
            fs::write_bytes(&bent, &record).unwrap();
            fs::write_bytes(&file("short"), b"\x01cut").unwrap();
            fs::truncate(&file("empty"));
            fs::unlink(&file("gone"));
            let states = ["old", "bent", "short", "empty", "gone", "never"].map(|n| load(n).err());
            println!("{:?}", states);
            let failed = Some(Error::Failed);
            let told = states == [None, failed, failed, failed, Some(Error::NotFound), Some(Error::NotFound)];
            let kept = fs::read_to_vec(&bent).unwrap() == record;
            // Whoever knows the secret may write it again, or remove it.
            let again = keyring.store("bent", b"new").is_ok() && load("bent").as_deref() == Ok(b"new");
            let removed = keyring.delete("short").is_ok() && load("short") == Err(Error::NotFound) && keyring.delete("never").is_ok();
            told && kept && again && removed
        }
        // The service must refuse to start, not make another key.
        "nokey" => fs::rename("/System/keyring/master.key", "/System/keyring/kept.key") == 0 && fs::write_bytes("/System/keyring/master.key", b"cut").is_ok(),
        "stillnokey" => fs::read_to_vec("/System/keyring/master.key").as_deref() == Ok(b"cut"),
        "kept" => load("old").as_deref() == Ok(b"old") && load("bent").as_deref() == Ok(b"new"),
        "key" => fs::rename("/System/keyring/kept.key", "/System/keyring/master.key") == 0,
        _ => false,
    };
    println!("KEYRING {step} {}", if good { "OK" } else { "BAD" });
}
