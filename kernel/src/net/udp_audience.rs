//! Who reaches the UDP port of a program that is only for its own user.
use super::types::IpAddr;
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, Ordering};

/// Places a program can wait for an answer from at the same time.
const MAX_ASKED: usize = 64;

/// Spares all other programs the search. Set with the first such port.
static USED: AtomicBool = AtomicBool::new(false);

pub fn used() -> bool {
    USED.load(Ordering::Acquire)
}

/// The user of the running program, and the audience if there is a limit.
pub fn binder() -> (u16, Option<Audience>) {
    let user = crate::task::scheduler::current_thread_uid();
    (user, crate::task::scheduler::listens_only_locally().then(|| Audience::new(user)))
}

/// UDP has no connections. Besides the programs of the same user on this
/// computer, only those can send something that the program has asked before,
/// such as a name server.
pub struct Audience {
    user: u16,
    /// Without an address: everyone at this port, after a question to a group.
    asked: VecDeque<(Option<IpAddr>, u16)>,
}

impl Audience {
    pub fn new(user: u16) -> Self {
        USED.store(true, Ordering::Release);
        Audience { user, asked: VecDeque::new() }
    }

    pub fn belongs_to(&self, user: u16) -> bool {
        crate::task::linux_identity::takes_connection(self.user, user)
    }

    /// Program `user` sends from this port.
    pub fn asks(&mut self, user: u16, ip: Option<IpAddr>, port: u16) {
        if user != self.user {
            return;
        }
        if let Some(i) = self.asked.iter().position(|&asked| asked == (ip, port)) {
            self.asked.remove(i);
        } else if self.asked.len() == MAX_ASKED {
            self.asked.pop_front();
        }
        self.asked.push_back((ip, port));
    }

    /// `sender` is the user of a program on this computer. The address alone
    /// does not prove that.
    pub fn admits(&self, sender: Option<u16>, ip: IpAddr, port: u16) -> bool {
        sender.is_some_and(|user| self.belongs_to(user))
            || self.asked.iter().any(|&(asked, p)| p == port && asked.is_none_or(|a| a == ip))
    }
}
