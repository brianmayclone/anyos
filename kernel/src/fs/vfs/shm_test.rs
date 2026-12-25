//! Anonymous files that occupy more than MAX_SHM_BYTES, as graphics drivers
//! use them: all their memory is one file that grows.
use super::shm::{create, get, large_pages, MAX_SHM_BYTES};
use super::*;
use crate::kunit::TestContext;

pub(crate) fn test(ctx: &mut TestContext) {
    // Nothing goes to the volume, but it brings the table of open files.
    if super::extent_test::on_test_volume(|| grow(ctx)).is_none() {
        ctx.expect_true(false, "the test volume is mounted");
    }
}

fn grow(ctx: &mut TestContext) {
    let Ok(id) = create("kunit-large", false) else {
        ctx.expect_true(false, "an anonymous file");
        return;
    };
    let before = large_pages();
    let (small, large) = (MAX_SHM_BYTES - 4096, MAX_SHM_BYTES + (8 << 20));
    ctx.expect_true(ftruncate_to(id, large).is_ok(), "the file is longer than the limit");
    if let Some((file, _)) = get(id) {
        ctx.expect_true(file.data.lock().object.occupy(small).is_ok(), "the first part is occupied");
        ctx.expect_true(large_pages() == before, "a small object does not count");
        ctx.expect_true(file.data.lock().object.occupy(large).is_ok(), "all of it is occupied");
        ctx.expect_true(large_pages() - before == (large / 4096) as usize, "a large object counts once");
        ctx.expect_true(file.data.lock().object.occupy(1 << 40).is_err(), "more than there is memory");
    }
    let (word, mut read) = (*b"last", [1u8; 4]);
    ctx.expect_true(write_at(id, large - 4, &word).is_ok(), "write to the end");
    ctx.expect_true(read_at(id, large - 4, &mut read).is_ok() && read == word, "read from the end");
    ctx.expect_true(ftruncate_to(id, 4096).is_ok() && large_pages() - before <= 1, "a shorter file gives memory back");
    decref(id);
    ctx.expect_true(large_pages() == before, "nothing is left");
}
