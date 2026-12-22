//! Single LDAPS bind at a time. Network operations stay off the UI thread.
use crate::directory::{self, Profile, Transport};
use alloc::{boxed::Box, string::String, vec::Vec};
use anyos_std::process;
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering::*},
};

#[path = "ldap_tls.rs"]
mod tls;
fn authenticate(p: &Profile, pass: &[u8]) -> Option<()> {
    let mut socket = tls::connect(p.host,p.pin,10000)?;
    directory::verify(&mut *socket, p, pass)
}

struct Job {
    uid: u16,
    name: String,
    pass: Vec<u8>,
}
impl Drop for Job {
    fn drop(&mut self) {
        directory::wipe(&mut self.pass)
    }
}
static NEXT: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
static SUCCESS: AtomicBool = AtomicBool::new(false);
fn worker() {
    let ptr = NEXT.swap(ptr::null_mut(), AcqRel);
    if ptr.is_null() {
        return;
    }
    let job = unsafe { Box::from_raw(ptr) };
    let mut config = [0; 4096];
    let Some(line) = process::directory_profile(job.uid, &mut config) else {
        return;
    };
    let Some(p) = Profile::parse(line, &job.name) else {
        return;
    };
    if authenticate(&p, &job.pass).is_some() {
        let mut current = [0; 4096];
        if process::directory_profile(job.uid, &mut current) == Some(line) {
            SUCCESS.store(true, Release);
        }
    }
}
pub struct Pending {
    thread: process::Thread,
    uid: u16,
}
impl Pending {
    pub fn begin(uid: u16, name: &str, password: &[u8]) -> Option<Self> {
        SUCCESS.store(false, Release);
        let job = Box::new(Job {
            uid,
            name: String::from(name),
            pass: password.to_vec(),
        });
        NEXT.store(Box::into_raw(job), Release);
        match process::Thread::spawn_with_stack(worker, 256 * 1024, "LDAPS") {
            Ok(thread) => Some(Self { thread, uid }),
            Err(_) => {
                unsafe { drop(Box::from_raw(NEXT.swap(ptr::null_mut(), AcqRel))) };
                None
            }
        }
    }
    pub fn poll(&mut self) -> Option<bool> {
        self.thread.try_join()?;
        Some(
            SUCCESS.swap(false, AcqRel)
                && (process::getuid() == self.uid || process::set_identity(self.uid) == 0)
                && process::getuid() == self.uid,
        )
    }
}
