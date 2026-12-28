//! Large sections whose pages come with their first use: what they cost, who
//! sees which page, and that all of it is free again on every way out.
use super::{clone_for_fork, destroy_process, free_region64, init_process, live_mmap, reservation, VMA_REGISTRY, MMAP_BASE};
use crate::fs::vfs::shm::{large_pages, MAX_SHM_BYTES};
use crate::kunit::TestContext;
use crate::memory::address::PhysAddr;
use reservation::SharedPages;

// Address spaces that no processor ever loads. Only the table is used.
const FIRST: PhysAddr = PhysAddr::new(0x0bad_1000);
const SECOND: PhysAddr = PhysAddr::new(0x0bad_2000);
const SIZE: u64 = MAX_SHM_BYTES + (8 << 20);
const VIEW: u64 = 4 << 20;

fn frame(pd: PhysAddr, addr: u64) -> Option<u64> {
    live_mmap(&mut VMA_REGISTRY.lock(), pd, addr, |_, shared| shared).map(|frame| frame.as_u64())
}

fn view(pd: PhysAddr, pages: &alloc::sync::Arc<SharedPages>, offset: u64) -> Option<u64> {
    reservation::map_shared(pd, None, VIEW, pages.clone(), offset, true, true)
}

pub(crate) fn test(ctx: &mut TestContext) {
    let before = large_pages();
    init_process(FIRST, u64::from(MMAP_BASE));
    init_process(SECOND, u64::from(MMAP_BASE));
    round(ctx, before);
    destroy_process(FIRST);
    destroy_process(SECOND);
    ctx.expect_true(large_pages() == before, "nothing is left");
}

fn round(ctx: &mut TestContext, before: usize) {
    ctx.expect_true(SharedPages::committed(1 << 45).is_none(), "more than there is memory");
    ctx.expect_true(large_pages() == before, "a refused section does not count");
    let Some(pages) = SharedPages::committed(SIZE) else {
        ctx.expect_true(false, "a large section");
        return;
    };
    ctx.expect_true(large_pages() - before == (SIZE / 4096) as usize, "its room counts from the start");
    // The view crosses the pieces of the page list.
    let last = SIZE - VIEW;
    let (Some(a), Some(b)) = (view(FIRST, &pages, last), view(SECOND, &pages, last)) else {
        ctx.expect_true(false, "a view in two programs");
        return;
    };
    ctx.expect_true(view(FIRST, &pages, SIZE - VIEW / 2).is_none(), "no view past the end");
    let whole = |at| reservation::query(FIRST, at).map(|(base, end, _, now, shared)| (base, end, now, shared));
    ctx.expect_true(whole(a) == Some((a, a + VIEW, 4, true)), "all of the view is committed");
    let first = frame(FIRST, a + VIEW - 4096);
    ctx.expect_true(first.is_some() && first == frame(SECOND, b + VIEW - 4096), "both see the same page");
    ctx.expect_true(first != frame(FIRST, a), "another page has its own frame");
    ctx.expect_true(whole(a + 4096) == Some((a, a + VIEW, 4, true)), "a used page changes nothing");
    // The handle goes first, then a view, then a program ends.
    drop(pages);
    free_region64(FIRST, a, VIEW);
    ctx.expect_true(first == frame(SECOND, b + VIEW - 4096), "the page outlives the other view");
    ctx.expect_true(large_pages() - before == (SIZE / 4096) as usize, "a view keeps the room");
    destroy_process(SECOND);
    ctx.expect_true(large_pages() == before, "the last program gives it back");

    // A child sees the section too and may outlive its parent.
    if let Some(at) = SharedPages::committed(SIZE).and_then(|pages| view(FIRST, &pages, 0)) {
        let own = frame(FIRST, at);
        clone_for_fork(FIRST, SECOND);
        destroy_process(FIRST);
        ctx.expect_true(own.is_some() && own == frame(SECOND, at), "the child has the page of its parent");
        destroy_process(SECOND);
        ctx.expect_true(large_pages() == before, "the child gives it back");
    } else {
        ctx.expect_true(false, "a section for a child");
    }

    // Only a section that is reserved needs a commit first.
    init_process(FIRST, u64::from(MMAP_BASE));
    if let Some(at) = SharedPages::new(SIZE).and_then(|pages| view(FIRST, &pages, 0)) {
        ctx.expect_true(large_pages() == before && frame(FIRST, at).is_none(), "reserved pages cost nothing");
        ctx.expect_true(whole(at) == Some((at, at + VIEW, 0, true)), "all of it is reserved");
        ctx.expect_true(reservation::commit(FIRST, at + 8192, at + 12288, 4), "commit one page");
        ctx.expect_true(whole(at) == Some((at, at + 8192, 0, true)), "reserved up to that page");
        ctx.expect_true(whole(at + 8192) == Some((at, at + 12288, 4, true)), "only one is committed");
        ctx.expect_true(whole(at + 12288) == Some((at, at + VIEW, 0, true)), "the rest is reserved");
    }
}
