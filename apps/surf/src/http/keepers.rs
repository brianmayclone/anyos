// SPDX-License-Identifier: MIT
//! Which thread an open connection belongs to.
//!
//! The system closes the connections of a thread when it ends, and gives
//! their numbers to new ones. A connection may therefore only wait for its
//! next request while its thread stays. The network workers do that, see
//! `retire`. Connections of other threads are closed after their request.

use super::*;
use core::sync::atomic::AtomicU32;

/// Connection number and the network worker that opened it.
/// Protected by GLOBAL_POOL_LOCK.
static mut OWNERS: Vec<(u32, u32)> = Vec::new();
/// Network workers that stay as long as their connections. Same lock.
static mut KEEPERS: Vec<u32> = Vec::new();
/// Requests on their way in any thread. They may use a connection of another.
static ACTIVE: AtomicU32 = AtomicU32::new(0);

/// Lives as long as a request.
pub(super) struct Active(());

impl Active {
    pub(super) fn new() -> Self {
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The calling thread will end only through `retire`.
pub(crate) fn enlist() {
    let thread = anyos_std::process::getpid();
    acquire_global_pool();
    // SAFETY: the lock is held.
    unsafe { (*core::ptr::addr_of_mut!(KEEPERS)).push(thread) };
    release_global_pool();
}

/// Whether the calling worker may end now. If so, none of its connections is
/// left. Connections that waited too long or ended are closed first.
pub(crate) fn retire() -> bool {
    let thread = anyos_std::process::getpid();
    let now = anyos_std::sys::uptime_ms();
    acquire_global_pool();
    // SAFETY: the lock is held. A request takes its connection under the same
    // lock after it became active.
    let (done, ended) = unsafe {
        let owners = &mut *core::ptr::addr_of_mut!(OWNERS);
        let pool = (*core::ptr::addr_of_mut!(GLOBAL_CONN_POOL)).get_or_insert_with(Vec::new);
        let own = |entry: &PoolEntry| owners.contains(&(entry.sock, thread));
        let mut ended = Vec::new();
        let mut at = 0;
        while at < pool.len() {
            let old = now.wrapping_sub(pool[at].idle_since_ms) > MAX_POOL_IDLE_MS;
            if own(&pool[at]) && (old || !pool[at].is_quiet()) {
                ended.push(pool.remove(at));
            } else {
                at += 1;
            }
        }
        let done = ACTIVE.load(Ordering::SeqCst) == 0 && !transfers_open() && !pool.iter().any(own);
        if done {
            owners.retain(|&(_, owner)| owner != thread);
            (*core::ptr::addr_of_mut!(KEEPERS)).retain(|&keeper| keeper != thread);
        }
        (done, ended)
    };
    release_global_pool();
    for entry in ended {
        close_conn(entry.sock, entry.tls_handle);
    }
    done
}

/// Note a new connection of the calling thread.
pub(super) fn opened(sock: u32) {
    let thread = anyos_std::process::getpid();
    acquire_global_pool();
    // SAFETY: the lock is held.
    unsafe {
        let owners = &mut *core::ptr::addr_of_mut!(OWNERS);
        // The number may have belonged to a connection closed since.
        owners.retain(|&(known, _)| known != sock);
        if (*core::ptr::addr_of!(KEEPERS)).contains(&thread) {
            owners.push((sock, thread));
        }
    }
    release_global_pool();
}

/// Whether the connection outlasts the request. The caller holds the lock.
pub(super) unsafe fn is_kept(sock: u32) -> bool {
    (*core::ptr::addr_of!(OWNERS)).iter().any(|&(known, _)| known == sock)
}
