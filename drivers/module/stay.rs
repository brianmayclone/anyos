//! Drivers that stay after a visit of Remote Driver Assistance: how they are
//! listed, and which of them load after the computer stopped unexpectedly.
//!
//! The kernel cannot tell the next start why it stopped, and a power cut looks
//! the same. So one time is forgiven. The second time in a row blocks the driver
//! that was added last, the third all that were on trial. Only a start that
//! has proved itself forgets that.
use super::trial::{self, Entry, State};
use alloc::{format, string::String, vec::Vec};

const STOPS: &str = "stops ";

/// In the order in which they were added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub list: Vec<Entry>,
    /// Starts in a row that ended unexpectedly with drivers on trial
    pub stops: u32,
}

impl Kept {
    pub fn parse(text: &str) -> Self {
        let stops = text.lines().find_map(|l| l.strip_prefix(STOPS)?.parse().ok()).unwrap_or(0);
        Self { list: trial::parse(text), stops }
    }

    pub fn text(&self) -> String {
        format!("{STOPS}{}\n{}", self.stops, trial::text(&self.list))
    }

    /// Judges the last start. True if something changed.
    pub fn after_start(&mut self) -> bool {
        let tried: Vec<usize> = (0..self.list.len()).filter(|&i| self.list[i].state == State::Trial).collect();
        let Some(&newest) = tried.last() else { return false };
        self.stops = self.stops.saturating_add(1);
        for i in tried {
            let entry = &mut self.list[i];
            let blocked = self.stops > 2 || self.stops == 2 && i == newest;
            entry.state = if blocked { State::Blocked } else { State::On };
            if blocked {
                entry.why = "The computer stopped unexpectedly several times with this driver".into();
            }
        }
        true
    }

    /// Names and checksums of those that wait for an answer. An answer counts only
    /// while this is what it was when the question was asked.
    pub fn offered(&self) -> String {
        self.list.iter().filter(|e| e.state == State::Offered).map(|e| format!("{} {}\n", e.name, e.sum)).collect()
    }

    /// The person decided about the drivers that were offered. `same` tells
    /// whether an old one gives way to a new one, because of its name or device.
    pub fn decide(&mut self, yes: bool, same: impl Fn(&str, &str) -> bool) {
        let (offered, rest): (Vec<Entry>, _) = core::mem::take(&mut self.list).into_iter().partition(|e| e.state == State::Offered);
        self.list = rest;
        for mut entry in offered.into_iter().filter(|_| yes) {
            self.list.retain(|old| !same(&old.name, &entry.name));
            entry.state = State::On;
            entry.why = String::new();
            self.list.push(entry);
        }
    }
}
