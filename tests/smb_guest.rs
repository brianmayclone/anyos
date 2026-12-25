//! Exercise the real kernel SMB2 wire implementation against an isolated
//! loopback server. Only the TCP transport and filesystem types are adapted.
#![allow(dead_code)]
extern crate alloc;
#[macro_export]
macro_rules! serial_verbose_println { ($($arg:tt)*) => { eprintln!($($arg)*) }; }
mod net {
    pub mod types {
        pub struct Ipv4Addr(pub [u8; 4]);
    }
    pub mod tcp {
        pub mod util {
            pub fn own_by_descriptor(_: u32) {}
        }
        use std::{
            io::{Read, Write},
            net::TcpStream,
            sync::Mutex,
            time::Duration,
        };
        static STREAM: Mutex<Option<TcpStream>> = Mutex::new(None);
        /// What a busy server says before it answers.
        static INTERIM: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        fn interim(request: &[u8]) -> Vec<u8> {
            let mut message = vec![0, 0, 0, 73];
            message.extend_from_slice(&request[4..68]);
            message[4 + 8..4 + 12].copy_from_slice(&0x103u32.to_le_bytes());
            message[4 + 16..4 + 20].copy_from_slice(&3u32.to_le_bytes());
            message[4 + 48..4 + 64].fill(0);
            message.extend_from_slice(&[9, 0, 0, 0, 0, 0, 0, 0, 0]);
            message
        }
        pub fn connect(ip: super::types::Ipv4Addr, port: u16, _: u32) -> u32 {
            assert_eq!(ip.0, [127, 0, 0, 1]);
            assert_eq!(port, 445);
            let s = TcpStream::connect("127.0.0.1:15445").unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            *STREAM.lock().unwrap() = Some(s);
            1
        }
        pub fn recv(_: u32, b: &mut [u8], _: u32) -> u32 {
            let n = b.len().min(3);
            let mut first = INTERIM.lock().unwrap();
            if !first.is_empty() {
                let n = n.min(first.len());
                b[..n].copy_from_slice(&first[..n]);
                first.drain(..n);
                return n as u32;
            }
            STREAM
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .read(&mut b[..n])
                .unwrap() as u32
        }
        pub fn send(_: u32, b: &[u8], _: u32) -> u32 {
            // Reading takes longer than everything else.
            if b[4 + 12..4 + 14] == [8, 0] {
                *INTERIM.lock().unwrap() = interim(b);
            }
            STREAM
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .write_all(b)
                .unwrap();
            b.len() as u32
        }
        pub fn close(_: u32) -> u32 {
            STREAM.lock().unwrap().take();
            0
        }
    }
}
mod fs {
    pub mod file {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum FileType {
            Directory,
            Regular,
        }
        pub struct DirEntry {
            pub dos_attrs: u8,
            pub name: String,
            pub file_type: FileType,
            pub size: u64,
            pub is_symlink: bool,
            pub uid: u16,
            pub gid: u16,
            pub mode: u16,
            pub mtime: u32,
        }
    }
    pub mod vfs {
        #[derive(Debug)]
        pub enum FsError {
            AlreadyExists,
            InvalidPath,
            IoError,
            NotFound,
            PermissionDenied,
        }
    }
}
#[path = "../kernel/src/fs/smbfs.rs"]
mod smbfs;
#[path = "../system/compositor/finder/src/unc.rs"]
mod unc;
#[test]
#[ignore = "requires local Samba guest fixtures on 127.0.0.1:15445"]
fn guest() {
    let mut client = smbfs::SmbFs::connect("//127.0.0.1/public").unwrap();
    assert!(matches!(
        client.signed_referral("127.0.0.1", "public", "/link"),
        Err(fs::vfs::FsError::PermissionDenied)
    ));
    let dir = client.lookup("/").unwrap();
    assert!(client
        .read_dir(dir.0)
        .unwrap()
        .iter()
        .any(|entry| entry.name == "hello.txt"));
    let file = client.lookup("/hello.txt").unwrap();
    let mut buf = [0; 32];
    let n = client.read_file(file.0, 0, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"ok\n");
    client.disconnect();
    let q = unc::Share::parse("//127.0.0.1/dfs/link/hello.txt").unwrap();
    let data = smbfs::SmbFs::dfs([127, 0, 0, 1], &q.request()).unwrap();
    let targets = q.referrals(&data).unwrap();
    assert_eq!(
        targets,
        [unc::Share::parse("//127.0.0.1/public/hello.txt").unwrap()]
    );
}
mod task {
    pub mod scheduler {
        use std::sync::atomic::{AtomicU16, Ordering};
        pub static UID: AtomicU16 = AtomicU16::new(23);
        pub fn current_thread_uid() -> u16 {
            UID.load(Ordering::Relaxed)
        }
    }
}
#[path="../kernel/src/crypto/hmac.rs"] pub mod hmac_kernel;
#[path="../kernel/src/crypto/sha1.rs"] pub mod sha1_kernel;
#[path="../kernel/src/crypto/sha256.rs"] pub mod sha256_kernel;
mod crypto {
    pub use crate::{hmac_kernel as hmac,sha1_kernel as sha1,sha256_kernel as sha256};
    pub mod random {
        pub fn fill_from_rng(buf: &mut [u8]) -> usize {
            use std::io::Read;
            std::fs::File::open("/dev/urandom")
                .unwrap()
                .read_exact(buf)
                .unwrap();
            buf.len()
        }
    }
}
#[test]
#[ignore = "requires local Samba"]
fn signed() {
    let pass = std::fs::read_to_string(std::env::var("SMB_FIXTURE_PASS").unwrap()).unwrap();
    let user = std::env::var("SMB_FIXTURE_USER").unwrap();
    let account = smbfs::Account {
        host: "127.0.0.1",
        domain: "WORKGROUP",
        user: &user,
        password: pass.trim(),
    };
    let mut client = smbfs::SmbFs::connect_as("//127.0.0.1/private", Some(account)).unwrap();
    assert!(client.visible_to(23));
    assert!(!client.visible_to(24));
    let file = client.lookup("/hello.txt").unwrap();
    task::scheduler::UID.store(24, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        client.lookup("/"),
        Err(fs::vfs::FsError::PermissionDenied)
    ));
    assert!(matches!(
        client.read_file(file.0, 0, &mut [0; 16]),
        Err(fs::vfs::FsError::PermissionDenied)
    ));
    assert!(matches!(
        client.write_file(file.0, 0, b"x"),
        Err(fs::vfs::FsError::PermissionDenied)
    ));
    task::scheduler::UID.store(23, std::sync::atomic::Ordering::Relaxed);
    let mut buf = [0; 32];
    let n = client.read_file(file.0, 0, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"ok\n");
    client.disconnect();
}

#[test]
#[ignore = "requires local Samba"]
fn signed_dfs() {
    let pass = std::fs::read_to_string(std::env::var("SMB_FIXTURE_PASS").unwrap()).unwrap();
    let user = std::env::var("SMB_FIXTURE_USER").unwrap();
    let account = smbfs::Account {
        host: "127.0.0.1",
        domain: "WORKGROUP",
        user: &user,
        password: pass.trim(),
    };
    let q = unc::Share::parse("//127.0.0.1/namespace/private_link/hello.txt").unwrap();
    let mut client = smbfs::SmbFs::connect_as("//127.0.0.1/namespace", Some(account)).unwrap();
    assert!(client.signed_referral(&q.host, &q.share, "/local").unwrap().is_none());
    let data = client.signed_referral(&q.host, &q.share, &q.suffix).unwrap().unwrap();
    client.disconnect();
    assert_eq!(
        q.referrals(&data).unwrap(),
        [unc::Share::parse("//127.0.0.1/private/hello.txt").unwrap()]
    );
}
