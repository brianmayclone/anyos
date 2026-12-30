// SPDX-License-Identifier: MIT
//! Volatile, bounded print jobs. Only the RPC envelope supplies the owner.
//! Each job must be committed and explicitly released before dispatch.
use crate::protocol::*;
use alloc::{sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

const MAX_JOBS: usize = 32;
const MAX_USER_JOBS: usize = 8;
const MAX_TOTAL: usize = 32 * 1024 * 1024;
const MAX_USER_BYTES: usize = 16 * 1024 * 1024;

pub struct Document(pub Vec<u8>);
impl Drop for Document {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

/// Set once the owner wants no more of a job. Each job has its own, so ending
/// one never reaches the next.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn asked(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

struct Job {
    id: u32,
    uid: u16,
    text: bool,
    size: usize,
    state: State,
    changed: u32,
    /// The printer still gets the last part of a stopped job.
    stop: Stop,
    document: Document,
}
impl Job {
    fn reserved(&self) -> usize {
        if matches!(self.state, State::Accepted | State::Sent | State::Failed) {
            0
        } else {
            self.size
        }
    }
    fn set(&mut self, state: State, now: u32) {
        self.state = state;
        self.changed = now;
    }
}

pub struct Queue {
    jobs: Vec<Job>,
    next: u32,
    enabled: bool,
    text: bool,
    /// Whether the printer can be denied the rest of a job
    pub stoppable: bool,
}

impl Queue {
    pub fn new(seed: u32, enabled: bool) -> Self {
        Self {
            jobs: Vec::new(),
            next: seed,
            enabled,
            text: false,
            stoppable: false,
        }
    }

    pub fn reconfigure(&mut self, enabled: bool, text: bool) -> bool {
        if self
            .jobs
            .iter()
            .any(|j| matches!(j.state, State::Sending | State::Queued))
        {
            return false;
        }
        self.enabled = enabled;
        self.text = text;
        true
    }
    pub fn uploading(&self) -> bool {
        self.jobs.iter().any(|j| j.state == State::Receiving)
    }
    pub fn expire(&mut self, now: u32) {
        self.jobs.retain(|job| {
            let ttl = match job.state {
                State::Receiving => 60_000,
                State::Held => 15 * 60_000,
                State::Accepted | State::Sent | State::Failed => 60_000,
                State::Queued | State::Sending => return true,
            };
            now.wrapping_sub(job.changed) < ttl
        });
    }

    pub fn handle(&mut self, uid: u16, msg: &[u8], now: u32) -> Vec<u8> {
        self.expire(now);
        if msg == [LIST] {
            let mut response = vec![0];
            for job in self.jobs.iter().filter(|j| j.uid == uid) {
                response.extend_from_slice(&job.id.to_le_bytes());
                response.extend_from_slice(&(job.size as u32).to_le_bytes());
                response.push(job.state as u8);
            }
            return response;
        }
        if msg.len() < 5 || msg.len() > MAX_REQUEST || (msg[0] != APPEND && msg.len() != 5) {
            return vec![ERROR];
        }
        let n = u32::from_le_bytes(msg[1..5].try_into().unwrap());
        if matches!(msg[0], BEGIN | BEGIN_TEXT) {
            let text = msg[0] == BEGIN_TEXT;
            let size = n as usize;
            let valid = if text { 1..=TEXT_LIMIT } else { 10..=LIMIT };
            if !valid.contains(&size) {
                return vec![ERROR];
            }
            let mine = self.jobs.iter().filter(|j| j.uid == uid);
            if self.jobs.len() >= MAX_JOBS
                || mine.clone().count() >= MAX_USER_JOBS
                || self.jobs.iter().map(Job::reserved).sum::<usize>() + size > MAX_TOTAL
                || mine.map(Job::reserved).sum::<usize>() + size > MAX_USER_BYTES
            {
                return vec![BUSY];
            }
            let mut bytes = Vec::new();
            if bytes.try_reserve_exact(size).is_err() {
                return vec![BUSY];
            }
            loop {
                self.next = self.next.wrapping_add(1);
                if self.next != 0 && !self.jobs.iter().any(|j| j.id == self.next) {
                    break;
                }
            }
            self.jobs.push(Job {
                id: self.next,
                uid,
                text,
                size,
                state: State::Receiving,
                changed: now,
                stop: Stop::default(),
                document: Document(bytes),
            });
            let mut response = vec![0];
            response.extend_from_slice(&self.next.to_le_bytes());
            return response;
        }
        let Some(i) = self.jobs.iter().position(|j| j.id == n && j.uid == uid) else {
            return vec![UNKNOWN];
        };
        let j = &mut self.jobs[i];
        match msg[0] {
            APPEND if j.state == State::Receiving => {
                if msg.len() == 5 || msg.len() - 5 > j.size - j.document.0.len() {
                    return vec![ERROR];
                }
                j.document.0.extend_from_slice(&msg[5..]);
                j.changed = now;
            }
            COMMIT if j.state == State::Receiving => {
                let pdf = &j.document.0;
                // Lightweight format gate only. No untrusted PDF is rendered
                // or opened as a file by the privileged spooler.
                if pdf.len() != j.size
                    || (if j.text {
                        !crate::driver::valid_text(pdf)
                    } else {
                        !pdf.starts_with(b"%PDF-") || !pdf.trim_ascii_end().ends_with(b"%%EOF")
                    })
                {
                    return vec![ERROR];
                }
                j.set(State::Held, now);
            }
            CANCEL if j.state != State::Sending => {
                self.jobs.remove(i);
            }
            CANCEL if self.stoppable => j.stop.0.store(true, Ordering::Release),
            RELEASE if j.state == State::Held => {
                if !self.enabled {
                    return vec![NO_QUEUE];
                }
                if self.text != j.text {
                    return vec![MISMATCH];
                }
                j.set(State::Queued, now);
                // Dispatch FIFO follows release order.
                let released = self.jobs.remove(i);
                self.jobs.push(released);
            }
            _ => return vec![WRONG_STATE],
        }
        vec![0]
    }

    pub fn start(&mut self, now: u32) -> Option<(u32, Document, Stop)> {
        if self.jobs.iter().any(|j| j.state == State::Sending) {
            return None;
        }
        let j = self.jobs.iter_mut().find(|j| j.state == State::Queued)?;
        j.set(State::Sending, now);
        Some((
            j.id,
            Document(core::mem::take(&mut j.document.0)),
            j.stop.clone(),
        ))
    }

    pub fn finish(&mut self, id: u32, sent: bool, confirmed: bool, now: u32) {
        if let Some(j) = self
            .jobs
            .iter_mut()
            .find(|j| j.id == id && j.state == State::Sending && !j.stop.asked())
        {
            j.set(
                if !sent {
                    State::Failed
                } else if confirmed {
                    State::Accepted
                } else {
                    State::Sent
                },
                now,
            );
        }
        self.jobs.retain(|j| !j.stop.asked());
    }
}
