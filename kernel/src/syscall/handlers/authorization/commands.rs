// SPDX-License-Identifier: MIT
//! The question whether a foreign program may start commands of anyOS, see
//! `task::commands`. The answer needs no password.
use super::*;
use crate::task::commands::Starter;
use alloc::{sync::Arc, vec::Vec};

/// The programs that a question is open for, by its number. Taken after the queue.
static STARTED: Spinlock<Vec<(u32, Arc<Starter>)>> = Spinlock::new(Vec::new());

/// The start of a program with its arguments, for the desktop: "NAME\0ARGUMENTS\0\0\0"
/// as `elevation::shown`. Without it nobody can agree.
pub(super) fn shown(request: &Request, ptr: u64) -> u32 {
    let Some(starter) = starter(request.id) else { return 0 };
    let name = request.subject.split(|&b| b == b'\n' || b == 0).next().unwrap_or(&[]);
    let mut text = name.to_vec();
    text.push(0);
    text.extend_from_slice(starter.started().as_bytes());
    text.extend_from_slice(&[0; 3]);
    if copy_to_user_bytes(ptr, &text, elevation::SHOWN) { text.len() as u32 } else { 0 }
}

pub(super) fn starter(id: u32) -> Option<Arc<Starter>> {
    STARTED.lock().iter().find(|(open, _)| *open == id).map(|(_, starter)| Arc::clone(starter))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answer {
    Waiting,
    Once,
    Running,
    Always,
    No,
}

/// Asks the user of `session` whether the program `start` may start commands.
/// Later calls tell how it stands. The question goes when its thread does.
pub(crate) fn ask_commands(start: u64, uid: u16, session: u32, always: bool, question: &str, starter: &Arc<Starter>) -> Answer {
    let Some(owner) = commands_owner(uid, session) else { return Answer::No };
    let mut subject = NO_SUBJECT;
    let mut end = question.len().min(subject.len() - 1);
    while !question.is_char_boundary(end) {
        end -= 1;
    }
    subject[..end].copy_from_slice(&question.as_bytes()[..end]);
    let mut about = [0; 32];
    about[..8].copy_from_slice(&start.to_le_bytes());
    let now = monotonic_ms();
    let mut q = QUEUE.lock();
    for slot in &mut q.slots {
        let Some(r) = slot else { continue };
        if !r.live(session, now) {
            *slot = None;
        } else if r.owner == owner && r.action == COMMANDS {
            // An ended program had the same numbers.
            if r.about[..8] != about[..8] {
                *slot = None;
                continue;
            }
            let answer = match r.state {
                WAIT => return Answer::Waiting,
                ALLOWED if r.about[8] == 2 && always => Answer::Always,
                ALLOWED if r.about[8] == 3 => Answer::Running,
                ALLOWED => Answer::Once,
                _ => Answer::No,
            };
            *slot = None;
            return answer;
        }
    }
    let state = enqueue(&mut q, owner, COMMANDS, always as u32, subject, about);
    if state == WAIT {
        let mut texts = STARTED.lock();
        texts.retain(|(id, _)| q.slots.iter().flatten().any(|r| r.id == *id));
        texts.push((q.sequence, Arc::clone(starter)));
    }
    match state {
        WAIT | BUSY => Answer::Waiting,
        _ => Answer::No,
    }
}

/// Another process of the same program has the answer already.
pub(crate) fn forget_commands(uid: u16, session: u32) {
    let Some(owner) = commands_owner(uid, session) else { return };
    for slot in &mut QUEUE.lock().slots {
        if slot.is_some_and(|r| r.owner == owner && r.action == COMMANDS) {
            *slot = None;
        }
    }
}

fn commands_owner(uid: u16, session: u32) -> Option<Owner> {
    let address_space = scheduler::current_thread_page_directory()?.as_u64();
    Some(Owner { tid: scheduler::current_tid(), address_space, uid, session })
}
