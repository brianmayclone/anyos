//! Which graphics card the user wants for programs, for all of them and for single ones.
//!
//! A single one has its choice in a variable, which the desktop sets when it starts.
//! Everything that it starts has the same one, also programs of other systems.
use super::routing::choice::{Card, Wish};
use crate::{memory::address::PhysAddr, task::env};
use core::sync::atomic::{AtomicU64, Ordering};
use libgpu_abi::adapter::{program_word, unpack, PERFORMANCE, PROGRAM_KEY, SAVING};

static ALL: AtomicU64 = AtomicU64::new(0);

/// The signed-in user's choice. Programs that already draw keep their card.
pub fn prefer(wanted: u64) {
    ALL.store(wanted, Ordering::Release);
}

/// The card that the user has chosen for all programs
pub fn card() -> Option<Card> {
    match wish(ALL.load(Ordering::Acquire)) {
        Wish::Card(card) => Some(card),
        _ => None,
    }
}

fn wish(value: u64) -> Wish {
    match value {
        SAVING => Wish::Saving,
        PERFORMANCE => Wish::Performance,
        _ => match unpack(value) {
            Some((bdf, vendor, device)) => Wish::Card(Card { bdf, vendor, device }),
            None if crate::arch::hal::on_battery() => Wish::Saving,
            None => Wish::Performance,
        },
    }
}

/// For the program with this address space
pub fn of(space: u64) -> Wish {
    let word = env::get(space, PROGRAM_KEY);
    let own = [SAVING, PERFORMANCE].into_iter().find(|w| word.is_some() && program_word(*w) == word.as_deref());
    wish(own.unwrap_or_else(|| ALL.load(Ordering::Acquire)))
}

/// For a program that does not get all variables of the one that starts it
pub fn inherit(child: PhysAddr) {
    let parent = crate::task::scheduler::current_thread_page_directory();
    if let Some(word) = parent.and_then(|p| env::get(p.as_u64(), PROGRAM_KEY)) {
        env::set(child.as_u64(), PROGRAM_KEY, &word);
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    // No address space has these numbers.
    const PARENT: u64 = u64::MAX - 1;
    const CHILD: u64 = u64::MAX - 2;
    let before = ALL.swap(SAVING, Ordering::AcqRel);
    ctx.expect_true(of(PARENT) == Wish::Saving, "the choice for all programs");
    env::set(PARENT, PROGRAM_KEY, "performance");
    ctx.expect_true(of(PARENT) == Wish::Performance, "its own choice counts");
    env::clone_env(PARENT, CHILD);
    ctx.expect_true(of(CHILD) == Wish::Performance, "also for what it starts");
    env::set(CHILD, PROGRAM_KEY, "something");
    ctx.expect_true(of(CHILD) == Wish::Saving, "an unknown word says nothing");
    let some = Card { bdf: 0x100, vendor: 0x10de, device: 0x1d34 };
    prefer(libgpu_abi::adapter::pack(some.bdf, some.vendor, some.device));
    ctx.expect_true(of(CHILD) == Wish::Card(some) && card() == Some(some), "a certain card");
    env::cleanup(PARENT);
    env::cleanup(CHILD);
    ALL.store(before, Ordering::Release);
}
