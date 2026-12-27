//! Rules of a macOS program that locks itself in.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::confinement::Confinement;

pub static SUITE: TestSuite = TestSuite {
    name: "task::confinement",
    cases: &[
        TestCase { name: "reading", run: reading },
        TestCase { name: "changes", run: changes },
        TestCase { name: "links", run: links },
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
    for path in ["/app/data", "/home/page", "/home/Library/Data/Network", "/home/Library/Data/Network/", "/home/Library/Data/Network//",
        "/home/Library/Data/NetworkX/file", "/home/Library/Data/Network/../key", "/home/Library/Data/Network/keys/one", "/home/library/data/network/one", "/tmp/one"] {
        ctx.expect_true(!own.may_change(path, no_link), path);
    }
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
