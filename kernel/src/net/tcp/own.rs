//! Confined programs get no way to this computer, except to a listener of the
//! same program. Such a connection carries the `Launch` it was allowed for.
//! The listener is compared under the lock of the table when the connection
//! begins, and again when its first segment arrives: another program may have
//! taken the port in between.
use super::tcb::{Tcb, TcpState};
use crate::net::types::IpAddr;
use crate::task::launch::Launch;
use crate::task::linux_identity::takes_connection;

/// Instead of the number of a connection: there is no listener of this program.
/// It says nothing about listeners of others.
pub(crate) const NOT_OWN: u32 = u32::MAX - 1;

/// The first listener there that `allowed` lets through.
fn listener(table: &[Option<Tcb>], local: IpAddr, port: u16, allowed: impl Fn(&Tcb) -> bool) -> Option<usize> {
    table.iter().position(|slot| slot.as_ref().is_some_and(|tcb| tcb.listens_on(local, port) && allowed(tcb)))
}

/// Whether a connection that is allowed only for `own` may begin.
pub(crate) fn may_connect(table: &[Option<Tcb>], own: Option<Launch>, remote: IpAddr, port: u16) -> bool {
    own.is_none_or(|own| listener(table, remote, port, |_| true).is_some_and(|i| belongs(table, i, own)))
}

/// The listener for a first segment from `remote` to `local`. A listener that
/// is only for its own user takes no one else, and a connection that is only
/// for its own program reaches no other one. Both rules hold side by side.
pub(crate) fn listener_for(table: &[Option<Tcb>], local: IpAddr, port: u16, remote: IpAddr, remote_port: u16) -> Option<usize> {
    // The other end of a connection within this computer is in the same table.
    // Without it nobody knows the user, so that nobody may connect.
    let client = || {
        table.iter().flatten().find(|tcb| {
            tcb.state == TcpState::SynSent && tcb.local_port == remote_port && tcb.remote_port == port && tcb.ends() == (remote, local)
        })
    };
    let found = listener(table, local, port, |tcb| {
        tcb.only_user.is_none_or(|user| client().and_then(|tcb| tcb.opener).is_some_and(|opener| takes_connection(user, opener)))
    })?;
    // Only connections within this computer carry a program, see `socket::own::listener`.
    let within = match remote { IpAddr::V4(ip) => ip.0[0] == 127, IpAddr::V6(ip) => ip.is_loopback() };
    let own = if within { client().and_then(|tcb| tcb.own) } else { None };
    own.is_none_or(|own| belongs(table, found, own)).then_some(found)
}

fn belongs(table: &[Option<Tcb>], listener: usize, own: Launch) -> bool {
    table[listener].as_ref().is_some_and(|tcb| tcb.launch.is_same(own))
}
