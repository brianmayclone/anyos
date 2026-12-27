//! Lengths that cannot be computed before layout: `min()`, `max()` and
//! `clamp()` of percentages and other lengths
//! (https://www.w3.org/TR/css-values-4/#comp-func).
//!
//! A style stores a percentage in hundredths. Numbers from [`FIRST`] on stand
//! for an expression in a table that only grows, so that styles stay small
//! and can be compared and copied as before.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Node {
    /// Hundredths of pixels and of percent.
    Linear(i32, i32),
    Min(u16, u16),
    Max(u16, u16),
    Sum(u16, u16),
    Scale(u16, f64),
    /// `round()`, `mod()` or `rem()` of a value and a step.
    Step(u16, u16, Stepping),
}

/// https://www.w3.org/TR/css-values-4/#round-func
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stepping {
    Nearest,
    Up,
    Down,
    ToZero,
    Mod,
    Rem,
}

impl Stepping {
    /// `step` is not zero.
    pub(crate) fn apply(self, value: f64, step: f64) -> f64 {
        let ratio = value / step;
        let zero = ratio as i64 as f64;
        let down = if zero > ratio { zero - 1.0 } else { zero };
        match self {
            Self::Mod => value - down * step,
            Self::Rem => value - zero * step,
            Self::Down => down * step,
            Self::Up => (if down < ratio { down + 1.0 } else { down }) * step,
            Self::ToZero => zero * step,
            Self::Nearest => (if ratio - down >= 0.5 { down + 1.0 } else { down }) * step,
        }
    }
}

const SLOTS: usize = 4096;
/// Beyond every percentage that a style sheet can name.
const FIRST: i32 = 1 << 30;
static TABLE: [AtomicPtr<Vec<Node>>; SLOTS] = [const { AtomicPtr::new(core::ptr::null_mut()) }; SLOTS];

/// The number for an expression. Its last node is the result.
pub(crate) fn intern(nodes: &[Node]) -> Option<i32> {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for node in nodes {
        let (kind, a, b) = match *node {
            Node::Linear(px, percent) => (1, px as u64, percent as u64),
            Node::Min(a, b) => (2, a as u64, b as u64),
            Node::Max(a, b) => (3, a as u64, b as u64),
            Node::Sum(a, b) => (4, a as u64, b as u64),
            Node::Scale(a, factor) => (5, a as u64, factor.to_bits()),
            Node::Step(a, b, how) => (6 + how as u64, a as u64, b as u64),
        };
        for part in [kind, a, b] {
            hash = (hash ^ part).wrapping_mul(0x100_0000_01b3);
            hash ^= hash >> 29;
        }
    }
    let mut fresh: *mut Vec<Node> = core::ptr::null_mut();
    let mut found = None;
    for step in 0..64 {
        let slot = (hash as usize).wrapping_add(step) % SLOTS;
        let mut entry = TABLE[slot].load(Ordering::Acquire);
        if entry.is_null() {
            if fresh.is_null() {
                fresh = Box::into_raw(Box::new(nodes.to_vec()));
            }
            match TABLE[slot].compare_exchange(core::ptr::null_mut(), fresh, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(FIRST + slot as i32),
                Err(other) => entry = other,
            }
        }
        // SAFETY: entries are never changed or freed once they are in the table.
        if unsafe { &*entry }.as_slice() == nodes {
            found = Some(FIRST + slot as i32);
            break;
        }
    }
    if !fresh.is_null() {
        // SAFETY: it did not get into the table, so nothing else knows it.
        drop(unsafe { Box::from_raw(fresh) });
    }
    found
}

fn nodes(percent: i32) -> Option<&'static [Node]> {
    let slot = usize::try_from(percent.checked_sub(FIRST)?).ok()?;
    let entry = TABLE.get(slot)?.load(Ordering::Acquire);
    // SAFETY: entries are never changed or freed once they are in the table.
    (!entry.is_null()).then(|| unsafe { &*entry }.as_slice())
}

/// Whether the number stands for more than a share.
pub(crate) fn is_expression(percent: i32) -> bool {
    percent >= FIRST
}

/// The length of a stored percentage of `basis`.
pub(crate) fn percent_of(basis: i32, percent: i32) -> i32 {
    if percent < FIRST {
        return (basis as i64 * percent as i64 / 10_000) as i32;
    }
    nodes(percent).map_or(0, |nodes| evaluate(nodes, nodes.len().saturating_sub(1), basis as f64) as i32)
}

fn evaluate(nodes: &[Node], index: usize, basis: f64) -> f64 {
    let value = |index: u16| evaluate(&nodes[..index as usize + 1], index as usize, basis);
    match nodes.get(index) {
        Some(&Node::Linear(px, percent)) => px as f64 / 100.0 + basis * percent as f64 / 10_000.0,
        Some(&Node::Min(a, b)) => value(a).min(value(b)),
        Some(&Node::Max(a, b)) => value(a).max(value(b)),
        Some(&Node::Sum(a, b)) => value(a) + value(b),
        Some(&Node::Scale(a, factor)) => value(a) * factor,
        Some(&Node::Step(a, b, how)) => match value(b) {
            0.0 => 0.0,
            step => how.apply(value(a), step),
        },
        None => 0.0,
    }
}
