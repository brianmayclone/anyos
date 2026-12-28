//! Rules of a macOS program that locks itself in.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::net::tcp::{own, tcb::{ConnectFailure, Tcb, TcpState}};
use crate::net::types::{IpAddr, Ipv4Addr, Ipv6Addr, NetConfig};
use crate::task::{confinement::Confinement, launch::Launch};
use alloc::vec::Vec;

pub static SUITE: TestSuite = TestSuite {
    name: "task::confinement",
    cases: &[
        TestCase { name: "reading", run: reading },
        TestCase { name: "changes", run: changes },
        TestCase { name: "spellings", run: spellings },
        TestCase { name: "links", run: links },
        TestCase { name: "this_computer", run: this_computer },
        TestCase { name: "own_name_service", run: own_name_service },
        TestCase { name: "own_listener", run: own_listener },
        TestCase { name: "changed_listener", run: changed_listener },
        TestCase { name: "refused_rules", run: refused_rules },
    ],
};

const RULES: &[u8] = b"+/app\0+/home\0-/home/Library\0w/home/Library/Data/Network\0-/home/Library/Data/Network/keys\0n\0";

fn reading(ctx: &mut TestContext) {
    let own = Confinement::new(RULES).unwrap();
    ctx.expect_true(own.has_internet(), "internet");
    for path in ["/app/data", "/app", "/home/page", "/home/Library/Data/Network/Cookies"] {
        ctx.expect_true(own.may_read(path), path);
    }
    for path in ["/application", "/", "/home/Library/key", "/home/LIBRARY/key", "/home/Library/Data", "/app/../home/Library/key",
        "/home/Library/Data/Network/keys/one", "/home/Library/Data/Network/KEYS/one", "app/data"] {
        ctx.expect_true(!own.may_read(path), path);
    }
    ctx.expect_true(!Confinement::new(b"+/app\0").unwrap().has_internet(), "no internet without the rule");
}

fn changes(ctx: &mut TestContext) {
    let own = Confinement::new(RULES).unwrap();
    let no_link = |_: &str| false;
    for path in ["/home/Library/Data/Network/Cookies", "/home/Library/Data/Network/Cache/index", "/home/Library/Data/Network/Cache/"] {
        ctx.expect_true(own.may_change(path, no_link), path);
    }
    for path in ["/app/data", "/home/page", "/home/Library/Data/Network", "/home/Library/Data/Network/", "/home/Library/Data/Network//", "/home/Library/Data/Network/.", "/home/Library/Data/Network/./",
        "/home/Library/Data/NetworkX/file", "/home/Library/Data/Network/../key", "/home/Library/Data/Network/keys/one", "/home/library/data/network/one", "/tmp/one"] {
        ctx.expect_true(!own.may_change(path, no_link), path);
    }
}

/// A folder for reading, or for nothing, inside of one for changes.
fn spellings(ctx: &mut TestContext) {
    let own = Confinement::new(b"w/data\0+/data/fixed\0w/data/fixed/again\0-/data/closed\0+/data/closed/open\0").unwrap();
    let no_link = |_: &str| false;
    for path in ["/data/fixed/x", "/data/FIXED/x", "/data//fixed/x", "/data/./fixed/x", "/data/Fixed", "/data/./FIXED//x"] {
        ctx.expect_true(!own.may_change(path, no_link), path);
        ctx.expect_true(own.may_read(path), path);
    }
    for path in ["/data/closed/x", "/data/CLOSED/x", "/data//closed/x", "/data/./closed/x", "/data/Closed/OPEN/x"] {
        ctx.expect_true(!own.may_change(path, no_link) && !own.may_read(path), path);
    }
    ctx.expect_true(own.may_read("/data/closed/open/x") && !own.may_change("/data/closed/open/x", no_link), "read inside of closed");
    ctx.expect_true(own.may_change("/data/fixed/again/x", no_link) && !own.may_change("/data/fixed/AGAIN/x", no_link), "a right in its spelling");
    ctx.expect_true(own.may_change("/data/fixedX", no_link) && !own.may_read("/DATA/x"), "other names");
}

fn this_computer(ctx: &mut TestContext) {
    let v6 = |s: [u16; 8]| { let mut a = [0u8; 16]; s.iter().enumerate().for_each(|(i, n)| a[i * 2..i * 2 + 2].copy_from_slice(&n.to_be_bytes())); Ipv6Addr(a) };
    let mut net = NetConfig::new();
    net.ip = Ipv4Addr([192, 168, 1, 7]);
    net.ipv6_addr = v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 7]);
    net.ipv6_link_local = v6([0xfe80, 0, 0, 0, 0, 0, 0, 7]);
    for ip in [[127, 0, 0, 1], [127, 9, 9, 9], [0, 0, 0, 0], [192, 168, 1, 7]] {
        ctx.expect_true(net.stays_here(Ipv4Addr(ip)), "IPv4 here");
        let [a, b, c, d] = ip;
        let (high, low) = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));
        ctx.expect_true(net.stays_here_v6(v6([0, 0, 0, 0, 0, 0xffff, high, low])), "IPv4 inside of IPv6");
    }
    ctx.expect_true(!net.stays_here(Ipv4Addr([192, 168, 1, 1])) && !net.stays_here(Ipv4Addr([1, 1, 1, 1])), "IPv4 elsewhere");
    for ip in [[0, 0, 0, 0, 0, 0, 0, 1], [0; 8], [0x2001, 0xdb8, 0, 0, 0, 0, 0, 7], [0xfe80, 0, 0, 0, 0, 0, 0, 7]] {
        ctx.expect_true(net.stays_here_v6(v6(ip)), "IPv6 here");
    }
    ctx.expect_true(!net.stays_here_v6(v6([0x2001, 0xdb8, 0, 0, 0, 0, 0, 8])) && !net.stays_here_v6(v6([0, 0, 0, 0, 0, 0xffff, 0x0101, 0x0101])), "IPv6 elsewhere");
}

fn own_name_service(ctx: &mut TestContext) {
    let mapped = |a: [u8; 4]| Ipv6Addr([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, a[0], a[1], a[2], a[3]]);
    let mut net = NetConfig::new();
    net.dns = Ipv4Addr::ZERO;
    ctx.expect_true(!net.is_name_server(Ipv4Addr::ZERO, 53) && !net.is_name_server_v6(Ipv6Addr([0; 16]), 53), "none is set");
    ctx.expect_true(!net.is_name_server_v6(mapped([0; 4]), 53), "none is set, IPv4 inside of IPv6");
    net.dns = Ipv4Addr([127, 0, 0, 1]);
    ctx.expect_true(net.is_name_server(Ipv4Addr([127, 0, 0, 1]), 53) && net.is_name_server_v6(mapped([127, 0, 0, 1]), 53), "the one that is set");
    ctx.expect_true(!net.is_name_server(Ipv4Addr([127, 0, 0, 1]), 80) && !net.is_name_server_v6(mapped([127, 0, 0, 1]), 5353), "another port");
    ctx.expect_true(!net.is_name_server(Ipv4Addr([127, 0, 0, 2]), 53) && !net.is_name_server_v6(mapped([127, 0, 0, 2]), 53), "another address");
    let mut own = [0u8; 16];
    own[15] = 1;
    ctx.expect_true(!net.is_name_server_v6(Ipv6Addr(own), 53), "IPv6 is not set");
    net.ipv6_dns = Ipv6Addr(own);
    ctx.expect_true(net.is_name_server_v6(Ipv6Addr(own), 53) && !net.is_name_server_v6(Ipv6Addr(own), 54), "IPv6 is set");
}

fn links(ctx: &mut TestContext) {
    let own = Confinement::new(b"w/data\0").unwrap();
    let link = |path: &str| path == "/data/out" || path == "/data/deep/out";
    for path in ["/data/out/file", "/data/deep/out/file", "/data/out/a/b"] {
        ctx.expect_true(!own.may_change(path, link), path);
    }
    // The name itself may be a link: it is removed, not followed.
    for path in ["/data/out", "/data/deep/file", "/data/outside/file"] {
        ctx.expect_true(own.may_change(path, link), path);
    }
}

const HERE: Ipv4Addr = Ipv4Addr([127, 0, 0, 1]);
const PROGRAM: Launch = Launch::new(7, 1000);
const PORT: u16 = 8080;

fn listening(launch: Launch, address: Option<IpAddr>) -> Vec<Option<Tcb>> {
    let mut tcb = Tcb::new(HERE, PORT, Ipv4Addr([0; 4]), 0);
    tcb.state = TcpState::Listen;
    tcb.launch = launch;
    tcb.listen_addr = address;
    Vec::from([None, Some(tcb)])
}

/// A confined program reaches what it has started itself, and nothing says who
/// else listens.
fn own_listener(ctx: &mut TestContext) {
    let table = listening(PROGRAM, None);
    let v6 = IpAddr::V6(Ipv6Addr::LOOPBACK);
    ctx.expect_true(own::may_connect(&table, Some(PROGRAM), IpAddr::V4(HERE), PORT), "own listener");
    ctx.expect_true(own::may_connect(&table, Some(PROGRAM), v6, PORT), "own listener, IPv6");
    ctx.expect_true(!own::may_connect(&table, Some(PROGRAM), IpAddr::V4(HERE), PORT + 1), "nobody listens");
    ctx.expect_true(!own::may_connect(&table, Some(Launch::new(8, 1000)), IpAddr::V4(HERE), PORT), "another start");
    ctx.expect_true(!own::may_connect(&table, Some(Launch::new(7, 1001)), IpAddr::V4(HERE), PORT), "another user");
    ctx.expect_true(own::may_connect(&table, None, IpAddr::V4(HERE), PORT + 1), "a program that is not confined");
    let table = listening(Launch::NONE, None);
    ctx.expect_true(!own::may_connect(&table, Some(Launch::NONE), IpAddr::V4(HERE), PORT), "programs without a number");
    let table = listening(PROGRAM, Some(IpAddr::V4(Ipv4Addr([10, 0, 0, 2]))));
    ctx.expect_true(!own::may_connect(&table, Some(PROGRAM), IpAddr::V4(HERE), PORT), "own listener elsewhere");
}

/// The port can go to another program before the first segment arrives.
fn changed_listener(ctx: &mut TestContext) {
    let here = IpAddr::V4(HERE);
    let arrives = |listener: Launch, allowed: Option<Launch>| {
        let mut table = listening(listener, None);
        let mut client = Tcb::new(HERE, 50000, HERE, PORT);
        client.state = TcpState::SynSent;
        client.allow_only(allowed);
        table.push(Some(client));
        own::listener_for(&table, here, PORT, here, 50000)
    };
    ctx.expect_true(arrives(PROGRAM, Some(PROGRAM)) == Some(1), "the same listener");
    ctx.expect_true(arrives(Launch::new(8, 1000), Some(PROGRAM)).is_none(), "another program has the port now");
    ctx.expect_true(arrives(Launch::new(8, 1000), None) == Some(1), "ordinary connections go on");
    ctx.expect_true(own::listener_for(&[], here, PORT, here, 50000).is_none(), "nobody listens any more");
    let mut client = Tcb::new(HERE, 50000, HERE, PORT);
    client.allow_only(Some(PROGRAM));
    ctx.expect_true(client.connect_failure == ConnectFailure::NetUnreachable, "the refusal tells nothing");
}

fn refused_rules(ctx: &mut TestContext) {
    for rules in [&b"w/\0"[..], b"w//\0", b"wdata\0", b"n/\0", b"N\0", b"x/data\0", b"+/a/../b\0", b"/data\0"] {
        ctx.expect_true(Confinement::new(rules).is_none(), "refused");
    }
    ctx.expect_true(Confinement::new(b"").is_some_and(|own| !own.may_read("/app")), "no rules, no files");
}
