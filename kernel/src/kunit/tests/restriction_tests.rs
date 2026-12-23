//! Restricted threads: what remains of the rights of a user.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::restriction::*;

pub static SUITE: TestSuite = TestSuite {
    name: "task::restriction",
    cases: &[
        TestCase { name: "file_access", run: file_access },
        TestCase { name: "only_tighter", run: only_tighter },
    ],
};

const READ: u16 = 1;
const MODIFY: u16 = 2;

fn file_access(ctx: &mut TestContext) {
    let root = Caller { uid: 0, member: true };
    let user = Caller { uid: 1000, member: false };
    let none = Restriction::NONE;
    ctx.expect_true(none.permits_file(root, 1000, 0, 15), "root passes every mode");
    ctx.expect_true(none.permits_file(user, 1000, 0x300, READ | MODIFY), "owner may write");
    ctx.expect_true(!none.permits_file(user, 1000, 0x100, MODIFY), "owner may only read");

    // Without its administrators uid 0 is an ordinary owner.
    let plain = Restriction::new(ADMINISTRATORS, None, FULL);
    ctx.expect_true(!plain.permits_file(root, 1000, 0xF00, READ), "plain denied: root, 1000, 0xF00, READ");
    ctx.expect_true(plain.permits_file(root, 0, 0x100, READ), "plain allowed: root, 0, 0x100, READ");
    ctx.expect_true(!plain.permits_file(root, 0, 0x100, MODIFY), "plain denied: root, 0, 0x100, MODIFY");

    // Only what everybody may do
    let world = Restriction::new(USER | GROUP | ADMINISTRATORS, None, FULL);
    ctx.expect_true(world.permits_file(root, 0, 0xFF1, READ), "world allowed: root, 0, 0xFF1, READ");
    ctx.expect_true(!world.permits_file(root, 0, 0xFF0, READ), "world denied: root, 0, 0xFF0, READ");
    // A class that forbids something does not fall through to a wider one.
    ctx.expect_true(!world.permits_file(user, 1000, 0x00F, READ), "world denied: user, 1000, 0x00F, READ");

    // Two checks: the remaining identities and the restricting ones
    let both = Restriction::new(0, Some(EVERYONE), FULL);
    ctx.expect_true(both.permits_file(user, 1000, 0xF01, READ), "both allowed: user, 1000, 0xF01, READ");
    ctx.expect_true(!both.permits_file(user, 1000, 0xF01, MODIFY), "both denied: user, 1000, 0xF01, MODIFY");
    ctx.expect_true(!both.permits_file(root, 0, 0xF00, READ), "both denied: root, 0, 0xF00, READ");

    // Nothing at all, even for files open to everybody
    let locked = Restriction::new(ALL, Some(0), UNTRUSTED);
    ctx.expect_true(!locked.permits_file(root, 0, 0xFFF, READ), "locked denied: root, 0, 0xFFF, READ");
    ctx.expect_true(locked.is_locked() && !world.is_locked() && !none.is_locked(), "locked processes");
    let low = Restriction::new(0, None, LOW);
    ctx.expect_true(low.permits_file(user, 1000, 0xFFF, READ), "low allowed: user, 1000, 0xFFF, READ");
    ctx.expect_true(!low.permits_file(user, 1000, 0xFFF, MODIFY), "low denied: user, 1000, 0xFFF, MODIFY");
    ctx.expect_true(!low.permits_file(root, 0, 0xFFF, READ | MODIFY), "low denied: root, 0, 0xFFF, READ | MODIFY");
}

fn only_tighter(ctx: &mut TestContext) {
    let samples = [
        Restriction::NONE,
        Restriction::new(USER, None, LOW),
        Restriction::new(ADMINISTRATORS | GROUP, Some(EVERYONE | USER), FULL),
        Restriction::new(ALL, Some(0), UNTRUSTED),
    ];
    let caller = [Caller { uid: 0, member: true }, Caller { uid: 7, member: false }];
    for a in samples {
        ctx.expect_true(Restriction::from_bits(a.bits()) == a, "bits keep a restriction");
        for b in samples {
            let sum = a.with(b);
            ctx.expect_true(sum == b.with(a) && sum.with(a) == sum, "order and repetition do not matter");
            ctx.expect_true(a.with(Restriction::NONE) == a, "nothing loosens a restriction");
            for c in caller {
                for mode in [0, 0x111, 0x31F, 0xFFF] {
                    for needed in [READ, MODIFY] {
                        let each = a.permits_file(c, 7, mode, needed) && b.permits_file(c, 7, mode, needed);
                        ctx.expect_true(!sum.permits_file(c, 7, mode, needed) || each, "a combination grants no more");
                    }
                }
            }
        }
    }
}
