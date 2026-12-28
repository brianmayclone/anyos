//! Programs that listen only for connections of the same user on this computer.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::net::tcp::own::listener_for;
use crate::net::tcp::tcb::{Tcb, TcpState};
use crate::net::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use crate::task::launch::Launch;
use crate::net::udp_audience::Audience;
use crate::task::linux_identity::{started_by, takes_connection, works_for, DESKTOP_USER};
use crate::task::restriction::{Limits, Restriction, ADMINISTRATORS, FULL};
use alloc::vec::Vec;

pub static SUITE: TestSuite = TestSuite {
    name: "net::local_only",
    cases: &[
        TestCase { name: "inherited", run: inherited },
        TestCase { name: "never_taken_back", run: never_taken_back },
        TestCase { name: "addresses", run: addresses },
        TestCase { name: "same_user", run: same_user },
        TestCase { name: "programs_of_root", run: programs_of_root },
        TestCase { name: "ipv6", run: ipv6 },
        TestCase { name: "user_and_program", run: user_and_program },
        TestCase { name: "others_unchanged", run: others_unchanged },
        TestCase { name: "shown_address", run: shown_address },
        TestCase { name: "programs_of_a_user", run: programs_of_a_user },
        TestCase { name: "change_of_account", run: change_of_account },
        TestCase { name: "udp", run: udp },
    ],
};

const PORT: u16 = 49183;
const FROM: u16 = 50000;
const LOOPBACK: Ipv4Addr = Ipv4Addr([127, 0, 0, 1]);
const LAN: Ipv4Addr = Ipv4Addr([10, 0, 2, 15]);
const OUTSIDE: Ipv4Addr = Ipv4Addr([10, 0, 2, 2]);

fn listening(only_user: Option<u16>) -> Option<Tcb> {
    let mut t = Tcb::new(LAN, PORT, Ipv4Addr::ZERO, 0);
    t.state = TcpState::Listen;
    t.only_user = only_user;
    Some(t)
}

/// The side of a connection within this computer that opens it
fn opening(from: Ipv4Addr, to: Ipv4Addr, opener: Option<u16>) -> Option<Tcb> {
    let mut t = Tcb::new(from, FROM, to, PORT);
    t.state = TcpState::SynSent;
    t.opener = opener;
    Some(t)
}

fn find(table: &[Option<Tcb>], from: Ipv4Addr, to: Ipv4Addr) -> Option<usize> {
    listener_for(table, IpAddr::V4(to), PORT, IpAddr::V4(from), FROM)
}

fn inherited(ctx: &mut TestContext) {
    let set = Limits { local_only: true, ..Limits::NONE };
    ctx.expect_true(!Limits::NONE.local_only && !Limits::NONE.inherited().local_only, "nobody has it by itself");
    ctx.expect_true(set.inherited().local_only, "a child has it");
    ctx.expect_true(set.inherited().inherited().local_only, "and the child of a child");
    ctx.expect_true(set.process.is_none() && set.current.is_none(), "it is no sandbox");
}

fn never_taken_back(ctx: &mut TestContext) {
    let mut set = Limits { local_only: true, ..Limits::NONE };
    set.replace(Limits::NONE);
    ctx.expect_true(set.local_only, "other limits do not end it");
    let sandbox = Restriction::new(ADMINISTRATORS, None, FULL);
    set.replace(Limits { process: sandbox, ..Limits::NONE });
    ctx.expect_true(set.local_only && set.process == sandbox, "a sandbox comes on top");
    let mut free = Limits::NONE;
    free.replace(set);
    ctx.expect_true(free.local_only, "limits can bring it");
}

fn addresses(ctx: &mut TestContext) {
    let table = Vec::from([listening(Some(1000)), opening(LOOPBACK, LOOPBACK, Some(1000)), opening(LAN, LAN, Some(1000))]);
    ctx.expect_true(find(&table, LOOPBACK, LOOPBACK) == Some(0), "this computer reaches it");
    ctx.expect_true(find(&table, LAN, LAN).is_none(), "not at the address in the network");
    ctx.expect_true(find(&table, OUTSIDE, LAN).is_none(), "another computer does not");
    ctx.expect_true(find(&table, OUTSIDE, LOOPBACK).is_none(), "also not with a wrong target");
}

fn same_user(ctx: &mut TestContext) {
    for (opener, allowed, what) in [
        (Some(1001), true, "the same user"),
        (Some(1002), false, "another user"),
        (Some(DESKTOP_USER), false, "Linux programs of root"),
        (Some(0), false, "root is another user"),
        (None, false, "an unknown user"),
    ] {
        let table = Vec::from([listening(Some(1001)), opening(LOOPBACK, LOOPBACK, opener)]);
        ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_some() == allowed, what);
    }
    let mut table = Vec::from([listening(Some(0))]);
    ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_none(), "nobody opens this connection");
    table.push(opening(LOOPBACK, LOOPBACK, None));
    ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_none(), "unknown is not root");
    // Another connection of the right user does not vouch for this one.
    let mut other = opening(LOOPBACK, LOOPBACK, Some(0));
    if let Some(t) = other.as_mut() {
        t.local_port = FROM + 1;
    }
    table.push(other);
    ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_none(), "another port");
}

fn programs_of_root(ctx: &mut TestContext) {
    ctx.expect_true(takes_connection(DESKTOP_USER, 0), "native programs of root reach its Linux programs");
    ctx.expect_true(!takes_connection(0, DESKTOP_USER), "those do not reach what has the rights of root");
    ctx.expect_true(takes_connection(0, 0) && !takes_connection(1001, 0), "root reaches itself, but no other account");
    for (listener, opener, allowed) in [(DESKTOP_USER, 0, true), (0, DESKTOP_USER, false)] {
        let table = Vec::from([listening(Some(listener)), opening(LOOPBACK, LOOPBACK, Some(opener))]);
        ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_some() == allowed, "the same in the connection table");
    }
}

fn ipv6(ctx: &mut TestContext) {
    let own = Ipv6Addr::LOOPBACK;
    let lan = Ipv6Addr([0xFE, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    for (to, opener, allowed, what) in [
        (own, Some(1000), true, "the same user"),
        (own, Some(1001), false, "another user"),
        (lan, Some(1000), false, "an address in the network"),
    ] {
        let mut t = Tcb::new_v6(to, FROM, to, PORT);
        t.state = TcpState::SynSent;
        t.opener = opener;
        let table = Vec::from([listening(Some(1000)), Some(t)]);
        let found = listener_for(&table, IpAddr::V6(to), PORT, IpAddr::V6(to), FROM);
        ctx.expect_true(found.is_some() == allowed, what);
    }
}

/// A listener that is only for its user, and a program that may reach only
/// itself: neither rule replaces the other one.
fn user_and_program(ctx: &mut TestContext) {
    let program = Launch::new(7, 1000);
    for (listener, opener, own, allowed, what) in [
        (program, 1000, Some(program), true, "the same user and program"),
        (program, 1001, Some(program), false, "the program, but another user"),
        (Launch::new(8, 1000), 1000, Some(program), false, "the user, but another program"),
        (Launch::new(8, 1000), 1000, None, true, "the user, and not confined"),
        (program, 1001, None, false, "another user, and not confined"),
    ] {
        let mut table = Vec::from([listening(Some(1000)), opening(LOOPBACK, LOOPBACK, Some(opener))]);
        if let [Some(server), Some(client)] = table.as_mut_slice() {
            server.launch = listener;
            client.allow_only(own);
        }
        ctx.expect_true(find(&table, LOOPBACK, LOOPBACK).is_some() == allowed, what);
    }
}

fn others_unchanged(ctx: &mut TestContext) {
    let table = Vec::from([listening(None)]);
    ctx.expect_true(find(&table, OUTSIDE, LAN) == Some(0), "other computers reach an ordinary listener");
    ctx.expect_true(find(&table, LOOPBACK, LOOPBACK) == Some(0), "and so does everybody here");
}

fn shown_address(ctx: &mut TestContext) {
    for (only_user, address, shown, what) in [
        (Some(1000), None, LOOPBACK, "only this computer"),
        (None, None, Ipv4Addr::ZERO, "all addresses"),
        (None, Some(IpAddr::V4(LAN)), LAN, "one address"),
        (None, Some(IpAddr::V6(Ipv6Addr::LOOPBACK)), LOOPBACK, "this computer with IPv6"),
    ] {
        let mut t = listening(only_user);
        if let Some(t) = t.as_mut() {
            t.listen_addr = address;
        }
        let ipv6 = match address {
            Some(IpAddr::V6(address)) => Some((address, Ipv6Addr::UNSPECIFIED)),
            _ => None,
        };
        ctx.expect_true(t.is_some_and(|t| t.shown_address() == shown && t.shown_ipv6() == ipv6), what);
    }
    let open = opening(LAN, OUTSIDE, None);
    ctx.expect_true(open.is_some_and(|t| t.shown_address() == LAN), "a connection keeps its address");
}

fn programs_of_a_user(ctx: &mut TestContext) {
    let linux = DESKTOP_USER as u32;
    ctx.expect_true(works_for(0, 0) && works_for(1001, 1001), "a user's own programs");
    ctx.expect_true(works_for(linux, 0), "Linux programs of root");
    ctx.expect_true(!works_for(1001, 0) && !works_for(1002, 1001), "programs of another user");
    ctx.expect_true(!works_for(0, 1001) && !works_for(linux, 1001), "also not those of root");
}

/// A terminal (2) with a shell (3), `lxe` (4) and a Linux program (5) below.
fn change_of_account(ctx: &mut TestContext) {
    let descends = |owner: u32, users: [u16; 4]| {
        started_by(owner, 2, 5, |tid| {
            let i = tid.checked_sub(2)? as usize;
            Some((tid - 1, *users.get(i)?, tid == 5))
        })
    };
    ctx.expect_true(descends(0, [0, 0, 0, DESKTOP_USER]), "a Linux program of root");
    ctx.expect_true(descends(0, [0; 4]) && descends(1001, [1001; 4]), "one user all the way");
    ctx.expect_true(!descends(0, [0, DESKTOP_USER, DESKTOP_USER, DESKTOP_USER]), "su to the account with the same number");
    ctx.expect_true(!descends(0, [DESKTOP_USER; 4]), "the terminal itself has changed");
    ctx.expect_true(!descends(0, [0, 0, 1001, 1001]), "su to another account");
    ctx.expect_true(!descends(1001, [0, 0, 0, 1001]), "programs of root between them");
    ctx.expect_true(!started_by(0, 9, 5, |tid| (tid > 1).then(|| (tid - 1, 0, false))), "another start chain");
}

fn udp(ctx: &mut TestContext) {
    let (server, here) = (IpAddr::V4(OUTSIDE), IpAddr::V4(LAN));
    let mut port = Audience::new(1001);
    ctx.expect_true(port.admits(Some(1001), here, FROM), "a program of the same user");
    ctx.expect_true(!port.admits(Some(1002), here, FROM), "a program of another user");
    ctx.expect_true(!port.admits(None, here, FROM), "the address of this computer from outside");
    ctx.expect_true(!port.admits(None, server, 53), "another computer");
    port.asks(1002, Some(server), 53);
    ctx.expect_true(!port.admits(None, server, 53), "asked by another user");
    port.asks(1001, Some(server), 53);
    ctx.expect_true(port.admits(None, server, 53) && port.admits(Some(1002), server, 53), "an answer");
    ctx.expect_true(!port.admits(None, server, 54) && !port.admits(None, here, 53), "not an answer");
    port.asks(1001, None, 5353);
    ctx.expect_true(port.admits(None, server, 5353) && !port.admits(None, server, 5354), "answers of a group");
    for other in 0..64 {
        port.asks(1001, Some(here), 1000 + other);
    }
    ctx.expect_true(!port.admits(None, server, 53) && port.admits(None, here, 1063), "only the last ones");
}
