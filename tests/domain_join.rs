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
    fn drop(&mut self){unsafe{client_clear()}}
}
impl crate::domain::wire::Transport for Socket {
    fn read(&mut self, out:&mut [u8])->Option<()>{
        (unsafe{client_read(out.as_mut_ptr(),out.len())}==1).then_some(())
    }
    fn send(&mut self,data:&[u8])->Option<()>{
        (unsafe{client_write(data.as_ptr(),data.len())}==1).then_some(())
    }
}
pub fn connect(host:&str,pin:[u8;32],_:u32)->Option<Box<Socket>>{
    let mut s=Box::new(Socket(TcpStream::connect((host,636)).ok()?,pin));
    s.0.set_read_timeout(Some(std::time::Duration::from_secs(8))).ok()?;
    let mut seed=[0;48];
    std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut seed).ok()?;
    (unsafe{client_start((&mut *s as *mut Socket).cast(),seed.as_ptr())}==1).then_some(s)
}
}
