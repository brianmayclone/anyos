//! What a child needs of the runtime. It has only the thread that forks, so a
//! lock that another one held in that moment would stay locked in it. Before
//! children start a program they close and copy descriptors, map memory, look
//! for functions and may use ports. The thread that forks holds the locks of
//! all that meanwhile. The C library takes care of its own.
//!
//! `arm64` does the same for the translator. These come before that: a thread
//! that loads a library runs translated code and must be able to finish.
use super::{exception, kqueue, port, proc, pthread, zones};
use std::mem::{zeroed, MaybeUninit};
use std::time::{Duration, Instant};

/// Something that holds a lock until it goes.
pub trait Lock {}
impl<T> Lock for std::sync::MutexGuard<'static, T> {}
pub type Held = Box<dyn Lock>;

/// A handler of a signal that makes a child may have stopped its own thread
/// while that held a lock. Then the child has to do without.
const PATIENCE: Duration = Duration::from_secs(2);

/// Threads take several of these in orders of their own, so nobody waits for
/// one of them while holding another.
fn all() -> Option<Vec<Held>> {
    let mut held = Vec::with_capacity(16);
    // Metal first: to give memory back it needs some of the others.
    port::try_hold(&mut held)?;
    held.push(kqueue::try_hold()?);
    held.push(crate::dyld::try_hold()?);
    pthread::try_hold(&mut held)?;
    exception::try_hold(&mut held)?;
    zones::try_hold(&mut held)?;
    proc::try_hold(&mut held)?;
    Some(held)
}

struct Fork {
    held: Vec<Held>,
    mask: libc::sigset_t,
}
/// Of the thread that forks. The C library lets only one do that at a time.
static mut FORK: Option<Fork> = None;

/// Call this after `arm64::activate`, what is registered last runs first.
pub fn init() {
    unsafe { libc::pthread_atfork(Some(before), Some(after), Some(after)) };
}

extern "C" fn before() {
    unsafe {
        // The handler of a signal may need one of them as well.
        let (mut signals, mut mask) = (zeroed(), MaybeUninit::uninit());
        libc::sigfillset(&mut signals);
        libc::pthread_sigmask(libc::SIG_BLOCK, &signals, mask.as_mut_ptr());
        let (start, mut tries) = (Instant::now(), 0);
        let held = loop {
            if let Some(held) = all() {
                break held;
            }
            if start.elapsed() > PATIENCE {
                break Vec::new();
            }
            tries += 1;
            if tries < 50 { std::thread::yield_now() } else { std::thread::sleep(Duration::from_micros(20)) }
        };
        FORK = Some(Fork { held, mask: mask.assume_init() });
    }
}

#[allow(static_mut_refs)]
extern "C" fn after() {
    unsafe {
        let Some(Fork { held, mask }) = FORK.take() else { return };
        drop(held);
        libc::pthread_sigmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut());
    }
}

/// `None` while another thread holds it.
pub fn try_hold<T>(lock: &'static std::sync::Mutex<T>) -> Option<Held> {
    use std::sync::TryLockError::*;
    match lock.try_lock() {
        Ok(guard) => Some(Box::new(guard)),
        Err(Poisoned(e)) => Some(Box::new(e.into_inner())),
        Err(WouldBlock) => None,
    }
}
