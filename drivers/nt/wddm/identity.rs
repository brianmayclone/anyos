// SPDX-License-Identifier: MIT
//! What a token says about its owner, laid out as in Microsoft's description of
//! TOKEN_INFORMATION_CLASS. Only facts that are the same on every computer.
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    /// The kernel itself
    System,
    /// Work for a program. It never has more rights than an ordinary user.
    User,
}

/// Threads that work for somebody else just now. Each card has a thread of its own.
pub struct Others(Vec<u32>);
impl Others {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
    pub fn begin(&mut self, thread: u32) {
        self.0.push(thread);
    }
    pub fn end(&mut self, thread: u32) {
        if let Some(i) = self.0.iter().rposition(|t| *t == thread) {
            self.0.swap_remove(i);
        }
    }
    pub fn who(&self, thread: u32) -> Who {
        if self.0.contains(&thread) { Who::User } else { Who::System }
    }
}

/// Enabled, by default and always
const GROUP: u32 = 7;
/// An integrity level that counts
const INTEGRITY: u32 = 0x60;

fn sid(authority: u8, parts: &[u32]) -> Vec<u8> {
    let mut out = vec![1, parts.len() as u8, 0, 0, 0, 0, 0, authority];
    parts.iter().for_each(|p| out.extend(p.to_le_bytes()));
    out
}

/// SID_AND_ATTRIBUTES for each, and the SIDs behind them. `at`: where the list lies
fn named(at: u64, list: &[(Vec<u8>, u32)]) -> Vec<u8> {
    let (mut heads, mut sids): (Vec<u8>, Vec<u8>) = Default::default();
    for (sid, attributes) in list {
        heads.extend((at + (list.len() * 16 + sids.len()) as u64).to_le_bytes());
        heads.extend(u64::from(*attributes).to_le_bytes());
        sids.extend(sid);
    }
    heads.extend(sids);
    heads
}

/// Identifiers that lists of rights know the owner of a token by, its own one first
pub fn sids(who: Who) -> Vec<Vec<u8>> {
    let (own, group) = if who == Who::System { (sid(5, &[18]), 544) } else { (sid(5, &[21, 1, 1, 1, 1001]), 545) };
    vec![own, sid(5, &[32, group]), sid(1, &[0]), sid(5, &[11])]
}

/// The answer for a buffer at `at`, or None for a class that is not known here
pub fn describe(who: Who, class: u32, at: u64) -> Option<Vec<u8>> {
    let system = who == Who::System;
    let number = |n: u32| n.to_le_bytes().to_vec();
    let owner = if system { sid(5, &[18]) } else { sid(5, &[21, 1, 1, 1, 1001]) };
    let everyone = (sid(1, &[0]), GROUP);
    let known = (sid(5, &[11]), GROUP);
    Some(match class {
        // TokenUser
        1 => named(at, &[(owner, 0)]),
        // TokenGroups. Administrators only for the system
        2 => {
            let rights = if system { (sid(5, &[32, 544]), 0xe) } else { (sid(5, &[32, 545]), GROUP) };
            let list = [rights, everyone, known];
            let mut out = (list.len() as u64).to_le_bytes().to_vec();
            out.extend(named(at + 8, &list));
            out
        }
        // TokenOwner, a pointer alone
        4 => {
            let mut out = (at + 8).to_le_bytes().to_vec();
            out.extend(owner);
            out
        }
        // TokenType: primary
        8 => number(1),
        // TokenStatistics
        10 => {
            let session: u64 = if system { 0x3e7 } else { 0x1_0001 };
            let mut out = Vec::new();
            [session + 1, session, i64::MAX as u64].iter().for_each(|n: &u64| out.extend(n.to_le_bytes()));
            [1u32, 0, 0, 0, 3, 0].iter().for_each(|n| out.extend(n.to_le_bytes()));
            out.extend((session + 1).to_le_bytes());
            out
        }
        // TokenSessionId
        12 => number(!system as u32),
        // TokenElevationType: no second token
        18 => number(1),
        // TokenElevation
        20 => number(system as u32),
        // TokenIntegrityLevel: system or medium
        25 => named(at, &[(sid(16, &[if system { 0x4000 } else { 0x2000 }]), INTEGRITY)]),
        // TokenIsAppContainer
        29 => number(0),
        // TokenCapabilities: none
        30 => 0u64.to_le_bytes().to_vec(),
        // TokenAppContainerSid: none
        31 => 0u64.to_le_bytes().to_vec(),
        _ => return None,
    })
}
