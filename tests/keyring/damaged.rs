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

/// Damaged files that the service keeps beside this one.
fn kept(path: &str) -> Vec<String> {
    let mut all = Vec::new();
    records(path.rsplit_once('/').unwrap().0, &mut all);
    all.retain(|path| path.contains("/.damaged-"));
    all
}

/// The service is there, but it knows nothing and takes nothing.
fn locked() -> bool {
    let failed = Err(Error::Failed);
    Keyring::connect().is_ok_and(|mut k| k.state() == failed && k.store("bent", b"x") == failed) && load("old") == Err(Error::Failed)
}

const ALL: [&str; 6] = ["old", "bent", "short", "empty", "folder", "gone"];
const KEY: &str = "/System/keyring/master.key";
const SAVED: &str = "/System/keyring/kept.key";

fn main() {
    let mut raw = [0u8; 64];
    let step = anyos_std::process::args(&mut raw).trim();
    // Some steps run while the service is stopped.
    let keyring = Keyring::connect();
    let good = match step {
        // With the service of the version before.
        "prepare" => keyring.is_ok_and(|mut keyring| ALL.iter().all(|n| keyring.store(n, n.as_bytes()).is_ok())),
        "old" => keyring.is_ok_and(|mut k| k.state().is_ok()) && ALL.iter().all(|n| load(n).as_deref() == Ok(n.as_bytes())),
        "damaged" => {
            let mut keyring = keyring.expect("no keyring");
            let (bent, folder) = (file("bent"), file("folder"));
            let mut record = fs::read_to_vec(&bent).unwrap();
            *record.last_mut().unwrap() ^= 1;
            fs::write_bytes(&bent, &record).unwrap();
            fs::write_bytes(&file("short"), b"\x01cut").unwrap();
            fs::truncate(&file("empty"));
            fs::unlink(&file("gone"));
            // The service treats a folder like a file that the disk does not give.
            fs::unlink(&folder);
            fs::mkdir(&folder);
            // With something in it, so that it cannot be deleted either.
            fs::write_bytes(&format!("{folder}/x"), b"x").unwrap();
            let states = ["old", "bent", "short", "empty", "folder", "gone", "never"].map(|n| load(n).err());
            println!("{:?}", states);
            let (damaged, missing) = (Some(Error::Damaged), Some(Error::NotFound));
            let told = states == [None, damaged, damaged, damaged, Some(Error::Failed), missing, missing];
            let refused = keyring.store("folder", b"new") == Err(Error::Failed) && keyring.delete("folder") == Err(Error::Failed);
            fs::unlink(&format!("{folder}/x"));
            fs::unlink(&folder);
            // Whoever knows the secret may write it again. The damaged one stays.
            let again = kept(&bent).is_empty() && keyring.store("bent", b"new").is_ok() && load("bent").as_deref() == Ok(b"new");
            let aside = kept(&bent).iter().any(|path| fs::read_to_vec(path).as_deref() == Ok(&record[..]));
            // Removing one leaves nothing, not even of the damaged one.
            let before = kept(&bent).len();
            let removed = keyring.store("short", b"new").is_ok() && kept(&bent).len() == before + 1
                && keyring.delete("short").is_ok() && kept(&bent).len() == before
                && load("short") == Err(Error::NotFound) && keyring.delete("never").is_ok();
            println!("told {told} refused {refused} again {again} aside {aside} removed {removed}");
            told && refused && again && aside && removed
        }
        // Without power, a part of a new file can be left.
        "names" => {
            let mut keyring = keyring.expect("no keyring");
            let old = file("old");
            let folder = old.rsplit_once('/').unwrap().0;
            fs::write_bytes(&format!("{folder}/.new"), b"part").unwrap();
            let few = keyring.store("n/1", b"1").is_ok() && keyring.names("n/").as_deref() == Ok(&[String::from("1")]) && keyring.delete("n/1").is_ok();
            // "OK" and 1297 times a tab and 100 letters are the most that fits into 128 KiB.
            let path = |n: usize| format!("{folder}/{}", hex(&format!("n/{n:0>100}")));
            (0..1297).for_each(|n| fs::write_bytes(&path(n), b"").unwrap());
            let full = keyring.names("n/").map(|names| (names.len(), names.iter().all(|n| n.len() == 100)));
            fs::write_bytes(&path(1297), b"").unwrap();
            let more = keyring.names("n/").err();
            (0..1298).for_each(|n| { fs::unlink(&path(n)); });
            println!("few {few} full {full:?} more {more:?}");
            few && full == Ok((1297, true)) && more == Some(Error::Failed) && keyring.names("n/").as_deref() == Ok(&[]) && load("old").is_ok()
        }
        // Programs that ask for a lot and do not read it, or only a little.
        "readers" => {
            let mut keyring = keyring.expect("no keyring");
            let old = file("old");
            let folder = old.rsplit_once('/').unwrap().0;
            let path = |n: usize| format!("{folder}/{}", hex(&format!("n/{n:0>100}")));
            (0..1290).for_each(|n| fs::write_bytes(&path(n), b"").unwrap());
            let long = |reply: &str| {
                let answer = anyos_std::ipc::pipe_create(reply);
                let service = anyos_std::ipc::pipe_open("keyringd");
                let line = format!("{}\t{reply}\tNAMES\tn/\n", anyos_std::process::getpid());
                (0..6).for_each(|_| { anyos_std::ipc::pipe_write(service, line.as_bytes()); });
                answer
            };
            let timed = |keyring: &mut Keyring| {
                let begin = anyos_std::sys::uptime_ms();
                let good = keyring.load("old").as_deref() == Ok(b"old");
                (good, anyos_std::sys::uptime_ms().wrapping_sub(begin))
            };
            let tid = anyos_std::process::getpid();
            let deaf = long(&format!("keyring-{tid}-900"));
            let first = timed(&mut keyring);
            let slow = long(&format!("keyring-{tid}-901"));
            // A few bytes make room, but not enough for an answer.
            let (mut most, mut good) = (0, true);
            for _ in 0..20 {
                anyos_std::ipc::pipe_read(slow, &mut [0; 1]);
                let (fine, time) = timed(&mut keyring);
                good &= fine;
                most = most.max(time);
            }
            anyos_std::ipc::pipe_close(deaf);
            anyos_std::ipc::pipe_close(slow);
            (0..1290).for_each(|n| { fs::unlink(&path(n)); });
            println!("first {first:?} slow {good} {most}");
            // Six long lists have to be read from the disk before the first one.
            first.0 && good && first.1 < 4000 && most < 4000
        }
        // A damaged list trusts nobody, but there is an answer.
        "servers" => {
            let folder = "/System/keyring/0/tls.trust";
            fs::mkdir(folder);
            fs::write_bytes(&format!("{folder}/{}", hex("authorities")), b"\x01cut").unwrap();
            keyring.is_ok_and(|mut k| k.authorities() == Ok(Vec::new()))
        }
        "nokey" => fs::rename(KEY, SAVED) == 0 && fs::write_bytes(KEY, b"cut").is_ok(),
        "stillnokey" => locked() && fs::read_to_vec(KEY).as_deref() == Ok(b"cut"),
        // The service tries again every five seconds.
        "missing" => {
            fs::unlink(KEY);
            anyos_std::process::sleep(7000);
            locked() && fs::read_to_vec(KEY).is_err()
        }
        "key" => {
            let back = fs::rename(SAVED, KEY) == 0;
            anyos_std::process::sleep(7000);
            back && load("old").as_deref() == Ok(b"old") && load("bent").as_deref() == Ok(b"new")
        }
        _ => false,
    };
    println!("KEYRING {step} {}", if good { "OK" } else { "BAD" });
}
