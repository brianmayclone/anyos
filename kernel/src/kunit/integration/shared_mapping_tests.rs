//! Two threads write back the same shared mapping of a file, and the first one
//! meets an error. The second one must not report success for data that is
//! still missing. A file system in user space answers, so the order is fixed.
use crate::fs::fuse::{self, FuseSession, PendingReply};
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::memory::{address::{PhysAddr, VirtAddr}, physical, virtual_mem, vma};
use crate::syscall::linux::sync_shared_mapping;
use crate::task::scheduler;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use fuse_proto::{Attr, Reply, ReplyPayload, Request};

pub static SUITE: TestSuite = TestSuite {
    name: "shared_mapping",
    cases: &[TestCase { name: "a_failed_write_is_not_lost", run: a_failed_write_is_not_lost }],
};

const MOUNT: &str = "/mnt/kunit-shared";
const AT: u64 = 0x7000_0000;
const PAGE: u64 = 4096;
const EIO: i32 = 5;
/// A thread that has not answered yet
const OPEN: i32 = -1;
/// Ticks without a request after which something is stuck
const PATIENCE: u32 = 2000;

static SPACE: AtomicU64 = AtomicU64::new(0);
/// Threads that still use the address space
static INSIDE: AtomicU32 = AtomicU32::new(0);
static ANSWERS: [AtomicI32; 2] = [const { AtomicI32::new(OPEN) }; 2];

fn start(entry: extern "C" fn(), name: &str) {
    INSIDE.fetch_add(1, Ordering::AcqRel);
    scheduler::spawn(entry, 100, name);
}

fn sync(which: usize) {
    let pd = PhysAddr::new(SPACE.load(Ordering::Acquire));
    scheduler::set_kernel_thread_page_table(pd);
    if which == 0 {
        virtual_mem::shared_dirty::mark(AT);
    }
    let answer = sync_shared_mapping(pd).err().unwrap_or(0);
    ANSWERS[which].store(answer, Ordering::Release);
    scheduler::set_kernel_thread_page_table(PhysAddr::new(virtual_mem::kernel_cr3()));
    INSIDE.fetch_sub(1, Ordering::AcqRel);
    scheduler::exit_current(0);
}

extern "C" fn first() {
    sync(0);
}

extern "C" fn second() {
    sync(1);
}

fn attr(ino: u64) -> Attr {
    let (kind, mode) = if ino == 1 { (2, 0o40777) } else { (1, 0o100666) };
    Attr { ino, size: PAGE, blocks: 8, mode, nlink: 1, uid: 0, gid: 0, kind, crtime_secs: 0, mtime_secs: 0, ctime_secs: 0 }
}

/// Answer until both threads are done. Returns how many writes came.
fn serve(session: &FuseSession) -> u32 {
    let now = crate::arch::hal::timer_current_ticks;
    let (mut since, mut writes) = (now(), 0);
    while ANSWERS.iter().any(|a| a.load(Ordering::Acquire) == OPEN) && now().wrapping_sub(since) < PATIENCE {
        let Some(pending) = session.pop_request() else {
            scheduler::sleep_until(now().wrapping_add(1));
            continue;
        };
        since = now();
        let request = bincode::serde::decode_from_slice(&pending.body, bincode::config::legacy()).map(|(r, _)| r);
        let reply = match request {
            Ok(Request::Getattr { ino }) => ReplyPayload::Ok(Reply::Getattr(attr(ino))),
            Ok(Request::Lookup { .. }) => ReplyPayload::Ok(Reply::Lookup(attr(2))),
            Ok(Request::Open { .. }) => ReplyPayload::Ok(Reply::Open { fh: 1, flags: 0 }),
            Ok(Request::Release { .. }) => ReplyPayload::Ok(Reply::Release),
            Ok(Request::Write { data, .. }) => {
                writes += 1;
                if writes == 1 {
                    // The page counts as unchanged now. Let the second thread look.
                    start(second, "kunit-sync2");
                    scheduler::sleep_until(now().wrapping_add(100));
                    ReplyPayload::Err { errno: EIO, message: None }
                } else {
                    ReplyPayload::Ok(Reply::Write { written: data.len() as u32 })
                }
            }
            _ => ReplyPayload::Err { errno: 38, message: None },
        };
        if let Ok(body) = bincode::serde::encode_to_vec(&reply, bincode::config::legacy()) {
            let _ = session.deliver_reply(PendingReply { unique: pending.unique, body });
        }
    }
    writes
}

fn a_failed_write_is_not_lost(ctx: &mut TestContext) {
    let ran = crate::fs::vfs::extent_test::on_test_root(|| one_write_fails(ctx)).is_some();
    ctx.expect_true(ran, "test volume mounted");
}

fn one_write_fails(ctx: &mut TestContext) {
    let (Some(pd), Some(frame)) = (virtual_mem::create_user_page_directory_no_low_identity(), physical::alloc_frame())
    else {
        ctx.expect_true(false, "memory for an address space");
        return;
    };
    let flags = virtual_mem::PAGE_WRITABLE | virtual_mem::PAGE_USER;
    ctx.expect_true(virtual_mem::map_page_in_pd(pd, VirtAddr::new(AT), frame, flags), "page mapped");
    vma::init_process(pd, AT);
    let path = alloc::format!("{MOUNT}/file");
    ctx.expect_true(vma::alloc_fixed_region64(pd, AT, PAGE)
        && vma::shared_files::register(pd, AT, PAGE, (path, 1), 0, None, None), "file mapped");
    let session = Arc::new(FuseSession::new());
    let id = fuse::register_session(session.clone());
    ctx.expect_true(crate::fs::vfs::mount_fuse(MOUNT, id).is_ok(), "file system mounted");
    SPACE.store(pd.as_u64(), Ordering::Release);

    start(first, "kunit-sync1");
    let writes = serve(&session);
    ctx.expect_eq(ANSWERS[0].load(Ordering::Acquire), EIO, "the first thread reports the error");
    ctx.expect_eq(ANSWERS[1].load(Ordering::Acquire), 0, "the second one succeeds");
    ctx.expect_eq(writes, 2, "because it has written the page again");

    // This also ends a call that still waits for an answer.
    session.close();
    let now = crate::arch::hal::timer_current_ticks;
    let since = now();
    while INSIDE.load(Ordering::Acquire) != 0 && now().wrapping_sub(since) < PATIENCE {
        scheduler::sleep_until(now().wrapping_add(1));
    }
    let left = INSIDE.load(Ordering::Acquire) == 0;
    ctx.expect_true(left, "both threads have left the address space");
    let _ = crate::fs::vfs::umount_fs(MOUNT);
    fuse::unregister_session(id);
    if left {
        vma::destroy_process(pd);
        virtual_mem::destroy_user_page_directory(pd);
    }
}
