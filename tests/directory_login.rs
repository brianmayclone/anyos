//! Exercise the real protocol and TLS implementation against a private slapd.
extern crate alloc;
#[path = "../system/compositor/login/src/directory.rs"]
mod directory;
use directory::{Profile, Transport};
use std::{
    io::{Read, Write},
    net::TcpStream,
};

extern "C" {
    fn client_start(socket: *mut core::ffi::c_void, seed: *const u8) -> i32;
    fn client_read(buf: *mut u8, len: usize) -> i32;
    fn client_write(buf: *const u8, len: usize) -> i32;
    fn client_clear();
}
struct Connection(TcpStream, [u8; 32]);
#[no_mangle]
unsafe extern "C" fn client_recv(s: *mut Connection, p: *mut u8, n: usize) -> i32 {
    (*s).0
        .read(core::slice::from_raw_parts_mut(p, n))
        .ok()
        .filter(|n| *n > 0)
        .map_or(-1, |n| n as i32)
}
#[no_mangle]
unsafe extern "C" fn client_send(s: *mut Connection, p: *const u8, n: usize) -> i32 {
    (*s).0
        .write(core::slice::from_raw_parts(p, n))
        .map_or(-1, |n| n as i32)
}
#[no_mangle]
unsafe extern "C" fn client_trust(s: *const Connection, pin: *const [u8; 32]) -> i32 {
    ((*s).1 == *pin) as i32
}
impl Transport for Connection {
    fn read(&mut self, out: &mut [u8]) -> Option<()> {
        (unsafe { client_read(out.as_mut_ptr(), out.len()) } == 1).then_some(())
    }
    fn send(&mut self, data: &[u8]) -> Option<()> {
        (unsafe { client_write(data.as_ptr(), data.len()) } == 1).then_some(())
    }
}
fn check(line: &str, password: &[u8]) -> bool {
    check_port(line, password, 16636)
}
fn check_port(line: &str, password: &[u8], port: u16) -> bool {
    let p = Profile::parse(line, "alice@lab.test").unwrap();
    let mut c = Connection(TcpStream::connect((p.host, port)).unwrap(), p.pin);
    c.0.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut seed = [0; 48];
    std::fs::File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut seed)
        .unwrap();
    let started = unsafe { client_start((&mut c as *mut Connection).cast(), seed.as_ptr()) } == 1;
    let ok = started && directory::verify(&mut c, &p, password).is_some();
    unsafe { client_clear() };
    ok
}
#[test]
fn private_directory() {
    let config = std::fs::read_to_string("profile").unwrap();
    let mut pass = std::fs::read("pass").unwrap();
    assert!(check(&config, &pass));
    assert!(!check(&config.replace("cn=allowed", "cn=denied"), &pass));
    let p = Profile::parse(&config, "alice@lab.test").unwrap();
    let guid = config.split('|').nth(5).unwrap();
    assert!(!check(
        &config.replace(guid, "00000000-0000-0000-0000-000000000000"),
        &pass
    ));
    assert!(!check(
        &config.replace(config.split('|').nth(2).unwrap(), &"0".repeat(64)),
        &pass
    ));
    assert!(!check(&config, b""));
    assert!(!check(&config, b"incorrect"));
    assert!(Profile::parse(&config, "bob@lab.test").is_none());
    assert!(Profile::parse(&config.replace("ldap|", "ad|"), "alice@lab.test").is_none());
    assert_eq!(p.host, "127.0.0.1");
    directory::wipe(&mut pass);
}

#[test]
#[ignore = "requires an isolated Samba AD controller"]
fn private_ad() {
    let line = std::fs::read_to_string("profile").unwrap();
    let mut pass = std::fs::read("pass").unwrap();
    let policy = format!("{}|logonHours", line.trim_end());
    let mode = std::env::var("AD_TEST_MODE").unwrap();
    assert!(matches!(mode.as_str(), "missing" | "allowed" | "closed"));
    let managed = |text: &str| {
        let mut fields = text.trim_end().split('|').collect::<Vec<_>>();
        fields[6] = "@tokenGroups";
        fields.join("|")
    };
    assert_eq!(check_port(&managed(&line), &pass, 636), mode != "closed");
    assert_eq!(check_port(&managed(&policy), &pass, 636), mode == "allowed");
    if mode != "closed" {
        assert!(check_port(&line, &pass, 636), "base AD bind and search");
    }
    assert_eq!(
        check_port(&policy, &pass, 636),
        mode == "allowed",
        "AD hours"
    );
    if mode == "allowed" {
        for (case, expected) in [
            ("group", true),
            ("user", true),
            ("conflict", false),
            ("empty", false),
            ("everyone", true),
            ("interactive", true),
            ("authenticated", true),
            ("excluded", false),
        ] {
            let imported = std::fs::read_to_string(case).unwrap();
            assert_eq!(check_port(&imported, &pass, 636), expected, "{case}");
            assert_eq!(
                check_port(&managed(&imported), &pass, 636),
                expected,
                "managed {case}"
            );
        }
        assert!(!check_port(
            &policy.replace("CN=allowed,", "CN=denied,"),
            &pass,
            636
        ));
        let guid = line.split('|').nth(5).unwrap();
        assert!(!check_port(
            &policy.replace(guid, &"0".repeat(32)),
            &pass,
            636
        ));
    }
    directory::wipe(&mut pass);
}
