//! Run tests/rdp_pair.sh on Linux. Both peers use their production TLS engines.
extern crate alloc;
#[path = "../apps/rdpclient/src/credssp/mod.rs"]
#[allow(dead_code)]
mod credssp;
#[path = "../system/daemons/rdpd/src/protocol.rs"]
mod server;
#[path = "../apps/rdpclient/src/wire.rs"]
mod wire;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

extern "C" {
    fn rdp_identity(seed: *const u8, pin: *mut u8) -> i32;
    fn rdp_tls_start(sock: *mut std::ffi::c_void, seed: *const u8) -> i32;
    fn rdp_tls_write(p: *const u8, n: usize) -> i32;
    fn rdp_tls_read(p: *mut u8, n: usize) -> i32;
    fn rdp_tls_clear();
    fn client_start(sock: *mut std::ffi::c_void, seed: *const u8) -> i32;
    fn client_write(p: *const u8, n: usize) -> i32;
    fn client_read(p: *mut u8, n: usize) -> i32;
    fn client_clear();
}
#[no_mangle]
unsafe extern "C" fn rdp_recv(s: *mut UnixStream, p: *mut u8, n: usize) -> i32 {
    (*s).read(std::slice::from_raw_parts_mut(p, n))
        .ok()
        .filter(|x| *x > 0)
        .map_or(-1, |x| x as i32)
}
#[no_mangle]
unsafe extern "C" fn rdp_send(s: *mut UnixStream, p: *const u8, n: usize) -> i32 {
    (*s).write(std::slice::from_raw_parts(p, n))
        .map_or(-1, |x| x as i32)
}
#[no_mangle]
unsafe extern "C" fn client_recv(s: *mut UnixStream, p: *mut u8, n: usize) -> i32 {
    rdp_recv(s, p, n)
}
#[no_mangle]
unsafe extern "C" fn client_send(s: *mut UnixStream, p: *const u8, n: usize) -> i32 {
    rdp_send(s, p, n)
}
fn seed() -> [u8; 48] {
    let mut b = [0; 48];
    std::fs::File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut b)
        .unwrap();
    b
}
struct Peer(UnixStream, bool, [u8; 32]);
static EXPECTED: std::sync::Mutex<[u8; 32]> = std::sync::Mutex::new([0; 32]);
#[no_mangle]
unsafe extern "C" fn client_trust(_: *mut UnixStream, p: *const [u8; 32]) -> i32 {
    (*EXPECTED.lock().unwrap() == *p) as i32
}
impl server::Link for Peer {
    fn start_tls(&mut self) -> bool {
        self.1 =
            unsafe { rdp_tls_start((&mut self.0 as *mut UnixStream).cast(), seed().as_ptr()) == 1 };
        self.1
    }
    fn read_exact(&mut self, p: &mut [u8]) -> bool {
        if self.1 {
            unsafe { rdp_tls_read(p.as_mut_ptr(), p.len()) == 1 }
        } else {
            self.0.read_exact(p).is_ok()
        }
    }
    fn write_all(&mut self, p: &[u8]) -> bool {
        if self.1 {
            unsafe { rdp_tls_write(p.as_ptr(), p.len()) == 1 }
        } else {
            self.0.write_all(p).is_ok()
        }
    }
}
impl wire::Link for Peer {
    fn secure(&mut self) -> wire::Result<()> {
        *EXPECTED.lock().unwrap() = self.2;
        self.1 =
            unsafe { client_start((&mut self.0 as *mut UnixStream).cast(), seed().as_ptr()) == 1 };
        self.1.then_some(()).ok_or("pin")
    }
    fn send(&mut self, p: &[u8]) -> wire::Result<()> {
        if self.1 {
            unsafe { client_write(p.as_ptr(), p.len()) == 1 }
        } else {
            self.0.write_all(p).is_ok()
        }
        .then_some(())
        .ok_or("write")
    }
    fn read(&mut self, p: &mut [u8]) -> wire::Result<()> {
        if self.1 {
            unsafe { client_read(p.as_mut_ptr(), p.len()) == 1 }
        } else {
            self.0.read_exact(p).is_ok()
        }
        .then_some(())
        .ok_or("read")
    }
}

#[test]
fn pinned_pair() {
    for wrong in [true, false] {
        let (a, b) = UnixStream::pair().unwrap();
        for s in [&a, &b] {
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        }
        let mut pin = [0; 32];
        assert_eq!(
            unsafe { rdp_identity(seed().as_ptr(), pin.as_mut_ptr()) },
            1
        );
        pin[0] ^= wrong as u8;
        let thread = std::thread::spawn(move || {
            let mut io = Peer(a, false, [0; 32]);
            let result = server::Session::accept(&mut io, 13, 7, |u, p| {
                assert!(!wrong);
                u == "Test" && p == "über"
            });
            if wrong {
                assert!(result.is_err());
                return;
            }
            let mut session = result.unwrap();
            let pixels: Vec<_> = (0..91).collect();
            session
                .send_bitmap(&mut io, &pixels, 13, 2, 1, 7, 4)
                .unwrap();
            let mut events = vec![];
            session.read_input(&mut io, |e| events.push(e)).unwrap();
            assert_eq!(
                events,
                [server::Input::Mouse {
                    x: 8,
                    y: 4,
                    flags: 0x1000
                }]
            );
        });
        let mut io = Peer(b, false, pin);
        let result = wire::connect(&mut io, "Test", "über");
        if wrong {
            assert_eq!(result, Err("pin"));
        } else {
            let (channels, w, h) = result.unwrap();
            assert_eq!((w, h), (13, 7));
            let mut px = [0; 91];
            wire::update(&channels, &mut io, 13, &mut px).unwrap();
            for (i, p) in px.iter().enumerate() {
                assert_eq!(
                    *p,
                    if (2..9).contains(&(i % 13)) && (1..5).contains(&(i / 13)) {
                        0xff000000 | i as u32
                    } else {
                        0
                    }
                );
            }
            wire::input(&channels, &mut io, [0x8001, 0x1000, 8, 4]).unwrap();
        }
        drop(io);
        thread.join().unwrap();
        unsafe {
            client_clear();
            rdp_tls_clear();
        }
    }
}

#[test]
fn nla_requirement_stops_before_credentials() {
    struct Nla;
    impl wire::Link for Nla {
        fn send(&mut self, p: &[u8]) -> wire::Result<()> {
            assert_eq!(p.len(), 19);
            Ok(())
        }
        fn read(&mut self, p: &mut [u8]) -> wire::Result<()> {
            p.copy_from_slice(&[3, 0, 0, 19, 14, 208, 0, 0, 0, 0, 0, 3, 0, 8, 0, 5, 0, 0, 0]);
            Ok(())
        }
        fn secure(&mut self) -> wire::Result<()> {
            panic!()
        }
    }
    assert!(wire::connect(&mut Nla, "user", "test")
        .unwrap_err()
        .contains("CredSSP"));
}

#[test]
fn kerberos_refuses_tls_only_before_submitting_credentials() {
    struct TlsOnly;
    impl wire::Link for TlsOnly {
        fn send(&mut self, p: &[u8]) -> wire::Result<()> {
            assert_eq!(p.len(), 19);
            Ok(())
        }
        fn read(&mut self, p: &mut [u8]) -> wire::Result<()> {
            p.copy_from_slice(&[3, 0, 0, 19, 14, 208, 0, 0, 0, 0, 0, 2, 0, 8, 0, 1, 0, 0, 0]);
            Ok(())
        }
        fn secure(&mut self) -> wire::Result<()> {
            panic!("must stop before TLS-only authentication")
        }
    }
    assert!(wire::connect(&mut TlsOnly, "user@example.org", "test")
        .unwrap_err()
        .contains("Kerberos"));
}
