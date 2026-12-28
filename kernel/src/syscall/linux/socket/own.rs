//! The way of a confined program to its own listeners on this computer. All
//! other services here stay out of its reach, see `udp_has_route`.

use super::*;

/// Some programs talk to their own helpers over TCP, for example Logseq to its
/// database. A confined program with the internet may do that at 127.0.0.1 and
/// ::1, and only there: `net::tcp::own` compares who listens.
pub(super) fn listener(remote: IpAddr) -> Option<crate::task::launch::Launch> {
    let stack = crate::net::namespace::current();
    let here = match remote {
        IpAddr::V4(ip) => ip == Ipv4Addr([127, 0, 0, 1]),
        IpAddr::V6(ip) => ip.is_loopback(),
    };
    let allowed = here && stack.loopback_up() && crate::task::confinement::current().is_some_and(|own| own.has_internet());
    allowed.then(crate::task::scheduler::current_launch)
}
