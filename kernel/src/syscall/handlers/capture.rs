// SPDX-License-Identifier: MIT
//! Session-scoped recording. CAP_AUDIO permits a request, never consent.
//! The compositor binds its own trusted audiomon child for the current
//! desktop. A request can only be approved by that exact thread and PD.
use super::{helpers::copy_to_user_bytes, is_compositor, sys_desktop_session, sys_uptime_ms};
use crate::{drivers::audio::hda::input, sync::spinlock::Spinlock, task::scheduler};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    tid: u32,
    pd: u64,
}

struct Request {
    owner: Identity,
    id: u32,
    name: [u8; 32],
    active: bool,
    updated: u32,
}

struct Capture {
    session: u32,
    broker: Option<Identity>,
    next_id: u32,
    request: Option<Request>,
}

impl Capture {
    fn revoke(&mut self) {
        if self.request.take().is_some_and(|r| r.active) {
            input::stop();
        }
    }
    fn reset(&mut self) {
        self.revoke();
        self.broker = None;
        self.session = 0;
    }
}

static STATE: Spinlock<Capture> = Spinlock::new(Capture {
    session: 0,
    broker: None,
    next_id: 0,
    request: None,
});

pub(crate) fn logout() {
    STATE.lock().reset();
}

pub(crate) fn exit(tid: u32) {
    let mut state = STATE.lock();
    if state.broker.is_some_and(|b| b.tid == tid) {
        state.reset();
    } else if state.request.as_ref().is_some_and(|r| r.owner.tid == tid) {
        state.revoke();
    }
}

pub(crate) fn control(cmd: u32, arg: u64, value: u32) -> u32 {
    run(cmd, arg, value).unwrap_or(u32::MAX)
}

fn run(cmd: u32, arg: u64, value: u32) -> Option<u32> {
    let session = sys_desktop_session(0);
    if session == 0 || session as u16 != scheduler::current_thread_uid() {
        return None;
    }
    if cmd == 16 {
        if !is_compositor() {
            return None;
        }
        let tid = u32::try_from(arg).ok()?;
        let pd = scheduler::thread_page_directory(tid)?.as_u64();
        let mut state = STATE.lock();
        state.reset();
        state.broker = Some(Identity { tid, pd });
        state.session = session;
        return Some(0);
    }
    let caller = Identity {
        tid: scheduler::current_tid(),
        pd: scheduler::current_thread_page_directory()?.as_u64(),
    };
    let name = if cmd == 11 {
        scheduler::current_thread_name()
    } else {
        [0; 32]
    };
    let now = sys_uptime_ms();
    let mut state = STATE.lock();
    if state.session != session {
        return None;
    }
    let broker = state.broker?;
    if state
        .request
        .as_ref()
        .is_some_and(|r| now.wrapping_sub(r.updated) > if r.active { 5000 } else { 30000 })
    {
        state.revoke();
    }
    if cmd == 11 {
        if state.request.is_some() || !input::available() || caller == broker {
            return None;
        }
        state.next_id = state.next_id.wrapping_add(1).max(1);
        state.request = Some(Request {
            owner: caller,
            id: state.next_id,
            name,
            active: false,
            updated: now,
        });
        return Some(0);
    }
    let r = state.request.as_mut()?;
    match cmd {
        12 if caller == r.owner && value >= 4 => {
            if !r.active {
                return Some(0);
            }
            let mut buf = [0u8; 4096];
            let n = match input::read(&mut buf[..(value as usize).min(4096)], now) {
                Some(n) => n,
                None => {
                    state.revoke();
                    return None;
                }
            };
            r.updated = now;
            drop(state);
            if n > 0 && !copy_to_user_bytes(arg, &buf[..n], 4096) {
                return None;
            }
            Some(n as u32)
        }
        13 if caller == r.owner => {
            state.revoke();
            Some(0)
        }
        14 if caller == broker && value == 40 => {
            let mut buf = [0; 40];
            buf[..4].copy_from_slice(&r.id.to_le_bytes());
            buf[4..8].copy_from_slice(&r.owner.tid.to_le_bytes());
            buf[8..].copy_from_slice(&r.name);
            let mode = if r.active { 2 } else { 1 };
            drop(state);
            copy_to_user_bytes(arg, &buf, 40).then_some(mode)
        }
        15 if caller == broker && arg == r.id as u64 => {
            if value == 0 {
                state.revoke();
                return Some(0);
            }
            if value != 1 || r.active {
                return None;
            }
            if input::start(now).is_none() {
                state.revoke();
                return None;
            }
            r.active = true;
            r.updated = now;
            Some(0)
        }
        _ => None,
    }
}
