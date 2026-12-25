//! Writing, renaming, interruptions and a full share. Part of `smb_guest.rs`.
use super::*;
use fs::vfs::FsError;
use smbfs::{Access, SmbFs};
use std::sync::atomic::Ordering::Relaxed;

const WRITE: Access = Access { read: false, write: true, create: true, truncate: false };
const REPLACE: Access = Access { truncate: true, ..WRITE };

fn work() -> (SmbFs, std::path::PathBuf) {
    let folder = std::path::PathBuf::from(std::env::var("SMB_FIXTURE_WORK").unwrap());
    (SmbFs::connect("//127.0.0.1/work").unwrap(), folder)
}

fn put(client: &mut SmbFs, path: &str, access: Access, offset: u64, data: &[u8]) {
    let (file, _) = client.open(path, access).unwrap();
    assert_eq!(client.write(file, offset, data).unwrap(), data.len());
    client.close(file).unwrap();
}

/// Let this many bytes through, then break the connection.
fn cut_after(bytes: usize) {
    *net::tcp::CUT.lock().unwrap() = Some(bytes);
}

#[test]
#[ignore = "requires local Samba"]
fn files() {
    let (mut client, folder) = work();
    let on_disk = |name: &str| std::fs::read(folder.join(name)).unwrap();
    // These names once had the same number.
    put(&mut client, "/Ab.txt", REPLACE, 0, b"one");
    put(&mut client, "/BA.txt", REPLACE, 0, b"two");
    assert_eq!((on_disk("Ab.txt"), on_disk("BA.txt")), (b"one".to_vec(), b"two".to_vec()));
    put(&mut client, "/Ab.txt", REPLACE, 0, b"1");
    put(&mut client, "/Ab.txt", WRITE, 1, b"23");
    assert_eq!(on_disk("Ab.txt"), b"123");
    client.truncate("/Ab.txt", 2).unwrap();
    assert_eq!(on_disk("Ab.txt"), b"12");

    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(7) >> 5) as u8).collect();
    put(&mut client, "/big", REPLACE, 0, &big);
    assert!(on_disk("big") == big);
    assert!(client.read_all("/big").unwrap() == big);

    let (dir, inside) = ("/Ordner ä😀", "/Ordner ä😀/c");
    client.mkdir(dir).unwrap();
    assert!(matches!(client.mkdir(dir), Err(FsError::AlreadyExists)));
    client.rename("/BA.txt", inside).unwrap();
    assert_eq!(on_disk(&inside[1..]), b"two");
    assert!(matches!(client.delete(dir), Err(FsError::DirectoryNotEmpty)));
    assert!(client.stat(dir).unwrap().directory);
    // A file in the way is replaced. One that is open can be moved.
    let (open, _) = client.open(inside, READ).unwrap();
    client.rename(inside, "/Ab.txt").unwrap();
    assert_eq!(on_disk("Ab.txt"), b"two");
    assert_eq!(client.read(open, 0, &mut [0; 8]).unwrap(), 3);
    client.close(open).unwrap();
    client.delete(dir).unwrap();
    assert!(!folder.join(&dir[1..]).exists());
    assert!(matches!(client.stat("/BA.txt"), Err(FsError::NotFound)));
    for bad in ["/Ab.txt:part", r"/x\y", "/a*"] {
        assert!(matches!(client.open(bad, REPLACE), Err(FsError::InvalidPath)));
    }
    assert!(matches!(client.open("/", WRITE), Err(FsError::IsADirectory)));
    assert!(client.space().unwrap().0 > 0);
    client.disconnect();
    assert!(client.stat("/Ab.txt").is_err());
}

#[test]
#[ignore = "requires local Samba"]
fn interrupted() {
    let (mut client, folder) = work();
    std::fs::write(folder.join("same"), b"0123456789").unwrap();
    std::fs::write(folder.join("other"), b"0123456789").unwrap();
    let (same, _) = client.open("/same", READ).unwrap();
    let (other, _) = client.open("/other", READ).unwrap();
    let (writing, _) = client.open("/half", REPLACE).unwrap();
    let data = vec![7; 1_000_000];
    cut_after(200_000);
    // Some of it, then an error with the next call and when closing.
    let n = client.write(writing, 0, &data).unwrap();
    assert!(n > 0 && n < data.len());
    std::fs::write(folder.join("other"), b"changed").unwrap();
    assert!(client.write(writing, n as u64, &data[n..]).is_err());
    assert!(client.close(writing).is_err());
    let mut buf = [0; 16];
    assert_eq!(client.read(same, 5, &mut buf).unwrap(), 5);
    assert_eq!(&buf[..5], b"56789");
    assert!(client.read(other, 0, &mut buf).is_err());
    // Whoever does not try again is told when closing.
    let (writing, _) = client.open("/half", REPLACE).unwrap();
    cut_after(200_000);
    assert!(client.write(writing, 0, &data).unwrap() < data.len());
    assert!(client.close(writing).is_err());
    // If nothing is lost, nobody notices.
    client.stat("/").unwrap();
    cut_after(0);
    client.mkdir("/new").unwrap();
    assert!(folder.join("new").is_dir());
    client.disconnect();
}

#[test]
#[ignore = "requires local Samba"]
fn ended() {
    let (mut client, folder) = work();
    std::fs::write(folder.join("one"), b"1").unwrap();
    std::fs::write(folder.join("two"), b"22").unwrap();
    let (open, _) = client.open("/kept", REPLACE).unwrap();
    client.write(open, 0, b"kept").unwrap();
    let turn = client.turn();
    assert!(!turn.take());
    assert!(!turn.try_stop());
    net::tcp::END.store(true, Relaxed);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| client.stat("/one").map(|_| ())));
    assert!(caught.is_err());
    // It waited, so threads may be ended now. Nobody gets in meanwhile.
    assert!(turn.try_stop());
    assert!(!turn.try_stop());
    turn.resume();
    assert!(turn.take());
    client.taken_over();
    // The answer for it is skipped. The connection and the open file stay.
    assert_eq!(client.stat("/two").unwrap().size, 2);
    client.write(open, 4, b" too").unwrap();
    client.close(open).unwrap();
    assert_eq!(std::fs::read(folder.join("kept")).unwrap(), b"kept too");
    client.disconnect();
    turn.give();
}

#[test]
#[ignore = "requires local Samba"]
fn full() {
    if std::env::var_os("SMB_FIXTURE_FULL").is_none() {
        eprintln!("skipped, bwrap is missing");
        return;
    }
    let mut client = SmbFs::connect("//127.0.0.1/full").unwrap();
    let (file, _) = client.open("/much", REPLACE).unwrap();
    let data = vec![1; 1_000_000];
    let mut at = 0;
    let error = loop {
        match client.write(file, at, &data) {
            Ok(n) => at += n as u64,
            Err(error) => break error,
        }
        assert!(at < 20_000_000);
    };
    assert!(matches!(error, FsError::NoSpace));
    let _ = client.close(file);
    client.delete("/much").unwrap();
    // Too much at once: whoever does not go on is told when closing.
    let (file, _) = client.open("/much", REPLACE).unwrap();
    assert!(client.write(file, 0, &vec![1; 20_000_000]).unwrap() < 20_000_000);
    assert!(matches!(client.close(file), Err(FsError::NoSpace)));
    client.delete("/much").unwrap();
    client.disconnect();
}
