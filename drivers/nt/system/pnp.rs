// SPDX-License-Identifier: MIT
//! Device interface notifications within one driver domain. Registering
//! and switching an interface both lock interfaces before notifications.
//! The dispatcher holds neither lock while calling the driver.
use super::{
    context::{self, Domain},
    thread_number, INVALID, NO_MEMORY, OK, UNSUPPORTED,
};
use alloc::{collections::VecDeque, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

const PROFILE_CHANGE: u32 = 1;
const INTERFACE_CHANGE: u32 = 2;
const TARGET_CHANGE: u32 = 3;
const INCLUDE_EXISTING: u32 = 1;
const MAX_REGISTRATIONS: usize = 128;
const MAX_CHANGES: usize = 256;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
struct Listener {
    id: u64,
    /// None for what never happens here
    class: Option<[u8; 16]>,
    callback: u64,
    argument: u64,
}

struct Change {
    class: [u8; 16],
    name: Vec<u16>,
    arrived: bool,
    recipients: Vec<u64>,
}

#[derive(Default)]
pub(crate) struct Notifications {
    closed: bool,
    listeners: Vec<Listener>,
    pending: VecDeque<Change>,
    dispatching: bool,
    // Registration and thread. A callback can give up the driver gate.
    active: Option<(u64, u64)>,
}

pub(crate) fn end(domain: &Domain) {
    let old = {
        let mut state = domain.notifications.lock();
        let old = core::mem::take(&mut *state);
        state.closed = true;
        // An Ex caller may already be waiting while this invocation
        // is outside the driver gate. Only its return ends that wait.
        state.active = old.active;
        old
    };
    drop(old);
}

// DEVICE_INTERFACE_CHANGE_NOTIFICATION and UNICODE_STRING on Win64.
#[repr(C)]
struct Event {
    version: u16,
    size: u16,
    event: [u8; 16],
    class: [u8; 16],
    reserved: u32,
    link: *mut Link,
}
#[repr(C)]
struct Link {
    length: u16,
    capacity: u16,
    reserved: u32,
    buffer: *mut u16,
}

unsafe fn notify(listener: Listener, change: &Change) {
    // Each recipient gets its own counted string and terminator.
    let mut name = change.name.clone();
    let length = (name.len() * 2) as u16;
    name.push(0);
    let mut link = Link {
        length,
        capacity: length + 2,
        reserved: 0,
        buffer: name.as_mut_ptr(),
    };
    // GUID_DEVICE_INTERFACE_ARRIVAL / GUID_DEVICE_INTERFACE_REMOVAL
    let mut event = Event {
        version: 1,
        size: core::mem::size_of::<Event>() as u16,
        event: [
            if change.arrived { 4 } else { 5 },
            0x40,
            0x3a,
            0xcb,
            0xf0,
            0x46,
            0xd0,
            0x11,
            0xb0,
            0x8f,
            0,
            0x60,
            0x97,
            0x13,
            0x05,
            0x3f,
        ],
        class: change.class,
        reserved: 0,
        link: &mut link,
    };
    let run: unsafe extern "win64" fn(*mut Event, u64) -> u32 = core::mem::transmute(listener.callback);
    run(&mut event, listener.argument);
}

// Serialize nested changes. Recheck every ID immediately before delivery:
// a previous recipient may have removed it and freed its context.
pub(super) unsafe fn dispatch(domain: &Domain) {
    let tid = thread_number();
    {
        let mut state = domain.notifications.lock();
        if state.dispatching || state.closed || state.pending.is_empty() {
            return;
        }
        state.dispatching = true;
    }
    loop {
        let change = {
            let mut state = domain.notifications.lock();
            let Some(change) = state.pending.pop_front() else {
                state.dispatching = false;
                return;
            };
            change
        };
        for &id in &change.recipients {
            let listener = {
                let mut state = domain.notifications.lock();
                if state.closed || domain.dead() {
                    return;
                }
                let Some(listener) = state.listeners.iter().find(|l| l.id == id).copied() else {
                    continue;
                };
                state.active = Some((id, tid));
                listener
            };
            notify(listener, &change);
            domain.notifications.lock().active = None;
        }
    }
}

/// As in Windows a thread of the system tells of a change. The one that made it may hold
/// a lock that the callback takes.
pub(super) unsafe extern "win64" fn deliver(_: u64) {
    if let Some(ref domain) = context::domain() {
        dispatch(domain);
    }
}

/// Called with the interface table locked, before committing the change.
pub(super) fn enqueue(domain: &Domain, class: [u8; 16], name: &[u16], arrived: bool) -> Result<(), u32> {
    let mut state = domain.notifications.lock();
    if state.closed || domain.dead() {
        return Err(INVALID);
    }
    let recipients: Vec<_> = state
        .listeners
        .iter()
        .filter(|l| l.class == Some(class))
        .map(|l| l.id)
        .collect();
    if !recipients.is_empty() {
        if state.pending.len() >= MAX_CHANGES {
            return Err(NO_MEMORY);
        }
        state.pending.push_back(Change {
            class,
            name: name.to_vec(),
            arrived,
            recipients,
        });
    }
    Ok(())
}

pub(super) unsafe extern "win64" fn register(
    category: u32,
    flags: u32,
    data: *const u8,
    driver: u64,
    callback: u64,
    argument: u64,
    out: *mut u64,
) -> u32 {
    // There are no docks, and no device goes away while its driver runs. Who asks for
    // that is registered and never called.
    let calls = match category {
        INTERFACE_CHANGE => true,
        PROFILE_CHANGE | TARGET_CHANGE => false,
        _ => return UNSUPPORTED,
    };
    if flags & !INCLUDE_EXISTING != 0
        || (calls && data.is_null())
        || driver == 0
        || callback == 0
        || out.is_null()
        || context::irql() != 0
    {
        return INVALID;
    }
    let Some(ref domain) = context::domain() else {
        return INVALID;
    };
    let class = if calls { data.cast::<[u8; 16]>().read_unaligned() } else { [0; 16] };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let entries = domain.interfaces.lock();
        let mut state = domain.notifications.lock();
        if state.closed || domain.dead() {
            return INVALID;
        }
        if state.listeners.len() >= MAX_REGISTRATIONS {
            return NO_MEMORY;
        }
        if calls && flags & INCLUDE_EXISTING != 0 {
            let current = entries.iter().filter_map(|e| e.active_name(class));
            if current.clone().count() + state.pending.len() > MAX_CHANGES {
                return NO_MEMORY;
            }
            for name in current {
                state.pending.push_back(Change {
                    class,
                    name: name.to_vec(),
                    arrived: true,
                    recipients: alloc::vec![id],
                });
            }
        }
        state.listeners.push(Listener {
            id,
            class: calls.then_some(class),
            callback,
            argument,
        });
    }
    out.write_unaligned(id);
    dispatch(domain);
    OK
}

fn remove(id: u64, wait: bool) -> u32 {
    let Some(domain) = context::domain() else {
        return INVALID;
    };
    if context::irql() != 0 {
        return INVALID;
    }
    let tid = thread_number();
    {
        let mut state = domain.notifications.lock();
        let Some(index) = state.listeners.iter().position(|l| l.id == id) else {
            return INVALID;
        };
        state.listeners.remove(index);
    }
    if wait {
        context::wait(
            None,
            || !matches!(domain.notifications.lock().active, Some((token, owner)) if token == id && owner != tid),
        );
    }
    OK
}

pub(super) extern "win64" fn unregister(id: u64) -> u32 {
    remove(id, false)
}

pub(super) extern "win64" fn unregister_ex(id: u64) -> u32 {
    remove(id, true)
}
