//! VirtualQuery for memory that belongs to a program but to no allocation of
//! its own: the TEB of each thread, the PEB, and tables of the runtime.
//! Windows reports them as committed private memory. Garbage collectors walk
//! the whole address space and give up at an address without an answer.

use super::PAGE_SIZE;

/// Pages to look at in each direction. A longer range is reported in parts,
/// which a program cannot tell from separate allocations.
const REACH: u64 = 64;
const NO_ACCESS: u32 = 1;

/// The range around `page` of equal protection: allocation, end, protection.
/// `protection` reads a page, zero means that nobody can access it.
/// `owned` says that another kind of region or free memory starts there.
pub(super) fn around(
    page: u64,
    limit: u64,
    protection: impl Fn(u64) -> u32,
    owned: impl Fn(u64) -> bool,
) -> (u64, u64, u32) {
    let kind = protection(page);
    let same = |at: u64| protection(at) == kind && !owned(at);
    let (mut start, mut end) = (page, page + PAGE_SIZE);
    while end < limit && end - page < REACH * PAGE_SIZE && same(end) {
        end += PAGE_SIZE;
    }
    while start >= PAGE_SIZE && page - start < REACH * PAGE_SIZE && same(start - PAGE_SIZE) {
        start -= PAGE_SIZE;
    }
    (start, end, if kind == 0 { NO_ACCESS } else { kind })
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    // Pages 10 to 12 can be written, 13 not at all, 14 belongs to a program.
    let protection = |at: u64| if (10..13).contains(&(at / PAGE_SIZE)) { 4 } else { 0 };
    let owned = |at: u64| at / PAGE_SIZE < 10 || at / PAGE_SIZE == 14;
    let ask = |page: u64, limit: u64| {
        let (start, end, kind) = around(page * PAGE_SIZE, limit * PAGE_SIZE, protection, owned);
        (start / PAGE_SIZE, end / PAGE_SIZE, kind)
    };
    ctx.expect_eq(ask(10, 100), (10, 13, 4), "first writable page");
    ctx.expect_eq(ask(12, 100), (10, 13, 4), "last writable page");
    ctx.expect_eq(ask(13, 100), (13, 14, NO_ACCESS), "inaccessible page before an owned range");
    ctx.expect_eq(ask(11, 12), (10, 12, 4), "end at the address limit");
    let (start, end, _) = around(1000 * PAGE_SIZE, 1 << 40, |_| 2, |_| false);
    ctx.expect_eq((start / PAGE_SIZE, end / PAGE_SIZE), (1000 - REACH, 1000 + REACH), "bounded search in both directions");
}
