//! Test the native join protocol with a disposable Samba AD directory.
extern crate alloc;
#[path = "../system/compositor/settings/src/domain.rs"]
mod domain;
mod test_tls {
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
    pub struct Socket(TcpStream, [u8; 32]);
    #[no_mangle]
    unsafe extern "C" fn client_recv(s: *mut Socket, p: *mut u8, n: usize) -> i32 {
        (*s).0
            .read(core::slice::from_raw_parts_mut(p, n))
            .ok()
            .filter(|n| *n > 0)
            .map_or(-1, |n| n as i32)
    }
    #[no_mangle]
    unsafe extern "C" fn client_send(s: *mut Socket, p: *const u8, n: usize) -> i32 {
        (*s).0
            .write(core::slice::from_raw_parts(p, n))
            .map_or(-1, |n| n as i32)
    }
    #[no_mangle]
    unsafe extern "C" fn client_trust(s: *const Socket, pin: *const [u8; 32]) -> i32 {
        ((*s).1 == *pin) as i32
    }

    impl Drop for Socket {
        fn drop(&mut self) {
            unsafe { client_clear() }
        }
    }
    impl crate::domain::wire::Transport for Socket {
        fn read(&mut self, out: &mut [u8]) -> Option<()> {
            (unsafe { client_read(out.as_mut_ptr(), out.len()) } == 1).then_some(())
        }
        fn send(&mut self, data: &[u8]) -> Option<()> {
            (unsafe { client_write(data.as_ptr(), data.len()) } == 1).then_some(())
        }
    }
    pub fn connect(host: &str, pin: [u8; 32], _: u32) -> Option<Box<Socket>> {
        let mut s = Box::new(Socket(TcpStream::connect((host, 636)).ok()?, pin));
        s.0.set_read_timeout(Some(std::time::Duration::from_secs(8)))
            .ok()?;
        let mut seed = [0; 48];
        std::fs::File::open("/dev/urandom")
            .ok()?
            .read_exact(&mut seed)
            .ok()?;
        (unsafe { client_start((&mut *s as *mut Socket).cast(), seed.as_ptr()) } == 1).then_some(s)
    }

    #[test]
    #[ignore = "requires tests/directory_ad.sh --join"]
    fn enterprise_trust() {
        extern "C" {
            fn directory_probe(
                socket: *mut core::ffi::c_void,
                seed: *const u8,
                name: *const u8,
                ca: *const u8,
                size: usize,
                days: u32,
                seconds: u32,
                pin: *mut u8,
            ) -> i32;
        }
        let ca = std::fs::read("ca.der").unwrap();
        let expected = std::fs::read_to_string("pin").unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let check = |hostname: &str, ca: &[u8], when: u64| {
            let mut s = Box::new(Socket(
                TcpStream::connect(("127.0.0.1", 636)).unwrap(),
                [0; 32],
            ));
            s.0.set_read_timeout(Some(std::time::Duration::from_secs(8)))
                .unwrap();
            let mut seed = [0; 48];
            std::fs::File::open("/dev/urandom")
                .unwrap()
                .read_exact(&mut seed)
                .unwrap();
            let mut pin = [0; 32];
            let name = std::ffi::CString::new(hostname).unwrap();
            let verified = unsafe {
                directory_probe(
                    (&mut *s as *mut Socket).cast(),
                    seed.as_ptr(),
                    name.as_ptr().cast(),
                    ca.as_ptr(),
                    ca.len(),
                    719528 + (when / 86400) as u32,
                    (when % 86400) as u32,
                    pin.as_mut_ptr(),
                )
            };
            if verified == 1 {
                let hex = pin.iter().map(|b| format!("{b:02x}")).collect::<String>();
                assert_eq!(hex, expected.trim());
            }
            verified == 1
        };
        assert!(check("dc.lab.test", &ca, now));
        assert!(!check("wrong.lab.test", &ca, now));
        assert!(!check("dc.lab.test", &ca, 0));
        assert!(!check("dc.lab.test", &ca[..20], now));
    }
}
