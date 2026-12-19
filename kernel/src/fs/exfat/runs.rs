//! Keep a single contiguous disk extent in the read plan itself. Only a
//! fragmented range needs a heap allocation while the exFAT lock is held.
use alloc::vec::Vec;

type Run = (u32, u32);

#[derive(Default)]
pub struct Runs(Storage);

#[derive(Default)]
enum Storage {
    #[default]
    Empty,
    One(Run),
    Many(Vec<Run>),
}

impl Runs {
    pub(super) fn push(&mut self, run: Run) {
        match &mut self.0 {
            Storage::Empty => self.0 = Storage::One(run),
            Storage::One(first) => {
                let mut runs = Vec::with_capacity(4);
                runs.push(*first);
                runs.push(run);
                self.0 = Storage::Many(runs);
            }
            Storage::Many(runs) => runs.push(run),
        }
    }
}

impl core::ops::Deref for Runs {
    type Target = [Run];

    fn deref(&self) -> &[Run] {
        match &self.0 {
            Storage::Empty => &[],
            Storage::One(run) => core::slice::from_ref(run),
            Storage::Many(runs) => runs,
        }
    }
}
