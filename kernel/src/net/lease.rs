//! When an address from DHCP has to be renewed, and when it ends (RFC 2131,
//! 4.4.5). An address without a time, or one that somebody set by hand, stays.
use super::{change_ipv4, dhcp::{self, DhcpResult}, types::{Ipv4Addr, MacAddr}};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

/// Times of an address, in seconds since the server confirmed it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    /// Ask the server that gave the address.
    pub renew: u32,
    /// Ask any server.
    pub rebind: u32,
    pub end: u32,
}
impl Times {
    /// From the options 51, 58 and 59 of the server. `None` never ends.
    pub fn new(end: Option<u32>, renew: Option<u32>, rebind: Option<u32>) -> Option<Self> {
        let end = end.filter(|end| !matches!(*end, 0 | u32::MAX))?;
        let rebind = rebind.filter(|t| (1..end).contains(t)).unwrap_or(end - end.div_ceil(8));
        let renew = renew.filter(|t| (1..=rebind).contains(t)).unwrap_or(end / 2).min(rebind);
        Some(Self { renew, rebind, end })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Due {
    Nothing,
    /// The address and the server to ask, or none for all
    Ask(Ipv4Addr, Option<Ipv4Addr>),
    Over,
}

/// Belongs to an adapter and its address, because both outlive a generation:
/// an adapter that is no longer the preferred one takes its address along.
struct Lease {
    /// Every answer of a server makes another one.
    id: u64,
    mac: MacAddr,
    server: Ipv4Addr,
    /// As the server said: address, network, router and name server
    given: [Ipv4Addr; 4],
    times: Times,
    /// Milliseconds since the start: confirmed, and the next question
    since: u64,
    next: u64,
}
impl Lease {
    fn new(answer: &DhcpResult) -> Option<Self> {
        static ID: AtomicU64 = AtomicU64::new(0);
        let mut lease = Self {
            id: ID.fetch_add(1, Ordering::Relaxed),
            mac: answer.mac,
            server: answer.server_ip,
            given: given(answer),
            times: answer.times?,
            since: answer.asked,
            next: 0,
        };
        lease.next = lease.at(lease.times.renew);
        Some(lease)
    }
    fn at(&self, seconds: u32) -> u64 {
        self.since + u64::from(seconds) * 1000
    }
    /// Notes the question, so that the next one waits: half of what is left of
    /// this phase, but at least a minute and never beyond its end.
    fn due(&mut self, now: u64) -> Due {
        if now >= self.at(self.times.end) {
            return Due::Over;
        }
        if now < self.next {
            return Due::Nothing;
        }
        let rebind = self.at(self.times.rebind);
        let (server, until) = if now < rebind {
            (Some(self.server), rebind)
        } else {
            (None, self.at(self.times.end))
        };
        self.next = (now + ((until - now) / 2).max(60_000)).min(until);
        Due::Ask(self.given[0], server)
    }
}

/// Taken last, while the lock of the settings is held. So nobody sees an
/// address with the times of another one.
static LEASES: Spinlock<Vec<Lease>> = Spinlock::new(Vec::new());

fn given(answer: &DhcpResult) -> [Ipv4Addr; 4] {
    [answer.ip, answer.mask, answer.gateway, answer.dns]
}
/// The settings of this adapter do not come from a server any more. The caller
/// holds the lock of the settings.
pub(super) fn forget(mac: MacAddr) {
    LEASES.lock().retain(|l| l.mac != mac);
}
/// Use a new address. False if the adapter changed its role in the meantime.
pub(crate) fn obtained(answer: &DhcpResult) -> bool {
    change_ipv4(answer.generation, |mac, _| {
        let mut leases = LEASES.lock();
        leases.retain(|l| l.mac != mac);
        leases.extend(Lease::new(answer));
        (Some(given(answer)), ())
    })
    .is_some()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Nothing was due, or the address stays as it is.
    Same,
    /// Router, network or name server are different now.
    Changed,
    /// The address is gone. Ask for a new one.
    Ended,
}

/// Do what is due for the address of this adapter. Waits for the server.
/// While it waits, anybody may change the settings: they win.
pub(crate) fn keep(generation: u64) -> Outcome {
    let now = super::uptime_ms();
    let due = change_ipv4(generation, |mac, _| {
        let mut leases = LEASES.lock();
        (None, leases.iter_mut().find(|l| l.mac == mac).map(|l| (l.id, l.due(now))))
    });
    let Some(Some((id, due))) = due else { return Outcome::Same };
    let answer = match due {
        Due::Nothing => return Outcome::Same,
        Due::Over => None,
        Due::Ask(ip, server) => match dhcp::renew(generation, ip, server) {
            Ok(answer) => Some(answer),
            Err(dhcp::REFUSED) => None,
            Err(_) => return Outcome::Same,
        },
    };
    let outcome = change_ipv4(generation, |_, _| {
        let mut leases = LEASES.lock();
        let Some(at) = leases.iter().position(|l| l.id == id) else {
            return (None, Outcome::Same);
        };
        let old = leases.swap_remove(at).given;
        let Some(answer) = &answer else {
            return (Some([Ipv4Addr::ZERO; 4]), Outcome::Ended);
        };
        leases.extend(Lease::new(answer));
        // A router or name server set by hand stays as long as the server says the same.
        let new = given(answer);
        if new == old { (None, Outcome::Same) } else { (Some(new), Outcome::Changed) }
    });
    outcome.unwrap_or(Outcome::Same)
}
