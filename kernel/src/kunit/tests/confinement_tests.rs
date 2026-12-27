//! Rules of a macOS program that locks itself in.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::net::types::{Ipv4Addr, Ipv6Addr, NetConfig};
use crate::task::confinement::Confinement;

pub static SUITE: TestSuite = TestSuite {
    name: "task::confinement",
    cases: &[
        TestCase { name: "reading", run: reading },
        TestCase { name: "changes", run: changes },
        TestCase { name: "spellings", run: spellings },
        TestCase { name: "links", run: links },
        TestCase { name: "this_computer", run: this_computer },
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

fn refused_rules(ctx: &mut TestContext) {
    for rules in [&b"w/\0"[..], b"w//\0", b"wdata\0", b"n/\0", b"N\0", b"x/data\0", b"+/a/../b\0", b"/data\0"] {
        ctx.expect_true(Confinement::new(rules).is_none(), "refused");
    }
    ctx.expect_true(Confinement::new(b"").is_some_and(|own| !own.may_read("/app")), "no rules, no files");
}
