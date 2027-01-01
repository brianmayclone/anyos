//! Records that programs read consist of their fields and nothing else.

use crate::arch::x86::virt::GuestSregs;
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::handlers::DisplayInfoFfi;
use crate::syscall::record::{bytes, filled, Record};
use crate::task::crash_info::CrashReport;

const PATTERN: u8 = 0xA5;

pub static SUITE: TestSuite = TestSuite {
    name: "syscall::record",
    cases: &[
        TestCase { name: "every_byte_belongs_to_a_field", run: test_fields },
        TestCase { name: "display_list_has_its_own_bytes", run: test_display_list },
        TestCase { name: "a_gap_is_noticed", run: test_gap },
    ],
};

/// Bytes that keep the pattern when every field is set.
fn left<R: Record>() -> usize {
    let mut memory = alloc::vec![PATTERN; core::mem::size_of::<R>()];
    for &(at, size) in R::FIELDS {
        memory[at..at + size].fill(0);
    }
    memory.iter().filter(|&&b| b == PATTERN).count()
}

fn test_fields(ctx: &mut TestContext) {
    ctx.expect_eq(left::<DisplayInfoFfi>(), 0, "display");
    ctx.expect_eq(left::<CrashReport>(), 0, "crash report");
    ctx.expect_eq(left::<GuestSregs>(), 0, "segment registers");
}

/// The list is built in memory that held something else before.
fn test_display_list(ctx: &mut TestContext) {
    let entries = crate::syscall::handlers::display_list_in_used_memory(PATTERN);
    ctx.expect_false(entries.is_empty(), "one display");
    ctx.expect_false(bytes(&entries).contains(&PATTERN), "no byte of the earlier content");
}

fn test_gap(ctx: &mut TestContext) {
    ctx.expect_eq(filled(&[(0, 4), (4, 8)]), 12, "without a gap");
    ctx.expect_eq(filled(&[(0, 4), (8, 8)]), 4, "ends at the gap");
}
