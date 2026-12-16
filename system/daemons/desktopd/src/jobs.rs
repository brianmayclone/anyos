//! One background transfer at a time. UI and ConfD calls stay on the
//! window thread. The worker only owns names and filesystem buffers.
use super::transfers;
use alloc::{boxed::Box, string::String, vec::Vec};
use anyos_std::process::Thread;
use core::sync::atomic::{AtomicPtr, Ordering};

struct Job {
    sources: Vec<String>,
    dir: String,
    copied: Vec<String>,
}
static PENDING: AtomicPtr<Job> = AtomicPtr::new(core::ptr::null_mut());
fn work() {
    let ptr = PENDING.load(Ordering::Acquire);
    // SAFETY: start publishes the Box before spawning. poll reclaims it
    // only after the worker exits. No UI code reads it while running.
    let job = unsafe { &mut *ptr };
    for src in &job.sources {
        if let Some(dst) = transfers::copy_to(src, &job.dir) {
            job.copied.push(dst);
        }
    }
    // Publish the completed result before the UI thread reclaims the box.
    PENDING.store(ptr, Ordering::Release);
}

pub struct Transfer(Thread);
impl Transfer {
    pub fn start(sources: Vec<String>, dir: String) -> Option<Self> {
        let job = Box::into_raw(Box::new(Job {
            sources,
            dir,
            copied: Vec::new(),
        }));
        if PENDING
            .compare_exchange(
                core::ptr::null_mut(),
                job,
                Ordering::Release,
                Ordering::Relaxed,
            )
            .is_err()
        {
            unsafe { drop(Box::from_raw(job)) };
            return None;
        }
        match Thread::spawn_with_stack(work, 512 * 1024, "Desktop Copy") {
            Ok(thread) => Some(Self(thread)),
            Err(_) => {
                let ptr = PENDING.swap(core::ptr::null_mut(), Ordering::Acquire);
                unsafe { drop(Box::from_raw(ptr)) };
                None
            }
        }
    }
    pub fn poll(&mut self) -> Option<(Vec<String>, bool)> {
        self.0.try_join()?;
        let ptr = PENDING.swap(core::ptr::null_mut(), Ordering::Acquire);
        if ptr.is_null() {
            return None;
        }
        let job = unsafe { Box::from_raw(ptr) };
        let success = job.sources.len() == job.copied.len();
        Some((job.copied, success))
    }
}
