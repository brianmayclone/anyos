//! Tests the servers of an account beside the window, so the window stays
//! alive while a server is slow or the system asks about its certificate.

use alloc::boxed::Box;
use alloc::string::String;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::storage::account::Account;

const IDLE: u32 = 0;
const RUNNING: u32 = 1;
const DONE: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(IDLE);

struct Task {
    account: Account,
    result: Result<(), String>,
}
/// The window owns it while `STATE` is not `RUNNING`, the worker otherwise.
static mut TASK: Option<Task> = None;

fn task() -> &'static mut Option<Task> {
    unsafe { &mut *core::ptr::addr_of_mut!(TASK) }
}

/// Calls `done` in the window thread. `false` while another test runs.
pub fn start(account: Account, done: impl FnOnce(Account, Result<(), String>) + 'static) -> bool {
    if STATE.load(Ordering::Acquire) != IDLE {
        return false;
    }
    crate::trust::ask_again();
    *task() = Some(Task { account, result: Err(String::new()) });
    STATE.store(RUNNING, Ordering::Release);
    if anyos_std::process::Thread::spawn_with_stack(work, 512 * 1024, "mail-test")
        .map(core::mem::forget)
        .is_err()
    {
        STATE.store(IDLE, Ordering::Release);
        return false;
    }
    let mut done = Some(Box::new(done));
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let own = timer.clone();
    timer.set(libanyui_client::set_timer(100, move || {
        if STATE.load(Ordering::Acquire) != DONE {
            return;
        }
        libanyui_client::kill_timer(own.get());
        let finished = task().take();
        STATE.store(IDLE, Ordering::Release);
        if let (Some(task), Some(done)) = (finished, done.take()) {
            done(task.account, task.result);
        }
    }));
    true
}

fn work() {
    if let Some(task) = task() {
        task.result = crate::test_account_settings(&task.account);
    }
    STATE.store(DONE, Ordering::Release);
}
