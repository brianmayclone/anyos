//! Sizes and places of all columns or all rows. Only those that differ from the
//! usual size are kept, so a million rows need no memory and are found at once.
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq)]
struct Other {
    index: u32,
    size: i32,
    /// Where it begins
    start: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    count: u32,
    usual: i32,
    others: Vec<Other>,
}

impl Axis {
    /// `others` must be sorted by index, each index at most once.
    pub fn new(count: u32, usual: i32, others: impl IntoIterator<Item = (u32, i32)>) -> Self {
        let usual = usual.max(1);
        let mut list: Vec<Other> = Vec::new();
        for (index, size) in others {
            if size == usual || index >= count {
                continue;
            }
            let start = match list.last() {
                Some(last) => last.start + last.size as i64 + (index - last.index - 1) as i64 * usual as i64,
                None => index as i64 * usual as i64,
            };
            list.push(Other { index, size: size.max(0), start });
        }
        Axis { count, usual, others: list }
    }
    pub fn count(&self) -> u32 {
        self.count
    }
    /// 0 when hidden.
    pub fn size(&self, index: u32) -> i32 {
        self.others.binary_search_by_key(&index, |o| o.index).map_or(self.usual, |at| self.others[at].size)
    }
    /// Where a column or row begins. `count` gives the end of all.
    pub fn start(&self, index: u32) -> i64 {
        let index = index.min(self.count);
        match self.others.partition_point(|o| o.index < index).checked_sub(1) {
            Some(at) => {
                let o = &self.others[at];
                o.start + o.size as i64 + (index - o.index - 1) as i64 * self.usual as i64
            }
            None => index as i64 * self.usual as i64,
        }
    }
    pub fn length(&self) -> i64 {
        self.start(self.count)
    }
    /// The one at a place, never a hidden one. Places outside give the first or last.
    pub fn at(&self, place: i64) -> u32 {
        let place = place.max(0);
        let found = match self.others.partition_point(|o| o.start <= place).checked_sub(1) {
            Some(at) => {
                let o = &self.others[at];
                if place < o.start + o.size as i64 {
                    return o.index;
                }
                o.index as i64 + 1 + (place - o.start - o.size as i64) / self.usual as i64
            }
            None => place / self.usual as i64,
        };
        if found < self.count as i64 {
            return found as u32;
        }
        self.shown(self.count - 1, false).unwrap_or(self.count - 1)
    }
    /// The nearest one that is not hidden, itself or further on in one direction.
    pub fn shown(&self, mut index: u32, forward: bool) -> Option<u32> {
        while self.size(index) == 0 {
            index = if forward { index.checked_add(1).filter(|&i| i < self.count)? } else { index.checked_sub(1)? };
        }
        Some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_back() {
        let axis = Axis::new(100, 20, [(0, 30), (3, 0), (4, 0), (7, 5), (99, 50)]);
        let mut place = 0;
        for i in 0..100 {
            assert_eq!(axis.start(i), place, "{i}");
            for p in [place, place + axis.size(i) as i64 - 1] {
                if axis.size(i) > 0 {
                    assert_eq!(axis.at(p), i, "place {p}");
                }
            }
            place += axis.size(i) as i64;
        }
        assert_eq!(axis.length(), place);
        assert_eq!(axis.at(place + 1000), 99);
        assert_eq!(axis.at(-5), 0);
        assert_eq!(axis.shown(3, true), Some(5));
        assert_eq!(axis.shown(4, false), Some(2));
    }

    #[test]
    fn a_million_rows() {
        let axis = Axis::new(1_048_576, 20, (0..500_000).map(|i| (i * 2, 0)));
        assert_eq!(axis.length(), 548_576 * 20);
        assert_eq!(axis.at(axis.start(777_777)), 777_777);
        // The last ones are hidden
        let axis = Axis::new(10, 20, [(8, 0), (9, 0)]);
        assert_eq!(axis.at(1 << 40), 7);
    }
}
