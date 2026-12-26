// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! One window of the settings per user. A second start hands the page it was
//! asked for to the open window, brings that to the front and ends.

use core::sync::atomic::{AtomicU32, Ordering};

use anyos_std::{ipc, process, sys};
use libanyui_client as ui;

use crate::types::BuiltinId;

const CHANNEL: &str = "settings.open";
/// Page, user, subscription for the answer
const OPEN: u32 = 1;
/// Process that shows the page
const TAKEN: u32 = 2;
/// The start did not name a page.
const ANY_PAGE: u32 = u32::MAX;
/// The open window answers from its own thread, also while a page is loading.
const ANSWER_MS: u32 = 80;
/// Name of that thread. No start waits for an answer unless there is one.
const THREAD: &str = "settings-open";

static OWNER: AtomicU32 = AtomicU32::new(0);

/// True if an open window took over. Any program can send on the channel, so
/// it carries nothing but the number of a page.
pub fn hand_over(page: Option<BuiltinId>) -> bool {
    if !answered() {
        return false;
    }
    let channel = ipc::evt_chan_create(CHANNEL);
    let answers = ipc::evt_chan_subscribe(channel, TAKEN);
    let page = page.map_or(ANY_PAGE, |page| page as u32);
    ipc::evt_chan_emit(channel, &[OPEN, page, process::getuid() as u32, answers, 0]);
    let mut event = [0; 5];
    ipc::evt_chan_wait(channel, answers, ANSWER_MS);
    let taken = ipc::evt_chan_poll(channel, answers, &mut event) && event[0] == TAKEN;
    ipc::evt_chan_unsubscribe(channel, answers);
    if taken {
        ui::focus_by_tid(event[1]);
    }
    taken
}

/// Whether some window may answer. Its user is only known from the answer.
fn answered() -> bool {
    const ENDED: u8 = 3;
    let Some(threads) = sys::threads() else { return true };
    threads.chunks_exact(sys::THREAD_RECORD).any(|row| {
        let name = &row[8..32];
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        row[5] < ENDED && &name[..end] == THREAD.as_bytes()
    })
}

/// Answer later starts from now on. Call it once the window is complete.
pub fn listen() {
    OWNER.store(process::getpid(), Ordering::Release);
    // Without the thread a second start opens its own window.
    if let Ok(thread) = process::Thread::spawn_with_stack(answer, 64 * 1024, THREAD) {
        thread.detach();
    }
}

/// The window closes: the next start needs a new one.
pub fn stop() {
    OWNER.store(0, Ordering::Release);
}

fn answer() {
    let channel = ipc::evt_chan_create(CHANNEL);
    let requests = ipc::evt_chan_subscribe(channel, OPEN);
    let user = process::getuid() as u32;
    loop {
        ipc::evt_chan_wait(channel, requests, u32::MAX);
        let mut event = [0; 5];
        while ipc::evt_chan_poll(channel, requests, &mut event) {
            let owner = OWNER.load(Ordering::Acquire);
            if owner == 0 {
                ipc::evt_chan_unsubscribe(channel, requests);
                return;
            }
            if event[0] != OPEN || event[2] != user {
                continue;
            }
            ipc::evt_chan_emit_to(channel, event[3], &[TAKEN, owner, 0, 0, 0]);
            if event[1] != ANY_PAGE {
                ui::marshal_dispatch(show, event[1] as u64);
            }
        }
    }
}

extern "C" fn show(page: u64) {
    if let Some(id) = crate::app().pages.iter().map(|page| page.id).find(|id| *id as u64 == page) {
        crate::open_page(id);
    }
}
