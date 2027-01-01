// SPDX-License-Identifier: MIT
//! Host driver domains shared by the system and interface registry fixtures.
pub(super) fn thread_number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! { static TID: u64 = NEXT.fetch_add(1, Ordering::Relaxed); }
    TID.with(|n| *n)
}

use super::interfaces::Interface;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, MutexGuard,
};

#[derive(Default)]
pub struct Entries<T>(Mutex<T>);
impl<T> Entries<T> {
    pub fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap()
    }
}

#[derive(Default)]
pub struct Domain {
    pub bugchecks: Entries<super::bugcheck::Table>,
    pub interfaces: Entries<Vec<Interface>>,
    pub registrations: Entries<super::notifications::Table>,
    pub notifications: Entries<super::pnp::Notifications>,
    pub stopped: AtomicBool,
}

impl Domain {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        super::bugcheck::end(self);
        self.registrations.lock().end();
        super::pnp::end(self);
        self.interfaces.lock().clear();
    }
    pub fn dead(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

thread_local! {
    pub static LEVEL: Cell<u8> = const { Cell::new(0) };
    pub static ON_WAIT: Cell<Option<std::sync::mpsc::Sender<bool>>> = const { Cell::new(None) };
    pub static CURRENT: RefCell<Option<Arc<Domain>>> = RefCell::new(Some(Arc::default()));
}

pub fn irql() -> u8 {
    LEVEL.get()
}
pub fn wait(_: Option<u64>, mut ready: impl FnMut() -> bool) -> bool {
    if let Some(resume) = ON_WAIT.take() {
        let blocked = !ready();
        super::pnp::end(&domain().unwrap());
        resume.send(blocked && !ready()).unwrap();
    }
    let start = std::time::Instant::now();
    while !ready() {
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now();
    }
    true
}
pub fn domain() -> Option<Arc<Domain>> {
    CURRENT.with_borrow(Clone::clone)
}
