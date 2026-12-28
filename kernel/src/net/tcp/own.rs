//! Confined programs get no way to this computer, except to a listener of the
//! same program. Such a connection carries the `Launch` it was allowed for.
//! The listener is compared under the lock of the table when the connection
//! begins, and again when its first segment arrives: another program may have
//! taken the port in between.
use super::tcb::{Tcb, TcpState};
use crate::net::types::IpAddr;
use crate::task::launch::Launch;

/// Instead of the number of a connection: there is no listener of this program.
/// It says nothing about listeners of others.
pub(crate) const NOT_OWN: u32 = u32::MAX - 1;

fn listener(table: &[Option<Tcb>], local: IpAddr, port: u16) -> Option<usize> {
    table.iter().position(|slot| slot.as_ref().is_some_and(|tcb| tcb.listens_on(local, port)))
}

/// Whether a connection that is allowed only for `own` may begin.
pub(crate) fn may_connect(table: &[Option<Tcb>], own: Option<Launch>, remote: IpAddr, port: u16) -> bool {
    own.is_none_or(|own| listener(table, remote, port).is_some_and(|i| belongs(table, i, own)))
}

/// The listener for a first segment from `remote` to `local`.
pub(crate) fn listener_for(table: &[Option<Tcb>], local: IpAddr, port: u16, remote: IpAddr, remote_port: u16) -> Option<usize> {
    let found = listener(table, local, port)?;
    // Only connections within this computer carry a program, see `socket::own::listener`.
    let within = match remote { IpAddr::V4(ip) => ip.0[0] == 127, IpAddr::V6(ip) => ip.is_loopback() };
    if !within {
        return Some(found);
    }
    // The other end is in the same table.
    let client = table.iter().flatten().find(|tcb| {
        tcb.own.is_some() && tcb.state == TcpState::SynSent && tcb.local_port == remote_port && tcb.remote_port == port && tcb.ends() == (remote, local)
    });
    client.and_then(|tcb| tcb.own).is_none_or(|own| belongs(table, found, own)).then_some(found)
}

fn belongs(table: &[Option<Tcb>], listener: usize, own: Launch) -> bool {
    table[listener].as_ref().is_some_and(|tcb| tcb.launch.is_same(own))
}
