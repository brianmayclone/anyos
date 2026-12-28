//! What a player can read up on: open tasks, pages that were found, what was
//! decided and how people think of them.

use alloc::vec::Vec;

use super::tasks::{self, Need, Task};
use super::{Story, Who};

#[derive(Clone, Copy)]
pub enum Entry {
    Task(&'static Task),
    /// A diary of the plant, and a page from an old place.
    Page(u8),
    Sheet(u8),
    Person(Who),
    /// All answers so far.
    Decisions,
}

/// Parts of the list, in this order.
pub const PARTS: [&str; 4] = ["Story", "Beside the way", "Found", "People"];

impl Entry {
    pub fn part(&self) -> usize {
        match self {
            Self::Task(t) => t.side as usize,
            Self::Page(_) | Self::Sheet(_) => 2,
            Self::Person(_) | Self::Decisions => 3,
        }
    }
}

/// What was collected for a need, also after its task is over.
fn gathered(story: &Story, is: impl Fn(&Need) -> bool, all: u16) -> u16 {
    let has = |t: &&Task| t.needs.iter().any(&is);
    match tasks::all().find(has) {
        Some(t) if story.is_done(t.number) => all,
        Some(t) => t.needs.iter().find(|n| is(n)).map_or(0, |n| story.counted(*n)),
        None => 0,
    }
}

/// Somebody has come into the story.
fn met(story: &Story, who: Who) -> bool {
    let tells = |t: &Task| t.told.is_some_and(|(by, _)| by == who);
    tasks::all().any(|t| tells(t) && story.is_done(t.number)) || story.open().any(tells)
}

pub fn entries(story: &Story) -> Vec<Entry> {
    let mut out: Vec<Entry> = story.open().map(Entry::Task).collect();
    let read = gathered(story, |n| *n == Need::Read, u16::MAX);
    out.extend((0..super::pages::PAGES.len() as u8).filter(|i| read >> i & 1 == 1).map(Entry::Page));
    let most = super::sheets::SHEETS.len() as u16;
    let sheets = gathered(story, |n| matches!(n, Need::Pages(_)), most).min(most);
    out.extend((0..sheets as u8).map(Entry::Sheet));
    out.extend(Who::ALL.into_iter().filter(|w| met(story, *w)).map(Entry::Person));
    if (0..super::choices::CHOICES.len() as u8).any(|c| story.way(c).is_some()) {
        out.push(Entry::Decisions);
    }
    out
}

/// How somebody thinks of the player.
pub fn thinks(trust: i8) -> &'static str {
    match trust {
        6.. => "Would go through fire for you.",
        3..=5 => "Trusts you.",
        0..=2 => "Is still getting to know you.",
        -4..=-1 => "Has doubts about you.",
        _ => "Is bitterly disappointed in you.",
    }
}
