//! Bounded path cache. A hash selects only the bucket. Callers must still
//! compare the complete path, root and lookup flags before reusing a result.
use alloc::vec::Vec;

const WAYS: usize = 8;

pub(super) struct Cache<T, const SETS: usize> {
    buckets: [Vec<T>; SETS],
}

impl<T, const SETS: usize> Cache<T, SETS> {
    pub(super) const fn new() -> Self {
        Self {
            buckets: [const { Vec::new() }; SETS],
        }
    }

    pub(super) fn bucket(path: &str) -> usize {
        let hash = path.bytes().fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        });
        (hash ^ (hash >> 16)) as usize % SETS
    }

    pub(super) fn entries(&self, index: usize) -> &[T] {
        &self.buckets[index]
    }

    pub(super) fn insert(&mut self, index: usize, item: T, matches: impl Fn(&T, &T) -> bool) {
        let bucket = &mut self.buckets[index];
        if let Some(old) = bucket.iter_mut().find(|old| matches(old, &item)) {
            *old = item;
            return;
        }
        if bucket.len() == WAYS {
            bucket.remove(0);
        }
        bucket.push(item);
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        for bucket in &mut self.buckets {
            bucket.retain(&mut keep);
        }
    }
}
