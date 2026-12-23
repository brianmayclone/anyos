//! Windows jobs: nesting, process limits and ownership.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::jobs::*;

pub static SUITE: TestSuite = TestSuite {
    name: "task::jobs",
    cases: &[
        TestCase { name: "nested_limits", run: nested_limits },
        TestCase { name: "released_children", run: released_children },
    ],
};

fn nested_limits(ctx: &mut TestContext) {
    let owner = u64::MAX;
    let outer = create(owner, &[]).unwrap();
    let inner = create(owner, &[]).unwrap();
    let other = create(owner, &[]).unwrap();
    ctx.expect_true(join(owner - 1, outer, NO_JOB, &[]) == Err(6), "step 1");
    ctx.expect_true(limit(owner, outer, 2), "step 2");
    ctx.expect_true(join(owner, outer, NO_JOB, &[]) == Ok(()), "step 3");
    // A member enters a second, empty job, which moves into the first.
    ctx.expect_true(join(owner, inner, outer, &[]) == Ok(()), "step 4");
    ctx.expect_true(contains(outer, inner) && !contains(inner, outer), "step 5");
    ctx.expect_true(join(owner, outer, inner, &[inner]) == Err(5), "step 6");
    ctx.expect_true(join(owner, inner, other, &[inner]) == Err(5), "step 7");
    ctx.expect_true(join(owner, outer, NO_JOB, &[inner]) == Ok(()), "step 8");
    ctx.expect_true(join(owner, outer, NO_JOB, &[inner, outer]) == Err(1816), "step 9");
    ctx.expect_true(admits(inner, &[inner, outer]) && !admits(inner, &[inner, inner, outer]), "step 10");
    ctx.expect_true(admits(other, &[inner, inner, outer, other]), "step 11");
    ctx.expect_true(active(owner, outer, &[inner, outer, other]) == Some(2), "step 12");
    // Limits outlive the owner as long as there are members.
    cleanup(owner);
    ctx.expect_true(active(owner, outer, &[]) == None, "step 13");
    let next = create(owner, &[inner]).unwrap();
    ctx.expect_true(contains(outer, inner) && !contains(other, other), "step 14");
    ctx.expect_true(close(owner, next) && !close(owner, next), "step 15");
    let last = create(owner, &[]).unwrap();
    cleanup(owner);
    ctx.expect_true(contains(last, last) && !contains(next, next), "step 16");
}

fn released_children(ctx: &mut TestContext) {
    let owner = u64::MAX - 2;
    let outer = create(owner, &[]).unwrap();
    let inner = create(owner, &[]).unwrap();
    ctx.expect_true(join(owner, inner, outer, &[outer]) == Ok(()), "step 1");
    ctx.expect_true(for_child(inner) == inner && for_child(NO_JOB) == NO_JOB, "step 2");
    ctx.expect_true(!release_children(owner - 1, inner, true) && release_children(owner, inner, true), "step 3");
    // Only the job that lets it go loses the child.
    ctx.expect_true(for_child(inner) == outer, "step 4");
    ctx.expect_true(release_children(owner, outer, true) && for_child(inner) == NO_JOB, "step 5");
    ctx.expect_true(release_children(owner, inner, false) && for_child(inner) == inner, "step 6");
    cleanup(owner);
}
