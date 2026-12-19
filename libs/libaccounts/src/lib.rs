//! Native Internet Accounts. Only the broker can read the stored grants.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::process;
const APP: &str = "/System/Accounts.app/Accounts";
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Service {
    Mail = 1,
    Calendar = 2,
    Contacts = 4,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub email: String,
}
pub fn manage() {
    let tid = process::spawn(APP, "");
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}
const ERROR: &str = "Internet Accounts unavailable";
pub fn list(service: Service) -> Result<Vec<Account>, String> {
    let body = call(1, &[service as u8])?;
    body.lines()
        .map(|line| {
            let (id, email) = line.split_once('\t').ok_or(ERROR)?;
            Ok(Account {
                id: id.into(),
                email: email.into(),
            })
        })
        .collect()
}
pub fn access_token(id: &str, service: Service) -> Result<String, String> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ERROR.into());
    }
    call(1, format!("{}{}", service as u8 as char, id).as_bytes())
}
fn rpc(op: u32, ticket: u32, data: &[u8]) -> u32 {
    libsyscall::syscall4(
        714,
        op as u64,
        ticket as u64,
        data.as_ptr() as u64,
        data.len() as u64,
    ) as u32
}
fn read(op: u32, ticket: u32, buf: &mut [u8]) -> u32 {
    libsyscall::syscall4(
        714,
        op as u64,
        ticket as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    ) as u32
}
#[doc(hidden)]
pub fn call(op: u32, data: &[u8]) -> Result<String, String> {
    let key = rpc(op, 0, data);
    if key == 0 || key == u32::MAX {
        return Err(ERROR.into());
    }
    if op == 1 {
        let tid = process::spawn(APP, "Accounts --broker");
        if tid == 0 || tid == u32::MAX {
            rpc(5, key, &[]);
            return Err(ERROR.into());
        }
        process::detach(tid);
    }
    let mut buf = vec![0; 65540];
    let start = anyos_std::sys::uptime_ms();
    while anyos_std::sys::uptime_ms().wrapping_sub(start) < if op == 2 { 3000 } else { 60000 } {
        let n = read(4, key, &mut buf);
        if n == u32::MAX {
            break;
        }
        if n > 0 {
            let s = core::str::from_utf8(&buf[..n as usize]).map_err(|_| ERROR)?;
            return s
                .strip_prefix('+')
                .map(String::from)
                .ok_or_else(|| String::from("Account unavailable or permission withdrawn"));
        }
        process::sleep(5);
    }
    rpc(5, key, &[]);
    Err(ERROR.into())
}
/// Requests begin with a kernel-assigned ticket and UID. The kernel chooses
/// which endpoint the current process may serve.
#[doc(hidden)]
pub fn serve(buf: &mut [u8], handler: impl FnOnce(u16, &[u8]) -> Option<String>) -> bool {
    let n = read(3, 0, buf) as usize;
    if n < 7 || n > buf.len() {
        return false;
    }
    let ticket = u32::from_le_bytes(buf[..4].try_into().unwrap());
    let uid = u16::from_le_bytes(buf[4..6].try_into().unwrap());
    let mut response = handler(uid, &buf[6..n])
        .map(|s| format!("+{}", s))
        .unwrap_or_else(|| "-".into());
    rpc(6, ticket, response.as_bytes());
    unsafe { response.as_mut_vec().fill(0) }
    buf[..n].fill(0);
    true
}
