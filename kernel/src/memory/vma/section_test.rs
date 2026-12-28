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
    commit_across_pieces(ctx);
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
    // Simulate pressure for this section without draining the test machine.
    let low = crate::memory::pager::reserve_frames();
    let next = (last / 4096) as usize + 1;
    ctx.expect_true(pages.frame(next, || low).is_none(), "leave the reserve untouched");
    ctx.expect_true(pages.frame(next, || 0).is_none(), "a refused page has no frame");
    let mut samples = [low + 1, low - 1].into_iter();
    let raced = pages.frame(next, || samples.next().unwrap_or(0));
    ctx.expect_true(raced.is_none(), "a competing allocation crossed the reserve");
    ctx.expect_true(pages.frame(next, || 0).is_none(), "the lost race left no resident frame");
    let mut samples = [low + 1, low].into_iter();
    let allocated = pages.frame(next, || samples.next().unwrap_or(0));
    ctx.expect_true(allocated.is_some(), "retry when a frame is available");
    ctx.expect_true(pages.frame(next, || 0) == allocated, "a resident page needs no new frame");
    ctx.expect_true(frame(SECOND, b + 4096) == allocated.map(|f| f.as_u64()), "the other view sees the retry");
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

fn commit_across_pieces(ctx: &mut TestContext) {
    let Some(pages) = SharedPages::new(VIEW) else {
        ctx.expect_true(false, "reserve two pieces");
        return;
    };
    let (Some(a), Some(b)) = (view(FIRST, &pages, 0), view(SECOND, &pages, 0)) else {
        ctx.expect_true(false, "map both views of the reservation");
        return;
    };
    let edge = 512 * 4096;
    let start = a + edge - 8192;
    let end = a + edge + 4096;
    ctx.expect_true(reservation::commit(FIRST, start, start + 4096, 4), "commit an earlier page");
    let old = frame(FIRST, start);
    pages.fail_next_piece();
    ctx.expect_true(!reservation::commit(FIRST, start, end, 4), "the second piece cannot be allocated");
    let other = b + edge - 4096;
    let state = |at| reservation::query(SECOND, at).map(|(_, end, _, now, _)| (end, now));
    ctx.expect_true(state(other) == Some((b + VIEW, 0)), "neither side of the boundary was committed");
    ctx.expect_true(old.is_some() && frame(SECOND, other - 4096) == old, "the old frame survives failure");
    ctx.expect_true(reservation::commit(FIRST, start, end, 4), "retry across the boundary");
    ctx.expect_true(state(other) == Some((other + 8192, 4)), "both pages are now committed");
    ctx.expect_true(frame(SECOND, other - 4096) == old, "retry preserves the old frame");
    free_region64(FIRST, a, VIEW);
    free_region64(SECOND, b, VIEW);
}
