//! When an address from DHCP has to be renewed, and when it ends (RFC 2131,
//! 4.4.5). An address without a time, or one that somebody set by hand, stays.
use super::{dhcp::{self, DhcpResult}, links, types::{Ipv4Addr, MacAddr}};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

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
    mac: MacAddr,
    ip: Ipv4Addr,
    server: Ipv4Addr,
    times: Times,
    /// Milliseconds since the start: confirmed, and the next question
    since: u64,
    next: u64,
}
impl Lease {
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
        Due::Ask(self.ip, server)
    }
}

/// Never held together with another lock
static LEASES: Spinlock<Vec<Lease>> = Spinlock::new(Vec::new());

/// A server gave or confirmed this address.
pub(crate) fn confirmed(answer: &DhcpResult) {
    let mut leases = LEASES.lock();
    leases.retain(|l| l.mac != answer.mac);
    if let Some(times) = answer.times {
        let DhcpResult { mac, ip, server_ip: server, asked: since, .. } = *answer;
        let mut lease = Lease { mac, ip, server, times, since, next: 0 };
        lease.next = lease.at(times.renew);
        leases.push(lease);
    }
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
/// Not for adapters with a fixed address.
pub(crate) fn keep(generation: u64) -> Outcome {
    let now = super::uptime_ms();
    let Some(cfg) = links::config(generation) else { return Outcome::Same };
    let due = {
        let mut leases = LEASES.lock();
        // Another address was set in the meantime.
        leases.retain(|l| l.mac != cfg.mac || l.ip == cfg.ip);
        let lease = leases.iter_mut().find(|l| l.mac == cfg.mac);
        lease.map_or(Due::Nothing, |l| l.due(now))
    };
    let answer = match due {
        Due::Nothing => return Outcome::Same,
        Due::Over => None,
        Due::Ask(ip, server) => match dhcp::renew(generation, ip, server) {
            Ok(answer) => Some(answer),
            Err(dhcp::REFUSED) => None,
            Err(_) => return Outcome::Same,
        },
    };
    let Some(answer) = answer else {
        LEASES.lock().retain(|l| l.mac != cfg.mac);
        super::drop_address(generation, cfg.ip);
        return Outcome::Ended;
    };
    confirmed(&answer);
    if (answer.mask, answer.gateway, answer.dns) == (cfg.mask, cfg.gateway, cfg.dns) {
        return Outcome::Same;
    }
    super::apply_dhcp(&answer);
    Outcome::Changed
}
